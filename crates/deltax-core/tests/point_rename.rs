//! Rename points in a disposable project with no hardware access.
use deltax_core::{CommandOrigin::Manual, Engine, Point3, VarValue};
use std::fs;

#[tokio::test]
async fn rename_edits_programs_and_point_together() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let projects = tmp.path().join("projects");
    fs::create_dir_all(&data).unwrap();
    fs::write(
        data.join("settings.json"),
        r#"{"safety":{"autoProbePorts":false}}"#,
    )
    .unwrap();
    let e = Engine::with_dirs(data.clone(), projects.clone())
        .await
        .unwrap();
    let p = Point3 {
        x: 1.,
        y: 2.,
        z: 3.,
        w: Some(-170.),
        u: Some(0.),
        v: Some(23.),
    };
    e.set_var("D1", VarValue::Point3(p), true, Manual).unwrap();
    e.set_var("D10", VarValue::Point3(p), true, Manual).unwrap();
    let a = e
        .create_program("A", Some("MOVE #D1 XYZ F100\r\n; #D1\r\n".into()), Manual)
        .unwrap();
    let b = e
        .create_program(
            "B",
            Some("G01 X[#D1.X] Z[#D1.Z + 50]\nMOVE #D10".into()),
            Manual,
        )
        .unwrap();
    let c = e
        .create_program("C", Some("print(\"#D1\") ; #D1".into()), Manual)
        .unwrap();
    let time = e.get_var("D1").unwrap().updated_at;
    for name in ["D10", "d10", "Bad name", "robot0", "Checked"] {
        assert!(e.rename_point("D1", name, time, p, Manual).is_err());
    }
    assert!(e.rename_point("D1", "Bin.A", time + 1, p, Manual).is_err());
    assert_eq!(e.get_program(&a.id).unwrap().meta.revision, a.revision);
    let mut next = p;
    next.z = 17.;
    assert_eq!(
        e.rename_point("D1", "Bin.A", time, next, Manual).unwrap(),
        2
    );
    assert!(e.get_var("D1").is_err());
    assert_eq!(e.get_var("Bin.A").unwrap().value, VarValue::Point3(next));
    assert_eq!(e.get_var("D10").unwrap().value, VarValue::Point3(p));
    assert_eq!(
        e.get_program(&b.id).unwrap().source,
        "G01 X[#Bin.A.X] Z[#Bin.A.Z + 50]\nMOVE #D10"
    );
    assert_eq!(e.get_program(&c.id).unwrap().meta.revision, c.revision);
    assert!(e
        .save_program(&a.id, "stale", Some(a.revision), Manual)
        .is_err());
    e.flush().unwrap();
    e.shutdown().await;
    drop(e);
    let e = Engine::with_dirs(data, projects).await.unwrap();
    assert_eq!(
        e.get_program(&a.id).unwrap().source,
        "MOVE #Bin.A XYZ F100\r\n; #D1\r\n"
    );
    assert_eq!(e.get_program(&a.id).unwrap().meta.revision, a.revision + 1);
    assert_eq!(e.get_var("Bin.A").unwrap().value, VarValue::Point3(next));
    assert!(e.get_var("D1").is_err());
    e.shutdown().await;
}
