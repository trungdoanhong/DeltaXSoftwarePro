//! Tests of the legacy importer. Every input here is synthetic: nothing is read from, or
//! copied out of, a real installation of the legacy app.

use super::ini::testdata::{escape_key, escape_value, wrap_bytes};
use super::qvariant::testdata::stream;
use super::*;
use std::fs;
use std::sync::Arc;

fn num(n: f64) -> VarValue {
    VarValue::Number(n)
}

fn text(s: &str) -> VarValue {
    VarValue::Text(s.to_string())
}

fn point(x: f64, y: f64) -> VarValue {
    VarValue::Point2(Point2 { x, y })
}

fn qtext(s: &str) -> QtValue {
    QtValue::Text(s.to_string())
}

fn map(entries: &[(&str, VarValue)]) -> VarValue {
    VarValue::Map(
        entries
            .iter()
            .map(|(key, value)| (key.to_string(), value.clone()))
            .collect(),
    )
}

/// Writes a `settings.ini` the way Qt does.
struct IniWriter {
    /// Qt 5 escapes every non-ASCII character; Qt 6 writes UTF-8.
    ascii_only: bool,
    sections: Vec<(String, Vec<String>)>,
}

impl IniWriter {
    fn new(ascii_only: bool) -> Self {
        Self {
            ascii_only,
            sections: Vec::new(),
        }
    }

    fn line(&mut self, section: &str, key: &str, raw_value: String) {
        let line = format!("{}={raw_value}", escape_key(key));
        match self.sections.iter_mut().find(|(name, _)| name == section) {
            Some((_, lines)) => lines.push(line),
            None => self.sections.push((section.to_string(), vec![line])),
        }
    }

    /// A string, number or boolean: Qt stores all of them as text.
    fn text(&mut self, section: &str, key: &str, value: &str) {
        self.line(section, key, escape_value(value, self.ascii_only));
    }

    fn list(&mut self, section: &str, key: &str, items: &[&str]) {
        let raw = if items.is_empty() {
            "@Invalid()".to_string()
        } else {
            let items: Vec<String> = items
                .iter()
                .map(|item| escape_value(item, self.ascii_only))
                .collect();
            items.join(", ")
        };
        self.line(section, key, raw);
    }

    /// A project variable together with the Qt type the legacy app recorded for it.
    fn var(&mut self, key: &str, value: &str, tag: &str) {
        self.text("General", key, value);
        self.text("__variable_types", key, tag);
    }

    fn render(&self) -> Vec<u8> {
        let mut out = String::new();
        for (section, lines) in &self.sections {
            out.push_str(&format!("[{section}]\n"));
            for line in lines {
                out.push_str(line);
                out.push('\n');
            }
            out.push('\n');
        }
        out.into_bytes()
    }
}

const PROGRAMS_JSON: &str = r#"[{"name":"main","path":"","source":"G28\nG01 X10 Y-5\n"},{"name":"","path":"","source":""},{"name":"lost","path":"/nonexistent/folder/lost.gcode","source":""}]"#;

/// A complete legacy settings file with three projects and some app preferences.
fn fixture(ascii_only: bool) -> Vec<u8> {
    let mut ini = IniWriter::new(ascii_only);
    ini.list("General", "Workspace.Projects", &["project0", "project1"]);
    ini.text("General", "Operator.fullScreen", "true");

    // ── project0: a full production line ──
    ini.var("project0.DisplayName", "Dây chuyền 1", "QString");
    ini.list(
        "General",
        "project0.Devices.Inventory",
        &[
            "robot0",
            "robot1",
            "conveyor0",
            "encoder0",
            "slider0",
            "device0",
            "robot3",
        ],
    );
    ini.list("General", "project0.Devices.RemovedSerial", &["robot2"]);
    ini.var("project0.robot0.COM.Name", "COM5", "QString");
    ini.var("project0.robot0.COM.Baudrate", "115200", "int");
    ini.var("project0.robot0.COM.State", "open", "QString");
    ini.var("project0.robot0.Model", "1", "int");
    ini.var(
        "project0.robot1.COM.Name",
        "tcp://192.168.1.20:5000",
        "QString",
    );
    ini.var("project0.robot1.COM.ConnectOnStartup", "true", "bool");
    ini.var("project0.robot1.Model", "2", "int");
    ini.var("project0.robot1.DisplayName", "Máy gắp", "QString");
    ini.var("project0.robot1.DOF", "1", "int");
    ini.var("project0.robot2.COM.Name", "COM9", "QString");
    ini.var("project0.robot3.COM.Name", "auto", "QString");
    ini.var("project0.robot3.COM.LastSerialPort", "COM7", "QString");
    ini.var("project0.robot3.Model", "3", "int");
    ini.var("project0.conveyor0.COM.Name", "COM6", "QString");
    ini.var("project0.conveyor0.COM.Baudrate", "9600", "QString");
    ini.var("project0.Conveyor_conveyor0.ConveyorType", "1", "int");
    ini.var("project0.encoder0.COM.Name", "NONE", "QString");
    ini.var("project0.encoder0.EncoderType", "0", "int");
    ini.var("project0.slider0.COM.Name", "Simulation", "QString");
    ini.var("project0.device0.COM.Name", "10.0.0.7:23", "QString");

    ini.var("project0.count", "12", "int");
    ini.var("project0.speed", "12.5", "double");
    ini.var("project0.name", "Khay số 1", "QString");
    ini.var("project0.code", "007", "QString");
    ini.var("project0.enabled", "true", "bool");
    ini.var("project0.pick.offset", "12.5,-3", "QPointF");
    ini.var("project0.pick.position", "1,2,3.5", "QVector3D");
    ini.var("project0.camera.calibration", "1,0,0,1,10,20", "QTransform");
    ini.var(
        "project0.camera.homography",
        "1,2,3,4,5,6,7,8,9",
        "QTransform",
    );
    ini.var("project0.camera.roi", "0,0,640,480", "QRectF");
    ini.var("project0.zone", "[[0,0],[10,0],[10,5]]", "QPolygonF");
    ini.var(
        "project0.recipe",
        r#"{"name":"A","steps":[1,2]}"#,
        "QVariantMap",
    );
    ini.list("General", "project0.tags", &["red", "green"]);
    ini.text("__variable_types", "project0.tags", "QStringList");
    ini.list("General", "project0.empty.list", &[]);
    ini.text("__variable_types", "project0.empty.list", "QStringList");
    ini.var("project0.robot0.X", "10.5", "double");
    // Saved by a build that did not record types yet.
    ini.text(
        "General",
        "project0.old.point",
        &wrap_bytes("@Variant", &stream().u32(26).f64(12.5).f64(-3.0).0),
    );
    ini.text("General", "project0.untyped.pair", "3,4");
    ini.text("General", "project0.untyped.flag", "true");
    // Values only Qt understands.
    ini.text(
        "General",
        "project0.editor.font",
        &wrap_bytes("@Variant", &stream().u32(64).string("Menlo").0),
    );
    ini.text(
        "General",
        "project0.blob",
        &wrap_bytes("@ByteArray", &[0, 1, 2, 255]),
    );
    ini.var("project0.Programs.Sources", PROGRAMS_JSON, "QVariantList");
    ini.var("project0.Program.DefaultRobot", "robot0", "QString");

    // ── project1: an old project without a device list ──
    ini.var("project1.robot0.COM.Name", "COM3", "QString");
    ini.var("project1.counter", "5", "QString");

    // ── project7: closed in the legacy app, its data still in the file ──
    ini.text("General", "project7.note", "orphan");

    // ── app preferences ──
    ini.list(
        "__variables",
        "keys",
        &["project0.count", "project0.speed", "project1.counter"],
    );
    ini.text("%General", "language", "vi");
    ini.text("Editor", "fontSize", "11");
    ini.text("Device", "defaultBaudrate", "250000");
    ini.render()
}

fn device(id: &str, name: &str, kind: DeviceKind, profile: &str, link: LinkConfig) -> DeviceConfig {
    DeviceConfig {
        id: id.to_string(),
        name: name.to_string(),
        kind,
        profile: profile.to_string(),
        link,
        auto_connect: false,
        options: DeviceOptions::default(),
        usb: None,
    }
}

fn serial(port: &str, baud: u32) -> LinkConfig {
    LinkConfig::Serial {
        port: port.to_string(),
        baud,
    }
}

fn tcp(host: &str, port: u16) -> LinkConfig {
    LinkConfig::Tcp {
        host: host.to_string(),
        port,
    }
}

fn expected_devices() -> Vec<DeviceConfig> {
    let mut robot1 = device(
        "robot1",
        "Máy gắp",
        DeviceKind::Robot,
        "delta-x-3",
        tcp("192.168.1.20", 5000),
    );
    robot1.auto_connect = true;
    // The legacy DOF choice 1: W only. Robots without one keep every axis of their model.
    robot1.options.extra_axes = Some(1);
    vec![
        device(
            "robot0",
            "Robot 1",
            DeviceKind::Robot,
            "delta-x-2",
            serial("COM5", 115_200),
        ),
        robot1,
        device(
            "conveyor0",
            "Conveyor 1",
            DeviceKind::Conveyor,
            "x-conveyor",
            serial("COM6", 9600),
        ),
        device(
            "slider0",
            "Slider 1",
            DeviceKind::Slider,
            "slider-x",
            LinkConfig::Simulated {
                model: "slider-x".to_string(),
            },
        ),
        device(
            "device0",
            "External device 1",
            DeviceKind::Generic,
            "generic",
            tcp("10.0.0.7", 23),
        ),
        device(
            "robot3",
            "Robot 4",
            DeviceKind::Robot,
            "generic",
            serial("COM7", 250_000),
        ),
    ]
}

fn expected_variables() -> BTreeMap<String, VarValue> {
    let entries = [
        (
            "camera.calibration",
            VarValue::Matrix(vec![
                vec![1.0, 0.0, 0.0],
                vec![0.0, 1.0, 0.0],
                vec![10.0, 20.0, 1.0],
            ]),
        ),
        (
            "camera.homography",
            VarValue::Matrix(vec![
                vec![1.0, 2.0, 3.0],
                vec![4.0, 5.0, 6.0],
                vec![7.0, 8.0, 9.0],
            ]),
        ),
        (
            "camera.roi",
            map(&[
                ("x", num(0.0)),
                ("y", num(0.0)),
                ("width", num(640.0)),
                ("height", num(480.0)),
            ]),
        ),
        ("code", text("007")),
        ("count", num(12.0)),
        ("empty.list", VarValue::List(Vec::new())),
        ("enabled", VarValue::Bool(true)),
        ("name", text("Khay số 1")),
        ("old.point", point(12.5, -3.0)),
        ("pick.offset", point(12.5, -3.0)),
        (
            "pick.position",
            VarValue::Point3(Point3 {
                x: 1.0,
                y: 2.0,
                z: 3.5,
            }),
        ),
        (
            "recipe",
            map(&[
                ("name", text("A")),
                ("steps", VarValue::List(vec![num(1.0), num(2.0)])),
            ]),
        ),
        ("robot0.X", num(10.5)),
        ("speed", num(12.5)),
        ("tags", VarValue::List(vec![text("red"), text("green")])),
        ("untyped.flag", VarValue::Bool(true)),
        ("untyped.pair", point(3.0, 4.0)),
        (
            "zone",
            VarValue::List(vec![point(0.0, 0.0), point(10.0, 0.0), point(10.0, 5.0)]),
        ),
    ];
    entries
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect()
}

struct Env {
    tmp: tempfile::TempDir,
    store: Arc<ProjectStore>,
}

impl Env {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let store = Self::open(tmp.path());
        Self { tmp, store }
    }

    fn open(root: &Path) -> Arc<ProjectStore> {
        ProjectStore::open_last_or_default(&root.join("data"), &root.join("projects"), Bus::new())
            .unwrap()
    }

    /// A legacy data folder with the fixture in it.
    fn legacy_file(&self, ascii_only: bool) -> PathBuf {
        let dir = self.tmp.path().join("legacy").join(APPLICATION);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(SETTINGS_FILE);
        fs::write(&path, fixture(ascii_only)).unwrap();
        path
    }
}

fn has(items: &[ImportItem], kind: &str, name: &str) -> bool {
    items.iter().any(|i| i.kind == kind && i.name == name)
}

fn detail<'a>(items: &'a [ImportItem], kind: &str, name: &str) -> &'a str {
    items
        .iter()
        .find(|i| i.kind == kind && i.name == name)
        .map(|i| i.detail.as_str())
        .unwrap_or_else(|| panic!("no {kind} item named {name} in {items:#?}"))
}

/// Every file under `dir` with its content.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(snapshot(&path));
        } else {
            files.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
    files
}

// ───────────────────────────── locations ─────────────────────────────

#[test]
fn default_locations_follow_qt_app_data_rules() {
    // macOS, Windows and Linux differ only in the data folder the OS reports.
    for (data, home) in [
        ("/Users/u/Library/Application Support", "/Users/u"),
        ("C:/Users/u/AppData/Roaming", "C:/Users/u"),
        ("/home/u/.local/share", "/home/u"),
    ] {
        let (data, home) = (Path::new(data), Path::new(home));
        let paths = candidate_paths(Some(data), Some(home));
        assert_eq!(
            paths,
            vec![
                data.join("DeltaXRobotics/DeltaRobotSoftware/settings.ini"),
                data.join("DeltaRobotSoftware/settings.ini"),
                home.join(".DeltaRobotSoftware/settings.ini"),
            ]
        );
    }
    assert_eq!(
        candidate_paths(None, Some(Path::new("/home/u"))),
        vec![PathBuf::from("/home/u/.DeltaRobotSoftware/settings.ini")]
    );
    assert!(candidate_paths(None, None).is_empty());
}

#[test]
fn scanning_the_default_locations_prefers_the_current_layout() {
    let tmp = tempfile::tempdir().unwrap();
    let candidates = candidate_paths(
        Some(&tmp.path().join("data")),
        Some(&tmp.path().join("home")),
    );

    let nothing = scan_default(&candidates).unwrap();
    assert!(!nothing.found);
    assert_eq!(nothing.path, None);
    assert!(nothing.projects.is_empty());
    assert_eq!(nothing.notes.len(), 1);

    // Only the old layout exists: it is used.
    fs::create_dir_all(candidates[1].parent().unwrap()).unwrap();
    fs::write(&candidates[1], b"[General]\nproject0.old=1\n").unwrap();
    let old = scan_default(&candidates).unwrap();
    assert!(old.found);
    assert_eq!(old.path, Some(candidates[1].display().to_string()));
    assert_eq!(old.projects.len(), 1);

    // Both exist: the current layout wins and the other one is mentioned.
    fs::create_dir_all(candidates[0].parent().unwrap()).unwrap();
    fs::write(
        &candidates[0],
        b"[General]\nproject0.new=1\nproject1.new=2\n",
    )
    .unwrap();
    let both = scan_default(&candidates).unwrap();
    assert_eq!(both.path, Some(candidates[0].display().to_string()));
    assert_eq!(both.projects.len(), 2);
    assert!(
        both.notes
            .iter()
            .any(|note| note.contains(&candidates[1].display().to_string())),
        "{:?}",
        both.notes
    );
}

#[test]
fn a_missing_file_is_not_an_error_for_scan() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("nowhere").join("settings.ini");
    let result = scan(Some(&path)).unwrap();
    assert!(!result.found);
    assert_eq!(result.path, Some(path.display().to_string()));
    assert!(result.projects.is_empty());

    // An empty file has nothing to import, but it was found.
    let empty = tmp.path().join("settings.ini");
    fs::write(&empty, b"").unwrap();
    let result = scan(Some(&empty)).unwrap();
    assert!(result.found);
    assert!(result.projects.is_empty());
    assert!(result.notes.iter().any(|n| n.contains("no project")));
}

// ───────────────────────────── values ─────────────────────────────

#[test]
fn typed_text_converts_by_its_recorded_qt_type() {
    let cases: Vec<(&str, &str, VarValue)> = vec![
        ("12", "int", num(12.0)),
        ("4000000000", "uint", num(4e9)),
        ("-9000000000", "qlonglong", num(-9e9)),
        ("7", "qulonglong", num(7.0)),
        ("12.5", "double", num(12.5)),
        ("1e-05", "double", num(0.00001)),
        ("true", "bool", VarValue::Bool(true)),
        ("false", "bool", VarValue::Bool(false)),
        ("0", "bool", VarValue::Bool(false)),
        ("hello", "QString", text("hello")),
        ("", "QString", text("")),
        // Numbers typed into text boxes are numbers to every script.
        ("115200", "QString", num(115_200.0)),
        ("-0.25", "QString", num(-0.25)),
        // …but codes are not.
        ("007", "QString", text("007")),
        ("true", "QString", text("true")),
        ("1,2", "QString", text("1,2")),
        ("12.5,-3", "QPointF", point(12.5, -3.0)),
        ("3, 4", "QPoint", point(3.0, 4.0)),
        (
            "1,2,3.5",
            "QVector3D",
            VarValue::Point3(Point3 {
                x: 1.0,
                y: 2.0,
                z: 3.5,
            }),
        ),
        (
            "0,0,640,480",
            "QRectF",
            map(&[
                ("x", num(0.0)),
                ("y", num(0.0)),
                ("width", num(640.0)),
                ("height", num(480.0)),
            ]),
        ),
        (
            "1,0,0,1,10,20",
            "QTransform",
            VarValue::Matrix(vec![
                vec![1.0, 0.0, 0.0],
                vec![0.0, 1.0, 0.0],
                vec![10.0, 20.0, 1.0],
            ]),
        ),
        (
            "2,0,0,2,5,6",
            "QMatrix",
            VarValue::Matrix(vec![
                vec![2.0, 0.0, 0.0],
                vec![0.0, 2.0, 0.0],
                vec![5.0, 6.0, 1.0],
            ]),
        ),
        (
            "1,2,3,4,5,6,7,8,9",
            "QTransform",
            VarValue::Matrix(vec![
                vec![1.0, 2.0, 3.0],
                vec![4.0, 5.0, 6.0],
                vec![7.0, 8.0, 9.0],
            ]),
        ),
        (
            "[[0,0],[10,0.5]]",
            "QPolygonF",
            VarValue::List(vec![point(0.0, 0.0), point(10.0, 0.5)]),
        ),
        (
            r#"{"a":1,"b":[true,null,"x"],"c":{"d":"7"}}"#,
            "QVariantMap",
            map(&[
                ("a", num(1.0)),
                (
                    "b",
                    VarValue::List(vec![VarValue::Bool(true), VarValue::Null, text("x")]),
                ),
                // Text inside JSON stays text.
                ("c", map(&[("d", text("7"))])),
            ]),
        ),
        (
            r#"[1,"two"]"#,
            "QVariantList",
            VarValue::List(vec![num(1.0), text("two")]),
        ),
        (
            "http://example.test/x",
            "QUrl",
            text("http://example.test/x"),
        ),
        ("2026-12-02", "QDate", text("2026-12-02")),
        // A list of one item is stored as plain text.
        ("only", "QStringList", VarValue::List(vec![text("only")])),
        // A value that does not fit its recorded type is still kept.
        ("abc", "double", text("abc")),
        ("maybe", "bool", text("maybe")),
        (
            "1,2,3",
            "QPointF",
            VarValue::Point3(Point3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            }),
        ),
        ("not json", "QVariantMap", text("not json")),
        ("x", "SomeFutureType", text("x")),
    ];
    for (raw, tag, expected) in cases {
        assert_eq!(
            convert_value(&qtext(raw), Some(tag)),
            Ok(expected),
            "{raw:?} as {tag}"
        );
    }
}

#[test]
fn untyped_text_is_guessed_like_the_legacy_app_did() {
    let cases: Vec<(&str, VarValue)> = vec![
        ("42", num(42.0)),
        ("-1.5", num(-1.5)),
        ("hello", text("hello")),
        ("hello, world", text("hello, world")),
        ("true", VarValue::Bool(true)),
        ("false", VarValue::Bool(false)),
        ("3,4", point(3.0, 4.0)),
        (
            "1, 2, 3",
            VarValue::Point3(Point3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            }),
        ),
        (
            "1,0,0,1,5,6",
            VarValue::Matrix(vec![
                vec![1.0, 0.0, 0.0],
                vec![0.0, 1.0, 0.0],
                vec![5.0, 6.0, 1.0],
            ]),
        ),
        ("1,2,3,4", text("1,2,3,4")),
        (r#"{"k":2}"#, map(&[("k", num(2.0))])),
        ("[1,2]", VarValue::List(vec![num(1.0), num(2.0)])),
        ("{not json", text("{not json")),
        ("", text("")),
        ("007", text("007")),
        ("nan", text("nan")),
    ];
    for (raw, expected) in cases {
        assert_eq!(convert_value(&qtext(raw), None), Ok(expected), "{raw:?}");
    }
}

#[test]
fn qt_values_convert_to_variables() {
    let strings =
        |items: &[&str]| QtValue::StringList(items.iter().map(|s| s.to_string()).collect());
    let cases: Vec<(QtValue, Option<&str>, VarValue)> = vec![
        (QtValue::Invalid, None, VarValue::Null),
        (
            QtValue::Invalid,
            Some("QStringList"),
            VarValue::List(Vec::new()),
        ),
        (QtValue::Bool(true), None, VarValue::Bool(true)),
        (QtValue::Int(-3), None, num(-3.0)),
        (QtValue::UInt(7), None, num(7.0)),
        (QtValue::Double(0.5), None, num(0.5)),
        (
            strings(&["a", "b"]),
            Some("QStringList"),
            VarValue::List(vec![text("a"), text("b")]),
        ),
        // Items of a string list stay text, as they were.
        (
            strings(&["1", "2"]),
            None,
            VarValue::List(vec![text("1"), text("2")]),
        ),
        // A point whose quotes were lost in a hand-edited file.
        (strings(&["1", "2"]), Some("QPointF"), point(1.0, 2.0)),
        (
            QtValue::List(vec![
                QtValue::Int(1),
                qtext("x"),
                QtValue::Point { x: 1.0, y: 2.0 },
            ]),
            None,
            VarValue::List(vec![num(1.0), text("x"), point(1.0, 2.0)]),
        ),
        (
            QtValue::Map(BTreeMap::from([
                ("on".to_string(), QtValue::Bool(false)),
                (
                    "size".to_string(),
                    QtValue::Size {
                        width: 2.0,
                        height: 3.0,
                    },
                ),
            ])),
            None,
            map(&[
                ("on", VarValue::Bool(false)),
                ("size", map(&[("width", num(2.0)), ("height", num(3.0))])),
            ]),
        ),
        (
            QtValue::Bytes(b"plain text".to_vec()),
            None,
            text("plain text"),
        ),
        (QtValue::Point { x: 1.0, y: -2.0 }, None, point(1.0, -2.0)),
        (
            QtValue::Rect {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
            },
            None,
            map(&[
                ("x", num(1.0)),
                ("y", num(2.0)),
                ("width", num(3.0)),
                ("height", num(4.0)),
            ]),
        ),
        (QtValue::Vector(vec![1.0, 2.0]), None, point(1.0, 2.0)),
        (
            QtValue::Vector(vec![1.0, 2.0, 3.0]),
            None,
            VarValue::Point3(Point3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            }),
        ),
        (
            QtValue::Vector(vec![1.0, 2.0, 3.0, 4.0]),
            None,
            VarValue::List(vec![num(1.0), num(2.0), num(3.0), num(4.0)]),
        ),
        (
            QtValue::Matrix(vec![vec![1.0, 0.0], vec![0.0, 1.0]]),
            None,
            VarValue::Matrix(vec![vec![1.0, 0.0], vec![0.0, 1.0]]),
        ),
        (
            QtValue::Polygon(vec![(0.0, 0.0), (1.0, 2.0)]),
            None,
            VarValue::List(vec![point(0.0, 0.0), point(1.0, 2.0)]),
        ),
    ];
    for (value, tag, expected) in cases {
        assert_eq!(
            convert_value(&value, tag),
            Ok(expected),
            "{value:?} as {tag:?}"
        );
    }
}

#[test]
fn values_that_cannot_be_variables_say_why() {
    let cases: Vec<(QtValue, &str)> = vec![
        (QtValue::Unsupported("QFont".to_string()), "QFont"),
        (QtValue::Bytes(vec![0, 1, 2]), "binary data (3 bytes)"),
        (QtValue::Bytes(vec![0xFF, 0xFE]), "binary data (2 bytes)"),
        (QtValue::Double(f64::NAN), "not finite"),
        (
            QtValue::Point {
                x: f64::INFINITY,
                y: 0.0,
            },
            "not finite",
        ),
        // One unreadable item makes the whole list unreadable.
        (
            QtValue::List(vec![
                QtValue::Int(1),
                QtValue::Unsupported("QColor".to_string()),
            ]),
            "QColor",
        ),
        (
            QtValue::Map(BTreeMap::from([(
                "k".to_string(),
                QtValue::Unsupported("QPixmap".to_string()),
            )])),
            "QPixmap",
        ),
    ];
    for (value, reason) in cases {
        let error = convert_value(&value, None).unwrap_err();
        assert!(error.contains(reason), "{value:?}: {error}");
    }
}

#[test]
fn only_plain_decimal_text_is_a_number() {
    let numbers = [
        ("0", 0.0),
        ("12", 12.0),
        ("-0.5", -0.5),
        ("0.125", 0.125),
        ("1e5", 100_000.0),
        ("1E-2", 0.01),
        ("2.5e+3", 2500.0),
        ("123456789012345", 123_456_789_012_345.0),
    ];
    for (raw, expected) in numbers {
        assert_eq!(canonical_number(raw), Some(expected), "{raw}");
    }
    let not_numbers = [
        "",
        "-",
        "007",
        "00",
        "1.",
        ".5",
        "+1",
        "0x10",
        "1 ",
        " 1",
        "1,5",
        "1e",
        "1e+",
        "inf",
        "NaN",
        "1e400",
        "1234567890123456",
        "12a",
        "１２",
    ];
    for raw in not_numbers {
        assert_eq!(canonical_number(raw), None, "{raw:?}");
    }
}

#[test]
fn variable_names_are_kept_or_repaired() {
    let cases = [
        ("count", Some(("count", false))),
        ("pick.offset", Some(("pick.offset", false))),
        ("Camera.Roi_1", Some(("Camera.Roi_1", false))),
        ("#count", Some(("count", true))),
        ("my var", Some(("my_var", true))),
        ("a..b", Some(("a.b", true))),
        (".lead.", Some(("lead", true))),
        ("...", None),
        ("", None),
    ];
    for (key, expected) in cases {
        let expected = expected.map(|(name, renamed)| (name.to_string(), renamed));
        assert_eq!(variable_name(key), expected, "{key:?}");
    }
}

// ───────────────────────────── devices ─────────────────────────────

#[test]
fn saved_ports_become_links() {
    let cases: Vec<(&str, bool, LinkConfig)> = vec![
        ("COM5", false, serial("COM5", 9600)),
        ("COM5", true, serial("COM5", 9600)),
        ("com12", true, serial("com12", 9600)),
        (
            "cu.usbserial-10",
            true,
            serial("/dev/cu.usbserial-10", 9600),
        ),
        ("cu.usbserial-10", false, serial("cu.usbserial-10", 9600)),
        ("ttyUSB0", true, serial("/dev/ttyUSB0", 9600)),
        ("/dev/ttyACM0", true, serial("/dev/ttyACM0", 9600)),
        ("192.168.1.20:5000", true, tcp("192.168.1.20", 5000)),
        ("tcp://robot.local:8080", true, tcp("robot.local", 8080)),
        ("TCP://10.0.0.1:23", false, tcp("10.0.0.1", 23)),
        ("localhost:65535", false, tcp("localhost", 65535)),
        // Not a usable port number: the legacy app treated these as serial names too.
        ("host:0", false, serial("host:0", 9600)),
        ("host:70000", false, serial("host:70000", 9600)),
        ("host:name", false, serial("host:name", 9600)),
        (":5000", false, serial(":5000", 9600)),
        ("COM3:1", false, serial("COM3:1", 9600)),
    ];
    for (saved, unix, expected) in cases {
        assert_eq!(
            parse_link(saved, 9600, unix),
            expected,
            "{saved} (unix: {unix})"
        );
    }
    for placeholder in ["", "NONE", "none", "auto", "Auto", "Simulation"] {
        assert!(!is_real_port(placeholder), "{placeholder:?}");
    }
    assert!(is_real_port("COM1"));
}

#[test]
fn device_ids_kinds_and_names() {
    let cases = [
        ("robot0", Some(DeviceKind::Robot)),
        ("robot19", Some(DeviceKind::Robot)),
        ("conveyor2", Some(DeviceKind::Conveyor)),
        ("encoder0", Some(DeviceKind::Encoder)),
        ("slider1", Some(DeviceKind::Slider)),
        ("device3", Some(DeviceKind::Generic)),
        ("robot", None),
        ("robot01", None),
        ("robotx", None),
        ("robot-1", None),
        ("Robot0", None),
        ("camera0", None),
        ("robot0.COM", None),
    ];
    for (id, expected) in cases {
        assert_eq!(device_kind(id), expected, "{id}");
    }
    assert_eq!(friendly_name("robot0", DeviceKind::Robot), "Robot 1");
    assert_eq!(
        friendly_name("conveyor2", DeviceKind::Conveyor),
        "Conveyor 3"
    );
    assert_eq!(
        friendly_name("device0", DeviceKind::Generic),
        "External device 1"
    );
    let mut ids = vec![
        "device0",
        "slider0",
        "robot10",
        "encoder1",
        "robot2",
        "conveyor0",
    ];
    ids.sort_by_key(|id| device_order(id));
    assert_eq!(
        ids,
        [
            "robot2",
            "robot10",
            "conveyor0",
            "encoder1",
            "slider0",
            "device0"
        ]
    );
}

#[test]
fn legacy_models_map_to_profiles() {
    let robot = |value: Option<QtValue>| robot_profile(value.as_ref());
    assert_eq!(robot(Some(QtValue::Int(1))), ("delta-x-2", None));
    assert_eq!(robot(Some(qtext("2"))), ("delta-x-3", None));
    assert_eq!(robot(Some(qtext("Delta X 2"))), ("delta-x-2", None));
    assert_eq!(robot(Some(qtext("delta-x-3"))), ("delta-x-3", None));
    for (value, mention) in [
        (Some(QtValue::Int(0)), "Delta X 1"),
        (Some(QtValue::Int(3)), "Delta X S"),
        (Some(qtext("5")), "Delta X S V6"),
        (Some(QtValue::Int(42)), "number 42"),
        (Some(qtext("Prototype Z")), "Prototype Z"),
        (None, "does not say"),
    ] {
        let (profile, attention) = robot(value.clone());
        assert_eq!(profile, "generic", "{value:?}");
        assert!(
            attention.as_deref().is_some_and(|a| a.contains(mention)),
            "{attention:?}"
        );
    }

    let conveyor = |value: Option<QtValue>| conveyor_profile(value.as_ref());
    assert_eq!(conveyor(None), ("x-conveyor", None));
    assert_eq!(conveyor(Some(QtValue::Int(1))), ("x-conveyor", None));
    let (profile, attention) = conveyor(Some(QtValue::Int(0)));
    assert_eq!(profile, "x-conveyor");
    assert!(attention.unwrap().contains("Desktop Conveyor"));
    let (profile, attention) = conveyor(Some(QtValue::Int(2)));
    assert_eq!(profile, "generic");
    assert!(attention.unwrap().contains("Conveyor Hub X"));

    let encoder = |value: Option<QtValue>| encoder_profile(value.as_ref());
    assert_eq!(encoder(None), ("x-encoder", None));
    assert_eq!(encoder(Some(qtext("0"))), ("x-encoder", None));
    let (profile, attention) = encoder(Some(QtValue::Int(2)));
    assert_eq!(profile, "generic");
    assert!(attention.unwrap().contains("Virtual Encoder"));
}

// ───────────────────────────── projects ─────────────────────────────

#[test]
fn projects_are_found_like_the_legacy_app_finds_them() {
    let cell = format!("cell_{}", "0123456789abcdef".repeat(2));
    let ini = format!(
        "[General]\n\
         Workspace.Projects=project1, project0, bogus, {cell}\n\
         project0.a=1\n\
         project1.DisplayName=Line\n\
         {cell}.DisplayName=Line\n\
         project10.b=2\n\
         project2.c=3\n\
         demo.Devices.Inventory=robot0\n\
         other.thing=4\n"
    );
    let legacy = Legacy::parse(ini.as_bytes());
    let ids: Vec<&str> = legacy.scopes.iter().map(|s| s.id.as_str()).collect();
    // The legacy list first (in its order), then projects that only have data.
    assert_eq!(
        ids,
        [
            "project1",
            "project0",
            cell.as_str(),
            "project2",
            "project10",
            "demo"
        ]
    );
    let listed: Vec<&str> = legacy.scopes.iter().map(|s| s.listed.as_str()).collect();
    assert_eq!(
        listed,
        [
            "Line (project1)",
            "project0",
            format!("Line ({cell})").as_str(),
            "project2",
            "project10",
            "demo"
        ]
    );
    let find = |wanted: &str| legacy.find_scope(wanted).map(|s| s.id.as_str());
    assert_eq!(find("Line (project1)"), Some("project1"));
    assert_eq!(find("line (PROJECT1)"), Some("project1"));
    assert_eq!(find("project1"), Some("project1"));
    assert_eq!(find(" project0 "), Some("project0"));
    // An ambiguous name picks the first project with that name.
    assert_eq!(find("Line"), Some("project1"));
    assert_eq!(find(&cell), Some(cell.as_str()));
    assert_eq!(find("bogus"), None);
    assert_eq!(find("other"), None);

    // Without a project list: every projectN that has data, in numeric order.
    let legacy = Legacy::parse(b"[General]\nproject10.a=1\nproject9.a=1\nproject0.a=1\nx.y=2\n");
    let ids: Vec<&str> = legacy.scopes.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["project0", "project9", "project10"]);

    // "project" and "cell_" look-alikes are not projects.
    for id in ["project", "projectx", "project1a", "cell_123", "Project1"] {
        assert!(!is_scope_id(id), "{id}");
    }
}

#[test]
fn the_device_list_follows_the_legacy_rules() {
    let summaries = |ini: &str| {
        let legacy = Legacy::parse(ini.as_bytes());
        legacy.plan(&legacy.scopes[0]).device_summaries
    };
    // A saved list is used as it is, in the order the user added the devices.
    assert_eq!(
        summaries(
            "project0.Devices.Inventory=conveyor0, robot0, robot0, camera0\n\
             project0.conveyor0.COM.Name=COM2\n\
             project0.robot0.COM.Name=COM1\n\
             project0.robot1.COM.Name=COM9\n"
        ),
        ["conveyor0 — COM2 @115200", "robot0 — COM1 @115200"]
    );
    // No saved list: every device that has data, minus the removed ones.
    assert_eq!(
        summaries(
            "project0.robot1.COM.Name=COM4\n\
             project0.robot0.Model=1\n\
             project0.conveyor0.COM.Name=10.1.1.1:99\n\
             project0.slider0.COM.Name=COM8\n\
             project0.Devices.RemovedSerial=slider0\n"
        ),
        [
            "robot0 — no saved port",
            "robot1 — COM4 @115200",
            "conveyor0 — 10.1.1.1:99 (TCP)"
        ]
    );
    // An empty saved list is stored as an invalid value, which the legacy app treats as
    // "no list saved".
    assert_eq!(
        summaries("project0.Devices.Inventory=@Invalid()\nproject0.robot0.COM.Name=COM1\n"),
        ["robot0 — COM1 @115200"]
    );
    // The baud rate comes from the device, else from the legacy default, else 115200.
    assert_eq!(
        summaries(
            "project0.robot0.COM.Name=COM1\n\
             project0.robot0.COM.Baudrate=250000\n\
             project0.robot1.COM.Name=COM2\n\
             project0.robot1.COM.Baudrate=fast\n\
             [Device]\n\
             defaultBaudrate=57600\n"
        ),
        ["robot0 — COM1 @250000", "robot1 — COM2 @57600"]
    );
    // A simulated device needs a known model to be simulated here.
    assert_eq!(
        summaries(
            "project0.robot0.COM.Name=Simulation\n\
             project0.robot0.Model=2\n\
             project0.robot1.COM.Name=Simulation\n\
             project0.robot2.COM.Name=Simulation\n\
             project0.robot2.COM.LastSerialPort=COM3\n"
        ),
        [
            "robot0 — the built-in simulator",
            "robot1 — no saved port",
            "robot2 — COM3 @115200"
        ]
    );
}

#[test]
fn qt5_and_qt6_files_read_the_same() {
    let qt5 = fixture(true);
    let qt6 = fixture(false);
    assert!(qt5.is_ascii());
    assert!(!qt6.is_ascii());
    let (qt5, qt6) = (Legacy::parse(&qt5), Legacy::parse(&qt6));
    assert_eq!(qt5.ini.values, qt6.ini.values);
    assert_eq!(qt5.ini.unreadable_lines, 0);
    assert_eq!(qt5.scopes, qt6.scopes);
    assert_eq!(
        qt6.ini.values.get("project0.DisplayName"),
        Some(&qtext("Dây chuyền 1"))
    );
}

#[test]
fn scan_lists_projects_devices_and_what_cannot_be_imported() {
    let env = Env::new();
    let path = env.legacy_file(false);
    let result = scan(Some(&path)).unwrap();
    assert!(result.found);
    assert_eq!(result.path, Some(path.display().to_string()));
    assert_eq!(
        result.projects,
        vec![
            LegacyProject {
                name: "Dây chuyền 1".to_string(),
                devices: vec![
                    "robot0 — COM5 @115200".to_string(),
                    "robot1 — 192.168.1.20:5000 (TCP)".to_string(),
                    "conveyor0 — COM6 @9600".to_string(),
                    "encoder0 — no saved port".to_string(),
                    "slider0 — the built-in simulator".to_string(),
                    "device0 — 10.0.0.7:23 (TCP)".to_string(),
                    "robot3 — COM7 @250000".to_string(),
                ],
                variable_count: expected_variables().len() as u32,
            },
            LegacyProject {
                name: "project1".to_string(),
                devices: vec!["robot0 — COM3 @250000".to_string()],
                variable_count: 1,
            },
            LegacyProject {
                name: "project7".to_string(),
                devices: Vec::new(),
                variable_count: 1,
            },
        ]
    );
    let notes = result.notes.join("\n");
    for expected in [
        "Dây chuyền 1: encoder0 — the legacy project has no port",
        "Dây chuyền 1: robot3.Model — there is no profile for the model \"Delta X S\"",
        "Dây chuyền 1: robot2 — it was removed from the legacy project",
        "Dây chuyền 1: lost — its file /nonexistent/folder/lost.gcode no longer exists",
        "Dây chuyền 1: 2 variables cannot be converted",
        "Dây chuyền 1: 1 program saved in the legacy project will be imported",
        "project1: robot0.Model — the legacy project does not say which robot model",
        "4 app preferences of the legacy app (Device, Editor, General, Operator) are not imported",
    ] {
        assert!(
            notes.contains(expected),
            "missing {expected:?} in:\n{notes}"
        );
    }
    // Scanning creates nothing.
    assert_eq!(env.store.info().name, "Default");
    assert!(env.store.devices().is_empty());
}

#[test]
fn import_creates_the_expected_project_and_never_touches_the_source() {
    let env = Env::new();
    let path = env.legacy_file(false);
    let legacy_dir = env.tmp.path().join("legacy");
    let before = snapshot(&legacy_dir);
    let modified_before = fs::metadata(&path).unwrap().modified().unwrap();

    // Work in the open project that must survive the import untouched.
    env.store.set("keep.me", num(1.0), true).unwrap();
    env.store.create_program("Old work", Some("G28\n")).unwrap();
    let default_dir = PathBuf::from(env.store.info().path);

    // A program file to copy in, with Windows line ends that must survive byte for byte.
    let program_bytes = b"; pick and place\r\nG28\r\nG01 X10 Y10 Z-300\r\n".to_vec();
    let program_file = env.tmp.path().join("Pick Place.gcode");
    fs::write(&program_file, &program_bytes).unwrap();
    let missing_file = env.tmp.path().join("gone.gcode");

    let report = import(
        &env.store,
        &LegacyImportRequest {
            path: Some(path.display().to_string()),
            project: "Dây chuyền 1".to_string(),
            program_files: vec![
                program_file.display().to_string(),
                missing_file.display().to_string(),
            ],
        },
    )
    .unwrap();

    // ── the new project ──
    let info = env.store.info();
    assert_eq!(report.project, info);
    assert_eq!(info.name, "Dây chuyền 1");
    assert!(!info.is_default);
    let project_dir = PathBuf::from(&info.path);
    assert_eq!(
        project_dir,
        env.tmp.path().join("projects").join("Dây chuyền 1")
    );
    assert_eq!(env.store.devices(), expected_devices());

    let variables: BTreeMap<String, VarValue> = env
        .store
        .list(None)
        .into_iter()
        .map(|entry| {
            assert!(entry.persistent, "{}", entry.name);
            (entry.name, entry.value)
        })
        .collect();
    assert_eq!(variables, expected_variables());

    let programs = env.store.programs();
    let ids: Vec<&str> = programs.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["main", "pick-place"]);
    for program in &programs {
        assert_eq!(program.default_device.as_deref(), Some("robot0"));
    }
    assert_eq!(
        env.store.program("main").unwrap().source,
        "G28\nG01 X10 Y-5\n"
    );
    assert_eq!(
        fs::read(project_dir.join("programs").join("pick-place.gscript")).unwrap(),
        program_bytes
    );

    // ── the report ──
    for device in expected_devices() {
        assert!(has(&report.imported, "device", &device.id), "{}", device.id);
    }
    assert_eq!(
        detail(&report.imported, "device", "robot0"),
        "Delta X 2 on COM5 @115200"
    );
    assert_eq!(
        detail(&report.imported, "device", "robot3"),
        "generic device on COM7 @250000"
    );
    for name in expected_variables().keys() {
        assert!(has(&report.imported, "variable", name), "{name}");
    }
    assert_eq!(
        detail(&report.imported, "variable", "pick.offset"),
        "point (x, y)"
    );
    assert_eq!(
        detail(&report.imported, "variable", "camera.calibration"),
        "matrix 3×3"
    );
    assert!(detail(&report.imported, "program", "main.gscript").contains("legacy project"));
    assert!(detail(&report.imported, "program", "pick-place.gscript").contains("Pick Place.gcode"));
    assert!(detail(&report.imported, "setting", "Program.DefaultRobot").contains("robot0"));
    assert_eq!(
        report.imported.len(),
        expected_devices().len() + expected_variables().len() + 2 + 1
    );

    assert!(detail(&report.skipped, "device", "encoder0").contains("no port"));
    assert!(detail(&report.skipped, "device", "robot2").contains("removed"));
    assert!(detail(&report.skipped, "setting", "robot3.Model").contains("Delta X S"));
    assert!(detail(&report.skipped, "variable", "editor.font").contains("QFont"));
    assert!(detail(&report.skipped, "variable", "blob").contains("binary data (4 bytes)"));
    assert!(detail(&report.skipped, "program", "lost").contains("no longer exists"));
    assert!(!detail(
        &report.skipped,
        "program",
        &missing_file.display().to_string()
    )
    .is_empty());
    for group in ["Device", "Editor", "General", "Operator"] {
        assert!(detail(&report.skipped, "setting", group).contains("1 app preference of"));
    }
    assert_eq!(report.skipped.len(), 11, "{:#?}", report.skipped);
    // Device keys and bookkeeping never show up as variables.
    for name in [
        "robot0.COM.Name",
        "robot0.Model",
        "robot1.DOF",
        "DisplayName",
        "Devices.Inventory",
    ] {
        assert!(!has(&report.imported, "variable", name), "{name}");
        assert!(!has(&report.skipped, "variable", name), "{name}");
    }

    // ── the source ──
    assert_eq!(snapshot(&legacy_dir), before);
    assert_eq!(
        fs::metadata(&path).unwrap().modified().unwrap(),
        modified_before
    );
    assert_eq!(fs::read(&program_file).unwrap(), program_bytes);

    // ── on disk: the import was flushed, and the project that was open is intact ──
    let on_disk: serde_json::Value =
        serde_json::from_slice(&fs::read(project_dir.join("devices.json")).unwrap()).unwrap();
    assert_eq!(on_disk, serde_json::to_value(expected_devices()).unwrap());
    let saved: serde_json::Value =
        serde_json::from_slice(&fs::read(project_dir.join("variables.json")).unwrap()).unwrap();
    assert_eq!(saved.as_object().unwrap().len(), expected_variables().len());
    assert_eq!(saved["pick.offset"]["type"], "point2");
    assert_eq!(saved["pick.offset"]["value"]["x"], 12.5);

    let Env { tmp, store } = env;
    drop(store);
    let store = Env::open(tmp.path());
    assert_eq!(store.info().name, "Dây chuyền 1");
    assert_eq!(store.devices(), expected_devices());
    store.open(&default_dir).unwrap();
    assert_eq!(store.get("keep.me"), Some(num(1.0)));
    assert_eq!(store.program("old-work").unwrap().source, "G28\n");
    assert!(store.devices().is_empty());
}

#[test]
fn importing_again_never_overwrites_a_project() {
    let env = Env::new();
    let path = env.legacy_file(true);
    let request = |project: &str| LegacyImportRequest {
        path: Some(path.display().to_string()),
        project: project.to_string(),
        program_files: Vec::new(),
    };
    let first = import(&env.store, &request("project0")).unwrap();
    assert_eq!(first.project.name, "Dây chuyền 1");
    env.store.set("added.later", num(1.0), true).unwrap();

    let second = import(&env.store, &request("Dây chuyền 1")).unwrap();
    assert_eq!(second.project.name, "Dây chuyền 1 (imported)");
    assert_ne!(first.project.path, second.project.path);
    assert_eq!(env.store.get("added.later"), None);
    let third = import(&env.store, &request("project0")).unwrap();
    assert_eq!(third.project.name, "Dây chuyền 1 (imported 2)");

    // The first import still has what was added to it.
    env.store.open(Path::new(&first.project.path)).unwrap();
    assert_eq!(env.store.get("added.later"), Some(num(1.0)));

    // The small projects import too.
    let old = import(&env.store, &request("project1")).unwrap();
    assert_eq!(old.project.name, "project1");
    assert_eq!(
        env.store.devices(),
        vec![device(
            "robot0",
            "Robot 1",
            DeviceKind::Robot,
            "generic",
            serial("COM3", 250_000)
        )]
    );
    assert_eq!(env.store.get("counter"), Some(num(5.0)));
    assert!(env.store.programs().is_empty());
    let orphan = import(&env.store, &request("project7")).unwrap();
    assert_eq!(orphan.project.name, "project7");
    assert_eq!(env.store.get("note"), Some(text("orphan")));
}

#[test]
fn import_reports_what_it_cannot_find() {
    let env = Env::new();
    let path = env.legacy_file(false);
    let before = env.store.info();
    let request = |path: &Path, project: &str| LegacyImportRequest {
        path: Some(path.display().to_string()),
        project: project.to_string(),
        program_files: Vec::new(),
    };

    let error = import(&env.store, &request(&path, "No such project")).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert!(
        error.message.contains("No such project"),
        "{}",
        error.message
    );

    let missing = env.tmp.path().join("missing").join("settings.ini");
    let error = import(&env.store, &request(&missing, "project0")).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // Nothing was created and the open project did not change.
    assert_eq!(env.store.info(), before);
    assert_eq!(env.store.recent().len(), 1);
}

#[test]
fn program_text_saved_in_the_project_is_imported_or_explained() {
    let env = Env::new();
    let on_disk = env.tmp.path().join("From Disk.gcode");
    fs::write(&on_disk, b"M03\n").unwrap();
    let programs = serde_json::json!([
        { "name": "main", "source": "G28\n", "path": "" },
        { "name": "main", "source": "G01 X1\n", "path": "/somewhere/else.gcode" },
        { "name": "", "source": "", "path": on_disk.display().to_string() },
        { "name": "", "source": "M05\n", "path": "" },
        { "name": "empty tab", "source": "   ", "path": "" },
        "not an entry"
    ]);
    let mut ini = IniWriter::new(false);
    ini.var(
        "project0.Programs.Sources",
        &programs.to_string(),
        "QVariantList",
    );
    ini.var("project0.Program.DefaultRobot", "robot5", "QString");
    let path = env.tmp.path().join("settings.ini");
    fs::write(&path, ini.render()).unwrap();

    let report = import(
        &env.store,
        &LegacyImportRequest {
            path: Some(path.display().to_string()),
            project: "project0".to_string(),
            program_files: Vec::new(),
        },
    )
    .unwrap();
    let ids: Vec<String> = env.store.programs().into_iter().map(|p| p.id).collect();
    assert_eq!(ids, ["from-disk", "main", "main-2", "program3"]);
    assert_eq!(env.store.program("main").unwrap().source, "G28\n");
    assert_eq!(env.store.program("main-2").unwrap().source, "G01 X1\n");
    assert_eq!(env.store.program("from-disk").unwrap().source, "M03\n");
    assert_eq!(env.store.program("program3").unwrap().source, "M05\n");
    // The default robot of the legacy project was not imported, so nothing points at it.
    assert!(env
        .store
        .programs()
        .iter()
        .all(|p| p.default_device.is_none()));
    assert!(detail(&report.skipped, "setting", "Program.DefaultRobot").contains("robot5"));
    assert!(env.store.list(None).is_empty());
}
