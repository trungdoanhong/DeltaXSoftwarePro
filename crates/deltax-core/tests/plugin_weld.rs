//! Delta X Weld on Elbot alone, then with the optional source test. No real links.
use deltax_core::dry_run::{DryRunRequest, DryRunVerdict};
use deltax_core::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn elbot_preview_with_and_without_a_virtual_source() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir(&data).unwrap();
    std::fs::write(
        data.join("settings.json"),
        r#"{"safety":{"autoProbePorts":false}}"#,
    )
    .unwrap();
    let engine = Engine::with_dirs(data, dir.path().join("projects"))
        .await
        .unwrap();
    let manual = CommandOrigin::Manual;
    let arm = engine
        .start_demo(Some("elbot".into()), manual.clone())
        .await
        .unwrap();
    let program = include_str!("../../../fixtures/plugins/weld-elbot.gscript");
    let checked = engine.gscript_validate(program);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let report = engine
        .dry_run(DryRunRequest {
            source: Some(program.into()),
            device: Some(arm.config.id.clone()),
            homed: Some(true),
            path: true,
            path_points: Some(3000),
            preview_tool_length: Some(150.0),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    assert!(report.collisions.is_empty());
    assert_eq!(report.devices.len(), 1);
    let robot = report
        .devices
        .iter()
        .find(|d| d.id == arm.config.id)
        .and_then(|d| d.robot.as_ref())
        .unwrap();
    assert_eq!(robot.outputs_on.unwrap_or_default(), 0);
    // At home the flange faces +Y, so the temporary tip is 150 mm beyond it.
    assert!((robot.start.y - 1005.).abs() < 0.1, "{:?}", robot.start);
    assert!(engine
        .get_device(&arm.config.id)
        .unwrap()
        .config
        .options
        .tool_tip()
        .is_none());
    assert!(robot.path.iter().all(|p| p.joints.is_some()));
    for x in [-100., 0., 100.] {
        assert!(
            robot.path.iter().any(|p| (p.x - x).abs() < 1.
                && (p.y - 650.).abs() < 1.
                && (p.z - 450.).abs() < 1.),
            "missing X{x} on the seam: {:?}",
            robot.path.last()
        );
    }
    assert_eq!(
        engine
            .get_device(&arm.config.id)
            .unwrap()
            .state
            .robot
            .unwrap()
            .position,
        arm.state.robot.unwrap().position
    );

    // A project may contain another Elbot first. Select the trace by ID.
    let other = engine
        .start_demo(Some("elbot".into()), manual.clone())
        .await
        .unwrap();
    assert_ne!(arm.config.id, other.config.id);
    let second = program.replace("#robot0.", &format!("#{}.", other.config.id));
    let replay = engine
        .dry_run(DryRunRequest {
            source: Some(second),
            device: Some(other.config.id.clone()),
            homed: Some(true),
            path: true,
            path_points: Some(3000),
            preview_tool_length: Some(150.0),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(replay.verdict, DryRunVerdict::Completed, "{replay:?}");
    for device in &replay.devices {
        let trace = device.robot.as_ref().unwrap();
        assert_eq!(trace.outputs_on.unwrap_or_default(), 0);
        assert_eq!(trace.path.len() > 1, device.id == other.config.id);
    }

    let source = engine
        .start_demo(Some("welder-sim".into()), manual.clone())
        .await
        .unwrap();
    let id = &source.config.id;
    assert_eq!(id, "io0");
    assert_eq!(source.config.kind, DeviceKind::Io);

    let values = || engine.get_device(id).unwrap().state.signals.unwrap().values;
    assert_eq!(values()["Ready"], 1.);
    assert_eq!(values()["ArcOn"], 0.);
    let write = |name: &str, value| DeviceAction::WriteSignal {
        name: name.into(),
        value,
    };
    assert!(engine
        .device_action(id, write("ArcOn", 1.), manual.clone())
        .await
        .is_err());
    for fault in [1., 0.] {
        engine
            .device_action(id, write("TestFault", fault), manual.clone())
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while values()["Fault"] != fault || values()["Ready"] != 1. - fault {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(values()["ArcOn"], 0.);
    }

    // A woven arc followed by three stitches. Test the same coordinates,
    // angles and dwell sequence emitted by the plugin, with no output words.
    let job = include_str!("../../../fixtures/plugins/weld-job.gscript");
    let checked = engine.gscript_validate(job);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let report = engine
        .dry_run(DryRunRequest {
            source: Some(job.into()),
            device: Some(arm.config.id.clone()),
            homed: Some(true),
            path: true,
            path_points: Some(3000),
            preview_tool_length: Some(150.0),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(report.verdict, DryRunVerdict::Completed, "{report:?}");
    assert!(report.collisions.is_empty());
    let robot = report
        .devices
        .iter()
        .find(|d| d.id == arm.config.id)
        .and_then(|d| d.robot.as_ref())
        .unwrap();
    assert_eq!(robot.outputs_on.unwrap_or_default(), 0);
    assert!(robot
        .path
        .iter()
        .all(|p| p.joints.is_some() && p.tool != Some(true)));
    let mut samples = robot.path.iter();
    for (x, y, z) in [
        (-100., 650., 450.),
        (0., 690., 450.),
        (100., 650., 450.),
        (100., 585., 450.),
        (55., 585., 450.),
        (20., 585., 450.),
        (-25., 585., 450.),
        (-60., 585., 450.),
        (-100., 585., 450.),
        (-100., 585., 470.),
    ] {
        assert!(
            samples
                .any(|p| (p.x - x).abs() < 2.5 && (p.y - y).abs() < 2.5 && (p.z - z).abs() < 2.5),
            "missing {x}, {y}, {z}"
        );
    }
    assert_eq!(values()["ArcOn"], 0.);
    engine.disconnect_device(id, manual.clone()).await.unwrap();
    let mut changed = source.config;
    changed.link = LinkConfig::Simulated {
        model: "modbus-io".into(),
    };
    assert!(engine.update_device(changed, manual).is_err());
}
