//! Delta X Paint end to end: the trial programs the plugin writes, tried on the simulated
//! Elbot as the plugin tries them (a dry run with the tool's path).
//!
//! - `paint-face-elbot.gscript`: a 300 × 200 face of the work frame "Panel", which leans 30°
//!   from level, painted by seven passes with the named tool "Gun". Every point sprayed is at
//!   the gun's stand-off from the face, on one of seven evenly spaced passes, the gun square
//!   to the face; the gun goes on and off past the edges, and is at its speed over the face.
//! - `paint-glue-elbot.gscript`: beads along the plate drawing (`fixtures/paths/plate.dxf`)
//!   on the level work frame "Jig", each stroke one path with the gun on: every point glued is
//!   at the nozzle's height over the part.
//!
//! The plugin's tests keep them equal to what it writes (`plugins/paint/src/paint.test.ts`).

use deltax_core::dry_run::{DryRunPoint, DryRunRequest, DryRunRobot, DryRunVerdict};
use deltax_core::*;
use deltax_protocol::arm::ArmGeometry;
use deltax_sim::{SimOptions, Simulator};
use std::sync::Arc;

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

fn fixture(name: &str) -> String {
    let path = format!(
        "{}/../../fixtures/plugins/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).expect("fixture")
}

const GUN: f64 = 150.0;
const JIG: [[f64; 3]; 3] = [
    [-150.0, 600.0, 300.0],
    [150.0, 600.0, 300.0],
    [-150.0, 800.0, 300.0],
];
const PANEL: [[f64; 3]; 3] = [
    [-150.0, 700.0, 250.0],
    [250.0, 700.0, 250.0],
    [-150.0, 873.2, 350.0],
];

/// A simulated Elbot on a loopback port, connected, with the tool "Gun" and the frames "Jig"
/// and "Panel" (the plugin's test robot). No tool is in use at the start: the programs pick
/// the gun with useTool, and the try follows its tip from then on.
async fn elbot(dir: &tempfile::TempDir) -> (Arc<Engine>, Simulator, String) {
    let engine = Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .expect("engine starts");
    let sim = Simulator::spawn(
        "elbot",
        SimOptions {
            time_scale: 40.0,
            start_homed: false,
        },
    )
    .expect("simulator starts");
    let addr = sim.serve_tcp("127.0.0.1:0").await.expect("tcp served");
    let info = engine
        .quick_connect(
            LinkConfig::Tcp {
                host: addr.ip().to_string(),
                port: addr.port(),
            },
            Some("elbot".to_string()),
            manual(),
        )
        .await
        .expect("Elbot connects");
    let id = info.config.id.clone();
    assert_eq!(id, "robot0", "the fixtures are written for robot0");
    let mut config = info.config;
    config.options.tools = vec![NamedTool {
        name: "Gun".into(),
        length: GUN,
        offset: None,
        mass: None,
    }];
    let frame = |name: &str, p: [[f64; 3]; 3]| WorkFrame {
        name: name.into(),
        origin: p[0],
        x_point: p[1],
        plane_point: p[2],
    };
    config.options.frames = vec![frame("Jig", JIG), frame("Panel", PANEL)];
    engine.update_device(config, manual()).unwrap();
    (engine, sim, id)
}

/// The Elbot's arm, as its built-in profile describes it.
fn arm() -> ArmGeometry {
    let text = std::fs::read_to_string(format!(
        "{}/../../profiles/elbot.toml",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("the Elbot's profile");
    let section = text.split("[robot.arm]").nth(1).expect("an arm section");
    let numbers = |key: &str| -> Vec<f64> {
        let line = section
            .lines()
            .find(|l| l.split('=').next().map(str::trim) == Some(key))
            .unwrap_or_else(|| panic!("{key} in the arm section"));
        line.split_once('=')
            .unwrap()
            .1
            .split([',', '[', ']'])
            .filter_map(|s| s.trim().parse().ok())
            .collect()
    };
    let six = |key: &str| <[f64; 6]>::try_from(numbers(key)).expect("six numbers");
    let t = numbers("tool");
    ArmGeometry {
        a: six("a"),
        d: six("d"),
        alpha: six("alpha"),
        offset: six("offset"),
        direction: six("direction"),
        base_turn: numbers("base_turn")[0],
        tool: [[t[0], t[1], t[2]], [t[3], t[4], t[5]], [t[6], t[7], t[8]]],
        min: six("min"),
        max: six("max"),
    }
}

/// A frame's origin and unit X, Y, Z (robot coordinates).
fn axes(p: [[f64; 3]; 3]) -> [[f64; 3]; 4] {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |a: [f64; 3]| {
        let n = dot(a, a).sqrt();
        [a[0] / n, a[1] / n, a[2] / n]
    };
    let x = unit(sub(p[1], p[0]));
    let q = sub(p[2], p[0]);
    let k = dot(q, x);
    let y = unit([q[0] - k * x[0], q[1] - k * x[1], q[2] - k * x[2]]);
    let z = [
        x[1] * y[2] - x[2] * y[1],
        x[2] * y[0] - x[0] * y[2],
        x[0] * y[1] - x[1] * y[0],
    ];
    [p[0], x, y, z]
}

/// A robot point in the frame's coordinates.
fn in_frame(f: &[[f64; 3]; 4], p: [f64; 3]) -> [f64; 3] {
    let d = [p[0] - f[0][0], p[1] - f[0][1], p[2] - f[0][2]];
    [1, 2, 3].map(|i| d[0] * f[i][0] + d[1] * f[i][1] + d[2] * f[i][2])
}

async fn try_it(engine: &Engine, id: &str, name: &str) -> DryRunRobot {
    let source = fixture(name);
    let checked = engine.gscript_validate(&source);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let report = engine
        .dry_run(DryRunRequest {
            source: Some(source),
            device: Some(id.to_string()),
            homed: Some(true),
            path: true,
            path_points: Some(3000),
            max_seconds: Some(600.0),
            ..DryRunRequest::default()
        })
        .await
        .expect("dry run");
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    assert!(report.collisions.is_empty(), "{:?}", report.collisions);
    report.devices[0].robot.clone().expect("the arm's travel")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tilted_face_is_painted_by_evenly_spaced_passes_square_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _sim, id) = elbot(&dir).await;
    let run = try_it(&engine, &id, "paint-face-elbot.gscript").await;
    assert_eq!(run.outputs_on, Some(7), "one switch-on a pass");
    let panel = axes(PANEL);
    let geometry = arm();
    let sprayed: Vec<&DryRunPoint> = run.path.iter().filter(|p| p.tool == Some(true)).collect();
    assert!(sprayed.len() > 200, "{} points sprayed", sprayed.len());
    let rows: Vec<f64> = (0..7).map(|i| i as f64 * 200.0 / 6.0).collect();
    let mut seen = [0usize; 7];
    let (mut x_min, mut x_max) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &sprayed {
        let f = in_frame(&panel, [p.x, p.y, p.z]);
        assert!((f[2] - 150.0).abs() < 0.5, "{f:?}: not at the stand-off");
        let row = rows
            .iter()
            .position(|y| (f[1] - y).abs() < 0.5)
            .unwrap_or_else(|| panic!("{f:?} is between the passes"));
        seen[row] += 1;
        x_min = x_min.min(f[0]);
        x_max = x_max.max(f[0]);
        // The gun's axis (the tool's Z) into the face.
        let q = p.joints.expect("the arm's joints");
        let (_, r) = geometry.forward_rotation(&q);
        let axis = [r[0][2], r[1][2], r[2][2]];
        let into = -(axis[0] * panel[3][0] + axis[1] * panel[3][1] + axis[2] * panel[3][2]);
        let off = into.clamp(-1.0, 1.0).acos().to_degrees();
        assert!(off < 1.0, "{f:?}: the gun is {off:.2}° off square");
    }
    assert!(seen.iter().all(|n| *n > 10), "{seen:?}");
    // On before it starts and off after it stops, both past the face's edges (0 to 300).
    assert!(x_min < -39.0 && x_max > 339.0, "{x_min} to {x_max}");
    // Over the face, at its speed: 300 mm at 150 mm/s on every pass.
    for row in &rows {
        let over: Vec<u64> = sprayed
            .iter()
            .filter(|p| {
                let f = in_frame(&panel, [p.x, p.y, p.z]);
                (f[1] - row).abs() < 0.5 && (0.0..=300.0).contains(&f[0])
            })
            .filter_map(|p| p.t_ms)
            .collect();
        let seconds = (over.iter().max().unwrap() - over.iter().min().unwrap()) as f64 / 1000.0;
        assert!(
            (1.9..2.15).contains(&seconds),
            "the pass at Y{row} took {seconds} s over the face"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_glue_bead_from_a_dxf_follows_the_plate_on_the_jig() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _sim, id) = elbot(&dir).await;
    let run = try_it(&engine, &id, "paint-glue-elbot.gscript").await;
    let strokes = fixture("paint-glue-elbot.gscript")
        .matches("PATH BEGIN")
        .count();
    assert_eq!(
        run.outputs_on,
        Some(strokes as u32),
        "one switch-on a stroke"
    );
    let jig = axes(JIG);
    let glued: Vec<[f64; 3]> = run
        .path
        .iter()
        .filter(|p| p.tool == Some(true))
        .map(|p| in_frame(&jig, [p.x, p.y, p.z]))
        .collect();
    assert!(glued.len() > 200, "{} points glued", glued.len());
    for f in &glued {
        assert!(
            (f[2] - 12.0).abs() < 0.3,
            "{f:?}: not at the nozzle's height"
        );
        // On the plate, 120 × 80, its centre at (150, 100) on the jig.
        assert!(
            (89.0..=211.0).contains(&f[0]) && (59.0..=141.0).contains(&f[1]),
            "{f:?}"
        );
    }
    // The outline's left and right sides are both glued.
    let near = |x: f64, y: f64| glued.iter().any(|f| (f[0] - x).hypot(f[1] - y) < 2.0);
    assert!(near(90.0, 100.0) && near(210.0, 90.0), "the outline");
}

/// `paint-hand-elbot.gscript`: a painting taught by hand (the recording of the plugin's test),
/// two strokes at 450 mm, the gun pointing down and turning with the hand: a 200 mm line along
/// X at Y 700, then a half circle of radius 60 about (0, 760). Each stroke is one path with the
/// gun on, played at the hand's speed; between them the gun backs off along its axis.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_painting_taught_by_hand_is_painted_again_as_the_hand_did() {
    check_hand("paint-hand-elbot.gscript").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_same_strokes_recorded_in_a_tilted_sheet_frame_replay_in_place() {
    check_hand("paint-hand-sheet-elbot.gscript").await;
}

async fn check_hand(name: &str) {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _sim, id) = elbot(&dir).await;
    let run = try_it(&engine, &id, name).await;
    assert_eq!(run.outputs_on, Some(2), "one switch-on a stroke");
    let geometry = arm();
    let sprayed: Vec<&DryRunPoint> = run.path.iter().filter(|p| p.tool == Some(true)).collect();
    assert!(sprayed.len() > 100, "{} points sprayed", sprayed.len());
    let (mut line, mut arc) = (Vec::new(), Vec::new());
    for p in &sprayed {
        assert!((p.z - 450.0).abs() < 1.0, "{p:?}: not at the hand's height");
        let on_line = (p.y - 700.0).abs() < 1.0 && (-101.0..=101.0).contains(&p.x);
        let on_arc = ((p.x).hypot(p.y - 760.0) - 60.0).abs() < 1.5 && p.y > 758.0;
        assert!(on_line || on_arc, "{p:?} is on neither stroke");
        if on_line {
            line.push(*p)
        } else {
            arc.push(*p)
        }
        // The gun points down, within the 10° the hand leaned it.
        let q = p.joints.expect("the arm's joints");
        let (_, r) = geometry.forward_rotation(&q);
        let off = (-r[2][2]).clamp(-1.0, 1.0).acos().to_degrees();
        assert!(off < 11.0, "{p:?}: the gun leans {off:.1}°");
    }
    // At the hand's speed: 200 mm in about 2 s, the half circle (188 mm) in about 3 s.
    let seconds = |ps: &[&DryRunPoint]| {
        let t: Vec<u64> = ps.iter().filter_map(|p| p.t_ms).collect();
        (t.iter().max().unwrap() - t.iter().min().unwrap()) as f64 / 1000.0
    };
    assert!(
        (1.9..2.4).contains(&seconds(&line)),
        "the line took {} s",
        seconds(&line)
    );
    assert!(
        (2.9..3.5).contains(&seconds(&arc)),
        "the arc took {} s",
        seconds(&arc)
    );
}
