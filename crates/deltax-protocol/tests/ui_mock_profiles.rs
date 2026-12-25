//! The UI's mock backend (`npm run dev`) shows the same profiles as the app: it reads
//! `src/api/mock/devices/profiles.json`, which must equal what the registry builds from
//! `profiles/*.toml`. After changing a profile, refresh the file with
//!
//! ```text
//! UPDATE_UI_PROFILES=1 cargo test -p deltax-protocol --test ui_mock_profiles
//! ```
//!
//! `reach.json` beside it holds where each simulated delta robot stands after Home and which
//! moves this crate accepts; the mock's own check is compared with it in `sim.test.ts`.

mod common;

use common::{move_to, Rig};
use deltax_contract::{Axis, ErrorCode, LinkEvent, ProfileSource};
use deltax_protocol::ProfileRegistry;
use deltax_sim::{SimOptions, Simulator};
use std::path::PathBuf;

fn ui_file() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src/api/mock/devices/profiles.json")
}

#[test]
fn the_ui_mock_backend_has_the_real_profiles() {
    let built = serde_json::to_value(ProfileRegistry::builtin().list()).expect("profiles as JSON");
    let path = ui_file();
    if std::env::var_os("UPDATE_UI_PROFILES").is_some() {
        let mut text = serde_json::to_string_pretty(&built).expect("pretty JSON");
        text.push('\n');
        std::fs::write(&path, text).expect("write the UI profiles");
        return;
    }
    let text = std::fs::read_to_string(&path).expect("the UI profiles file");
    let in_ui: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    assert!(
        in_ui == built,
        "{} is out of date; run UPDATE_UI_PROFILES=1 cargo test -p deltax-protocol --test ui_mock_profiles",
        path.display()
    );
}

/// Where the simulated robot stands after Home.
async fn home_z(profile: &str) -> f64 {
    let options = SimOptions {
        time_scale: 1.0,
        start_homed: true,
    };
    let mut link = Simulator::spawn(profile, options).unwrap().connect();
    link.tx.send_line("Position").await.unwrap();
    loop {
        let Some(LinkEvent::Line { text, .. }) = link.rx.recv().await else {
            panic!("{profile}: the link ended");
        };
        let numbers: Vec<f64> = text.split(',').filter_map(|n| n.parse().ok()).collect();
        if numbers.len() >= 3 {
            return numbers[2];
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_ui_mock_backend_refuses_the_moves_the_core_refuses() {
    let mut all = Vec::new();
    for info in ProfileRegistry::builtin().list() {
        let (Some(ws), Some(_)) = (&info.workspace, &info.geometry) else {
            continue;
        };
        let home = home_z(&info.id).await;
        // From Home, and from a place too high: a move back down is accepted from there.
        let from = [home, ws.z_max + 20.0];
        let rigs = from.map(|z| Rig::homed_robot(&info.id, &format!("0.00,0.00,{z:.2}")));
        let mut points = Vec::new();
        let steps = 14;
        for level in 0..=steps {
            let height = ws.z_max - ws.z_min;
            let z = ws.z_min - 15.0 + (height + 45.0) * f64::from(level) / f64::from(steps);
            for (part, turn) in [
                (0.0, 0.0),
                (0.4, 40.0),
                (0.8, 100.0),
                (0.99, 215.0),
                (1.03, 300.0),
            ] {
                let round = |v: f64| (v * 100.0).round() / 100.0;
                let at = f64::to_radians(turn);
                let x = round(ws.radius * part * at.cos());
                let y = round(ws.radius * part * at.sin());
                let z = round(z);
                let mut row = vec![serde_json::json!(x), y.into(), z.into()];
                for rig in &rigs {
                    let line = move_to(&[(Axis::X, x), (Axis::Y, y), (Axis::Z, z)]);
                    row.push(match rig.encode(&line) {
                        Ok(_) => 1.into(),
                        Err(e) if e.code == ErrorCode::OutOfWorkspace => 0.into(),
                        Err(e) => panic!("{}: {e}", info.id),
                    });
                }
                points.push(row);
            }
        }
        all.push(
            serde_json::json!({ "profile": info.id, "home": home, "from": from, "points": points }),
        );
    }
    assert_eq!(all.len(), 5, "every delta robot");
    let path = ui_file().with_file_name("reach.json");
    let rows: Vec<String> = all.iter().map(|r| r.to_string()).collect();
    let built = format!("[\n{}\n]\n", rows.join(",\n"));
    if std::env::var_os("UPDATE_UI_PROFILES").is_some() {
        std::fs::write(&path, built).expect("write the reach file");
        return;
    }
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        text.replace("\r\n", "\n") == built,
        "{} is out of date",
        path.display()
    );
}
