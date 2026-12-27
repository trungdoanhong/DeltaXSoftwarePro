//! `ProjectStore` through its public interface, the way `deltax-core` uses it: projects,
//! programs, devices, layout, variables, autosave and damaged files. Every test works in
//! its own temporary folder.

use deltax_contract::*;
use deltax_project::ProjectStore;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast::error::TryRecvError;
use tokio::sync::broadcast::Receiver;

struct Env {
    tmp: tempfile::TempDir,
    bus: Bus,
}

impl Env {
    fn new() -> Self {
        Self {
            tmp: tempfile::tempdir().unwrap(),
            bus: Bus::new(),
        }
    }

    fn data(&self) -> PathBuf {
        self.tmp.path().join("data")
    }

    fn projects(&self) -> PathBuf {
        self.tmp.path().join("projects")
    }

    /// Start the app: open the last project, or the default one.
    fn open(&self) -> Arc<ProjectStore> {
        ProjectStore::open_last_or_default(&self.data(), &self.projects(), self.bus.clone())
            .unwrap()
    }
}

/// Everything emitted since the last call.
fn drain(rx: &mut Receiver<CoreEvent>) -> Vec<CoreEvent> {
    let mut events = Vec::new();
    loop {
        match rx.try_recv() {
            Ok(event) => events.push(event),
            Err(TryRecvError::Empty | TryRecvError::Closed) => return events,
            Err(TryRecvError::Lagged(missed)) => panic!("{missed} events were lost"),
        }
    }
}

fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}\n{text}", path.display()))
}

/// Poll until `ready` is true; returns how long it took. Panics after five seconds.
fn wait_for(what: &str, mut ready: impl FnMut() -> bool) -> Duration {
    let start = Instant::now();
    while !ready() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    start.elapsed()
}

fn num(n: f64) -> VarValue {
    VarValue::Number(n)
}

fn text(s: &str) -> VarValue {
    VarValue::Text(s.to_string())
}

fn robot(id: &str, port: &str) -> DeviceConfig {
    DeviceConfig {
        id: id.to_string(),
        name: format!("Robot {id}"),
        kind: DeviceKind::Robot,
        profile: "delta-x-3".to_string(),
        link: LinkConfig::Serial {
            port: port.to_string(),
            baud: 115_200,
        },
        auto_connect: true,
        options: DeviceOptions::default(),
        usb: Some(UsbIdentity {
            vid: 0x1a86,
            pid: 0x7523,
            serial_number: None,
        }),
    }
}

fn conveyor(id: &str, host: &str) -> DeviceConfig {
    DeviceConfig {
        id: id.to_string(),
        name: "Băng tải".to_string(),
        kind: DeviceKind::Conveyor,
        profile: "x-conveyor".to_string(),
        link: LinkConfig::Tcp {
            host: host.to_string(),
            port: 8080,
        },
        auto_connect: false,
        options: DeviceOptions {
            safe_z: Some(-250.5),
            ..DeviceOptions::default()
        },
        usb: None,
    }
}

fn code(result: Result<impl std::fmt::Debug>) -> ErrorCode {
    result.expect_err("expected an error").code
}

fn file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

// ───────────────────────────── projects ─────────────────────────────

#[test]
fn first_launch_creates_the_default_project() {
    let env = Env::new();
    let store = env.open();
    let info = store.info();
    let dir = env.projects().join("Default");
    assert_eq!(info.name, "Default");
    assert!(info.is_default);
    assert_eq!(PathBuf::from(&info.path), dir);
    assert!(info.created_at > 0);
    assert_eq!(info.updated_at, info.created_at);

    // A valid project folder exists before anything is changed.
    assert_eq!(
        fs::read_to_string(dir.join("project.json")).unwrap(),
        format!(
            "{{\n  \"schemaVersion\": 1,\n  \"name\": \"Default\",\n  \"createdAt\": {},\n  \"updatedAt\": {}\n}}\n",
            info.created_at, info.updated_at
        )
    );
    assert_eq!(file_names(&dir), ["programs", "project.json"]);
    assert!(store.devices().is_empty());
    assert!(store.programs().is_empty());
    assert!(store.list(None).is_empty());
    assert_eq!(store.layout(), None);

    let recent = store.recent();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].name, "Default");
    assert_eq!(recent[0].path, info.path);
    assert!(!recent[0].missing);
    assert!(recent[0].opened_at > 0);

    // The next launch finds the same project, unchanged.
    drop(store);
    let store = env.open();
    assert_eq!(store.info(), info);
    assert_eq!(store.recent().len(), 1);
}

#[test]
fn create_open_rename_and_recent() {
    let env = Env::new();
    let store = env.open();
    let mut rx = env.bus.subscribe();

    let line_a = store.create("Line A", None).unwrap();
    assert_eq!(line_a.name, "Line A");
    assert!(!line_a.is_default);
    assert_eq!(PathBuf::from(&line_a.path), env.projects().join("Line A"));
    assert_eq!(store.info(), line_a);
    assert!(Path::new(&line_a.path).join("project.json").is_file());
    let events = drain(&mut rx);
    assert!(
        matches!(&events[..], [CoreEvent::Project { project }] if *project == line_a),
        "{events:?}"
    );

    // A folder that already holds something is never taken over — whatever the case.
    assert_eq!(code(store.create("Line A", None)), ErrorCode::Conflict);
    assert_eq!(code(store.create("line a", None)), ErrorCode::Conflict);
    assert_eq!(store.info(), line_a);
    assert!(drain(&mut rx).is_empty());

    // Anywhere else on disk.
    let elsewhere = env.tmp.path().join("elsewhere");
    let line_b = store.create("Line B", Some(&elsewhere)).unwrap();
    assert_eq!(PathBuf::from(&line_b.path), elsewhere.join("Line B"));

    // An empty folder may be used.
    fs::create_dir_all(env.projects().join("Empty")).unwrap();
    let empty = store.create("Empty", None).unwrap();
    assert_eq!(PathBuf::from(&empty.path), env.projects().join("Empty"));

    for bad in ["", "   ", "two\nlines", &"x".repeat(101)] {
        assert_eq!(
            code(store.create(bad, None)),
            ErrorCode::InvalidArgument,
            "{bad:?}"
        );
    }

    // Open an existing project.
    drain(&mut rx);
    let reopened = store.open(Path::new(&line_a.path)).unwrap();
    assert_eq!(reopened, line_a);
    assert_eq!(store.info(), line_a);
    let events = drain(&mut rx);
    assert!(
        matches!(&events[..], [CoreEvent::Project { project }] if *project == line_a),
        "{events:?}"
    );
    assert_eq!(
        code(store.open(&env.tmp.path().join("nope"))),
        ErrorCode::NotFound
    );
    let photos = env.tmp.path().join("photos");
    fs::create_dir_all(&photos).unwrap();
    fs::write(photos.join("a.txt"), b"not a project").unwrap();
    assert_eq!(code(store.open(&photos)), ErrorCode::NotFound);
    assert_eq!(file_names(&photos), ["a.txt"]);
    assert_eq!(store.info(), line_a);

    // Renaming changes the name shown, not the folder.
    drain(&mut rx);
    let renamed = store.rename("  Line A — ca đêm  ").unwrap();
    assert_eq!(renamed.name, "Line A — ca đêm");
    assert_eq!(renamed.path, line_a.path);
    assert_eq!(renamed.created_at, line_a.created_at);
    assert!(renamed.updated_at >= line_a.updated_at);
    let events = drain(&mut rx);
    assert!(
        matches!(&events[..], [CoreEvent::Project { project }] if *project == renamed),
        "{events:?}"
    );
    assert_eq!(store.rename("Line A — ca đêm").unwrap(), renamed);
    assert!(drain(&mut rx).is_empty(), "the same name is not a change");
    assert_eq!(code(store.rename(" ")), ErrorCode::InvalidArgument);
    store.flush().unwrap();
    assert_eq!(
        read_json(&Path::new(&line_a.path).join("project.json"))["name"],
        "Line A — ca đêm"
    );

    // Most recent first, each project once, with its current name.
    let names: Vec<String> = store.recent().into_iter().map(|r| r.name).collect();
    assert_eq!(names, ["Line A — ca đêm", "Empty", "Line B", "Default"]);
    assert!(store.recent().iter().all(|r| !r.missing));

    // The next launch reopens the last project.
    drop(store);
    let store = env.open();
    assert_eq!(store.info(), renamed);
    let names: Vec<String> = store.recent().into_iter().map(|r| r.name).collect();
    assert_eq!(names, ["Line A — ca đêm", "Empty", "Line B", "Default"]);
}

#[test]
fn missing_projects_are_flagged_and_startup_falls_back() {
    let env = Env::new();
    let store = env.open();
    let a = store.create("A", None).unwrap();
    let b = store.create("B", None).unwrap();
    drop(store);

    fs::remove_dir_all(&b.path).unwrap();
    let store = env.open();
    assert_eq!(
        store.info().name,
        "A",
        "the most recent project that still exists"
    );
    let recent = store.recent();
    assert_eq!(recent.len(), 3);
    assert_eq!(recent[0].name, "A");
    for entry in &recent {
        assert_eq!(entry.missing, entry.name == "B", "{entry:?}");
    }
    assert_eq!(code(store.open(Path::new(&b.path))), ErrorCode::NotFound);
    drop(store);

    fs::remove_dir_all(&a.path).unwrap();
    let store = env.open();
    assert_eq!(store.info().name, "Default");
    assert!(store.info().is_default);
}

#[test]
fn recent_list_keeps_fifteen_projects() {
    let env = Env::new();
    let store = env.open();
    for n in 0..20 {
        store.create(&format!("P{n:02}"), None).unwrap();
    }
    let names: Vec<String> = store.recent().into_iter().map(|r| r.name).collect();
    assert_eq!(names.len(), 15);
    assert_eq!(names[0], "P19");
    assert_eq!(names[14], "P05");
    let on_disk = read_json(&env.data().join("recent.json"));
    assert_eq!(on_disk.as_array().unwrap().len(), 15);
    assert_eq!(on_disk[0]["name"], "P19");
}

#[test]
fn project_folders_are_safe_on_every_os() {
    let env = Env::new();
    let store = env.open();
    // The name is kept as typed; only the folder is adapted.
    let reserved = store.create("CON", None).unwrap();
    assert_eq!(reserved.name, "CON");
    assert_eq!(PathBuf::from(&reserved.path), env.projects().join("_CON"));

    let odd = store.create("Cell 3: pick/place <v2>?", None).unwrap();
    assert_eq!(odd.name, "Cell 3: pick/place <v2>?");
    let folder = Path::new(&odd.path)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(
        !folder.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*']),
        "{folder}"
    );
    assert_eq!(Path::new(&odd.path).parent().unwrap(), env.projects());

    let dots = store.create("ends with dots...", None).unwrap();
    assert!(!dots.path.ends_with('.'));

    // Unicode names are fine as folder names.
    let unicode = store.create("Dự án gắp thả 搬运", None).unwrap();
    assert_eq!(
        PathBuf::from(&unicode.path),
        env.projects().join("Dự án gắp thả 搬运")
    );
    drop(store);
    assert_eq!(env.open().info(), unicode);
}

// ───────────────────────────── saving ─────────────────────────────

#[test]
fn everything_survives_flush_and_a_killed_process() {
    let env = Env::new();
    let store = env.open();
    store.create("Cell 1", None).unwrap();

    let devices = vec![
        robot("robot0", "COM5"),
        conveyor("conveyor0", "192.168.1.30"),
    ];
    store.set_devices(devices.clone()).unwrap();
    let layout = json!({ "panels": ["jog", "console"], "split": 0.375, "dock": { "left": null } });
    store.set_layout(layout.clone()).unwrap();

    let values = [
        ("count", num(3.0)),
        ("tiny", num(1e-7)),
        ("huge", num(-1.5e21)),
        ("third", num(1.0 / 3.0)),
        ("label", text("xin chào\n\"quoted\" \\ tab\t")),
        ("flag", VarValue::Bool(true)),
        ("nothing", VarValue::Null),
        ("pick.offset", VarValue::Point2(Point2 { x: 12.5, y: -3.0 })),
        (
            "pick.place",
            VarValue::Point3(Point3::at(1.0, 2.0, -300.25)),
        ),
        (
            "camera.matrix",
            VarValue::Matrix(vec![
                vec![1.0, 0.0, 0.0],
                vec![0.0, 1.0, 0.0],
                vec![10.5, 20.0, 1.0],
            ]),
        ),
        (
            "recipe",
            VarValue::Map(BTreeMap::from([
                ("name".to_string(), text("A")),
                (
                    "steps".to_string(),
                    VarValue::List(vec![num(1.0), text("two"), VarValue::Null]),
                ),
            ])),
        ),
        ("empty.list", VarValue::List(Vec::new())),
    ];
    for (name, value) in &values {
        store.set(name, value.clone(), true).unwrap();
    }
    store.set("runtime.only", num(1.0), false).unwrap();

    let first = store
        .create_program("Pick & Place", Some("G28\nG01 X10 Y10\n"))
        .unwrap();
    let second = store.create_program("Second", None).unwrap();
    store
        .save_program(&second.id, "M03\nM05\n", Some(1))
        .unwrap();
    store
        .set_program_device(&first.id, Some("robot0".to_string()))
        .unwrap();

    let info = store.info();
    let programs = store.programs();
    let variables: Vec<VarEntry> = store
        .list(None)
        .into_iter()
        .filter(|e| e.persistent)
        .collect();
    assert_eq!(variables.len(), values.len());

    store.flush().unwrap();
    // The process dies here: nothing else runs, not even destructors.
    std::mem::forget(store);

    let store = env.open();
    assert_eq!(store.info(), info);
    assert_eq!(store.devices(), devices);
    assert_eq!(store.layout(), Some(layout));
    assert_eq!(store.programs(), programs);
    assert_eq!(
        store.program(&first.id).unwrap().source,
        "G28\nG01 X10 Y10\n"
    );
    assert_eq!(store.program(&second.id).unwrap().source, "M03\nM05\n");
    assert_eq!(store.program(&second.id).unwrap().meta.revision, 2);
    assert_eq!(store.list(None), variables, "names, values and timestamps");
    assert_eq!(store.get("runtime.only"), None);
}

#[test]
fn changes_save_themselves_within_the_autosave_window() {
    let env = Env::new();
    let store = env.open();
    let dir = PathBuf::from(store.create("Auto", None).unwrap().path);

    store.set("a", num(1.0), true).unwrap();
    store.set_layout(json!({ "x": 1 })).unwrap();
    store.set_devices(vec![robot("robot0", "COM1")]).unwrap();
    let program = store.create_program("main", Some("G28\n")).unwrap();
    store.rename("Auto 2").unwrap();
    let waited = wait_for("the first autosave", || {
        [
            "variables.json",
            "layout.json",
            "devices.json",
            "programs/programs.json",
        ]
        .iter()
        .all(|file| dir.join(file).is_file())
            && read_json(&dir.join("project.json"))["name"] == "Auto 2"
    });
    // The contract is "within about 300 ms"; allow for a busy test machine.
    assert!(waited < Duration::from_secs(2), "{waited:?}");
    assert_eq!(read_json(&dir.join("variables.json"))["a"]["value"], 1.0);
    assert_eq!(read_json(&dir.join("layout.json")), json!({ "x": 1 }));
    assert_eq!(read_json(&dir.join("devices.json"))[0]["id"], "robot0");
    assert_eq!(
        read_json(&dir.join("programs/programs.json"))[&program.id]["revision"],
        1
    );

    // A burst of changes ends with the last value on disk, again without any flush.
    for n in 0..500 {
        store.set("burst", num(f64::from(n)), true).unwrap();
    }
    wait_for("the burst to be saved", || {
        read_json(&dir.join("variables.json"))["burst"]["value"] == 499.0
    });

    // Later changes are saved too, each within the window.
    store.remove("a");
    store.set_layout(Value::Null).unwrap();
    let waited = wait_for("the removal to be saved", || {
        read_json(&dir.join("variables.json")).get("a").is_none()
            && !dir.join("layout.json").exists()
    });
    assert!(waited < Duration::from_secs(2), "{waited:?}");

    // Atomic writes leave no temporary files behind.
    for folder in [dir.clone(), dir.join("programs")] {
        for name in file_names(&folder) {
            assert!(!name.contains("dxtmp") && !name.ends_with(".bad"), "{name}");
        }
    }
}

#[test]
fn switching_projects_saves_the_one_being_left() {
    let env = Env::new();
    let store = env.open();
    let one = store.create("One", None).unwrap();
    store.set("saved", num(1.0), true).unwrap();
    store.set("temp", num(2.0), false).unwrap();
    store.set_devices(vec![robot("robot0", "COM1")]).unwrap();
    store.set_layout(json!([1, 2, 3])).unwrap();

    // No flush, no waiting: the switch itself must save.
    let two = store.create("Two", None).unwrap();
    let one_dir = Path::new(&one.path);
    assert_eq!(
        read_json(&one_dir.join("variables.json"))["saved"]["value"],
        1.0
    );
    assert!(read_json(&one_dir.join("variables.json"))
        .get("temp")
        .is_none());
    assert_eq!(read_json(&one_dir.join("devices.json"))[0]["id"], "robot0");
    assert_eq!(read_json(&one_dir.join("layout.json")), json!([1, 2, 3]));

    // The new project starts empty and has its own variables.
    assert!(store.list(None).is_empty());
    assert!(store.devices().is_empty());
    assert_eq!(store.layout(), None);
    store.set("saved", num(99.0), true).unwrap();

    // Back in the first project: saved variables are there, runtime ones are gone.
    store.open(one_dir).unwrap();
    assert_eq!(store.get("saved"), Some(num(1.0)));
    assert_eq!(store.get("temp"), None);
    assert_eq!(store.devices().len(), 1);
    assert_eq!(
        read_json(&Path::new(&two.path).join("variables.json"))["saved"]["value"],
        99.0
    );

    // Opening the project that is already open keeps unsaved changes.
    store.set("late", text("change"), true).unwrap();
    store.open(one_dir).unwrap();
    assert_eq!(store.get("late"), Some(text("change")));
}

#[test]
fn files_are_plain_text_that_reads_and_diffs_well() {
    let env = Env::new();
    let store = env.open();
    let dir = PathBuf::from(store.create("Formats", None).unwrap().path);
    let devices = vec![robot("robot0", "COM5")];
    store.set_devices(devices.clone()).unwrap();
    store
        .set(
            "pick.offset",
            VarValue::Point2(Point2 { x: 12.5, y: -3.0 }),
            true,
        )
        .unwrap();
    store.set("count", num(3.0), true).unwrap();
    store.set("runtime", num(1.0), false).unwrap();
    store.set_layout(json!({ "split": 0.4 })).unwrap();
    let program = store.create_program("Pick & Place", Some("G28\n")).unwrap();
    let program = store
        .save_program(&program.id, "G28\nG01 X10\n", Some(program.revision))
        .unwrap();
    let program = store
        .set_program_device(&program.id, Some("robot0".to_string()))
        .unwrap();
    store.flush().unwrap();
    let info = store.info();

    let read = |file: &str| fs::read_to_string(dir.join(file)).unwrap();
    for file in [
        "project.json",
        "devices.json",
        "variables.json",
        "layout.json",
        "programs/programs.json",
    ] {
        let content = read(file);
        println!("── {file} ──\n{content}");
        assert!(
            content.ends_with('\n') && !content.ends_with("\n\n"),
            "{file}: one trailing newline"
        );
        assert!(!content.contains('\r') && !content.contains('\t'), "{file}");
        assert!(content.lines().count() > 2, "{file} is pretty-printed");
    }
    println!(
        "── programs/{} ──\n{}",
        program.file,
        read("programs/pick-place.gscript")
    );

    assert_eq!(
        read("project.json"),
        format!(
            "{{\n  \"schemaVersion\": 1,\n  \"name\": \"Formats\",\n  \"createdAt\": {},\n  \"updatedAt\": {}\n}}\n",
            info.created_at, info.updated_at
        )
    );
    assert_eq!(
        read("devices.json"),
        format!("{}\n", serde_json::to_string_pretty(&devices).unwrap())
    );
    assert_eq!(read("layout.json"), "{\n  \"split\": 0.4\n}\n");
    let stamp = |name: &str| store.list(Some(name))[0].updated_at;
    assert_eq!(
        read("variables.json"),
        format!(
            "{{\n  \"count\": {{\n    \"type\": \"number\",\n    \"value\": 3.0,\n    \"updatedAt\": {}\n  }},\n  \"pick.offset\": {{\n    \"type\": \"point2\",\n    \"value\": {{\n      \"x\": 12.5,\n      \"y\": -3.0\n    }},\n    \"updatedAt\": {}\n  }}\n}}\n",
            stamp("count"),
            stamp("pick.offset")
        )
    );
    assert_eq!(
        read("programs/programs.json"),
        format!(
            "{{\n  \"pick-place\": {{\n    \"name\": \"Pick & Place\",\n    \"defaultDevice\": \"robot0\",\n    \"revision\": 2,\n    \"updatedAt\": {},\n    \"check\": null\n  }}\n}}\n",
            program.updated_at
        )
    );
    assert_eq!(read("programs/pick-place.gscript"), "G28\nG01 X10\n");

    // Saving again without a change rewrites nothing.
    let modified = |file: &str| fs::metadata(dir.join(file)).unwrap().modified().unwrap();
    let before: Vec<_> = [
        "project.json",
        "devices.json",
        "variables.json",
        "layout.json",
    ]
    .iter()
    .map(|file| modified(file))
    .collect();
    store.set_devices(devices).unwrap();
    store.set("count", num(3.0), true).unwrap();
    store.set_layout(json!({ "split": 0.4 })).unwrap();
    store.flush().unwrap();
    let after: Vec<_> = [
        "project.json",
        "devices.json",
        "variables.json",
        "layout.json",
    ]
    .iter()
    .map(|file| modified(file))
    .collect();
    assert_eq!(before, after);
    assert_eq!(store.info(), info);
}

#[test]
fn devices_and_layout() {
    let env = Env::new();
    let store = env.open();
    let devices = vec![robot("robot0", "COM5"), conveyor("conveyor0", "10.0.0.5")];
    store.set_devices(devices.clone()).unwrap();
    assert_eq!(store.devices(), devices);

    let duplicate = vec![robot("robot0", "COM5"), robot("robot0", "COM6")];
    assert_eq!(
        code(store.set_devices(duplicate)),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(store.set_devices(vec![robot(" ", "COM5")])),
        ErrorCode::InvalidArgument
    );
    assert_eq!(store.devices(), devices, "a rejected list changes nothing");

    store.set_devices(Vec::new()).unwrap();
    assert!(store.devices().is_empty());
    store.flush().unwrap();
    let dir = PathBuf::from(store.info().path);
    assert_eq!(
        fs::read_to_string(dir.join("devices.json")).unwrap(),
        "[]\n"
    );

    assert_eq!(store.layout(), None);
    store
        .set_layout(json!({ "a": [1, { "b": null }] }))
        .unwrap();
    assert_eq!(store.layout(), Some(json!({ "a": [1, { "b": null }] })));
    store.flush().unwrap();
    assert!(dir.join("layout.json").is_file());
    // `null` means "no layout".
    store.set_layout(Value::Null).unwrap();
    assert_eq!(store.layout(), None);
    store.flush().unwrap();
    assert!(!dir.join("layout.json").exists());
}

// ───────────────────────────── programs ─────────────────────────────

#[test]
fn program_create_read_save_and_conflicts() {
    let env = Env::new();
    let store = env.open();
    let dir = PathBuf::from(store.info().path).join("programs");
    let mut rx = env.bus.subscribe();

    let meta = store
        .create_program("Pick & Place", Some("G28\nG01 X10\n"))
        .unwrap();
    assert_eq!(meta.id, "pick-place");
    assert_eq!(meta.file, "pick-place.gscript");
    assert_eq!(meta.revision, 1);
    assert_eq!(meta.default_device, None);
    assert!(meta.updated_at > 0);
    assert_eq!(
        fs::read(dir.join("pick-place.gscript")).unwrap(),
        b"G28\nG01 X10\n"
    );
    let events = drain(&mut rx);
    assert!(
        matches!(&events[..], [CoreEvent::Program { program }] if *program == meta),
        "{events:?}"
    );
    let doc = store.program("pick-place").unwrap();
    assert_eq!(doc.meta, meta);
    assert_eq!(doc.source, "G28\nG01 X10\n");
    assert_eq!(store.programs(), vec![meta.clone()]);

    // Saving with the revision that was read.
    let saved = store
        .save_program("pick-place", "G28\nG01 X20\n", Some(1))
        .unwrap();
    assert_eq!(saved.revision, 2);
    assert_eq!(saved.id, "pick-place");
    assert!(saved.updated_at >= meta.updated_at);
    // The text is on disk when the call returns, not a moment later.
    assert_eq!(
        fs::read(dir.join("pick-place.gscript")).unwrap(),
        b"G28\nG01 X20\n"
    );
    let events = drain(&mut rx);
    assert!(
        matches!(&events[..], [CoreEvent::Program { program }] if *program == saved),
        "{events:?}"
    );

    // Someone else saved in between: the stale save is refused and changes nothing.
    let stale = store
        .save_program("pick-place", "G28\n; mine\n", Some(1))
        .unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);
    assert_eq!(
        store.program("pick-place").unwrap().source,
        "G28\nG01 X20\n"
    );
    assert_eq!(store.program("pick-place").unwrap().meta, saved);
    assert!(drain(&mut rx).is_empty());

    // Identical text is not a change: no new revision, no event.
    assert_eq!(
        store
            .save_program("pick-place", "G28\nG01 X20\n", Some(2))
            .unwrap(),
        saved
    );
    assert_eq!(
        store
            .save_program("pick-place", "G28\nG01 X20\n", None)
            .unwrap(),
        saved
    );
    assert!(drain(&mut rx).is_empty());

    // Without a revision the save always goes through.
    let forced = store.save_program("pick-place", "", None).unwrap();
    assert_eq!(forced.revision, 3);
    assert_eq!(store.program("pick-place").unwrap().source, "");

    // Unicode and odd characters are kept exactly.
    let source = "; Gắp thả 搬运 😀\r\nG01 X1\t; tab\r\n";
    let unicode = store.save_program("pick-place", source, Some(3)).unwrap();
    assert_eq!(unicode.revision, 4);
    assert_eq!(
        fs::read(dir.join("pick-place.gscript")).unwrap(),
        source.as_bytes()
    );
    assert_eq!(store.program("pick-place").unwrap().source, source);

    assert_eq!(code(store.program("nope")), ErrorCode::NotFound);
    assert_eq!(
        code(store.save_program("nope", "x", None)),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(store.create_program("  ", None)),
        ErrorCode::InvalidArgument
    );

    // Revisions survive a restart.
    drop(store);
    let store = env.open();
    assert_eq!(store.program("pick-place").unwrap().meta, unicode);
}

#[test]
fn program_ids_are_file_safe_unique_and_stable() {
    let env = Env::new();
    let store = env.open();
    let dir = PathBuf::from(store.info().path).join("programs");
    let id = |name: &str| store.create_program(name, None).unwrap().id;

    assert_eq!(id("Pick & Place"), "pick-place");
    // The same name again, and names that differ only in case or punctuation.
    assert_eq!(id("Pick & Place"), "pick-place-2");
    assert_eq!(id("PICK place!"), "pick-place-3");
    assert_eq!(id("pick_place"), "pick-place-4");
    // Vietnamese and other accented names keep their letters.
    assert_eq!(id("Gắp thả sản phẩm"), "gap-tha-san-pham");
    assert_eq!(id("ĐƯỜNG đi số 2"), "duong-di-so-2");
    // Names with no ASCII letters at all still get a file.
    assert_eq!(id("搬运"), "program");
    assert_eq!(id("😀"), "program-2");
    // Names Windows reserves.
    assert_eq!(id("CON"), "con-program");
    assert_eq!(id("nul"), "nul-program");
    assert_eq!(id("com1"), "com1-program");
    // Long names are cut (and names beyond 100 characters are refused).
    let long = id(&"very long name ".repeat(6));
    assert!(long.len() <= 64 && !long.ends_with('-'), "{long}");
    assert!(long.starts_with("very-long-name-very-long-name"), "{long}");
    assert_eq!(
        code(store.create_program(&"x".repeat(101), None)),
        ErrorCode::InvalidArgument
    );
    assert_eq!(id("a/b\\c:d"), "a-b-c-d");

    for meta in store.programs() {
        assert!(
            meta.id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "{}",
            meta.id
        );
        assert_eq!(meta.file, format!("{}.gscript", meta.id));
        assert!(dir.join(&meta.file).is_file(), "{}", meta.file);
    }
    // No two ids are equal, even ignoring case (they are all lowercase).
    let ids: Vec<String> = store.programs().into_iter().map(|m| m.id).collect();
    let unique: std::collections::BTreeSet<&String> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len());

    // Ids, names and order are the same after a restart.
    let before = store.programs();
    drop(store);
    let store = env.open();
    assert_eq!(store.programs(), before);
    // The name the user typed is kept next to the id.
    let index = read_json(&dir.join("programs.json"));
    assert_eq!(index["gap-tha-san-pham"]["name"], "Gắp thả sản phẩm");
    assert_eq!(index["program"]["name"], "搬运");
    assert_eq!(index["con-program"]["name"], "CON");
}

#[test]
fn program_device_rename_and_trash() {
    let env = Env::new();
    let store = env.open();
    let dir = PathBuf::from(store.info().path).join("programs");
    let created = store.create_program("Draft", Some("G28\n")).unwrap();
    let saved = store.save_program("draft", "G28\nM03\n", Some(1)).unwrap();
    let mut rx = env.bus.subscribe();

    // Default device: metadata only, the text's revision does not move.
    let with_device = store
        .set_program_device("draft", Some("robot1".to_string()))
        .unwrap();
    assert_eq!(with_device.default_device.as_deref(), Some("robot1"));
    assert_eq!(with_device.revision, saved.revision);
    let events = drain(&mut rx);
    assert!(
        matches!(&events[..], [CoreEvent::Program { program }] if *program == with_device),
        "{events:?}"
    );
    assert_eq!(
        store
            .set_program_device("draft", Some("robot1".to_string()))
            .unwrap(),
        with_device
    );
    assert!(drain(&mut rx).is_empty());
    let cleared = store.set_program_device("draft", None).unwrap();
    assert_eq!(cleared.default_device, None);
    store
        .set_program_device("draft", Some("robot1".to_string()))
        .unwrap();
    assert_eq!(
        code(store.set_program_device("nope", None)),
        ErrorCode::NotFound
    );
    drain(&mut rx);

    // Rename: new id and file, same text, revision and device.
    let renamed = store.rename_program("draft", "Final version").unwrap();
    assert_eq!(renamed.id, "final-version");
    assert_eq!(renamed.file, "final-version.gscript");
    assert_eq!(renamed.revision, saved.revision);
    assert_eq!(renamed.default_device.as_deref(), Some("robot1"));
    assert!(renamed.updated_at >= created.updated_at);
    assert!(!dir.join("draft.gscript").exists());
    assert_eq!(
        fs::read(dir.join("final-version.gscript")).unwrap(),
        b"G28\nM03\n"
    );
    let events = drain(&mut rx);
    assert!(
        matches!(
            &events[..],
            [CoreEvent::ProgramRemoved { id }, CoreEvent::Program { program }]
                if id == "draft" && *program == renamed
        ),
        "{events:?}"
    );
    assert_eq!(code(store.program("draft")), ErrorCode::NotFound);
    assert_eq!(store.program("final-version").unwrap().source, "G28\nM03\n");

    // A new name with the same id only changes the name.
    let same_id = store
        .rename_program("final-version", "Final  Version!")
        .unwrap();
    assert_eq!(same_id.id, "final-version");
    let events = drain(&mut rx);
    assert!(
        matches!(&events[..], [CoreEvent::Program { .. }]),
        "{events:?}"
    );
    // Renaming onto another program's name gets its own id instead of replacing it.
    store.create_program("Other", Some("; other\n")).unwrap();
    let moved = store.rename_program("final-version", "Other").unwrap();
    assert_eq!(moved.id, "other-2");
    assert_eq!(store.program("other").unwrap().source, "; other\n");
    assert_eq!(store.program("other-2").unwrap().source, "G28\nM03\n");
    assert_eq!(code(store.rename_program("nope", "x")), ErrorCode::NotFound);
    assert_eq!(
        code(store.rename_program("other", "")),
        ErrorCode::InvalidArgument
    );
    drain(&mut rx);

    // Delete: the file moves to the trash, with a timestamp.
    store.delete_program("other-2").unwrap();
    let events = drain(&mut rx);
    assert!(
        matches!(&events[..], [CoreEvent::ProgramRemoved { id }] if id == "other-2"),
        "{events:?}"
    );
    assert_eq!(code(store.program("other-2")), ErrorCode::NotFound);
    assert_eq!(code(store.delete_program("other-2")), ErrorCode::NotFound);
    assert!(!dir.join("other-2.gscript").exists());
    let trash = file_names(&dir.join(".trash"));
    assert_eq!(trash.len(), 1);
    let name = &trash[0];
    // other-2.YYYYMMDD-HHMMSS.gscript
    assert!(
        name.starts_with("other-2.") && name.ends_with(".gscript"),
        "{name}"
    );
    let stamp = &name["other-2.".len()..name.len() - ".gscript".len()];
    assert_eq!(stamp.len(), 15, "{name}");
    assert!(stamp.bytes().enumerate().all(|(i, b)| if i == 8 {
        b == b'-'
    } else {
        b.is_ascii_digit()
    }));
    assert_eq!(
        fs::read(dir.join(".trash").join(name)).unwrap(),
        b"G28\nM03\n"
    );

    // A program with the same name can be created and deleted again: nothing in the trash
    // is ever overwritten.
    store.create_program("Other 2", Some("second\n")).unwrap();
    store.delete_program("other-2").unwrap();
    let trash = file_names(&dir.join(".trash"));
    assert_eq!(trash.len(), 2, "{trash:?}");

    // After a restart the trash is not a program.
    let ids: Vec<String> = store.programs().into_iter().map(|m| m.id).collect();
    assert_eq!(ids, ["other"]);
    drop(store);
    let store = env.open();
    let ids: Vec<String> = store.programs().into_iter().map(|m| m.id).collect();
    assert_eq!(ids, ["other"]);
    assert_eq!(file_names(&dir.join(".trash")).len(), 2);
}

#[test]
fn import_program_copies_the_text_byte_for_byte() {
    let env = Env::new();
    let store = env.open();
    let dir = PathBuf::from(store.info().path).join("programs");
    let outside = env.tmp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    let mut rx = env.bus.subscribe();

    // Windows line ends, a byte order mark, a tab, no final newline: all kept.
    let bytes = "\u{FEFF}; Chương trình gắp\r\nG28\r\n\tG01 X10 Y10"
        .as_bytes()
        .to_vec();
    let file = outside.join("Pick Place v2.GCODE");
    fs::write(&file, &bytes).unwrap();
    let meta = store.import_program(&file).unwrap();
    assert_eq!(meta.id, "pick-place-v2");
    assert_eq!(meta.file, "pick-place-v2.gscript");
    assert_eq!(meta.revision, 1);
    assert_eq!(fs::read(dir.join("pick-place-v2.gscript")).unwrap(), bytes);
    assert_eq!(fs::read(&file).unwrap(), bytes, "the original is untouched");
    let events = drain(&mut rx);
    assert!(
        matches!(&events[..], [CoreEvent::Program { program }] if *program == meta),
        "{events:?}"
    );
    // The byte order mark is not part of the program text.
    assert_eq!(
        store.program("pick-place-v2").unwrap().source,
        "; Chương trình gắp\r\nG28\r\n\tG01 X10 Y10"
    );

    // Every accepted extension; the original file name is remembered.
    for (name, id) in [
        ("a.gcode", "a"),
        ("b.gscript", "b"),
        ("c.nc", "c"),
        ("d.dtgc", "d"),
        ("e.txt", "e"),
        ("a.nc", "a-2"),
    ] {
        let file = outside.join(name);
        fs::write(&file, format!("; {name}\n")).unwrap();
        let meta = store.import_program(&file).unwrap();
        assert_eq!(meta.id, id);
        assert_eq!(meta.file, format!("{id}.gscript"));
    }
    store.flush().unwrap();
    let index = read_json(&dir.join("programs.json"));
    assert_eq!(
        index["pick-place-v2"]["importedFrom"],
        "Pick Place v2.GCODE"
    );
    assert_eq!(index["pick-place-v2"]["name"], "Pick Place v2");
    assert_eq!(index["a-2"]["importedFrom"], "a.nc");
    assert!(index["a"].get("note").is_none());

    // Text that is not UTF-8 is still imported; what could not be read is marked.
    let latin1 = outside.join("old.gcode");
    fs::write(&latin1, b"; caf\xE9\nG28\n").unwrap();
    let meta = store.import_program(&latin1).unwrap();
    assert_eq!(meta.file, "old.gscript");
    assert_eq!(store.program("old").unwrap().source, "; caf\u{FFFD}\nG28\n");
    // "Unicode" files of old Windows editors are converted.
    let utf16 = outside.join("wide.txt");
    let mut wide = vec![0xFF, 0xFE];
    for unit in "G28 ; đo\r\n".encode_utf16() {
        wide.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(&utf16, &wide).unwrap();
    store.import_program(&utf16).unwrap();
    assert_eq!(store.program("wide").unwrap().source, "G28 ; đo\r\n");
    store.flush().unwrap();
    let index = read_json(&dir.join("programs.json"));
    assert!(index["old"]["note"].as_str().unwrap().contains("not UTF-8"));
    assert!(index["wide"]["note"].as_str().unwrap().contains("UTF-16"));

    // What is not a program file is refused.
    let image = outside.join("photo.png");
    fs::write(&image, b"\x89PNG").unwrap();
    assert_eq!(
        code(store.import_program(&image)),
        ErrorCode::InvalidArgument
    );
    let no_extension = outside.join("README");
    fs::write(&no_extension, b"x").unwrap();
    assert_eq!(
        code(store.import_program(&no_extension)),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(store.import_program(&outside.join("missing.gcode"))),
        ErrorCode::NotFound
    );
    let folder = outside.join("folder.gcode");
    fs::create_dir(&folder).unwrap();
    assert_eq!(
        code(store.import_program(&folder)),
        ErrorCode::InvalidArgument
    );
    assert_eq!(store.programs().len(), 9);
}

#[test]
fn program_files_dropped_in_by_hand_are_picked_up() {
    let env = Env::new();
    let store = env.open();
    let dir = PathBuf::from(store.info().path).join("programs");
    store.create_program("Existing", Some("G28\n")).unwrap();
    store
        .save_program("existing", "G28\nG01 X5\n", Some(1))
        .unwrap();
    store
        .create_program("Deleted outside", Some("x\n"))
        .unwrap();

    // While the project is open, a file put there by hand is never overwritten.
    fs::write(dir.join("manual.gscript"), b"; by hand\n").unwrap();
    assert_eq!(
        store
            .create_program("manual", Some("; by app\n"))
            .unwrap()
            .id,
        "manual-2"
    );
    assert_eq!(
        fs::read(dir.join("manual.gscript")).unwrap(),
        b"; by hand\n"
    );
    drop(store);

    // Between two runs: files copied in, edited and removed outside the app.
    fs::write(dir.join("My File (v2).gscript"), b"; odd name\n").unwrap();
    fs::write(dir.join("UPPER.GSCRIPT"), b"; upper\n").unwrap();
    fs::write(dir.join("Gắp thả.gscript"), "; tiếng Việt\n").unwrap();
    fs::write(dir.join("notes.txt"), b"not a program").unwrap();
    fs::write(dir.join(".hidden.gscript"), b"not a program").unwrap();
    fs::write(
        dir.join("existing.gscript"),
        b"; edited in another editor\n",
    )
    .unwrap();
    fs::remove_file(dir.join("deleted-outside.gscript")).unwrap();

    let store = env.open();
    let programs: BTreeMap<String, ProgramMeta> = store
        .programs()
        .into_iter()
        .map(|m| (m.id.clone(), m))
        .collect();
    let ids: Vec<&str> = programs.keys().map(String::as_str).collect();
    assert_eq!(
        ids,
        [
            "existing",
            "gap-tha",
            "manual",
            "manual-2",
            "my-file-v2",
            "upper"
        ]
    );
    // Picked up as revision 1, with the text that was dropped in.
    for (id, source) in [
        ("manual", "; by hand\n"),
        ("my-file-v2", "; odd name\n"),
        ("upper", "; upper\n"),
        ("gap-tha", "; tiếng Việt\n"),
    ] {
        assert_eq!(programs[id].revision, 1, "{id}");
        assert_eq!(programs[id].file, format!("{id}.gscript"));
        assert_eq!(store.program(id).unwrap().source, source);
    }
    // Known programs keep their revision; the text is what is on disk now.
    assert_eq!(programs["existing"].revision, 2);
    assert_eq!(
        store.program("existing").unwrap().source,
        "; edited in another editor\n"
    );
    // Files were renamed to their ids; other files were left alone.
    assert_eq!(
        file_names(&dir),
        [
            ".hidden.gscript",
            "existing.gscript",
            "gap-tha.gscript",
            "manual-2.gscript",
            "manual.gscript",
            "my-file-v2.gscript",
            "notes.txt",
            "programs.json",
            "upper.gscript",
        ]
    );
    let index = read_json(&dir.join("programs.json"));
    assert_eq!(index["my-file-v2"]["name"], "My File (v2)");
    assert_eq!(index["gap-tha"]["name"], "Gắp thả");
    assert!(index.get("deleted-outside").is_none());

    // The same ids on the next run.
    let before = store.programs();
    drop(store);
    assert_eq!(env.open().programs(), before);
}

// ───────────────────────────── variables ─────────────────────────────

#[test]
fn variables_set_get_list_and_remove() {
    let env = Env::new();
    let store = env.open();
    assert_eq!(store.get("count"), None);
    store.set("count", num(1.0), true).unwrap();
    assert_eq!(store.get("count"), Some(num(1.0)));
    store.set("count", text("now text"), true).unwrap();
    assert_eq!(store.get("count"), Some(text("now text")));

    // The `#` of scripts and stray spaces are not part of the name; case is.
    store.set("#robot0.x", num(10.0), false).unwrap();
    store.set("  robot0.y ", num(20.0), false).unwrap();
    assert_eq!(store.get("robot0.x"), Some(num(10.0)));
    assert_eq!(store.get("#robot0.y"), Some(num(20.0)));
    assert_eq!(store.get("Robot0.x"), None);

    for bad in [
        "",
        "#",
        "a..b",
        ".a",
        "a.",
        "two words",
        "tab\tname",
        "a#b",
        &"n".repeat(201),
    ] {
        assert_eq!(
            code(store.set(bad, num(1.0), false)),
            ErrorCode::InvalidArgument,
            "{bad:?}"
        );
        assert_eq!(store.get(bad), None);
        assert!(!store.remove(bad));
    }
    // Unicode names are fine.
    store.set("tốc_độ.băng_tải", num(120.0), true).unwrap();
    assert_eq!(store.get("tốc_độ.băng_tải"), Some(num(120.0)));

    store.set("robot1.x", num(1.0), false).unwrap();
    store
        .set("robot0", text("the robot itself"), false)
        .unwrap();
    store
        .set("robot", text("not a prefix match for robot0."), false)
        .unwrap();
    let names = |prefix: Option<&str>| -> Vec<String> {
        store.list(prefix).into_iter().map(|e| e.name).collect()
    };
    assert_eq!(
        names(None),
        [
            "count",
            "robot",
            "robot0",
            "robot0.x",
            "robot0.y",
            "robot1.x",
            "tốc_độ.băng_tải"
        ]
    );
    assert_eq!(names(Some("")), names(None));
    assert_eq!(names(Some("robot0.")), ["robot0.x", "robot0.y"]);
    assert_eq!(names(Some("#robot0.")), ["robot0.x", "robot0.y"]);
    assert_eq!(names(Some("robot0")), ["robot0", "robot0.x", "robot0.y"]);
    assert_eq!(names(Some("robot0.x")), ["robot0.x"]);
    assert_eq!(
        names(Some("robot")),
        ["robot", "robot0", "robot0.x", "robot0.y", "robot1.x"]
    );
    assert!(names(Some("zzz")).is_empty());
    let entry = &store.list(Some("count"))[0];
    assert_eq!(
        (entry.name.as_str(), &entry.value, entry.persistent),
        ("count", &text("now text"), true)
    );
    assert!(entry.updated_at > 0);
    assert!(!store.list(Some("robot0.x"))[0].persistent);

    assert!(store.remove("robot0.x"));
    assert!(!store.remove("robot0.x"));
    assert!(store.remove("#count"));
    assert_eq!(store.get("count"), None);
    assert_eq!(names(Some("robot0.")), ["robot0.y"]);

    // Numbers that JSON cannot hold can live in memory but cannot be saved.
    assert_eq!(
        code(store.set("bad", num(f64::NAN), true)),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(store.set("bad", VarValue::List(vec![num(f64::INFINITY)]), true)),
        ErrorCode::InvalidArgument
    );
    assert_eq!(store.get("bad"), None);
    store.set("bad", num(f64::INFINITY), false).unwrap();
    assert_eq!(store.get("bad"), Some(num(f64::INFINITY)));
}

#[test]
fn compare_and_set_is_atomic() {
    let env = Env::new();
    let store = env.open();

    // `None` = must not exist yet.
    store
        .compare_and_set("lock", None, text("me"), false)
        .unwrap();
    assert_eq!(
        code(store.compare_and_set("lock", None, text("you"), false)),
        ErrorCode::Conflict
    );
    assert_eq!(store.get("lock"), Some(text("me")));
    // `Some` = must hold exactly that value.
    store
        .compare_and_set("lock", Some(&text("me")), text("you"), false)
        .unwrap();
    assert_eq!(store.get("lock"), Some(text("you")));
    assert_eq!(
        code(store.compare_and_set("lock", Some(&text("me")), text("x"), false)),
        ErrorCode::Conflict
    );
    assert_eq!(
        code(store.compare_and_set("absent", Some(&VarValue::Null), num(1.0), false)),
        ErrorCode::Conflict
    );
    assert_eq!(store.get("absent"), None);
    // The types must match too: the number 1 is not the text "1".
    store.set("n", num(1.0), false).unwrap();
    assert_eq!(
        code(store.compare_and_set("n", Some(&text("1")), num(2.0), false)),
        ErrorCode::Conflict
    );
    // It can change where the variable lives.
    store
        .compare_and_set("n", Some(&num(1.0)), num(2.0), true)
        .unwrap();
    assert!(store.list(Some("n"))[0].persistent);
    assert_eq!(
        code(store.compare_and_set("a b", None, num(1.0), false)),
        ErrorCode::InvalidArgument
    );

    // Eight scripts counting together never lose an increment.
    store.set("counter", num(0.0), false).unwrap();
    let workers: Vec<_> = (0..8)
        .map(|_| {
            let store = store.clone();
            std::thread::spawn(move || {
                for _ in 0..250 {
                    loop {
                        let current = store.get("counter").unwrap();
                        let next = num(current.as_number().unwrap() + 1.0);
                        if store
                            .compare_and_set("counter", Some(&current), next, false)
                            .is_ok()
                        {
                            break;
                        }
                    }
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    assert_eq!(store.get("counter"), Some(num(2000.0)));
}

#[test]
fn persistent_variables_are_saved_runtime_ones_are_not() {
    let env = Env::new();
    let store = env.open();
    let dir = PathBuf::from(store.info().path);
    store.set("saved", num(1.0), true).unwrap();
    store.set("temp", num(2.0), false).unwrap();
    store.set("flips", num(3.0), true).unwrap();
    store.flush().unwrap();
    let on_disk = read_json(&dir.join("variables.json"));
    let keys: Vec<&String> = on_disk.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["flips", "saved"]);

    // A saved variable that becomes a runtime one leaves the file, and the other way round.
    store.set("flips", num(3.0), false).unwrap();
    store.set("temp", num(2.0), true).unwrap();
    store.flush().unwrap();
    let on_disk = read_json(&dir.join("variables.json"));
    let keys: Vec<&String> = on_disk.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["saved", "temp"]);
    store.set("temp", num(2.0), false).unwrap();
    store.remove("saved");
    store.set("saved.again", text("kept"), true).unwrap();

    // Closing the app keeps exactly the persistent ones.
    drop(store);
    let store = env.open();
    let entries = store.list(None);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "saved.again");
    assert_eq!(entries[0].value, text("kept"));
    assert!(entries[0].persistent);
    assert_eq!(store.get("temp"), None);
    assert_eq!(store.get("flips"), None);
}

#[test]
fn variable_changes_are_announced() {
    let env = Env::new();
    let store = env.open();
    let mut rx = env.bus.subscribe();
    let vars = |events: Vec<CoreEvent>| -> Vec<(Vec<VarEntry>, Vec<String>)> {
        events
            .into_iter()
            .map(|event| match event {
                CoreEvent::Vars { changed, removed } => (changed, removed),
                other => panic!("unexpected event {other:?}"),
            })
            .collect()
    };

    // A single change is announced at once, with the complete entry.
    store.set("speed", num(120.0), true).unwrap();
    let events = vars(drain(&mut rx));
    assert_eq!(events.len(), 1);
    let (changed, removed) = &events[0];
    assert!(removed.is_empty());
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0], store.list(Some("speed"))[0]);
    assert_eq!(
        (
            changed[0].name.as_str(),
            &changed[0].value,
            changed[0].persistent
        ),
        ("speed", &num(120.0), true)
    );

    // Setting the same value again is not a change.
    store.flush().unwrap();
    store.set("speed", num(120.0), true).unwrap();
    store.flush().unwrap();
    assert!(drain(&mut rx).is_empty());

    // A script writing in a tight loop: every write is visible to `get` immediately, and
    // the UI still learns every final value — in a handful of events, not thousands.
    for n in 0..5000u32 {
        let name = format!("burst.{}", n % 50);
        store.set(&name, num(f64::from(n)), n % 2 == 0).unwrap();
        assert_eq!(store.get(&name), Some(num(f64::from(n))));
    }
    assert!(store.remove("speed"));
    store.flush().unwrap();
    let events = vars(drain(&mut rx));
    assert!(
        !events.is_empty() && events.len() < 500,
        "{} events",
        events.len()
    );
    let mut last: BTreeMap<String, VarEntry> = BTreeMap::new();
    let mut gone = Vec::new();
    for (changed, removed) in events {
        for entry in changed {
            last.insert(entry.name.clone(), entry);
        }
        gone.extend(removed);
    }
    assert_eq!(gone, ["speed"]);
    assert_eq!(last.len(), 50);
    for k in 0..50u32 {
        let entry = &last[&format!("burst.{k}")];
        assert_eq!(entry.value, num(f64::from(4950 + k)));
        assert_eq!(entry.persistent, k % 2 == 0);
    }

    // Without any flush, a batched change still arrives within a moment.
    store.set("late.a", num(1.0), false).unwrap();
    store.set("late.b", num(2.0), false).unwrap();
    store.remove("late.a");
    let mut seen = Vec::new();
    wait_for("the batched events", || {
        seen.extend(vars(drain(&mut rx)));
        seen.iter()
            .any(|(changed, _)| changed.iter().any(|e| e.name == "late.b"))
    });
    // A variable set and removed inside one batch is announced as removed, not as both.
    wait_for("the removal", || {
        seen.extend(vars(drain(&mut rx)));
        seen.iter()
            .any(|(_, removed)| removed.iter().any(|name| name == "late.a"))
    });
    let final_state_of_a = seen
        .iter()
        .rev()
        .find_map(|(changed, removed)| {
            if removed.iter().any(|name| name == "late.a") {
                Some("removed")
            } else if changed.iter().any(|e| e.name == "late.a") {
                Some("changed")
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(final_state_of_a, "removed");

    // A failed change announces nothing.
    store.flush().unwrap();
    drain(&mut rx);
    assert!(store.set("a b", num(1.0), false).is_err());
    assert!(store
        .compare_and_set("late.b", None, num(9.0), false)
        .is_err());
    assert!(!store.remove("never.existed"));
    store.flush().unwrap();
    assert!(drain(&mut rx).is_empty());
}

#[test]
fn setting_variables_never_waits_for_the_disk() {
    let env = Env::new();
    let store = env.open();
    let start = Instant::now();
    for n in 0..50_000u32 {
        store
            .set(&format!("v{}", n % 200), num(f64::from(n)), true)
            .unwrap();
    }
    let elapsed = start.elapsed();
    // 50 000 file writes would take minutes; in memory this is a few milliseconds.
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    store.flush().unwrap();
    let on_disk = read_json(&PathBuf::from(store.info().path).join("variables.json"));
    assert_eq!(on_disk.as_object().unwrap().len(), 200);
    assert_eq!(on_disk["v199"]["value"], 49_999.0);
}

#[test]
fn many_threads_and_the_autosave_do_not_lose_or_deadlock() {
    let env = Env::new();
    let store = env.open();
    store.create_program("shared", Some("0\n")).unwrap();
    let mut workers = Vec::new();
    for worker in 0..4 {
        let store = store.clone();
        workers.push(std::thread::spawn(move || {
            for n in 0..300 {
                store
                    .set(&format!("w{worker}.n"), num(f64::from(n)), true)
                    .unwrap();
                store
                    .set(&format!("w{worker}.runtime"), num(f64::from(n)), false)
                    .unwrap();
                if n % 25 == 0 {
                    store.flush().unwrap();
                    store
                        .create_program(&format!("w{worker} step {n}"), Some("G28\n"))
                        .unwrap();
                }
                if n % 40 == 0 {
                    std::thread::sleep(Duration::from_millis(3));
                }
            }
        }));
    }
    {
        let store = store.clone();
        workers.push(std::thread::spawn(move || {
            for n in 1..=60 {
                store
                    .save_program("shared", &format!("{n}\n"), None)
                    .unwrap();
                store.set_layout(json!({ "n": n })).unwrap();
                let _ = store.list(Some("w1."));
                let _ = store.programs();
            }
        }));
    }
    for worker in workers {
        worker.join().unwrap();
    }
    store.flush().unwrap();
    std::mem::forget(store);

    let store = env.open();
    for worker in 0..4 {
        assert_eq!(store.get(&format!("w{worker}.n")), Some(num(299.0)));
        assert_eq!(store.get(&format!("w{worker}.runtime")), None);
    }
    assert_eq!(store.program("shared").unwrap().source, "60\n");
    assert_eq!(store.program("shared").unwrap().meta.revision, 61);
    assert_eq!(store.layout(), Some(json!({ "n": 60 })));
    assert_eq!(store.programs().len(), 1 + 4 * 12);
}

#[tokio::test]
async fn works_inside_an_async_runtime() {
    // The engine creates and uses the store from async code.
    let env = Env::new();
    let store = env.open();
    store.set("a", num(1.0), true).unwrap();
    let program = store.create_program("main", Some("G28\n")).unwrap();
    let project = store.create("Async", None).unwrap();
    store.flush().unwrap();
    tokio::task::yield_now().await;
    assert_eq!(store.info(), project);
    drop(store);
    let store = env.open();
    assert_eq!(store.info().name, "Async");
    store.open(&env.projects().join("Default")).unwrap();
    assert_eq!(store.get("a"), Some(num(1.0)));
    assert_eq!(store.program(&program.id).unwrap().source, "G28\n");
}

// ───────────────────────────── damaged files ─────────────────────────────

/// A project with something in every file; returns its folder.
fn filled_project(env: &Env, name: &str) -> PathBuf {
    let store = env.open();
    let dir = PathBuf::from(store.create(name, None).unwrap().path);
    store.set_devices(vec![robot("robot0", "COM5")]).unwrap();
    store.set("count", num(3.0), true).unwrap();
    store.set_layout(json!({ "split": 0.4 })).unwrap();
    store.create_program("alpha", Some("; alpha\n")).unwrap();
    store.create_program("beta", Some("; beta\n")).unwrap();
    store.save_program("beta", "; beta 2\n", Some(1)).unwrap();
    dir
}

const PROJECT_FILES: [&str; 5] = [
    "project.json",
    "devices.json",
    "variables.json",
    "layout.json",
    "programs/programs.json",
];

#[test]
fn damaged_files_never_block_opening_a_project() {
    let env = Env::new();
    let dir = filled_project(&env, "Broken");
    let garbage = b"{ \"this is\": not json ";
    for file in PROJECT_FILES {
        assert!(dir.join(file).is_file(), "{file}");
        fs::write(dir.join(file), garbage).unwrap();
    }

    // The app starts and reopens the project.
    let store = env.open();
    let info = store.info();
    assert_eq!(PathBuf::from(&info.path), dir);
    assert_eq!(
        info.name, "Broken",
        "the folder name stands in for the lost name"
    );
    assert!(store.devices().is_empty());
    assert!(store.list(None).is_empty());
    assert_eq!(store.layout(), None);
    // Programs are files: they are all still there, as revision 1.
    let programs = store.programs();
    let ids: Vec<&str> = programs.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["alpha", "beta"]);
    assert!(programs.iter().all(|m| m.revision == 1));
    assert_eq!(store.program("beta").unwrap().source, "; beta 2\n");

    // Each damaged file was kept for inspection.
    for file in PROJECT_FILES {
        let bad = dir.join(format!("{file}.bad"));
        assert_eq!(fs::read(&bad).unwrap(), garbage, "{}", bad.display());
    }
    // The project is usable again and its files are valid.
    store.set("count", num(4.0), true).unwrap();
    store.set_devices(vec![robot("robot0", "COM6")]).unwrap();
    store.flush().unwrap();
    assert_eq!(read_json(&dir.join("project.json"))["schemaVersion"], 1);
    assert_eq!(read_json(&dir.join("project.json"))["name"], "Broken");
    assert_eq!(
        read_json(&dir.join("variables.json"))["count"]["value"],
        4.0
    );
    assert_eq!(
        read_json(&dir.join("devices.json"))[0]["link"]["port"],
        "COM6"
    );
    assert_eq!(
        read_json(&dir.join("programs/programs.json"))["beta"]["revision"],
        1
    );
    assert_eq!(
        fs::read(dir.join("layout.json")).unwrap(),
        garbage,
        "a damaged file stays until it is saved again"
    );

    // Damaged again: under a name of its own, the first copy is not lost.
    drop(store);
    fs::write(dir.join("variables.json"), b"second damage").unwrap();
    let store = env.open();
    assert!(store.list(None).is_empty());
    assert_eq!(
        fs::read(dir.join("variables.json.bad-2")).unwrap(),
        b"second damage"
    );
    assert_eq!(fs::read(dir.join("variables.json.bad")).unwrap(), garbage);
    assert_eq!(store.devices().len(), 1, "the other files are fine");
}

#[test]
fn files_of_the_wrong_shape_or_with_bad_entries_keep_what_is_good() {
    let env = Env::new();
    let dir = filled_project(&env, "Partly");
    let good_device = serde_json::to_value(robot("robot0", "COM5")).unwrap();
    let mut future_device = serde_json::to_value(conveyor("conveyor0", "10.0.0.9")).unwrap();
    future_device["addedInVersion9"] = json!({ "anything": [1, 2, 3] });
    let devices = json!([
        good_device,
        { "id": "broken", "name": "no kind or link" },
        42,
        future_device,
        good_device,
    ]);
    fs::write(dir.join("devices.json"), devices.to_string()).unwrap();
    let variables = json!({
        "good": { "type": "number", "value": 1.5, "updatedAt": 5 },
        "future": { "type": "text", "value": "mm", "updatedAt": 6, "unit": "extra field" },
        "no.timestamp": { "type": "bool", "value": true },
        "mystery": { "type": "quaternion", "value": [1, 2, 3, 4] },
        "not an object": 7,
        "bad name!": { "type": "number", "value": 1 },
        "wrong.value": { "type": "number", "value": "text" },
    });
    fs::write(dir.join("variables.json"), variables.to_string()).unwrap();
    let programs = json!({
        "alpha": { "name": "Alpha", "revision": 7, "updatedAt": 99, "defaultDevice": "robot0", "futureField": true },
        "beta": "not an object",
        "ghost": { "name": "no file", "revision": 3, "updatedAt": 1 },
    });
    fs::write(dir.join("programs/programs.json"), programs.to_string()).unwrap();
    fs::write(dir.join("layout.json"), b"null").unwrap();

    let store = env.open();
    // Devices: the readable ones, once each; fields from a newer version are ignored.
    assert_eq!(
        store.devices(),
        vec![robot("robot0", "COM5"), conveyor("conveyor0", "10.0.0.9")]
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(dir.join("devices.json.bad")).unwrap()).unwrap(),
        devices,
        "a copy of the file with the unreadable entries is kept"
    );
    // Variables: the readable ones.
    let entries: Vec<(String, VarValue, u64)> = store
        .list(None)
        .into_iter()
        .map(|e| (e.name, e.value, e.updated_at))
        .collect();
    assert_eq!(
        entries,
        vec![
            ("future".to_string(), text("mm"), 6),
            ("good".to_string(), num(1.5), 5),
            ("no.timestamp".to_string(), VarValue::Bool(true), 0),
        ]
    );
    assert!(dir.join("variables.json.bad").is_file());
    // Programs: metadata where it is readable, defaults where it is not, no ghosts.
    let programs = store.programs();
    assert_eq!(programs.len(), 2);
    assert_eq!(
        (
            programs[0].id.as_str(),
            programs[0].revision,
            programs[0].updated_at
        ),
        ("alpha", 7, 99)
    );
    assert_eq!(programs[0].default_device.as_deref(), Some("robot0"));
    assert_eq!((programs[1].id.as_str(), programs[1].revision), ("beta", 1));
    assert_eq!(code(store.program("ghost")), ErrorCode::NotFound);
    // A layout file holding `null` is simply "no layout".
    assert_eq!(store.layout(), None);
    assert!(!dir.join("layout.json.bad").exists());
    drop(store);

    // Files that are valid JSON of the wrong kind start empty and are kept as `.bad`.
    fs::write(dir.join("devices.json"), b"{}").unwrap();
    fs::write(dir.join("variables.json"), b"[1, 2]").unwrap();
    fs::write(dir.join("programs/programs.json"), b"\"text\"").unwrap();
    fs::write(dir.join("project.json"), b"[]").unwrap();
    let store = env.open();
    assert_eq!(store.info().name, "Partly");
    assert!(store.devices().is_empty());
    assert!(store.list(None).is_empty());
    assert_eq!(store.programs().len(), 2);
    assert_eq!(fs::read(dir.join("devices.json.bad-2")).unwrap(), b"{}");
    assert_eq!(
        fs::read(dir.join("variables.json.bad-2")).unwrap(),
        b"[1, 2]"
    );
    assert_eq!(
        fs::read(dir.join("programs/programs.json.bad")).unwrap(),
        b"\"text\""
    );
    assert_eq!(fs::read(dir.join("project.json.bad")).unwrap(), b"[]");
}

#[test]
fn unknown_fields_and_other_schema_versions() {
    let env = Env::new();
    let store = env.open();
    let home = store.info();

    // Fields this version does not know are kept when the file is rewritten.
    let annotated = env.projects().join("Annotated");
    fs::create_dir_all(&annotated).unwrap();
    fs::write(
        annotated.join("project.json"),
        r#"{ "schemaVersion": 1, "name": "Annotated", "createdAt": 11, "updatedAt": 22,
             "notes": "keep me", "future": { "a": [1, 2] } }"#,
    )
    .unwrap();
    let info = store.open(&annotated).unwrap();
    assert_eq!(
        (info.name.as_str(), info.created_at, info.updated_at),
        ("Annotated", 11, 22)
    );
    store.rename("Annotated 2").unwrap();
    store.flush().unwrap();
    let saved = read_json(&annotated.join("project.json"));
    assert_eq!(saved["name"], "Annotated 2");
    assert_eq!(saved["createdAt"], 11);
    assert_eq!(saved["notes"], "keep me");
    assert_eq!(saved["future"], json!({ "a": [1, 2] }));

    // A hand-made folder without version or timestamps is completed.
    let handmade = env.projects().join("Handmade");
    fs::create_dir_all(&handmade).unwrap();
    fs::write(
        handmade.join("project.json"),
        br#"{ "name": "Made by hand" }"#,
    )
    .unwrap();
    let info = store.open(&handmade).unwrap();
    assert_eq!(info.name, "Made by hand");
    assert!(info.created_at > 0);
    let saved = read_json(&handmade.join("project.json"));
    assert_eq!(saved["schemaVersion"], 1);
    assert_eq!(saved["createdAt"], info.created_at);

    // A folder with only programs is a project too.
    let bare = env.projects().join("Bare");
    fs::create_dir_all(bare.join("programs")).unwrap();
    fs::write(bare.join("programs").join("main.gscript"), b"G28\n").unwrap();
    let info = store.open(&bare).unwrap();
    assert_eq!(info.name, "Bare");
    assert_eq!(store.program("main").unwrap().source, "G28\n");
    assert!(bare.join("project.json").is_file());

    // A project saved by a newer version is refused, untouched, and the open one stays.
    let newer = env.projects().join("Newer");
    fs::create_dir_all(&newer).unwrap();
    let newer_json = br#"{ "schemaVersion": 99, "name": "From the future", "layoutV2": {} }"#;
    fs::write(newer.join("project.json"), newer_json).unwrap();
    let error = store.open(&newer).unwrap_err();
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.message.contains("newer version"), "{}", error.message);
    assert_eq!(store.info().name, "Bare");
    assert_eq!(fs::read(newer.join("project.json")).unwrap(), newer_json);
    assert_eq!(file_names(&newer), ["project.json"]);

    // Even when it is the most recent project at startup: the app falls back.
    store.open(Path::new(&home.path)).unwrap();
    drop(store);
    let recent = env.data().join("recent.json");
    let mut list = read_json(&recent);
    list.as_array_mut().unwrap().insert(
        0,
        json!({ "name": "From the future", "path": newer.display().to_string(), "openedAt": 1 }),
    );
    fs::write(&recent, list.to_string()).unwrap();
    let store = env.open();
    assert_eq!(store.info().name, "Default");
    assert_eq!(fs::read(newer.join("project.json")).unwrap(), newer_json);
}

#[test]
fn a_damaged_recent_list_does_not_stop_the_app() {
    let env = Env::new();
    let store = env.open();
    store.create("Kept", None).unwrap();
    drop(store);
    fs::write(env.data().join("recent.json"), b"\x00\x01 not json").unwrap();
    let store = env.open();
    // Without the list the app cannot know the last project: it opens the default one.
    assert_eq!(store.info().name, "Default");
    assert!(env.data().join("recent.json.bad").is_file());
    assert_eq!(store.recent().len(), 1);
    // The project is still there and can be opened by hand.
    assert_eq!(
        store.open(&env.projects().join("Kept")).unwrap().name,
        "Kept"
    );
}

#[test]
fn a_point_remembers_the_robot_it_was_taught_with() {
    let env = Env::new();
    let store = env.open();
    let dir = PathBuf::from(store.info().path);
    let at = |x: f64| VarValue::Point3(Point3::at(x, 0.0, -300.0));
    let taught = |store: &ProjectStore, name: &str| {
        let all = store.list(None);
        all.into_iter().find(|v| v.name == name).unwrap().taught_by
    };
    let one = Some("robot1".to_string());
    store
        .set_taught("P1", at(1.0), true, Some("robot1"))
        .unwrap();
    store
        .set_taught("N", num(1.0), true, Some("robot1"))
        .unwrap();
    assert_eq!(taught(&store, "P1"), one);
    assert_eq!(taught(&store, "N"), None, "only a place has a robot");
    // The same place written again is still that robot's.
    store.set("P1", at(1.0), true).unwrap();
    store.flush().unwrap();
    drop(store);
    let store = env.open();
    assert_eq!(taught(&store, "P1"), one);
    // Another place from someone who does not say for which robot.
    store.set("P1.X", num(5.0), true).unwrap();
    assert_eq!(store.get("P1"), Some(at(5.0)));
    assert_eq!(taught(&store, "P1"), None);
    store.flush().unwrap();
    drop(store);

    // A file of an older app, which never wrote a robot.
    let old = json!({ "P1": { "type": "point3", "value": { "x": 1.0, "y": 2.0, "z": 3.0 }, "updatedAt": 5 } });
    fs::write(dir.join("variables.json"), old.to_string()).unwrap();
    let store = env.open();
    assert_eq!(
        store.get("P1"),
        Some(VarValue::Point3(Point3::at(1.0, 2.0, 3.0)))
    );
    assert_eq!(taught(&store, "P1"), None);
}

#[test]
fn a_concurrent_file_edit_rolls_back_the_whole_point_rename() {
    let env = Env::new();
    let store = env.open();
    let point = Point3::at(1., 2., 3.);
    store.set("P1", VarValue::Point3(point), true).unwrap();
    let stamp = store.list(Some("P1"))[0].updated_at;
    let a = store.create_program("A", Some("MOVE #P1")).unwrap();
    let b = store.create_program("B", Some("MOVE #P1 F20")).unwrap();
    let dir = PathBuf::from(store.info().path);
    store.flush().unwrap();
    let original = fs::read(dir.join("variables.json")).unwrap();
    let result = store.rename_point("P1", "Pick", stamp, point, |source, old, new| {
        if source.ends_with("F20") {
            // Simulate another editor writing the second file after it was read.
            fs::write(
                dir.join("programs").join(format!("{}.gscript", b.id)),
                "newer",
            )
            .unwrap();
        }
        Ok(source.replace(old, new))
    });
    assert_eq!(code(result), ErrorCode::Conflict);
    assert_eq!(store.program(&a.id).unwrap().source, "MOVE #P1");
    assert_eq!(store.program(&a.id).unwrap().meta.revision, a.revision);
    assert_eq!(store.program(&b.id).unwrap().source, "newer");
    assert_eq!(store.get("P1"), Some(VarValue::Point3(point)));
    assert_eq!(store.get("Pick"), None);
    assert_eq!(fs::read(dir.join("variables.json")).unwrap(), original);
}
