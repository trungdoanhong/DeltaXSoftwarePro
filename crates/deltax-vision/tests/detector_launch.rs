//! External detectors the app starts itself (`detector.start`): nothing runs before the
//! operator allows the command on this computer, the approval belongs to the computer (not
//! the project) and to that exact command, a detector that ends is started again a few times,
//! and stopping, a changed job or a deleted job ends it (and what it started).
//!
//! Real processes (`sh`, and `python3` when this computer has it), so Unix only.
#![cfg(unix)]

use deltax_contract::*;
use deltax_vision::VisionService;
use std::path::Path;
use std::time::{Duration, Instant};

fn start(script: &str) -> DetectorStart {
    DetectorStart {
        command: "sh".into(),
        args: vec!["-c".into(), script.into()],
        folder: None,
        env: Default::default(),
    }
}

fn job_with(start: DetectorStart) -> VisionJob {
    VisionJob {
        name: "Job 1".into(),
        camera: Some(deltax_vision::SIM_CAMERA.into()),
        detector: Some(Detector::External(ExternalDetector {
            start: Some(start),
            ..ExternalDetector::default()
        })),
        ..VisionJob::default()
    }
}

/// A service on a free port, keeping its approvals in `data`, with the project in `dir` open.
fn service(data: &Path, dir: &Path) -> VisionService {
    let vision = VisionService::new();
    vision.use_detector_approvals(data.join("detector-approvals.json"));
    vision.open(dir);
    vision
}

fn run(vision: &VisionService) -> DetectorRun {
    let runs = vision.detectors().runs;
    assert_eq!(runs.len(), 1, "{runs:?}");
    runs[0].clone()
}

/// Wait until `check` holds for the job's run (asking the state like the panel does).
fn wait_for(
    vision: &VisionService,
    what: &str,
    check: impl Fn(&DetectorRun) -> bool,
) -> DetectorRun {
    let started = Instant::now();
    loop {
        let now = run(vision);
        if check(&now) {
            return now;
        }
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "waited for {what}: {now:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn alive(pid: u32) -> bool {
    // Signal 0 only checks that the process exists.
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

fn group_alive(pid: u32) -> bool {
    unsafe { libc::kill(-(pid as i32), 0) == 0 }
}

/// The port the app gave the job's detector (it asks there).
fn port(vision: &VisionService) -> u16 {
    vision.detectors().detectors[0]
        .url
        .as_deref()
        .expect("the app picked a port")
        .rsplit(':')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

/// Wait until the job's detector answers.
fn wait_ready(vision: &VisionService) {
    let started = Instant::now();
    while !vision.detectors().detectors.iter().all(|d| d.ready) {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the detector does not answer: {:?} {:?}",
            vision.detectors().detectors,
            run(vision)
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn nothing_runs_until_the_operator_allows_the_command_on_this_computer() {
    let data = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let vision = service(data.path(), dir.path());
    let job = vision
        .save_job(job_with(start(
            "echo \"host={host} port={port} job=$DELTAX_JOB\"; echo oops >&2; exec sleep 30",
        )))
        .unwrap();

    let asked = run(&vision);
    assert_eq!(asked.state, DetectorRunState::NeedsApproval);
    assert_eq!(asked.pid, None);
    // The operator reads what would run, with the address filled in.
    let port = port(&vision);
    assert!(asked.command_line.starts_with("sh -c \"echo"));
    assert!(asked.command_line.contains(&format!("port={port}")));
    assert_eq!(asked.folder, dir.path().display().to_string());

    // Starting it by hand is refused before it is allowed.
    assert!(vision.run_detector(&job.id, true).is_err());
    assert_eq!(run(&vision).pid, None);

    vision.allow_detector(&job.id).unwrap();
    let running = wait_for(&vision, "its output", |r| r.output.len() >= 2);
    assert_eq!(running.state, DetectorRunState::Running);
    let pid = running.pid.unwrap();
    assert!(alive(pid));
    assert!(running
        .output
        .contains(&format!("host=127.0.0.1 port={port} job=Job 1")));
    assert!(running.output.contains(&"oops".to_string()));

    // Stopped by the operator: it ends, and stays stopped.
    vision.run_detector(&job.id, false).unwrap();
    assert_eq!(run(&vision).state, DetectorRunState::Stopped);
    assert!(!alive(pid));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(run(&vision).state, DetectorRunState::Stopped);
    assert_eq!(run(&vision).pid, None);

    // Started again by the operator.
    vision.run_detector(&job.id, true).unwrap();
    let again = wait_for(&vision, "a new process", |r| r.pid.is_some());
    assert_ne!(again.pid, Some(pid));
    vision.stop_detectors();
    assert!(!alive(again.pid.unwrap()));
}

#[test]
fn the_approval_belongs_to_this_computer_this_project_folder_and_this_exact_command() {
    let data = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let first = service(data.path(), dir.path());
    let job = first.save_job(job_with(start("exec sleep 30"))).unwrap();
    first.allow_detector(&job.id).unwrap();
    assert_eq!(run(&first).state, DetectorRunState::Running);
    first.stop_detectors();
    drop(first);

    // Nothing about it was written into the project.
    let stored = std::fs::read_to_string(dir.path().join("vision.json")).unwrap();
    assert!(!stored.contains("allow") && !stored.contains("approv"));
    let approvals = std::fs::read_to_string(data.path().join("detector-approvals.json")).unwrap();
    assert!(approvals.contains("exec sleep 30"));

    // The app opened again on this computer: it runs without asking.
    let again = service(data.path(), dir.path());
    let running = wait_for(&again, "the allowed detector", |r| r.pid.is_some());
    assert_eq!(running.state, DetectorRunState::Running);

    // The same project in another folder (copied, or unpacked from a file): asks again.
    let copy = tempfile::tempdir().unwrap();
    std::fs::copy(
        dir.path().join("vision.json"),
        copy.path().join("vision.json"),
    )
    .unwrap();
    let elsewhere = service(data.path(), copy.path());
    assert_eq!(run(&elsewhere).state, DetectorRunState::NeedsApproval);

    // Another computer (other approvals): asks.
    let other_data = tempfile::tempdir().unwrap();
    let other_computer = service(other_data.path(), dir.path());
    assert_eq!(run(&other_computer).state, DetectorRunState::NeedsApproval);

    // The command changed: the old one stops, the new one asks.
    let pid = running.pid.unwrap();
    let mut changed = again.job(&job.id).unwrap();
    changed.detector = job_with(start("exec sleep 31")).detector;
    again.save_job(changed).unwrap();
    assert!(!alive(pid));
    let asked = run(&again);
    assert_eq!(asked.state, DetectorRunState::NeedsApproval);
    assert_eq!(asked.pid, None);
}

/// `deltax-pro remote detectors` allows a command for an app that is already running.
#[test]
fn a_command_allowed_from_a_terminal_starts_without_a_restart() {
    use deltax_vision::launch;
    let data = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let approvals = data.path().join("detector-approvals.json");
    let vision = service(data.path(), dir.path());
    vision.save_job(job_with(start("exec sleep 30"))).unwrap();
    assert_eq!(run(&vision).state, DetectorRunState::NeedsApproval);
    let waiting = launch::waiting(&approvals);
    assert_eq!(waiting.len(), 1);
    assert!(waiting[0].command_line.contains("exec sleep 30"));

    launch::allow_waiting(&approvals, &waiting[0]).unwrap();
    assert!(launch::waiting(&approvals).is_empty());
    let running = wait_for(&vision, "the allowed detector", |r| r.pid.is_some());
    assert_eq!(running.state, DetectorRunState::Running);
    assert!(!data.path().join("detector-requests.json").exists());
    vision.stop_detectors();
}

#[test]
fn a_detector_that_ends_starts_again_three_times_then_waits_for_the_operator() {
    let data = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let vision = service(data.path(), dir.path());
    let job = vision
        .save_job(job_with(start("echo model missing; exit 3")))
        .unwrap();
    vision.allow_detector(&job.id).unwrap();
    let failed = wait_for(&vision, "it to give up", |r| {
        r.state == DetectorRunState::Failed
    });
    assert_eq!(failed.restarts, 3);
    assert!(failed.problem.unwrap().contains("exit code 3"));
    assert_eq!(
        failed
            .output
            .iter()
            .filter(|l| *l == "model missing")
            .count(),
        4
    );
    // It stays down: no more starts on its own.
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(run(&vision).restarts, 3);
    assert_eq!(run(&vision).state, DetectorRunState::Failed);
}

#[test]
fn deleting_the_job_or_closing_the_project_stops_the_detector_and_what_it_started() {
    let data = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let vision = service(data.path(), dir.path());
    // A shell that starts its own child: both must end.
    let job = vision
        .save_job(job_with(start("sleep 30 & sleep 30; wait")))
        .unwrap();
    vision.allow_detector(&job.id).unwrap();
    let pid = wait_for(&vision, "it to run", |r| r.pid.is_some())
        .pid
        .unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert!(group_alive(pid));
    vision.delete_job(&job.id).unwrap();
    assert!(vision.detectors().runs.is_empty());
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        !group_alive(pid),
        "a child of the detector is still running"
    );

    // Another project opened: the detectors of the last one stop.
    let job = vision.save_job(job_with(start("exec sleep 30"))).unwrap();
    vision.allow_detector(&job.id).unwrap();
    let pid = wait_for(&vision, "it to run", |r| r.pid.is_some())
        .pid
        .unwrap();
    let other = tempfile::tempdir().unwrap();
    vision.open(other.path());
    assert!(vision.detectors().runs.is_empty());
    assert!(!alive(pid));
}

#[test]
fn a_command_that_is_not_there_says_so() {
    let data = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let vision = service(data.path(), dir.path());
    let job = vision
        .save_job(job_with(DetectorStart {
            command: "no-such-detector-xyz".into(),
            ..DetectorStart::default()
        }))
        .unwrap();
    vision.allow_detector(&job.id).unwrap();
    let failed = run(&vision);
    assert_eq!(failed.state, DetectorRunState::Failed);
    assert!(failed.problem.unwrap().contains("was not found"));

    let mut missing = vision.job(&job.id).unwrap();
    missing.detector = job_with(DetectorStart {
        folder: Some("detectors".into()),
        ..start("true")
    })
    .detector;
    vision.save_job(missing).unwrap();
    vision.allow_detector(&job.id).unwrap();
    assert!(run(&vision).problem.unwrap().contains("does not exist"));
}

/// The whole way: the app starts a Python detector from the project's folder, on the port it
/// picked, and `detect` gets its parts. Plain `http.server`, no helper: any web server will do.
#[test]
fn a_python_detector_the_app_started_finds_the_parts() {
    if std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("python3 is not installed here: skipped");
        return;
    }
    let data = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("detectors")).unwrap();
    std::fs::write(
        dir.path().join("detectors/one_box.py"),
        r#"
import json, os, sys
from http.server import BaseHTTPRequestHandler, HTTPServer
from socketserver import TCPServer
from urllib.parse import urlparse, parse_qs

class Detector(BaseHTTPRequestHandler):
    def answer(self, status, value):
        body = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        self.answer(200, {"name": "One box", "classes": ["box"]})

    def do_POST(self):
        query = parse_qs(urlparse(self.path).query)
        assert query["job"] == [os.environ["DELTAX_JOB"]]
        self.rfile.read(int(self.headers["Content-Length"]))
        w, h = int(query["width"][0]), int(query["height"][0])
        self.answer(200, {"objects": [{"class": 0, "box": [w / 2 - 15, h / 2 - 15, w / 2 + 15, h / 2 + 15], "confidence": 0.9}]})

class Server(HTTPServer):
    def server_bind(self):  # no name lookup: socket.getfqdn() can hang on a slow DNS
        TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address[:2]

server = Server((sys.argv[1], int(sys.argv[2])), Detector)
print("listening", flush=True)
server.serve_forever()
"#,
    )
    .unwrap();
    let vision = service(data.path(), dir.path());
    // The practice camera, calibrated: parts come out in robot millimetres.
    let practice = vision.practice(false).unwrap();
    let job = vision
        .save_job(VisionJob {
            id: String::new(),
            parts: vec![VisionPart {
                id: 1,
                name: "Box".into(),
                color: "#e5484d".into(),
                finder: Finder::External { class: 0 },
                tolerance: 0.3,
                enabled: true,
                ..Default::default()
            }],
            name: "Job 1".into(),
            detector: job_with(DetectorStart {
                command: "python3".into(),
                args: vec!["one_box.py".into(), "{host}".into(), "{port}".into()],
                folder: Some("detectors".into()),
                env: Default::default(),
            })
            .detector,
            ..practice
        })
        .unwrap();
    vision.allow_detector(&job.id).unwrap();
    wait_for(&vision, "the detector to listen", |r| {
        r.output.iter().any(|l| l == "listening")
    });
    wait_ready(&vision);
    let info = vision.detectors().detectors[0].clone();
    assert_eq!(info.name.as_deref(), Some("One box"));
    assert_eq!(info.job_name, "Job 1");
    let found = vision.detect(&job.name, None).unwrap();
    assert_eq!(found.parts.len(), 1, "{found:?}");
    vision.stop_detectors();
}

/// The sample detectors users start from (`examples/detectors`).
fn examples() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/detectors")
}

fn python_has(module: &str) -> bool {
    std::process::Command::new("python3")
        .args(["-c", &format!("import {module}")])
        .output()
        .is_ok_and(|o| o.status.success())
}

/// A project on the practice camera (calibrated) whose job lets the app start `args` of a
/// sample detector, with parts for detector types 0 (red) and 1 (blue). Waits until the
/// detector answers.
fn sample_project(data: &Path, dir: &Path, args: &[&str]) -> (VisionService, VisionJob) {
    let vision = service(data, dir);
    let practice = vision.practice(false).unwrap();
    let part = |id: u32, name: &str, class: i32| VisionPart {
        id,
        name: name.into(),
        color: "#e5484d".into(),
        finder: Finder::External { class },
        tolerance: 0.3,
        enabled: true,
        ..Default::default()
    };
    let job = vision
        .save_job(VisionJob {
            id: String::new(),
            name: "Samples".into(),
            parts: vec![part(1, "Red disc", 0), part(2, "Blue bar", 1)],
            detector: job_with(DetectorStart {
                command: "python3".into(),
                args: args.iter().map(|a| a.to_string()).collect(),
                folder: Some(examples().display().to_string()),
                // Leave no __pycache__ in the repository.
                env: [("PYTHONDONTWRITEBYTECODE".to_string(), "1".to_string())].into(),
            })
            .detector,
            ..practice
        })
        .unwrap();
    vision.allow_detector(&job.id).unwrap();
    wait_ready(&vision);
    (vision, job)
}

#[test]
fn the_sample_centre_box_detector_reports_the_middle_of_the_picture() {
    if !python_has("json") {
        eprintln!("python3 is not installed here: skipped");
        return;
    }
    let data = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (vision, job) = sample_project(
        data.path(),
        dir.path(),
        &["center_box.py", "--host", "{host}", "--port", "{port}"],
    );
    let info = vision.detectors().detectors[0].clone();
    assert_eq!(info.name.as_deref(), Some("Centre box"));
    assert_eq!(info.classes[0].label.as_deref(), Some("centre"));
    let found = vision.detect(&job.name, None).unwrap().parts;
    assert_eq!(found.len(), 1, "{found:?}");
    let scene = vision.scene();
    let [x, y] = scene.to_robot(scene.width as f64 / 2.0, scene.height as f64 / 2.0);
    let part = &found[0];
    assert!(
        (part.x.unwrap() - x).hypot(part.y.unwrap() - y) < 1.0,
        "{part:?} vs ({x}, {y})"
    );
    vision.stop_detectors();
}

/// The hand-written colour detector finds the practice scene's red discs and blue bars where
/// they are, the bars pointing the right way.
#[test]
fn the_sample_colour_detector_finds_the_practice_parts() {
    if !python_has("PIL") {
        eprintln!("python3 with Pillow is not installed here: skipped");
        return;
    }
    let data = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (vision, job) = sample_project(
        data.path(),
        dir.path(),
        &[
            "color_detect.py",
            "--port",
            "{port}",
            "--find",
            "0=red",
            "--find",
            "1=blue",
        ],
    );
    let found = vision.detect(&job.name, None).unwrap().parts;
    let scene = vision.scene();
    let margin = 40.0;
    let mut checked = 0;
    for (kind, id) in [("Red disc", 1), ("Blue bar", 2)] {
        let ours: Vec<_> = found.iter().filter(|p| p.part == id).collect();
        let items: Vec<_> = scene.items.iter().filter(|i| i.kind == kind).collect();
        assert!(ours.len() <= items.len(), "{kind}: {ours:?}");
        for item in items.iter().filter(|i| !i.touching) {
            let [u, v] = scene.to_pixel(item.x, item.y);
            if u < margin
                || v < margin
                || u > scene.width as f64 - margin
                || v > scene.height as f64 - margin
            {
                continue;
            }
            let hit = ours
                .iter()
                .find(|p| (p.x.unwrap() - item.x).hypot(p.y.unwrap() - item.y) < 2.0)
                .unwrap_or_else(|| {
                    panic!("{kind} at ({}, {}) not found: {ours:?}", item.x, item.y)
                });
            if kind == "Blue bar" {
                let turned = (hit.angle_robot.unwrap() - item.angle).rem_euclid(180.0);
                assert!(
                    turned.min(180.0 - turned) < 5.0,
                    "{hit:?} vs {}°",
                    item.angle
                );
            }
            checked += 1;
        }
    }
    assert!(checked >= 4, "only {checked} parts checked");
    vision.stop_detectors();
}

/// "Create a detector to start from": the template and the helper land in the project's
/// `detectors` folder, the app starts it (the operator asked for it, so it needs no other
/// permission) and it reports one object in the middle of the picture.
#[test]
fn a_created_detector_runs_from_the_project_and_finds_the_middle() {
    if !python_has("json") {
        eprintln!("python3 is not installed here: skipped");
        return;
    }
    let data = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let vision = service(data.path(), dir.path());
    let practice = vision.practice(false).unwrap();
    let job = vision
        .save_job(VisionJob {
            id: String::new(),
            name: "Created".into(),
            parts: vec![VisionPart {
                id: 1,
                name: "Part".into(),
                color: "#e5484d".into(),
                finder: Finder::External { class: 0 },
                tolerance: 0.3,
                enabled: true,
                ..Default::default()
            }],
            detector: Some(Detector::External(ExternalDetector::default())),
            ..practice
        })
        .unwrap();
    let saved = vision.create_detector(&job.id).unwrap();
    let Some(Detector::External(detector)) = &saved.detector else {
        panic!("{saved:?}")
    };
    assert_eq!(
        detector.start.as_ref().unwrap().args,
        vec!["detector.py".to_string()]
    );
    let folder = dir.path().join("detectors");
    assert!(folder.join("detector.py").is_file());
    assert!(folder.join("deltax_detector.py").is_file());
    // Notes for an AI coding assistant opened in the folder, and where its test pictures go.
    let agents = std::fs::read_to_string(folder.join("AGENTS.md")).unwrap();
    assert!(agents.contains("--try"), "{agents}");
    assert_eq!(
        std::fs::read_to_string(folder.join("CLAUDE.md")).unwrap(),
        "@AGENTS.md\n"
    );
    assert!(folder.join("samples").is_dir());
    wait_ready(&vision);
    assert_eq!(
        vision.detectors().detectors[0].name.as_deref(),
        Some("My detector")
    );
    let found = vision.detect(&job.name, None).unwrap().parts;
    assert_eq!(found.len(), 1, "{found:?}");
    let scene = vision.scene();
    let [x, y] = scene.to_robot(scene.width as f64 / 2.0, scene.height as f64 / 2.0);
    assert!((found[0].x.unwrap() - x).hypot(found[0].y.unwrap() - y) < 1.0);

    // Pictures saved for trying the detector without the app: what it gets, numbered.
    assert_eq!(
        vision.save_detector_sample(&job.id, None).unwrap(),
        "detectors/samples/created-1.jpg"
    );
    assert_eq!(
        vision.save_detector_sample(&job.id, None).unwrap(),
        "detectors/samples/created-2.jpg"
    );
    let sample = std::fs::read(folder.join("samples/created-1.jpg")).unwrap();
    assert_eq!(&sample[..2], b"\xff\xd8", "a JPEG");
    let tried = std::process::Command::new("python3")
        .args(["detector.py", "--try"])
        .current_dir(&folder)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&tried.stdout);
    assert!(tried.status.success(), "{said}");
    assert!(said.contains("1 object(s)"), "{said}");
    assert!(said.contains("2 picture(s), 0 failed"), "{said}");

    // An answer the app would refuse fails the try, and says why.
    std::fs::write(
        folder.join("refused.py"),
        "import deltax_detector as dx\n\
         dx.serve(lambda picture: [{\"class\": 0.5, \"box\": [0, 0, 1, 1]}])\n",
    )
    .unwrap();
    let tried = std::process::Command::new("python3")
        .args(["refused.py", "--try", "samples/created-1.jpg"])
        .current_dir(&folder)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&tried.stdout);
    assert_eq!(tried.status.code(), Some(1), "{said}");
    assert!(
        said.contains("REFUSED") && said.contains("whole number"),
        "{said}"
    );

    // A detector the user changed is kept when it is created again.
    vision.stop_detectors();
    std::fs::write(folder.join("detector.py"), "# mine\n").unwrap();
    vision.create_detector(&job.id).unwrap();
    assert_eq!(
        std::fs::read_to_string(folder.join("detector.py")).unwrap(),
        "# mine\n"
    );
    vision.stop_detectors();
}

/// A detector that stops because Python lacks a module says what to install, with the
/// Python that ran it.
#[test]
fn a_missing_python_module_is_named_with_the_command_that_installs_it() {
    if !python_has("json") {
        eprintln!("python3 is not installed here: skipped");
        return;
    }
    let data = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let vision = service(data.path(), dir.path());
    let job = vision
        .save_job(job_with(DetectorStart {
            command: "python3".into(),
            args: vec!["-c".into(), "import cv2_not_here_xyz".into()],
            ..DetectorStart::default()
        }))
        .unwrap();
    vision.allow_detector(&job.id).unwrap();
    let ended = wait_for(&vision, "the hint", |r| {
        r.problem
            .as_deref()
            .is_some_and(|p| p.contains("pip install"))
    });
    let problem = ended.problem.unwrap();
    assert!(
        problem.contains("`cv2_not_here_xyz`")
            && problem.contains("python3")
            && problem.contains("-m pip install cv2_not_here_xyz"),
        "{problem}"
    );
    vision.stop_detectors();
}
