//! Conformance with the programs shipped with the earlier Delta X Software
//! (`fixtures/gscript/legacy-examples`): each one validates, and runs to the result its
//! README / VERIFICATION record describes. Vision, tracking and cloud mapping are played by
//! fake script extensions, devices by the fake gateway.

mod common;

use async_trait::async_trait;
use common::*;
use deltax_contract::*;
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/gscript/legacy-examples")
}

fn example(relative: &str) -> String {
    let path = examples().join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Every program of the fixture tree (`.gscript-draft` files and READMEs are not programs).
fn programs() -> Vec<(String, String)> {
    fn walk(dir: &Path, root: &Path, found: &mut Vec<(String, String)>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .map(|entry| entry.expect("entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, root, found);
            } else if path.extension().is_some_and(|e| e == "gcode") {
                let name = path
                    .strip_prefix(root)
                    .expect("inside the fixture tree")
                    .to_string_lossy()
                    .replace('\\', "/");
                found.push((name, std::fs::read_to_string(&path).expect("readable")));
            }
        }
    }
    let root = examples();
    let mut found = Vec::new();
    walk(&root, &root, &mut found);
    found
}

fn number(value: &VarValue) -> f64 {
    match value {
        VarValue::Number(n) => *n,
        other => panic!("expected a number, got {other:?}"),
    }
}

fn text(value: &VarValue) -> String {
    match value {
        VarValue::Text(t) => t.clone(),
        other => panic!("expected text, got {other:?}"),
    }
}

fn map(entries: &[(&str, VarValue)]) -> VarValue {
    VarValue::Map(
        entries
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect::<BTreeMap<_, _>>(),
    )
}

/// Replace the line `#<name> = …` of a program, as the old test suite configured examples.
fn set(source: &mut String, name: &str, value: &str) {
    let prefix = format!("#{name} = ");
    let mut found = false;
    let lines: Vec<String> = source
        .lines()
        .map(|line| {
            if line.starts_with(&prefix) {
                found = true;
                format!("{prefix}{value}")
            } else {
                line.to_string()
            }
        })
        .collect();
    assert!(found, "no line assigns {name}");
    *source = lines.join("\n") + "\n";
}

// ───────────────────────────── Validation ─────────────────────────────

#[test]
fn every_example_passes_validation() {
    let programs = programs();
    let names: Vec<&str> = programs.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "cli-smoke.gcode",
            "gscript-command-tour/00-language.gcode",
            "gscript-command-tour/01-math.gcode",
            "gscript-command-tour/02-cloud-mapping.gcode",
            "gscript-command-tour/03-points-and-map.gcode",
            "gscript-command-tour/10-device-routing.gcode",
            "gscript-command-tour/11-vision-tracking.gcode",
            "gscript-command-tour/12-object-primitives.gcode",
            "gscript-command-tour/13-plugin.gcode",
            "gscript-command-tour/14-legacy-area-query.gcode",
            "gscript-command-tour/20-robot-readonly.gcode",
            "gscript-command-tour/90-expected-assert-failure.gcode",
            "gscript-command-tour/91-expected-wait-timeout.gcode",
            "multi-robot-sorting/00-vision-tracking.gcode",
            "multi-robot-sorting/10-robot0-type0.gcode",
            "multi-robot-sorting/11-robot1-type1.gcode",
            "robot-workshop/01-fixed-pick-place.gcode",
            "robot-workshop/02-area-to-grid.gcode",
            "robot-workshop/03-vector-out-and-back.gcode",
            "robot-y-tuning.gcode",
            "vision-moving-pick/delta-x2-compact-pick.gcode",
            "vision-moving-pick/delta-x2-compact-setup.gcode",
            "vision-moving-pick/delta-x2-moving-pick.gcode",
            "vision-moving-pick/track-list-pick-test.gcode",
        ]
    );
    // Programs that use a feature this build does not ship (vision, tracking, cloud
    // mapping) or a legacy flag: valid, with a warning that says so.
    let warned: HashMap<&str, Vec<&str>> = HashMap::from([
        (
            "gscript-command-tour/02-cloud-mapping.gcode",
            vec!["GS2903"],
        ),
        (
            "gscript-command-tour/10-device-routing.gcode",
            vec!["GS2902", "GS2902"],
        ),
        (
            "gscript-command-tour/11-vision-tracking.gcode",
            vec![
                "GS2903", "GS2903", "GS2903", "GS2903", "GS2903", "GS2903", "GS2903", "GS2903",
                "GS2903", "GS2903", "GS2903", "GS2903", "GS2903",
            ],
        ),
        (
            "gscript-command-tour/12-object-primitives.gcode",
            vec!["GS2903", "GS2903", "GS2903", "GS2903"],
        ),
        (
            "gscript-command-tour/14-legacy-area-query.gcode",
            vec!["GS2903"],
        ),
        (
            "multi-robot-sorting/00-vision-tracking.gcode",
            vec!["GS2903", "GS2903"],
        ),
        (
            "multi-robot-sorting/10-robot0-type0.gcode",
            vec!["GS2903", "GS2903", "GS2903"],
        ),
        (
            "multi-robot-sorting/11-robot1-type1.gcode",
            vec!["GS2903", "GS2903", "GS2903"],
        ),
        (
            "vision-moving-pick/delta-x2-compact-pick.gcode",
            vec!["GS2903", "GS2903"],
        ),
        (
            "vision-moving-pick/delta-x2-moving-pick.gcode",
            vec!["GS2903", "GS2903"],
        ),
        (
            "vision-moving-pick/track-list-pick-test.gcode",
            vec!["GS2903", "GS2903", "GS2903"],
        ),
    ]);
    for (name, source) in &programs {
        // The plugin example is the one program an unextended build cannot accept: its
        // primitive belongs to a plugin (checked separately below).
        if name == "gscript-command-tour/13-plugin.gcode" {
            continue;
        }
        let result = deltax_gscript::analyze(source);
        let errors: Vec<&Diagnostic> = result
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{name}: {errors:?}");
        assert!(result.ok, "{name}");
        let codes: Vec<&str> = result.diagnostics.iter().map(|d| d.code.as_str()).collect();
        let expected = warned.get(name.as_str()).cloned().unwrap_or_default();
        assert_eq!(codes, expected, "{name}: {:?}", result.diagnostics);
    }
}

/// `13-plugin.gcode` calls a primitive only a plugin provides: unknown without it (as in
/// the old application without the plugin), valid and runnable with it.
#[tokio::test(start_paused = true)]
async fn plugin_example_needs_its_plugin() {
    let source = example("gscript-command-tour/13-plugin.gcode");
    let result = deltax_gscript::analyze(&source);
    assert!(!result.ok);
    let errors: Vec<&Diagnostic> = result
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!((errors[0].code.as_str(), errors[0].line), ("GS1702", 4));

    let plugin = FakeExtension::new(&["testruntime"], |_, args| {
        Ok(VarValue::Number(number(&args[1]) * number(&args[2])))
    });
    let rig = Rig::with(vec![plugin]);
    rig.set_num("Examples.Isolated", 1.0);
    rig.run_ok("tour", &source).await;
    assert_eq!(rig.num("Examples.PluginProduct"), 42.0);
    assert_eq!(rig.num("Examples.PluginPassed"), 1.0);
    assert!(rig.sent().is_empty());
}

// Extend the tour without modifying the examples from the legacy application.
const NAMED_MOVES: &str = "MOVE #A0 XYZ F100\n\
                           MOVE #A0 ; XYZ in a comment has no effect\n\
                           #Speed = 55\n\
                           MOVETO #A0 xyz F[#Speed]\n\
                           MOVE #A0 XYZ\n\
                           MOVE #A0 F100\n";

#[tokio::test(start_paused = true)]
async fn xyz_keeps_the_current_tool_orientation_for_one_move_only() {
    let rig = Rig::new();
    rig.gateway.add_device("robot0", DeviceKind::Robot);
    rig.gateway.update_device("robot0", |info| {
        info.config.profile = "elbot".into();
        info.state.robot = Some(RobotState {
            absolute: true,
            ..RobotState::default()
        });
    });
    let pose = Point3 {
        w: Some(-150.0),
        u: Some(0.0),
        v: Some(90.0),
        ..Point3::at(10.0, 600.0, 350.0)
    };
    rig.vars.set("A0", VarValue::Point3(pose), true).unwrap();
    rig.run_ok("named_moves", NAMED_MOVES).await;
    assert_eq!(
        rig.sent(),
        vec![
            "robot0:G01 X10.000 Y600.000 Z350.000 F100.000",
            "robot0:G01 X10.000 Y600.000 Z350.000 W-150.000 U0.000 V90.000",
            "robot0:G01 X10.000 Y600.000 Z350.000 F55.000",
            "robot0:G01 X10.000 Y600.000 Z350.000",
            "robot0:G01 X10.000 Y600.000 Z350.000 W-150.000 U0.000 V90.000 F100.000",
        ]
    );
}

/// The tour is the inventory of the language: every keyword, function and primitive the
/// reference lists has an example there.
#[test]
fn command_tour_covers_the_reference() {
    let mut examples = String::from(NAMED_MOVES);
    for (name, source) in programs() {
        if !name.starts_with("gscript-command-tour/") {
            continue;
        }
        for line in source.lines() {
            examples.push_str(line.split(';').next().unwrap_or(""));
            examples.push('\n');
        }
    }
    let upper = examples.to_ascii_uppercase();
    let lower = examples.to_ascii_lowercase();
    let has_word = |haystack: &str, word: &str| {
        haystack.match_indices(word).any(|(at, _)| {
            let before = haystack[..at].chars().next_back();
            let after = haystack[at + word.len()..].chars().next();
            let is_word =
                |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            !is_word(before) && !is_word(after)
        })
    };
    let (mut keywords, mut functions, mut primitives) = (0, 0, 0);
    for item in deltax_gscript::reference() {
        match item.category {
            ReferenceCategory::Keyword => {
                keywords += 1;
                assert!(
                    has_word(&upper, &item.name.to_ascii_uppercase()),
                    "no example of keyword {}",
                    item.name
                );
            }
            ReferenceCategory::Function => {
                functions += 1;
                let name = item.name.to_ascii_lowercase();
                let call = if name == "map" {
                    ".map(".to_string()
                } else {
                    format!("#{name}(")
                };
                assert!(
                    lower.replace(' ', "").contains(&call),
                    "no example of function {}",
                    item.name
                );
            }
            ReferenceCategory::Primitive => {
                primitives += 1;
                let call = format!("m98 p{}", item.name.to_ascii_lowercase());
                assert!(
                    has_word(&lower, &call),
                    "no example of primitive {}",
                    item.name
                );
            }
            ReferenceCategory::DeviceCommand => panic!("not a GScript item: {}", item.name),
        }
        assert!(!item.signature.is_empty() && !item.summary.is_empty());
        assert!(item.example.is_some(), "{} has no example", item.name);
    }
    assert_eq!((keywords, functions, primitives), (32, 43, 26));
}

// ───────────────────────────── Command tour ─────────────────────────────

/// A small cloud mapping: enough to answer the tour the way the real feature does.
#[derive(Clone, Default)]
struct CloudPoint {
    image: [f64; 3],
    real: [f64; 3],
    confidence: f64,
}

#[derive(Default)]
struct CloudMapping {
    points: Mutex<Vec<CloudPoint>>,
    saved: Mutex<HashMap<String, Vec<CloudPoint>>>,
    calls: Mutex<Vec<String>>,
}

#[async_trait]
impl ScriptExtension for CloudMapping {
    fn names(&self) -> Vec<String> {
        [
            "cloudpointaddcalibration",
            "cloudpointtransformx",
            "cloudpointtransformy",
            "cloudpointtransformz",
            "cloudpointgetconfidence",
            "cloudpointgeterror",
            "cloudpointgetcount",
            "cloudpointisvalid",
            "cloudpointclear",
            "cloudpointbuildgrid",
            "cloudpointvalidate",
            "cloudpointsave",
            "cloudpointload",
            "cloudpointexport",
            "cloudpointimport",
            "cloudpointremove",
            "cloudpointupdate",
            "cloudpointgetimagex",
            "cloudpointgetimagey",
            "cloudpointgetimagez",
            "cloudpointgetrealx",
            "cloudpointgetrealy",
            "cloudpointgetrealz",
            "cloudpointgetpointconfidence",
            "cloudpointgetpointerror",
        ]
        .iter()
        .map(|n| n.to_string())
        .collect()
    }

    async fn call(&self, _program: &str, name: &str, args: &[VarValue]) -> Result<VarValue> {
        self.calls.lock().push(name.to_string());
        let n = |index: usize| number(&args[index]);
        let mut points = self.points.lock();
        let nearest = |points: &Vec<CloudPoint>| -> Option<CloudPoint> {
            points
                .iter()
                .min_by(|a, b| {
                    let d =
                        |p: &CloudPoint| (0..3).map(|i| (p.image[i] - n(i)).powi(2)).sum::<f64>();
                    d(a).total_cmp(&d(b))
                })
                .cloned()
        };
        let at = |points: &Vec<CloudPoint>| -> Result<CloudPoint> {
            points
                .get(n(0) as usize)
                .cloned()
                .ok_or_else(|| Error::invalid("no such calibration point"))
        };
        let value = match name {
            "cloudpointclear" => {
                points.clear();
                1.0
            }
            "cloudpointaddcalibration" => {
                assert_eq!(args.len(), 8);
                assert!(matches!(args[7], VarValue::Text(_)), "the label is text");
                points.push(CloudPoint {
                    image: [n(0), n(1), n(2)],
                    real: [n(3), n(4), n(5)],
                    confidence: n(6),
                });
                1.0
            }
            "cloudpointgetcount" => points.len() as f64,
            "cloudpointbuildgrid" => {
                assert_eq!(n(0), 5.0);
                1.0
            }
            "cloudpointtransformx" => nearest(&points).map_or(0.0, |p| p.real[0]),
            "cloudpointtransformy" => nearest(&points).map_or(0.0, |p| p.real[1]),
            "cloudpointtransformz" => nearest(&points).map_or(0.0, |p| p.real[2]),
            "cloudpointgetconfidence" => nearest(&points).map_or(0.0, |p| p.confidence),
            "cloudpointgeterror" | "cloudpointgetpointerror" => 0.0,
            "cloudpointvalidate" => {
                assert_eq!(n(0), 0.25);
                0.0
            }
            "cloudpointisvalid" => 1.0,
            "cloudpointsave" | "cloudpointexport" => {
                let key = text(&args[0]);
                assert!(
                    key == "tour-mapping.json" || key == "Examples.Mapping",
                    "{key}"
                );
                self.saved.lock().insert(key, points.clone());
                1.0
            }
            "cloudpointload" | "cloudpointimport" => match self.saved.lock().get(&text(&args[0])) {
                Some(saved) => {
                    *points = saved.clone();
                    1.0
                }
                None => 0.0,
            },
            "cloudpointupdate" => {
                let index = n(0) as usize;
                let point = points
                    .get_mut(index)
                    .ok_or_else(|| Error::invalid("no such calibration point"))?;
                *point = CloudPoint {
                    image: [n(1), n(2), n(3)],
                    real: [n(4), n(5), n(6)],
                    confidence: n(7),
                };
                1.0
            }
            "cloudpointgetimagex" => at(&points)?.image[0],
            "cloudpointgetimagey" => at(&points)?.image[1],
            "cloudpointgetimagez" => at(&points)?.image[2],
            "cloudpointgetrealx" => at(&points)?.real[0],
            "cloudpointgetrealy" => at(&points)?.real[1],
            "cloudpointgetrealz" => at(&points)?.real[2],
            "cloudpointgetpointconfidence" => at(&points)?.confidence,
            "cloudpointremove" => {
                let index = n(0) as usize;
                if index < points.len() {
                    points.remove(index);
                    1.0
                } else {
                    0.0
                }
            }
            other => return Err(Error::unsupported(other.to_string())),
        };
        Ok(VarValue::Number(value))
    }
}

/// Vision, tracking and object features as the old test harness simulated them.
fn tour_features() -> Arc<FakeExtension> {
    FakeExtension::new(
        &[
            "pausecamera",
            "capturecamera",
            "resumecamera",
            "captureanddetect",
            "updatetracking",
            "objectsinarea",
            "claimobject",
            "setobjectoffset",
            "releaseobject",
            "completeobject",
            "removeobject",
            "addobject",
            "clearobjects",
            "deleteobject",
            "deletefirstobject",
            "getobjectinarea",
            "waitsensor",
            "addcarton",
        ],
        |name, args| {
            let numbers = |range: std::ops::Range<usize>| -> Vec<f64> {
                args[range].iter().map(number).collect()
            };
            match name {
                "captureanddetect" | "updatetracking" => {
                    assert_eq!(numbers(0..1), vec![0.0]);
                    Ok(VarValue::Null)
                }
                "objectsinarea" => {
                    assert_eq!(number(&args[0]), 0.0);
                    assert_eq!(text(&args[1]), "Examples.Available");
                    assert_eq!(numbers(2..7), vec![-100.0, 100.0, -100.0, 100.0, -1.0]);
                    Ok(map(&[
                        ("Count", VarValue::Number(1.0)),
                        ("Status", VarValue::Text("READY".into())),
                    ]))
                }
                "claimobject" => {
                    assert_eq!(number(&args[0]), 0.0);
                    assert_eq!(text(&args[1]), "Examples.Target");
                    assert_eq!(text(&args[2]), "robot0");
                    assert_eq!(
                        numbers(3..9),
                        vec![-100.0, 100.0, -100.0, 100.0, -1.0, 5000.0]
                    );
                    Ok(map(&[
                        ("Found", VarValue::Number(1.0)),
                        ("UID", VarValue::Number(42.0)),
                    ]))
                }
                "setobjectoffset" => {
                    assert_eq!(numbers(0..2), vec![0.0, 42.0]);
                    assert_eq!(text(&args[2]), "robot0");
                    assert_eq!(numbers(3..7), vec![2.0, -1.0, 0.0, 5.0]);
                    Ok(VarValue::Null)
                }
                "releaseobject" | "completeobject" | "removeobject" => {
                    assert_eq!(numbers(0..2), vec![0.0, 42.0]);
                    assert_eq!(text(&args[2]), "robot0");
                    Ok(VarValue::Null)
                }
                "addobject" => {
                    assert_eq!(text(&args[0]), "Examples.Parts");
                    assert_eq!(numbers(1..8), vec![0.0, 10.0, 20.0, -300.0, 5.0, 6.0, 90.0]);
                    Ok(VarValue::Null)
                }
                "clearobjects" => {
                    assert_eq!(text(&args[0]), "Examples.Parts");
                    Ok(VarValue::Null)
                }
                "deleteobject" => {
                    assert_eq!(numbers(0..1), vec![3.0]);
                    Ok(VarValue::Null)
                }
                "waitsensor" => {
                    assert_eq!(number(&args[0]), 0.0);
                    assert_eq!(text(&args[1]), "Examples.Seen");
                    Ok(map(&[
                        ("Found", VarValue::Number(1.0)),
                        ("Travel", VarValue::Number(120.0)),
                    ]))
                }
                "addcarton" => {
                    assert_eq!(number(&args[0]), 0.0);
                    assert!(matches!(&args[1], VarValue::Map(_)));
                    assert_eq!(numbers(2..4), vec![1.0, 0.0]);
                    Ok(map(&[("Carton", VarValue::Number(1.0))]))
                }
                "getobjectinarea" => {
                    assert_eq!(number(&args[0]), 0.0);
                    assert_eq!(numbers(2..4), vec![-100.0, 100.0]);
                    Ok(map(&[("Count", VarValue::Number(0.0))]))
                }
                _ => Ok(VarValue::Null),
            }
        },
    )
}

struct Tour {
    rig: Rig,
    features: Arc<FakeExtension>,
    cloud: Arc<CloudMapping>,
}

/// The isolated harness of the old suite: devices answer `Ok`, a homing or position query
/// answers a position, the features are simulated.
fn tour() -> Tour {
    let features = tour_features();
    let cloud = Arc::new(CloudMapping::default());
    let plugin = FakeExtension::new(&["testruntime"], |_, args| {
        Ok(VarValue::Number(number(&args[1]) * number(&args[2])))
    });
    let rig = Rig::with(vec![features.clone(), cloud.clone(), plugin]);
    rig.set_num("Examples.Isolated", 1.0);
    rig.gateway.on("", "G28", Reply::lines(&["0,0,-300", "Ok"]));
    rig.gateway
        .on("", "Position", Reply::lines(&["0,0,-300", "Ok"]));
    rig.gateway
        .on("", "ROBOTMODEL", Reply::lines(&["MODEL:Simulated", "Ok"]));
    Tour {
        rig,
        features,
        cloud,
    }
}

async fn run_tour(file: &str, passed: &str) -> Tour {
    let tour = tour();
    let source = example(&format!("gscript-command-tour/{file}"));
    tour.rig.run_ok("tour", &source).await;
    assert_eq!(tour.rig.num(&format!("Examples.{passed}")), 1.0, "{file}");
    assert!(tour.rig.cell.balanced());
    assert!(tour.rig.cell.raised().is_empty());
    tour
}

#[tokio::test(start_paused = true)]
async fn tour_00_language() {
    let tour = run_tour("00-language.gcode", "LanguagePassed").await;
    assert!(tour.rig.sent().is_empty());
    assert!(tour.features.calls().is_empty());
    assert!(tour
        .rig
        .prints("tour")
        .contains(&"PASS language".to_string()));
}

#[tokio::test(start_paused = true)]
async fn tour_01_math() {
    let tour = run_tour("01-math.gcode", "MathPassed").await;
    assert!(tour.rig.sent().is_empty());
    assert_eq!(tour.rig.prints("tour"), vec!["PASS math"]);
}

#[tokio::test(start_paused = true)]
async fn tour_02_cloud_mapping() {
    let tour = run_tour("02-cloud-mapping.gcode", "CloudPassed").await;
    assert!(tour.rig.sent().is_empty());
    assert_eq!(tour.rig.num("Examples.Count"), 3.0);
    assert_eq!(tour.rig.num("Examples.X"), 10.0);
    assert_eq!(tour.rig.num("Examples.Y"), 20.0);
    assert_eq!(tour.rig.num("Examples.Z"), 30.0);
    // All 25 cloud functions were called.
    let mut called = tour.cloud.calls.lock().clone();
    called.sort();
    called.dedup();
    assert_eq!(called.len(), 25, "{called:?}");

    // Without the feature the program stops at its first cloud call, with a clear error.
    let bare = Rig::new();
    bare.set_num("Examples.Isolated", 1.0);
    let error = bare
        .run_failed(
            "tour",
            &example("gscript-command-tour/02-cloud-mapping.gcode"),
        )
        .await;
    assert!(
        error.contains("Line 4:")
            && error.contains("cloudPointClear is not available in this version"),
        "{error}"
    );
    assert!(!bare.has("Examples.CloudPassed"));
}

#[tokio::test(start_paused = true)]
async fn tour_03_points_and_map() {
    let tour = run_tour("03-points-and-map.gcode", "PointsPassed").await;
    assert!(tour.rig.sent().is_empty());
    assert_eq!(tour.rig.prints("tour"), vec!["PASS points and Map"]);
    assert_eq!(
        tour.rig.vars.get("Examples.Point2D"),
        Some(VarValue::Point2(Point2 { x: 2.0, y: 3.0 }))
    );
    assert_eq!(
        tour.rig.vars.get("Examples.Point3D"),
        Some(VarValue::Point3(Point3::at(2.0, 3.0, -300.0)))
    );
    assert_eq!(
        tour.rig.vars.get("Examples.Mapped"),
        Some(VarValue::Point2(Point2 { x: 13.0, y: 23.0 }))
    );
}

#[tokio::test(start_paused = true)]
async fn tour_10_device_routing() {
    let tour = run_tour("10-device-routing.gcode", "RoutingPassed").await;
    assert_eq!(
        tour.rig.sent(),
        vec![
            "robot0:G28",
            "robot0:G01 X15 F200",
            "robot1:G01 X20",
            "robot0:PATH F40 | G01 X10 | G01 Y10",
            "conveyor0:M311 S10",
            "encoder0:M317",
            "slider0:M320",
            "device0:M42 P1",
            "device0:M42 P0",
            "device0:M42 P1",
            "robot0:SYNC (10,0,0)",
            "robot0:G04 P200 SYNC",
            "robot0:G01 X20",
            "robot0:G01 X0",
            // The program ends while robot0 follows the conveyor: the app releases it.
            "robot0:SYNC OFF",
        ]
    );
    assert_eq!(tour.rig.text("Examples.Reply"), "Ok");
    // One command at a time per device, each awaited before the next.
    assert!(!tour.rig.gateway.overlapped());
    let log = tour.rig.gateway.log();
    for pair in log.chunks(2) {
        assert_eq!(pair[0].replacen("> ", "", 1), pair[1].replacen("< ", "", 1));
    }
}

#[tokio::test(start_paused = true)]
async fn tour_11_vision_tracking() {
    let tour = run_tour("11-vision-tracking.gcode", "VisionPassed").await;
    assert!(tour.rig.sent().is_empty());
    let count = |name: &str| {
        tour.features
            .call_names()
            .iter()
            .filter(|n| *n == name)
            .count()
    };
    assert_eq!(count("captureanddetect"), 1);
    assert_eq!(count("updatetracking"), 1);
    assert_eq!(count("claimobject"), 3);
    assert_eq!(count("releaseobject"), 1);
    assert_eq!(count("completeobject"), 1);
    assert_eq!(count("objectsinarea"), 1);
    assert_eq!(count("setobjectoffset"), 1);
    assert_eq!(count("removeobject"), 1);
    assert_eq!(count("pausecamera"), 1);
    assert_eq!(count("capturecamera"), 1);
    assert_eq!(count("resumecamera"), 1);

    // Without the features the program is valid but stops at the first one it needs.
    let bare = Rig::new();
    bare.set_num("Examples.Isolated", 1.0);
    let error = bare
        .run_failed(
            "tour",
            &example("gscript-command-tour/11-vision-tracking.gcode"),
        )
        .await;
    assert!(
        error.contains("Line 4:") && error.contains("pauseCamera is not available in this version"),
        "{error}"
    );
}

#[tokio::test(start_paused = true)]
async fn tour_12_object_primitives() {
    let tour = run_tour("12-object-primitives.gcode", "ObjectsPassed").await;
    assert!(tour.rig.sent().is_empty());
    assert_eq!(
        tour.features.call_names(),
        vec![
            "addobject",
            "clearobjects",
            "deletefirstobject",
            "deleteobject"
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn tour_13_plugin() {
    let tour = run_tour("13-plugin.gcode", "PluginPassed").await;
    assert_eq!(tour.rig.num("Examples.PluginProduct"), 42.0);
    assert!(tour.rig.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn tour_14_legacy_area_query() {
    let tour = run_tour("14-legacy-area-query.gcode", "AreaPassed").await;
    assert!(tour.rig.sent().is_empty());
    let calls = tour.features.calls();
    assert_eq!(calls.len(), 2);
    // First along X, then along Y.
    assert_eq!(text(&calls[0].2[1]), "X");
    assert_eq!(text(&calls[1].2[1]), "Y");
}

#[tokio::test(start_paused = true)]
async fn tour_20_robot_readonly() {
    let tour = run_tour("20-robot-readonly.gcode", "RobotQueriesPassed").await;
    assert_eq!(
        tour.rig.sent(),
        vec!["robot0:Position", "robot0:ROBOTMODEL"]
    );
    assert_eq!(
        tour.rig.gateway.requests()[0].timeout_ms,
        Some(3000),
        "the script's own timeout is passed to the device layer"
    );
    assert_eq!(
        tour.rig.prints("tour"),
        vec!["0", "0", "-300", "MODEL:Simulated", "PASS robot queries"]
    );
}

#[tokio::test(start_paused = true)]
async fn tour_90_and_91_fail_as_documented() {
    for (file, line) in [
        ("90-expected-assert-failure.gcode", 2),
        ("91-expected-wait-timeout.gcode", 2),
    ] {
        let tour = tour();
        let source = example(&format!("gscript-command-tour/{file}"));
        let started = tokio::time::Instant::now();
        let info = tour.rig.run("tour", &source).await;
        assert_eq!(info.state, WorkerState::Failed, "{file}");
        let error = info.error.expect("error");
        assert!(error.message.contains("EXPECTED"), "{}", error.message);
        assert_eq!(error.line, line);
        assert_eq!(error.code, "GSR1002");
        assert!(!tour.rig.has("Examples.Unreachable"), "{file}");
        assert!(tour.rig.sent().is_empty());
        assert!(tour.rig.gateway.stops().is_empty());
        assert!(tour.rig.cell.balanced());
        if file.starts_with("91") {
            // The wait really lasted its 30 ms.
            assert!(started.elapsed() >= Duration::from_millis(30));
        }
    }
}

// ───────────────────────────── Other bundled programs ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn cli_smoke() {
    let rig = Rig::new();
    let started = tokio::time::Instant::now();
    rig.run_ok("smoke", &example("cli-smoke.gcode")).await;
    assert_eq!(rig.num("CliSmoke.Result"), 42.0);
    assert!(started.elapsed() >= Duration::from_millis(100));
    assert!(rig.sent().is_empty());
}

/// `robot-y-tuning.gcode` shuttles between two points until `AB.StopAtA` is set.
#[tokio::test(start_paused = true)]
async fn robot_y_tuning_runs_until_told_to_stop() {
    let rig = Rig::new();
    rig.start("tuning", &example("robot-y-tuning.gcode"))
        .expect("start");
    rig.wait_sent(4).await;
    rig.set_num("AB.StopAtA", 1.0);
    let info = rig.wait_done("tuning").await;
    assert_eq!(info.state, WorkerState::Completed, "{:?}", info.error);
    let sent = rig.sent();
    assert_eq!(sent[0], "robot0:G90");
    assert_eq!(sent[1], "robot0:G01 Y-100 F40 A150 S0 E0 J2000");
    assert_eq!(sent[2], "robot0:G01 Y100 F40 A150 S0 E0 J2000");
    assert_eq!(sent[3], "robot0:G01 Y-100 F40 A150 S0 E0 J2000");
    // It always ends at point A.
    assert_eq!(
        sent.last().map(String::as_str),
        Some("robot0:G01 Y-100 F40 A150 S0 E0 J2000")
    );
}

/// Legacy `robotWorkshopExamples`.
#[tokio::test(start_paused = true)]
async fn robot_workshop_examples() {
    // (file, prefix, run robot, configured tool, angle, direction)
    let rows = [
        ("02-area-to-grid.gcode", "Grid", false, false, 0, 1),
        ("02-area-to-grid.gcode", "Grid", true, true, 0, 1),
        ("02-area-to-grid.gcode", "Grid", true, false, 0, 1),
        (
            "03-vector-out-and-back.gcode",
            "VectorRun",
            false,
            false,
            0,
            1,
        ),
        (
            "03-vector-out-and-back.gcode",
            "VectorRun",
            false,
            false,
            90,
            1,
        ),
        (
            "03-vector-out-and-back.gcode",
            "VectorRun",
            true,
            false,
            90,
            -1,
        ),
    ];
    for (file, prefix, run_robot, configured_tool, angle, direction) in rows {
        let row =
            format!("{file} run={run_robot} tool={configured_tool} angle={angle} dir={direction}");
        let mut source = example(&format!("robot-workshop/{file}"));
        if run_robot {
            set(&mut source, &format!("{prefix}.RunRobot"), "1");
        }
        if configured_tool {
            set(&mut source, &format!("{prefix}.VacuumOn"), "\"M03\"");
            set(&mut source, &format!("{prefix}.VacuumOff"), "\"M05\"");
            source = source.replace("delay(300)", "delay(1)");
        }
        if prefix == "VectorRun" && (angle != 0 || direction != 1) {
            set(&mut source, "VectorRun.AngleDeg", &angle.to_string());
            set(&mut source, "VectorRun.Direction", &direction.to_string());
        }
        assert!(deltax_gscript::analyze(&source).ok, "{row}");

        let rig = Rig::new();
        if run_robot {
            rig.set_num("robot0.HOME_Z", -280.0);
        }
        let info = rig.run("robot_workshop", &source).await;
        let commands: Vec<String> = rig
            .sent()
            .iter()
            .map(|c| c.strip_prefix("robot0:").expect("only robot0").to_string())
            .collect();
        if run_robot && prefix != "VectorRun" && !configured_tool {
            assert_eq!(info.state, WorkerState::Failed, "{row}");
            assert!(commands.is_empty(), "{row}");
            continue;
        }
        assert_eq!(
            info.state,
            WorkerState::Completed,
            "{row}: {:?}",
            info.error
        );
        if !run_robot {
            assert!(commands.is_empty(), "{row}");
        }
        if prefix == "Grid" {
            assert_eq!(rig.num("Grid.PlaceX"), 75.0);
            assert_eq!(rig.num("Grid.PlaceY"), 0.0);
            let logs = rig.prints("robot_workshop");
            assert_eq!(logs.len(), 6 * 5, "{row}: {logs:?}");
            for i in 0..6usize {
                let value = |offset: usize| -> f64 {
                    logs[i * 5 + offset]
                        .parse()
                        .unwrap_or_else(|_| panic!("{row}: {:?}", logs[i * 5 + offset]))
                };
                let (pick_x, pick_y) = (value(1), value(2));
                assert!(pick_x > -90.0 && pick_x < -35.0, "{row}: {pick_x}");
                assert!(pick_y > -35.0 && pick_y < 35.0, "{row}: {pick_y}");
                assert_eq!(value(3), 25.0 + (i % 3) as f64 * 25.0);
                assert_eq!(value(4), -25.0 + (i / 3) as f64 * 25.0);
            }
            if run_robot {
                assert_eq!(commands.iter().filter(|c| *c == "M03").count(), 6);
                assert_eq!(commands.iter().filter(|c| *c == "M05").count(), 6);
            }
        } else {
            let bx = rig.num("VectorRun.BX");
            let by = rig.num("VectorRun.BY");
            assert!(
                (bx - if angle == 0 { 50.0 } else { 0.0 }).abs() < 0.001,
                "{row}: {bx}"
            );
            let expected_by = if angle == 90 {
                50.0 * direction as f64
            } else {
                0.0
            };
            assert!((by - expected_by).abs() < 0.001, "{row}: {by}");
            if run_robot {
                assert_eq!(commands.len(), 5, "{row}: {commands:?}");
                assert!(commands[3].contains("Y-50 "), "{row}: {}", commands[3]);
                assert!(commands[4].contains("X0 Y0"), "{row}: {}", commands[4]);
            }
        }
    }
}

/// Legacy `deltaX2FixedProgramRespectsLowerLimit`.
#[tokio::test(start_paused = true)]
async fn delta_x2_fixed_program_respects_lower_limit() {
    // (home z, work offset, model, taught z, vacuum, preview, success, contact z, commands)
    let rows = [
        (-280, 0, 1, 0, false, false, true, -335, 10),
        (-245, 0, 1, 0, false, false, true, -325, 10),
        (-220, 0, 1, 0, false, false, true, -315, 10),
        (-245, 0, 1, -330, true, false, true, -330, 12),
        (-245, 3, 1, 0, false, false, false, 0, 2),
        (-310, 0, 1, 0, false, false, false, 0, 2),
        (-245, 0, 1, -346, true, false, false, 0, 0),
        (-245, 0, 2, 0, false, false, false, 0, 0),
        (0, 0, 0, 0, false, true, true, 0, 0),
    ];
    for (home_z, work_offset, model, taught_z, vacuum, preview, success, contact_z, count) in rows {
        let row = format!("home={home_z} offset={work_offset} model={model} taught={taught_z}");
        let mut source = example("robot-workshop/01-fixed-pick-place.gcode");
        if preview {
            source = source.replace("#Fixed.RunRobot = 1", "#Fixed.RunRobot = 0");
        }
        if vacuum {
            source = source.replace(
                "#Fixed.TaughtZ = 0",
                &format!("#Fixed.TaughtZ = {taught_z}"),
            );
            source = source.replace("VacuumOn = \"\"", "VacuumOn = \"M03\"");
            source = source.replace("VacuumOff = \"\"", "VacuumOff = \"M05\"");
            source = source.replace("delay(300)", "delay(1)");
        }
        assert!(deltax_gscript::analyze(&source).ok, "{row}");

        let rig = Rig::new();
        if !preview {
            rig.set_num("robot0.Model", model as f64);
            rig.set_num("robot0.HOME_Z", -200.0);
        }
        rig.gateway.on(
            "robot0",
            "G28",
            Reply::lines(&[&format!("0.00,0.00,{home_z}.00")]),
        );
        rig.gateway.on(
            "robot0",
            "PositionOffset",
            Reply::lines(&[&format!("0.00,0.00,{}.00", home_z + work_offset)]),
        );
        let info = rig.run("delta_x2_fixed", &source).await;
        assert_eq!(
            info.state == WorkerState::Completed,
            success,
            "{row}: {:?}",
            info.error
        );
        let commands: Vec<String> = rig
            .sent()
            .iter()
            .map(|c| c.strip_prefix("robot0:").expect("only robot0").to_string())
            .collect();
        assert_eq!(commands.len(), count, "{row}: {commands:?}");
        if count > 0 {
            assert_eq!(commands[..2], ["G28", "PositionOffset"]);
        }
        if contact_z == 0 {
            continue;
        }
        assert_eq!(rig.num("Fixed.ContactZ"), contact_z as f64, "{row}");
        assert_eq!(
            commands.iter().filter(|c| *c == "M03").count(),
            usize::from(vacuum)
        );
        assert_eq!(
            commands.iter().filter(|c| *c == "M05").count(),
            usize::from(vacuum)
        );
        assert!(
            commands.iter().any(|c| c.contains("X45 Y-20")),
            "{row}: {commands:?}"
        );
        let mut contacts = 0;
        for command in &commands {
            let Some(z) = command
                .split_whitespace()
                .find_map(|word| word.strip_prefix('Z'))
                .and_then(|z| z.parse::<f64>().ok())
            else {
                continue;
            };
            assert!(z >= -335.0, "{row}: {command}");
            if z == contact_z as f64 {
                contacts += 1;
            }
        }
        assert_eq!(contacts, 2, "{row}: {commands:?}");
    }
}

// ───────────────────────────── Vision examples ─────────────────────────────

/// Legacy `movingPickExample`: one tracked part, a frame per `captureAndDetect`, the
/// tracking snapshot published a moment after the capture answers.
#[tokio::test(start_paused = true)]
async fn moving_pick_example() {
    // (mode, scenario, compact program)
    let rows = [
        (0, "default", false),
        (0, "tracked", false),
        (1, "tracked", false),
        (2, "tracked", false),
        (2, "lost", false),
        (2, "slip", false),
        (0, "default", true),
        (0, "tracked", true),
        (1, "tracked", true),
        (2, "tracked", true),
        (2, "lost", true),
        (2, "changed-uid", true),
        (2, "slip", true),
    ];
    for (mode, scenario, compact) in rows {
        let row = format!("mode={mode} scenario={scenario} compact={compact}");
        let mut source = example(if compact {
            "vision-moving-pick/delta-x2-compact-pick.gcode"
        } else {
            "vision-moving-pick/delta-x2-moving-pick.gcode"
        });
        let mut setup = if compact {
            example("vision-moving-pick/delta-x2-compact-setup.gcode")
        } else {
            String::new()
        };
        let mode_text = mode.to_string();
        let settings = [
            ("Mode", mode_text.as_str()),
            ("GeometryVerified", "1"),
            ("TimedGripVerified", "1"),
            ("Vx", "50"),
            ("HoverLeadMs", "150"),
            ("ContactLeadMs", "100"),
            ("XMin", "-50"),
            ("XMax", "50"),
            ("YMin", "-50"),
            ("YMax", "50"),
            ("ZMin", "-310"),
            ("SafeZ", "-260"),
            ("ZC", "-300"),
            ("ZA", "0.1"),
            ("DropX", "80"),
            ("DropY", "-30"),
            ("DropZ", "-290"),
            ("TravelF", "150"),
            ("PickF", "100"),
            ("SampleGapMs", "1"),
            ("VacuumOn", "\"M03\""),
            ("VacuumOff", "\"M05\""),
            ("GripMs", "1"),
            ("ReleaseMs", "1"),
            ("ContactToClearMs", "80"),
            ("MaxSlipMm", if scenario == "slip" { "1" } else { "5" }),
        ];
        if scenario != "default" {
            for (key, value) in settings {
                if compact && key == "SampleGapMs" {
                    continue;
                }
                let key = match (compact, key) {
                    (true, "GeometryVerified") => "HoverVerified",
                    (true, "TimedGripVerified") => "GripVerified",
                    (true, "ZMin") => "MinZ",
                    (true, "SafeZ") => "ClearZ",
                    (_, key) => key,
                };
                let prefix = if compact { "CP" } else { "MP" };
                let destination = if compact && key != "Mode" {
                    &mut setup
                } else {
                    &mut source
                };
                set(destination, &format!("{prefix}.{key}"), value);
            }
        }
        assert!(deltax_gscript::analyze(&source).ok, "{row}");

        let final_frame: u64 = if compact { 2 } else { 3 };
        let vars = MemoryVars::new();
        let captures = Arc::new(AtomicU64::new(0));
        let (seen, published) = (captures.clone(), vars.clone());
        let vision = FakeExtension::new(&["captureanddetect", "pausecamera"], move |name, args| {
            if name != "captureanddetect" {
                return Ok(VarValue::Null);
            }
            assert_eq!(number(&args[0]), 0.0);
            let frame = seen.fetch_add(1, Ordering::SeqCst) + 1;
            let vars = published.clone();
            let last = frame == final_frame;
            // The capture answers before the tracking monitor publishes its variables.
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(1)).await;
                let put = |name: &str, value: VarValue| vars.set(name, value, false).expect("set");
                let num = VarValue::Number;
                put("Tracking.0.State", VarValue::Text("READY".into()));
                put("Tracking.0.LastCommitLatencyMs", num(20.0));
                put("Tracking.0.VisionAgeMs", num(0.0));
                let count = if scenario == "lost" && last { 0.0 } else { 1.0 };
                put("MovingParts.Count", num(count));
                put("MovingParts.0.State", VarValue::Text("CONFIRMED".into()));
                put("MovingParts.0.Confirmed", VarValue::Bool(true));
                put("MovingParts.0.MissedFrames", num(0.0));
                let uid = if scenario == "changed-uid" && last {
                    43.0
                } else {
                    42.0
                };
                put("MovingParts.0.UID", num(uid));
                put("MovingParts.0.X", num(10.0 + 2.0 * frame as f64));
                put("MovingParts.0.Y", num(5.0));
                put("Tracking.0.LastCommittedFrameId", num(frame as f64));
            });
            Ok(VarValue::Null)
        });
        let rig = Rig::with_vars(vars, vec![vision]);
        rig.set_num("Tracking.0.LastCommittedFrameId", 0.0);
        let commands = || -> Vec<String> {
            rig.sent()
                .iter()
                .map(|c| c.strip_prefix("robot0:").expect("only robot0").to_string())
                .collect()
        };
        let captured = || captures.load(Ordering::SeqCst);

        if compact {
            assert!(deltax_gscript::analyze(&setup).ok, "{row}");
            rig.run_ok("moving_pick_example", &setup).await;
            assert_eq!(captured(), 0);
            assert!(commands().is_empty());
        }
        let info = rig.run("moving_pick_example", &source).await;
        if scenario == "slip" {
            assert_eq!(info.state, WorkerState::Failed, "{row}");
            assert_eq!(captured(), 0, "{row}");
            assert!(commands().is_empty(), "{row}");
            continue;
        }
        if scenario == "lost" || scenario == "changed-uid" {
            assert_eq!(info.state, WorkerState::Failed, "{row}");
            assert_eq!(captured(), final_frame, "{row}");
            let moves = commands().iter().filter(|c| c.starts_with("G01")).count();
            assert_eq!(moves, 1, "{row}: {:?}", commands());
            assert!(!commands().contains(&"M03".to_string()), "{row}");
            continue;
        }
        assert_eq!(
            info.state,
            WorkerState::Completed,
            "{row}: {:?}",
            info.error
        );
        let expected_captures = if mode == 2 {
            final_frame
        } else {
            final_frame - 1
        };
        assert_eq!(captured(), expected_captures, "{row}");
        let result = rig.text(if compact { "CP.Result" } else { "MP.Result" });
        let commands = commands();
        match mode {
            0 => {
                assert!(commands.is_empty(), "{row}");
                if compact {
                    assert_eq!(result, "PREVIEW_ONLY", "{row}");
                    // The tracked position is already compensated: frame age is not added.
                    let x = if scenario == "default" { 12.0 } else { 17.0 };
                    assert_eq!(rig.num("CP.X"), x, "{row}");
                } else {
                    assert_eq!(result, "PLAN_ONLY", "{row}");
                    let next = if scenario == "default" { 14.0 } else { 20.0 };
                    assert_eq!(rig.num("MP.NextX"), next, "{row}");
                    let valid = if scenario == "default" { 0.0 } else { 1.0 };
                    assert_eq!(rig.num("MP.PredictionValid"), valid, "{row}");
                }
            }
            1 => {
                assert_eq!(result, "HOVER_COMPLETE", "{row}");
                assert_eq!(commands.len(), 2, "{row}: {commands:?}");
                let x = if compact { "X19.5" } else { "X22.5" };
                assert!(commands[1].contains(x), "{row}: {}", commands[1]);
            }
            _ => {
                assert_eq!(result, "TIMED_CYCLE_UNVERIFIED", "{row}");
                assert_eq!(commands.len(), 9, "{row}: {commands:?}");
                let (x, z) = if compact {
                    ("X19 ", "Z-298.1")
                } else {
                    ("X22 ", "Z-297.8")
                };
                assert!(commands[2].contains(x), "{row}: {}", commands[2]);
                assert!(commands[2].contains(z), "{row}: {}", commands[2]);
                assert_eq!(commands[3], "M03");
                assert_eq!(commands[7], "M05");
            }
        }
        assert!(rig.cell.balanced(), "{row}");
    }
}

/// A tracking list as the tracking feature keeps it: parts are claimed downstream first,
/// a claimed part belongs to its owner until it is released or completed.
#[derive(Clone, Debug)]
struct Part {
    uid: i64,
    kind: i64,
    x: f64,
    y: f64,
    angle: f64,
    confidence: f64,
    owner: Option<String>,
    picked: bool,
    released: bool,
}

struct TrackingList {
    parts: Mutex<Vec<Part>>,
    claims: Mutex<Vec<i64>>,
    calls: Mutex<Vec<String>>,
    /// Sort key of a claim: the part with the largest value goes first.
    along_y: bool,
}

impl TrackingList {
    fn new(along_y: bool, parts: &[(i64, i64, f64, f64, f64, f64)]) -> Arc<Self> {
        Arc::new(TrackingList {
            parts: Mutex::new(
                parts
                    .iter()
                    .map(|&(uid, kind, x, y, angle, confidence)| Part {
                        uid,
                        kind,
                        x,
                        y,
                        angle,
                        confidence,
                        owner: None,
                        picked: false,
                        released: false,
                    })
                    .collect(),
            ),
            claims: Mutex::new(Vec::new()),
            calls: Mutex::new(Vec::new()),
            along_y,
        })
    }

    fn count(&self, name: &str) -> usize {
        self.calls.lock().iter().filter(|c| *c == name).count()
    }
}

#[async_trait]
impl ScriptExtension for TrackingList {
    fn names(&self) -> Vec<String> {
        [
            "pausecamera",
            "captureanddetect",
            "updatetracking",
            "claimobject",
            "releaseobject",
            "completeobject",
        ]
        .iter()
        .map(|n| n.to_string())
        .collect()
    }

    async fn call(&self, _program: &str, name: &str, args: &[VarValue]) -> Result<VarValue> {
        self.calls.lock().push(name.to_string());
        let mut parts = self.parts.lock();
        match name {
            "claimobject" => {
                let owner = text(&args[2]);
                let bounds: Vec<f64> = args[3..7].iter().map(number).collect();
                let kind = number(&args[7]) as i64;
                let along_y = self.along_y;
                let found = parts
                    .iter_mut()
                    .filter(|p| p.owner.is_none() && !p.picked && !p.released)
                    .filter(|p| kind < 0 || p.kind == kind)
                    .filter(|p| p.x >= bounds[0] && p.x <= bounds[1])
                    .filter(|p| p.y >= bounds[2] && p.y <= bounds[3])
                    .max_by(|a, b| {
                        let key = |p: &Part| if along_y { p.y } else { p.x };
                        key(a).total_cmp(&key(b))
                    });
                let ready = ("Status", VarValue::Text("READY".into()));
                Ok(match found {
                    Some(part) => {
                        part.owner = Some(owner);
                        self.claims.lock().push(part.uid);
                        map(&[
                            ("Found", VarValue::Bool(true)),
                            ("UID", VarValue::Number(part.uid as f64)),
                            ("X", VarValue::Number(part.x)),
                            ("Y", VarValue::Number(part.y)),
                            ("A", VarValue::Number(part.angle)),
                            ("Confidence", VarValue::Number(part.confidence)),
                            ready,
                        ])
                    }
                    None => map(&[("Found", VarValue::Bool(false)), ready]),
                })
            }
            "releaseobject" | "completeobject" => {
                let uid = number(&args[1]) as i64;
                let owner = text(&args[2]);
                let part = parts
                    .iter_mut()
                    .find(|p| p.uid == uid && p.owner.as_deref() == Some(owner.as_str()))
                    .ok_or_else(|| Error::invalid(format!("{owner} does not hold part {uid}")))?;
                part.owner = None;
                if name == "completeobject" {
                    part.picked = true;
                } else {
                    part.released = true;
                }
                Ok(VarValue::Null)
            }
            _ => Ok(VarValue::Null),
        }
    }
}

/// Legacy `trackingListPickExample`.
#[tokio::test(start_paused = true)]
async fn tracking_list_pick_example() {
    for run_robot in [false, true] {
        let mut source = example("vision-moving-pick/track-list-pick-test.gcode");
        if run_robot {
            for (key, value) in [
                ("RunRobot", "1"),
                ("ClearZ", "-260"),
                ("PickZ", "-300"),
                ("DropZ", "-290"),
                ("DropX", "60"),
                ("Feed", "100"),
                ("ToolDelayMs", "1"),
                ("VacuumOn", "\"M03\""),
                ("VacuumOff", "\"M05\""),
            ] {
                set(&mut source, &format!("ListPick.{key}"), value);
            }
        }
        assert!(deltax_gscript::analyze(&source).ok);

        let tracking = TrackingList::new(
            false,
            &[
                (0, 0, 10.0, 5.0, 0.0, 1.0),
                (1, 0, 30.0, 5.0, 0.0, 1.0),
                (2, 0, 20.0, 5.0, 0.0, 1.0),
                (3, 0, 210.0, 5.0, 0.0, 1.0),
            ],
        );
        let rig = Rig::with(vec![tracking.clone()]);
        rig.set_num("PickTestParts.Count", 4.0);
        rig.run_ok("tracking_list_pick_example", &source).await;
        assert_eq!(*tracking.claims.lock(), vec![1, 2, 0]);
        assert_eq!(rig.num("ListPick.Completed"), 3.0);
        assert_eq!(tracking.count("captureanddetect"), 0);
        assert_eq!(tracking.count("pausecamera"), 0);
        let picked: Vec<bool> = tracking.parts.lock().iter().map(|p| p.picked).collect();
        assert_eq!(picked, vec![true, true, true, false]);
        let commands: Vec<String> = rig
            .sent()
            .iter()
            .map(|c| c.strip_prefix("robot0:").expect("only robot0").to_string())
            .collect();
        assert_eq!(
            commands.len(),
            if run_robot { 27 } else { 0 },
            "{commands:?}"
        );
        let count = |text: &str| commands.iter().filter(|c| *c == text).count();
        assert_eq!(count("M03"), if run_robot { 3 } else { 0 });
        assert_eq!(count("M05"), if run_robot { 3 } else { 0 });
        if run_robot {
            assert_eq!(commands[0], "G90");
            assert_eq!(commands[1], "G01 X30 Y5 Z-260 F100");
            assert_eq!(commands[5], "G01 X60 Y0 Z-260");
        }

        // A second run finds nothing left to pick.
        tracking.claims.lock().clear();
        let before = rig.sent().len();
        rig.run_ok("tracking_list_pick_example", &source).await;
        assert!(tracking.claims.lock().is_empty());
        assert_eq!(rig.sent().len(), before);
        assert_eq!(rig.num("ListPick.Completed"), 0.0);
    }
}

/// The three programs of `multi-robot-sorting` running together, as its README describes:
/// one vision loop and one worker per robot, sharing one tracking list.
#[tokio::test(start_paused = true)]
async fn multi_robot_sorting_runs_three_workers() {
    let tracking = TrackingList::new(
        true,
        &[
            // Type 0 in robot0's zone, confident: picked.
            (1, 0, 10.0, 350.0, 15.0, 0.9),
            // Type 1 in robot1's zone, below the confidence threshold: released.
            (2, 1, -20.0, 700.0, 0.0, 0.3),
        ],
    );
    let rig = Rig::with(vec![tracking.clone()]);
    // Conveyor-to-robot calibration: translation only.
    rig.vars
        .set(
            "0.ConveyorToRobot0",
            VarValue::Text("1,0,0,1,100,-300".into()),
            true,
        )
        .expect("set");
    rig.vars
        .set(
            "0.ConveyorToRobot1",
            VarValue::Text("1,0,0,1,0,0".into()),
            true,
        )
        .expect("set");
    for (program, file) in [
        ("vision", "00-vision-tracking.gcode"),
        ("robot0", "10-robot0-type0.gcode"),
        ("robot1", "11-robot1-type1.gcode"),
    ] {
        rig.start(program, &example(&format!("multi-robot-sorting/{file}")))
            .unwrap_or_else(|e| panic!("{program}: {e:?}"));
    }
    // Long enough for one full pick and place and several idle polls.
    tokio::time::sleep(Duration::from_millis(600)).await;
    let running: Vec<(String, bool)> = rig
        .pool
        .list()
        .into_iter()
        .map(|w| (w.program, w.state.is_active()))
        .collect();
    assert_eq!(
        running,
        vec![
            ("robot0".to_string(), true),
            ("robot1".to_string(), true),
            ("vision".to_string(), true)
        ]
    );
    assert_eq!(rig.cell.state().mode, CellMode::AutoRunning);
    assert_eq!(rig.cell.state().running.len(), 3);

    let sent = rig.sent();
    let of = |device: &str| -> Vec<String> {
        sent.iter()
            .filter_map(|c| c.strip_prefix(&format!("{device}:")))
            .map(str::to_string)
            .collect()
    };
    assert_eq!(
        of("robot0"),
        vec![
            "M05",
            "SYNC (0, 200, 0) MARKED",
            "G01 X110 Y50 Z-260 W15 F1200 SYNC",
            "G01 X110 Y50 Z-335 W15 F500 SYNC",
            "M03",
            "G01 Z-260 F700",
            "G01 X-180 Y40 Z-260 W0 F1200",
            "G01 Z-330 F500",
            "M05",
            "G01 Z-260 F700",
        ]
    );
    assert_eq!(of("robot1"), vec!["M05", "SYNC (0, 200, 0) MARKED"]);
    assert_eq!(sent.len(), 12, "{sent:?}");
    assert!(!rig.gateway.overlapped());
    let parts = tracking.parts.lock().clone();
    assert!(parts[0].picked && !parts[0].released);
    assert!(!parts[1].picked && parts[1].released);
    assert_eq!(tracking.count("pausecamera"), 1);
    assert!(tracking.count("captureanddetect") >= 10);

    rig.pool.stop_all().await;
    for worker in rig.pool.list() {
        assert_eq!(worker.state, WorkerState::Idle, "{}", worker.program);
        assert_eq!(worker.error, None);
    }
    assert!(rig.cell.balanced());
    assert_eq!(rig.cell.state().mode, CellMode::Ready);
    assert!(rig.cell.raised().is_empty());
}
