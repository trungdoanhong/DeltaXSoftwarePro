//! The runtime test suite of the earlier Delta X Software, ported case by case against the
//! fakes in `common`. Each test keeps the name of the case it was ported from.
//!
//! Where the old suite asserted the state `Faulted` for a script error, this one asserts
//! `Failed`: in this runtime `Faulted` is reserved for device and cell faults.

mod common;

use common::*;
use deltax_contract::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

fn number(value: &VarValue) -> f64 {
    match value {
        VarValue::Number(n) => *n,
        other => panic!("expected a number, got {other:?}"),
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

/// An extension standing in for the vision and tracking features.
fn tracking_extension() -> Arc<FakeExtension> {
    FakeExtension::new(
        &[
            "captureanddetect",
            "updatetracking",
            "claimobject",
            "releaseobject",
            "completeobject",
            "removeobject",
            "objectsinarea",
            "setobjectoffset",
            "addobject",
            "clearobjects",
            "deleteobject",
            "deletefirstobject",
            "pausecamera",
            "capturecamera",
            "resumecamera",
            "getobjectinarea",
            "cloudpointaddcalibration",
        ],
        |name, _args| match name {
            "claimobject" => Ok(map(&[
                ("Found", VarValue::Number(1.0)),
                ("UID", VarValue::Number(12.0)),
            ])),
            _ => Ok(VarValue::Null),
        },
    )
}

// ───────────────────────────── Legacy subprograms ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn legacy_return_restores_caller_blocks() {
    let bodies = [
        "IF 1\nM99\nENDIF\n",
        "FOR #j = 1 TO 3\nM99\nENDFOR\n",
        "WHILE 1\nM99\nENDWHILE\n",
        "SWITCH 1\nCASE 1\nM99\nENDSWITCH\n",
        "IF 1\nFOR #j = 1 TO 3\nWHILE 1\nSWITCH #j\nCASE 1\nM99\nENDSWITCH\nENDWHILE\nENDFOR\nENDIF\n",
    ];
    for body in bodies {
        let rig = Rig::new();
        let source = format!(
            "#Calls = 0\nFOR #i = 1 TO 2\nIF 1\nWHILE #Calls < #i\n\
             SWITCH #i\nCASE 1\nM98 P2000\nDEFAULT\nM98 P2000\nENDSWITCH\n\
             #Calls = #Calls + 1\nENDWHILE\nENDIF\nENDFOR\nGOTO 100\n\
             O2000\n{body}M99\nN100 #Done = 1\n"
        );
        assert!(deltax_gscript::analyze(&source).ok, "{source}");
        rig.run_ok("legacy_frame_return", &source).await;
        assert_eq!(rig.num("Calls"), 2.0, "{body}");
        assert_eq!(rig.num("Done"), 1.0, "{body}");

        // The original inline-definition idiom: the main flow skips the whole definition
        // instead of resuming after its first nested early return.
        let inline = format!(
            "#Calls = 0\nFOR #i = 1 TO 2\nM98 P2000\nO2000\n{body}M99\n\
             #Calls = #Calls + 1\nENDFOR\n#Done = 1\n"
        );
        assert!(deltax_gscript::analyze(&inline).ok, "{inline}");
        rig.run_ok("legacy_frame_return", &inline).await;
        assert_eq!(rig.num("Calls"), 2.0, "{body}");
        assert_eq!(rig.num("Done"), 1.0, "{body}");
    }
}

#[tokio::test(start_paused = true)]
async fn legacy_calls_keep_loop_control_inside_invocation() {
    for control in ["BREAK", "CONTINUE"] {
        let rig = Rig::new();
        // A legacy definition written inside a loop cannot control that loop once it is
        // entered through M98.
        let source = format!("FOR #i = 1 TO 2\nM98 P2000\nO2000\n{control}\nM99\nENDFOR\n");
        assert!(deltax_gscript::analyze(&source).ok);
        let error = rig.run_failed("legacy_loop_boundary", &source).await;
        assert!(error.contains("requires a loop"), "{error}");
    }
}

#[tokio::test(start_paused = true)]
async fn nested_legacy_returns_and_depth_limit() {
    let rig = Rig::new();
    let source = "#Calls = 0\nFOR #i = 1 TO 2\nM98 P2000\n#Calls = #Calls + 1\nENDFOR\nGOTO 100\n\
                  O2000\nFOR #j = 1 TO 2\nM98 P3000\nM99\nENDFOR\nM99\n\
                  O3000\nWHILE 1\nIF 1\nM99\nENDIF\nENDWHILE\nM99\nN100 #Done = 1\n";
    assert!(deltax_gscript::analyze(source).ok);
    rig.run_ok("legacy_nested", source).await;
    assert_eq!(rig.num("Calls"), 2.0);

    let error = rig
        .run_failed("legacy_nested", "M98 P2000\nO2000\nM98 P2000\nM99\n")
        .await;
    assert!(error.contains("limit of 20"), "{error}");

    // A function entered from a legacy subprogram cannot return that subprogram.
    let cross_boundary = "FUNCTION WrongReturn()\nM99\nENDFUNCTION\nM98 P2000\nGOTO 100\n\
                          O2000\n#Result = #WrongReturn()\nM99\nN100 #ShouldNotRun = 1\n";
    assert!(deltax_gscript::analyze(cross_boundary).ok);
    let error = rig.run_failed("legacy_nested", cross_boundary).await;
    assert!(error.contains("function call boundary"), "{error}");
    assert!(!rig.has("ShouldNotRun"));

    let crossed_legacy_call = "FUNCTION WrongReturn()\nM98 P2000\nO2000\nRETURN 1\nM99\n\
                               ENDFUNCTION\n#Result = #WrongReturn()\n#ShouldNotRun = 1\n";
    assert!(deltax_gscript::analyze(crossed_legacy_call).ok);
    let error = rig.run_failed("legacy_nested", crossed_legacy_call).await;
    assert!(error.contains("subprogram call boundary"), "{error}");
    assert!(!rig.has("ShouldNotRun"));
}

#[tokio::test(start_paused = true)]
async fn mixed_loop_transfers_unwind_crossed_blocks() {
    let rows = [
        (
            "FOR #i = 1 TO 3",
            "ENDFOR",
            "WHILE #j < 3\n#j = #j + 1",
            "ENDWHILE",
        ),
        ("WHILE #Outer < 3", "ENDWHILE", "FOR #j = 1 TO 3", "ENDFOR"),
    ];
    for (outer_open, outer_close, inner_open, inner_close) in rows {
        let rig = Rig::new();
        let worker = format!(
            "FUNCTION Work()\nLOCAL #j = 0\n{inner_open}\n#Visits = #Visits + 1\n\
             SWITCH #j\nCASE 1\nIF 1\nCONTINUE\nENDIF\nDEFAULT\nIF 1\nBREAK\nENDIF\n\
             ENDSWITCH\n{inner_close}\nRETURN 1\nENDFUNCTION\n"
        );
        let source = format!(
            "{worker}#Visits = 0\n#Outer = 0\n{outer_open}\nIF 1\n#Result = #Work()\n\
             #Outer = #Outer + 1\nENDIF\n{outer_close}\n#Done = 1\n"
        );
        assert!(deltax_gscript::analyze(&source).ok, "{source}");
        rig.run_ok("mixed_transfer", &source).await;
        assert_eq!(rig.num("Visits"), 6.0, "{source}");
        assert_eq!(rig.num("Outer"), 3.0);
        assert_eq!(rig.num("Done"), 1.0);

        // The same crossed blocks unwind when both loop kinds share one frame.
        let nested = format!(
            "#Visits = 0\n#Outer = 0\n{outer_open}\n#j = 0\n{inner_open}\n#Visits = #Visits + 1\n\
             SWITCH #j\nCASE 1\nIF 1\nCONTINUE\nENDIF\nDEFAULT\nIF 1\nBREAK\nENDIF\n\
             ENDSWITCH\n{inner_close}\n#Outer = #Outer + 1\n{outer_close}\n"
        );
        rig.run_ok("mixed_transfer", &nested).await;
        assert_eq!(rig.num("Visits"), 6.0, "{nested}");
        assert_eq!(rig.num("Outer"), 3.0);
    }
}

// ───────────────────────────── Strict expressions ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn invalid_expressions_and_parameters_fault_before_device() {
    let rows = [
        ("division-zero", "#X = 1 / 0"),
        ("modulo-zero", "#X = 3 % 0"),
        ("missing-operand", "#X = 1 +"),
        ("malformed-literal", "#X = 1.2.3"),
        ("overflow-literal", "#X = 1e999"),
        ("overflow-product", "#X = 1e300 * 1e300"),
        ("undefined-numeric", "#X = #Missing + 1"),
        ("undefined-gcode-coordinate", "robot0 G01 X[#Missing]"),
        (
            "undefined-inline-gcode-coordinate",
            "IF 1 THEN robot0 G01 X[#Missing]",
        ),
        ("invalid-root", "#X = #sqrt(-1)"),
        ("invalid-log", "#X = #log(0)"),
        ("builtin-arity", "#X = #atan2(1)"),
        ("cloud-arity", "#X = #cloudPointAddCalibration(1)"),
        ("function-unknown", "#X = #notAMathFunction(1)"),
        (
            "invalid-timeout",
            "M98 Psend(device0, \"M42 P1\", #Reply, \"bad\")",
        ),
        (
            "overflow-timeout",
            "M98 Psend(device0, \"M42 P1\", #Reply, 1e40)",
        ),
        ("negative-delay", "M98 Pdelay(-1)"),
        ("fractional-delay", "M98 Pdelay(0.5)"),
        ("invalid-wait-condition", "M98 PwaitUntil(#Missing, 100, 5)"),
        (
            "invalid-claim-zone",
            "M98 PclaimObject(0, #Target, \"r0\", 100, 0, 0, 100)",
        ),
        ("invalid-tracking-id", "M98 PcaptureAndDetect(-1)"),
        ("zero-for-step", "FOR #i = 1 TO 2 STEP 0\nENDFOR"),
        ("invalid-for-step", "FOR #i = 1 TO 2 STEP \"bad\"\nENDFOR"),
        ("macro-arity", "M98 PaddObject()"),
        (
            "empty-macro-argument",
            "M98 Psend(device0, \"M42 P1\", #Reply,)",
        ),
        ("missing-area-arguments", "#Area = #GetObjectInArea(0)"),
        (
            "mismatched-area-axis",
            "#Area = #GetObjectInArea(0, X_MIN=0, Y_MAX=100)",
        ),
        (
            "invalid-area-number",
            "#Area = #GetObjectInArea(0, X_MIN=\"bad\", X_MAX=100)",
        ),
    ];
    for (name, statement) in rows {
        // The features are present, so a failure here comes from the checks, not from a
        // missing feature.
        let extension = tracking_extension();
        let rig = Rig::with(vec![extension.clone()]);
        let source = format!("{statement}\nrobot0 G01 X100\n#ShouldNotRun = 1\n");
        let error = rig.run_failed("invalid_expression", &source).await;
        assert!(!error.is_empty(), "{name}");
        assert!(rig.sent().is_empty(), "{name}: {:?}", rig.sent());
        assert!(
            extension.calls().is_empty(),
            "{name}: {:?}",
            extension.calls()
        );
        assert!(!rig.has("ShouldNotRun"), "{name}");
        assert!(rig.cell.raised().is_empty(), "{name}");
        assert!(rig.cell.balanced(), "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn strict_math_and_expression_for_remain_compatible() {
    let rig = Rig::new();
    let source = "#Sum = 0\nFOR #i = 1 + 1 TO 2 * 3 STEP 1 + 1\n#Sum = #Sum + #i\nENDFOR\n\
                  M98 Passert(#Sum == 12)\nM98 Passert(2 ^ 3 ^ 2 == 512)\nM98 Passert(2 ^ -2 == 0.25)\n\
                  M98 Passert(1 OR 1 / 0)\nM98 Passert((0 AND 1 / 0) == 0)\n\
                  #Tag = \"THEN quoted text\"\nIF #Tag == \"THEN quoted text\"\n#Matched = 1\nENDIF\n\
                  #Literal = #UnknownName\n#Quoted = \"1 / 0\"\n";
    rig.run_ok("strict_math", source).await;
    assert_eq!(rig.text("Literal"), "UnknownName");
    assert_eq!(rig.text("Quoted"), "1 / 0");
    assert_eq!(rig.num("Matched"), 1.0);
    assert_eq!(rig.num("Sum"), 12.0);
}

#[tokio::test(start_paused = true)]
async fn runtime_fault_includes_call_context() {
    let rig = Rig::new();
    let source = "FUNCTION Fail()\nRETURN 1 / 0\nENDFUNCTION\n\
                  M98 P2000\nO2000\n#R = #Fail()\nM99\n";
    let info = rig.run("fault_context", source).await;
    assert_eq!(info.state, WorkerState::Failed);
    let error = info.error.expect("error");
    assert_eq!(error.line, 2);
    assert_eq!(error.code, "GSR1002");
    assert_eq!(error.severity, Severity::Error);
    // The line is in `error.line`; the text does not repeat it.
    assert!(!error.message.starts_with("Line "), "{}", error.message);
    assert!(
        error.message.contains("FAIL") && error.message.contains("P2000"),
        "{}",
        error.message
    );
    // The error is also written to the program's output.
    assert!(rig
        .outputs("fault_context")
        .iter()
        .any(|o| o.level == OutputLevel::Error && o.line == Some(2) && o.text == error.message));

    // A clean run afterwards carries no error.
    let info = rig.run_ok("fault_context", "#Clean = 1\n").await;
    assert_eq!(info.error, None);
}

// ───────────────────────────── Feature primitives through extensions ─────────────────────────────

/// Legacy `correlatedTrackingRejectsStoppedRunResults`: the answer to a request of a stopped
/// run must never reach the next run.
#[tokio::test(start_paused = true)]
async fn correlated_tracking_rejects_stopped_run_results() {
    let counter = Arc::new(AtomicU64::new(0));
    let seen = counter.clone();
    let extension =
        FakeExtension::slow(&["claimobject"], Duration::from_millis(100), move |_, _| {
            let call = seen.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(map(&[
                ("Found", VarValue::Number(1.0)),
                ("UID", VarValue::Number(100.0 * call as f64)),
            ]))
        });
    let rig = Rig::with(vec![extension.clone()]);
    let source = "M98 PclaimObject(0, #Target, \"robot0\", 0, 100, 0, 100)\n#Done = 1\n";
    rig.start("tracking_correlation", source).expect("start");
    rig.wait_state("tracking_correlation", WorkerState::WaitingForDevice)
        .await;
    assert_eq!(extension.calls().len(), 1);
    let stopped = rig.pool.stop("tracking_correlation").await.expect("stop");
    assert_eq!(stopped.state, WorkerState::Idle);
    assert!(rig.sent().is_empty());
    assert!(!rig.has("Target"));
    assert!(!rig.has("Done"));

    rig.start("tracking_correlation", source).expect("restart");
    // Long after the first request would have answered, only the second result is stored.
    rig.wait_done("tracking_correlation").await;
    assert_eq!(extension.calls().len(), 2);
    assert_eq!(rig.num("Done"), 1.0);
    assert_eq!(
        counter.load(Ordering::SeqCst),
        1,
        "the stopped call never answered"
    );
    let target = rig.vars.get("Target").expect("Target");
    assert_eq!(
        target,
        map(&[
            ("Found", VarValue::Number(1.0)),
            ("UID", VarValue::Number(100.0))
        ])
    );
}

#[tokio::test(start_paused = true)]
async fn synchronous_providers_complete_without_reentry_fault() {
    let extension = tracking_extension();
    let rig = Rig::with(vec![extension.clone()]);
    let source =
        "M98 Psend(device0, \"M42 P1\")\nM98 PcaptureAndDetect(0)\nM98 PupdateTracking(0)\n\
                  M98 PclaimObject(0, #Target, \"robot0\", 0, 100, 0, 100)\n\
                  M98 PreleaseObject(0, 12, \"robot0\")\nM98 PcompleteObject(0, 12, \"robot0\")\n\
                  M98 Pdelay(30)\n#Done = 1\n";
    rig.start("synchronous_providers", source).expect("start");
    rig.wait_state("synchronous_providers", WorkerState::WaitingForTimer)
        .await;
    assert!(!rig.has("Done"));
    assert!(!rig.has("I0"));
    rig.wait_done("synchronous_providers").await;
    assert_eq!(rig.num("Done"), 1.0);
    assert_eq!(rig.sent(), vec!["device0:M42 P1"]);
    assert_eq!(
        extension.call_names(),
        vec![
            "captureanddetect",
            "updatetracking",
            "claimobject",
            "releaseobject",
            "completeobject"
        ]
    );
    // The claim passes tracker, result name, owner, zone, type filter and lease.
    let claim = &extension.calls()[2].2;
    assert_eq!(number(&claim[0]), 0.0);
    assert_eq!(claim[1], VarValue::Text("Target".into()));
    assert_eq!(claim[2], VarValue::Text("robot0".into()));
    assert_eq!(
        claim[3..7].iter().map(number).collect::<Vec<_>>(),
        vec![0.0, 100.0, 0.0, 100.0]
    );
    assert_eq!(number(&claim[7]), -1.0);
    assert_eq!(number(&claim[8]), 30_000.0);
    assert_eq!(rig_read(&rig, "Target.UID").await, "12");
    assert_eq!(rig_read(&rig, "Target.Found").await, "1");
}

/// Read a variable the way a script does (`#Name`), through a tiny program.
async fn rig_read(rig: &Rig, name: &str) -> String {
    rig.run_ok("reader", &format!("#ReadBack = #{name}\n"))
        .await;
    rig.text("ReadBack")
}

#[tokio::test(start_paused = true)]
async fn parenthesized_zero_argument_primitives() {
    let extension = tracking_extension();
    let rig = Rig::with(vec![extension.clone()]);
    rig.run_ok(
        "zero_arity",
        "M98 PpauseCamera()\nM98 PcaptureCamera()\nM98 PresumeCamera()\n\
         M98 PdeleteFirstObject()\nM98 PsyncConveyor()\nM98 PstopSyncConveyor()\n",
    )
    .await;
    assert_eq!(
        extension.call_names(),
        vec![
            "pausecamera",
            "capturecamera",
            "resumecamera",
            "deletefirstobject"
        ]
    );
    assert!(rig.sent().is_empty());
}

/// Legacy `correlatedAreaQueryRejectsStoppedRunSnapshot`: an area query replaces the whole
/// result, and the answer to a stopped run's query is never stored.
#[tokio::test(start_paused = true)]
async fn correlated_area_query_rejects_stopped_run_snapshot() {
    let counter = Arc::new(AtomicU64::new(0));
    let seen = counter.clone();
    let extension = FakeExtension::slow(
        &["getobjectinarea"],
        Duration::from_millis(50),
        move |_, _| {
            seen.fetch_add(1, Ordering::SeqCst);
            Ok(map(&[
                ("Count", VarValue::Number(1.0)),
                (
                    "0",
                    map(&[
                        ("UID", VarValue::Number(200.0)),
                        ("X", VarValue::Number(10.0)),
                        ("Y", VarValue::Number(20.0)),
                    ]),
                ),
            ]))
        },
    );
    let rig = Rig::with(vec![extension.clone()]);
    let source = "#Area = #GetObjectInArea(0, X_MIN=0, X_MAX=100)\n";
    rig.start("area_correlation", source).expect("start");
    rig.wait_state("area_correlation", WorkerState::WaitingForDevice)
        .await;
    assert_eq!(extension.calls().len(), 1);
    rig.pool.stop("area_correlation").await.expect("stop");
    rig.set_num("Area.Count", 999.0);
    rig.set_num("Area.4.UID", 444.0);

    rig.start("area_correlation", source).expect("restart");
    rig.wait_state("area_correlation", WorkerState::WaitingForDevice)
        .await;
    // The stale snapshot is still what a reader sees while the new query is pending.
    assert_eq!(rig.num("Area.Count"), 999.0);
    rig.wait_done("area_correlation").await;
    assert_eq!(counter.load(Ordering::SeqCst), 1);
    assert_eq!(
        extension.calls()[1].2,
        vec![
            VarValue::Number(0.0),
            VarValue::Text("X".into()),
            VarValue::Number(0.0),
            VarValue::Number(100.0)
        ]
    );
    assert_eq!(rig_read(&rig, "Area.Count").await, "1");
    assert_eq!(rig_read(&rig, "Area.0.UID").await, "200");
    assert_eq!(rig_read(&rig, "Area.0.X").await, "10");
    assert!(!rig.has("Area.4.UID"));
}

// ───────────────────────────── Inline statements and literals ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn inline_statements_advance_exactly_once() {
    let rows = [
        ("assignment", "#X = 0\nIF 1 THEN #X = 1\n#Next = 2\n"),
        ("false-if", "#X = 1\nIF 0 THEN #X = 0\n#Next = 2\n"),
        (
            "elif",
            "IF 0\n#X = 0\nELIF 1 THEN #X = 1\n#Next = 2\nENDIF\n",
        ),
        ("else", "IF 0\n#X = 0\nELSE #X = 1\n#Next = 2\nENDIF\n"),
        ("delay", "#X = 1\nIF 1 THEN M98 Pdelay(5)\n#Next = 2\n"),
        ("device", "#X = 1\nIF 1 THEN device0 M42 P1\n#Next = 2\n"),
        (
            "function-return",
            "FUNCTION Value()\nRETURN 1\nENDFUNCTION\nIF 1 THEN #X = #Value()\n#Next = 2\n",
        ),
        (
            "legacy-return",
            "IF 1 THEN M98 P2000\n#Next = 2\nO2000\n#X = 1\nM99\n",
        ),
        (
            "lowercase-legacy-return",
            "if 1 then m98 p2000\n#Next = 2\no2000\n#X = 1\nm99\n",
        ),
        (
            "unprefixed-legacy-return",
            "IF 1 THEN M98 2000\n#Next = 2\nO2000\n#X = 1\nM99\n",
        ),
        (
            "macro-like-subprogram-name",
            "IF 1 THEN M98 PsendTask\n#Next = 2\nOsendTask\n#X = 1\nM99\n",
        ),
    ];
    for (name, source) in rows {
        let rig = Rig::new();
        assert!(deltax_gscript::analyze(source).ok, "{name}");
        rig.run_ok("inline_statement", source).await;
        assert_eq!(rig.num("X"), 1.0, "{name}");
        assert_eq!(rig.num("Next"), 2.0, "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn quoted_payloads_remain_literal() {
    let rig = Rig::new();
    let source = "#Message = \"https://host/a+b  c[42]\"\n\
                  #Compact=\"unchanged / +  value[\"\n\
                  #Unmatched = 'literal[; text'\n\
                  M98 PlogMessage(\"[1+2]\")\n\
                  M98 Psend(device0, \"M42 P1; a/b+c  [42]\", #Reply, 1000)\n\
                  #Coordinate = [1 + 2]\n";
    assert!(deltax_gscript::analyze(source).ok);
    rig.run_ok("literal_payloads", source).await;
    assert_eq!(rig.text("Message"), "https://host/a+b  c[42]");
    assert_eq!(rig.text("Unmatched"), "literal[; text");
    assert_eq!(rig.sent(), vec!["device0:M42 P1; a/b+c  [42]"]);
    assert_eq!(rig.gateway.requests()[0].timeout_ms, Some(1000));
    assert_eq!(rig.text("Compact"), "unchanged / +  value[");
    assert_eq!(rig.num("Coordinate"), 3.0);
    assert_eq!(rig.prints("literal_payloads"), vec!["[1+2]"]);
}

#[tokio::test(start_paused = true)]
async fn bracketed_wait_until_reevaluates_condition() {
    for call in [
        "M98 PwaitUntil",
        "m98 pwaituntil",
        "M98 Pwait_until",
        "M98 waitUntil",
    ] {
        let rig = Rig::new();
        rig.set_num("Ready", 0.0);
        let source = format!("{call}([#Ready == 1], 500, 5)\n#Done = 1\n");
        assert!(deltax_gscript::analyze(&source).ok, "{source}");
        rig.start("bracketed_wait", &source).expect("start");
        rig.wait_state("bracketed_wait", WorkerState::WaitingForCondition)
            .await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!rig.has("Done"));
        rig.set_num("Ready", 1.0);
        let info = rig.wait_done("bracketed_wait").await;
        assert_eq!(
            info.state,
            WorkerState::Completed,
            "{call}: {:?}",
            info.error
        );
        assert_eq!(rig.num("Done"), 1.0);
    }
}

#[tokio::test(start_paused = true)]
async fn local_loop_allows_queued_stop_and_clean_restart() {
    let rig = Rig::new();
    rig.start("local_loop", "LABEL LOOP\nJUMP LOOP\n")
        .expect("start");
    settle().await;
    assert!(rig
        .pool
        .get("local_loop")
        .expect("worker")
        .state
        .is_active());
    let stopped = rig.pool.stop("local_loop").await.expect("stop");
    assert_eq!(stopped.state, WorkerState::Idle);
    assert_eq!(stopped.error, None);

    rig.start("local_loop", "M98 Pdelay(30)\n#Restarted = 1\n")
        .expect("restart");
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert_eq!(
        rig.pool.get("local_loop").expect("worker").state,
        WorkerState::WaitingForTimer
    );
    assert!(!rig.has("Restarted"));
    let info = rig.wait_done("local_loop").await;
    assert_eq!(info.state, WorkerState::Completed);
    assert_eq!(rig.num("Restarted"), 1.0);

    rig.start(
        "local_loop",
        "#Counter = 0\nWHILE 1\n#Counter = #Counter + 1\nENDWHILE\n",
    )
    .expect("start loop");
    settle().await;
    let stopped = rig.pool.stop("local_loop").await.expect("stop");
    assert_eq!(stopped.state, WorkerState::Idle);
    assert!(rig.num("Counter") > 0.0);
    assert!(rig.cell.balanced());
    assert_eq!(rig.cell.begins().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn stopped_subprogram_does_not_leak_return_address() {
    let rig = Rig::new();
    rig.start(
        "legacy_restart",
        "M98 P2000\nO2000\nM98 Pdelay(1000)\nM99\n",
    )
    .expect("start");
    rig.wait_state("legacy_restart", WorkerState::WaitingForTimer)
        .await;
    rig.pool.stop("legacy_restart").await.expect("stop");
    // A bare top-level M99 is a validation error here (GS1704 belongs to definitions only),
    // so it reaches the runtime, which has no return address left over.
    let error = rig
        .run_failed("legacy_restart", "M99\n#ShouldNotRun = 1\n")
        .await;
    assert!(error.contains("no active subprogram"), "{error}");
    assert!(!rig.has("ShouldNotRun"));
}

#[tokio::test(start_paused = true)]
async fn early_function_return_restores_caller_blocks() {
    let rig = Rig::new();
    let source = "FUNCTION First()\nFOR #j = 1 TO 3\nWHILE 1\nIF 1\n\
                  SWITCH #j\nCASE 1\nRETURN #j\nENDSWITCH\nENDIF\nENDWHILE\n\
                  ENDFOR\nENDFUNCTION\n\
                  #Calls = 0\nFOR #i = 1 TO 2\nIF 1\nWHILE #Calls < #i\n\
                  SWITCH #i\nCASE 1\n#R = #First()\nDEFAULT\n#R = #First()\nENDSWITCH\n\
                  #Calls = #Calls + 1\nENDWHILE\nENDIF\nENDFOR\n";
    assert!(deltax_gscript::analyze(source).ok);
    rig.run_ok("function_unwind", source).await;
    assert_eq!(rig.num("Calls"), 2.0);
    assert_eq!(rig.num("R"), 1.0);
}

#[tokio::test(start_paused = true)]
async fn inline_comments_respect_quoted_semicolons() {
    let rig = Rig::new();
    let source = "M98 Passert(1, \"safe; message\") ; actual inline comment\n\
                  M98 PlogMessage(\"PASS; runtime\")\n";
    assert!(deltax_gscript::analyze(source).ok);
    rig.run_ok("quoted_semicolon", source).await;
    assert_eq!(rig.prints("quoted_semicolon"), vec!["PASS; runtime"]);
}

#[tokio::test(start_paused = true)]
async fn macro_aliases_do_not_modify_argument_identifiers() {
    let rig = Rig::new();
    rig.set_num("robot0.HOME_Z", -291.28);
    let source = "M98 Passert(#robot0.HOME_Z < -260, \"HOME_Z was modified\")\n";
    assert!(deltax_gscript::analyze(source).ok);
    rig.run_ok("macro_identifier", source).await;
}

/// Legacy `pluginPrimitiveIsAnalyzedExecutedAndStored`. The arity check of the old plugin
/// registry (`GS1920`) has no equivalent: an extension publishes names only.
#[tokio::test(start_paused = true)]
async fn plugin_primitive_is_analyzed_executed_and_stored() {
    let extension = FakeExtension::new(&["testruntime"], |name, args| {
        if name != "testruntime" || args.len() != 3 {
            return Err(Error::invalid("invalid test call"));
        }
        Ok(VarValue::Number(number(&args[1]) * number(&args[2])))
    });
    let rig = Rig::with(vec![extension.clone()]);
    let source = "M98 PtestRuntime(#Product, 6, 7)\ntestRuntime(#DirectProduct, 6, 8)\n";
    rig.run_ok("plugin_primitive", source).await;
    assert_eq!(rig.num("Product"), 42.0);
    assert_eq!(rig.num("DirectProduct"), 48.0);
    assert_eq!(extension.calls()[0].0, "plugin_primitive");

    // Without the extension the same program does not pass validation.
    let bare = Rig::new();
    let error = bare.start("plugin_primitive", source).expect_err("unknown");
    assert_eq!(error.code, ErrorCode::ScriptInvalid);
    // A failing extension call is a script error at that line.
    let error = rig
        .run_failed(
            "plugin_primitive",
            "#Seen = 1\nM98 PtestRuntime(#Product, 6)\n",
        )
        .await;
    assert!(
        error.contains("Line 2:") && error.contains("invalid test call"),
        "{error}"
    );
}

#[tokio::test(start_paused = true)]
async fn executes_direct_calls_and_keeps_legacy_calls() {
    let rig = Rig::new();
    let source = "#Total = 0\n\
                  IF [0] THEN\n  IF [1] THEN assert(0)\nENDIF\n\
                  N10 IF [1] THEN OpenValve(2)\n\
                  IF [0] THEN assert(0)\n\
                  PickPart()\n\
                  delay(1)\nM98 Pdelay(1)\n\
                  logMessage(\"A; B, C) (D robot0\")\n\
                  assert(#Total == 5, \"Named routines did not run\")\n\
                  FUNCTION OpenValve(value)\n  #Total = #Total + #value\nENDFUNCTION\n\
                  OPickPart\n  #Total = #Total + 3\nM99\n";
    rig.run_ok("direct_calls", source).await;
    assert_eq!(rig.num("Total"), 5.0);
    assert_eq!(rig.prints("direct_calls"), vec!["A; B, C) (D robot0"]);
}

// ───────────────────────────── Devices ─────────────────────────────

#[tokio::test(start_paused = true)]
async fn explicit_device_and_psend_route_deterministically() {
    let rig = Rig::new();
    rig.gateway.on("", "", Reply::lines(&["P123.5"]));
    rig.run_ok(
        "route",
        "encoder1 M317\nM98 Psend(device2, \"M42 P1\", #IoReply, 1000)\n",
    )
    .await;
    assert_eq!(rig.sent(), vec!["encoder1:M317", "device2:M42 P1"]);
    assert_eq!(rig.text("IoReply"), "P123.5");
    assert_eq!(rig.text("Response"), "P123.5");
    let requests = rig.gateway.requests();
    assert_eq!(requests[0].timeout_ms, None);
    assert_eq!(requests[1].timeout_ms, Some(1000));
    for request in requests {
        assert_eq!(
            request.origin,
            CommandOrigin::Script {
                program: "route".to_string()
            }
        );
    }
}

#[tokio::test(start_paused = true)]
async fn select_device_routes_generic_commands() {
    let rig = Rig::new();
    rig.run_ok("select", "SELECT device3\nM42 P1\n").await;
    assert_eq!(rig.sent(), vec!["device3:M42 P1"]);
}

#[tokio::test(start_paused = true)]
async fn claim_resolves_owner_value_and_result_identifier() {
    let extension = FakeExtension::new(&["claimobject"], |_, _| Ok(VarValue::Null));
    let rig = Rig::with(vec![extension.clone()]);
    rig.run_ok(
        "claim",
        "#Owner = \"robot7\"\nM98 PclaimObject(0, #Target, #Owner, 0, 100, 0, 100, -1, 5000)\n",
    )
    .await;
    let calls = extension.calls();
    assert_eq!(calls.len(), 1);
    let args = &calls[0].2;
    assert_eq!(number(&args[0]), 0.0);
    assert_eq!(args[1], VarValue::Text("Target".into()));
    assert_eq!(args[2], VarValue::Text("robot7".into()));
    assert_eq!(number(&args[7]), -1.0);
    assert_eq!(number(&args[8]), 5000.0);
    // "None" (nothing to claim) leaves the result variable alone.
    assert!(!rig.has("Target"));
}

#[tokio::test(start_paused = true)]
async fn local_while_and_switch_stay_inside_function() {
    let rig = Rig::new();
    let source = "FUNCTION Sum(limit)\n\
                  \x20 LOCAL #i = 0\n\
                  \x20 LOCAL #sum = 0\n\
                  \x20 WHILE #i < #limit\n\
                  \x20   #sum = #sum + #i\n\
                  \x20   #i = #i + 1\n\
                  \x20 ENDWHILE\n\
                  \x20 SWITCH #sum\n\
                  \x20   CASE 3\n\
                  \x20     RETURN #sum\n\
                  \x20   DEFAULT\n\
                  \x20     RETURN -1\n\
                  \x20 ENDSWITCH\n\
                  ENDFUNCTION\n\
                  #Result = #Sum(3)\n";
    rig.run_ok("language", source).await;
    assert_eq!(rig.num("Result"), 3.0);
    assert!(!rig.has("i"));
    assert!(!rig.has("sum"));
    assert!(!rig.has("limit"));
}

#[tokio::test(start_paused = true)]
async fn device_error_faults_immediately() {
    let rows = [
        ("error: limit reached", "limit reached"),
        (
            "Unknown:DesiredPoint is outside the moving area!",
            "DesiredPoint",
        ),
        ("Delta:EStop Pressing!", "EStop"),
        ("Delta:Stop", "Delta:Stop"),
    ];
    for (response, expected) in rows {
        let rig = Rig::new();
        rig.gateway.on(
            "robot4",
            "",
            Reply::Fail(ErrorCode::DeviceRejected, response.to_string()),
        );
        let info = rig
            .run("error", "robot4 G01 X999\n#ShouldNotRun = 1\n")
            .await;
        // A command the device refuses is a failed program, not a faulted cell.
        assert_eq!(info.state, WorkerState::Failed);
        let error = info.error.expect("error");
        assert_eq!(error.code, "GSR1003");
        assert_eq!(error.line, 1);
        assert!(error.message.contains(expected), "{}", error.message);
        assert!(error.message.contains("robot4") && error.message.contains("G01 X999"));
        assert!(!rig.has("ShouldNotRun"));
        assert!(rig.cell.raised().is_empty());
    }
}

/// Legacy `robotInfoTimeoutStopsOnlyTheScript`. The old runtime timed the query itself and
/// only failed the script; here the device layer reports the timeout, which always faults.
#[tokio::test(start_paused = true)]
async fn robot_info_timeout_ends_the_script() {
    let rig = Rig::new();
    rig.gateway.on(
        "robot0",
        "ROBOTMODEL",
        Reply::FailAfter(
            Duration::from_millis(40),
            ErrorCode::Timeout,
            "ROBOTMODEL timed out after 40 ms".to_string(),
        ),
    );
    let info = rig
        .run(
            "robot_info",
            "M98 Psend(robot0, \"ROBOTMODEL\", #Reply, 40)\nrobot0 G01 Y10\n",
        )
        .await;
    assert_eq!(info.state, WorkerState::Faulted);
    assert_eq!(rig.sent(), vec!["robot0:ROBOTMODEL"]);
    assert_eq!(rig.gateway.requests()[0].timeout_ms, Some(40));
    assert!(info.error.expect("error").message.contains("timed out"));
    // A status query that hangs is not stopped again by the script.
    assert!(rig.gateway.stops().is_empty());

    rig.cell.reset();
    rig.run_ok("robot_info", "#After = 1\n").await;
    assert_eq!(rig.num("After"), 1.0);
}

#[tokio::test(start_paused = true)]
async fn robot_info_timeout_after_device_action_still_faults() {
    let rig = Rig::new();
    rig.gateway
        .on("robot0", "ROBOTMODEL", Reply::fail(ErrorCode::Timeout));
    let info = rig
        .run(
            "robot_info",
            "conveyor0 M311 100\nM98 Psend(robot0, \"ROBOTMODEL\", #Reply, 40)\n",
        )
        .await;
    assert_eq!(info.state, WorkerState::Faulted);
    assert_eq!(rig.sent().len(), 2);
}

/// Legacy `stopBetweenMovesKeepsMotorsEnabled`. The old runtime sent `M84` / `M311 0`
/// itself; here the device layer's priority stop does that for the device's model.
#[tokio::test(start_paused = true)]
async fn stop_between_moves_keeps_motors_enabled() {
    let rig = Rig::new();
    rig.start(
        "stop_moves",
        "robot0 G01 Y10\nM98 Pdelay(1000)\nrobot0 G01 Y0\n",
    )
    .expect("start");
    rig.wait_state("stop_moves", WorkerState::WaitingForTimer)
        .await;
    let stopped = rig.pool.stop("stop_moves").await.expect("stop");
    assert_eq!(stopped.state, WorkerState::Idle);
    assert_eq!(rig.sent().len(), 1);
    // The move was acknowledged: the robot is not stopped a second time.
    assert!(rig.gateway.stops().is_empty());

    rig.gateway.on("robot0", "G01 Y0", Reply::Hang);
    rig.start("stop_moves", "robot0 G01 Y0\n").expect("start");
    rig.wait_state("stop_moves", WorkerState::WaitingForDevice)
        .await;
    let stopped = rig.pool.stop("stop_moves").await.expect("stop");
    assert_eq!(stopped.state, WorkerState::Idle);
    assert_eq!(rig.gateway.stops(), vec!["robot0"]);

    rig.gateway.add_belt("conveyor0");
    // A conveyor keeps running after its acknowledgement: stopping the program stops it.
    rig.start("stop_moves", "conveyor0 M311 100\nM98 Pdelay(1000)\n")
        .expect("start");
    rig.wait_state("stop_moves", WorkerState::WaitingForTimer)
        .await;
    rig.pool.stop("stop_moves").await.expect("stop");
    assert_eq!(rig.gateway.stops(), vec!["robot0", "conveyor0"]);
    assert!(rig.cell.balanced());
}

#[tokio::test(start_paused = true)]
async fn unknown_m98_faults_without_sending_to_device() {
    let rig = Rig::new();
    let error = rig
        .start("unknown_macro", "M98 PcalimObject(0)\n")
        .expect_err("invalid");
    assert_eq!(error.code, ErrorCode::ScriptInvalid);
    assert!(error.message.contains("Undefined M98"), "{}", error.message);
    let info = rig.pool.get("unknown_macro").expect("worker");
    assert_eq!(info.state, WorkerState::Failed);
    assert_eq!(info.error.expect("diagnostic").code, "GS1702");
    assert!(rig.sent().is_empty());
    assert!(rig.cell.begins().is_empty());
}

#[tokio::test(start_paused = true)]
async fn wait_until_observes_runtime_variable() {
    let rig = Rig::new();
    rig.set_num("Vacuum.OK", 0.0);
    rig.start(
        "wait_success",
        "M98 PwaitUntil(#Vacuum.OK == 1, 500, 5, \"Vacuum not reached\")\n#PickConfirmed = 1\n",
    )
    .expect("start");
    rig.wait_state("wait_success", WorkerState::WaitingForCondition)
        .await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    rig.set_num("Vacuum.OK", 1.0);
    let info = rig.wait_done("wait_success").await;
    assert_eq!(info.state, WorkerState::Completed);
    assert_eq!(rig.num("PickConfirmed"), 1.0);
}

#[tokio::test(start_paused = true)]
async fn final_async_instruction_waits_for_completion() {
    let rows = [
        ("M98 Pdelay(100)", WorkerState::WaitingForTimer),
        ("device4 M42 P1", WorkerState::WaitingForDevice),
        (
            "M98 Psend(device4, \"M42 P1\", #Reply, 1000)",
            WorkerState::WaitingForDevice,
        ),
        (
            "M98 PwaitUntil(#Ready == 1, 1000, 5)",
            WorkerState::WaitingForCondition,
        ),
    ];
    for (source, waiting) in rows {
        let rig = Rig::new();
        rig.set_num("Ready", 0.0);
        rig.gateway.on("device4", "", Reply::after_ms(60));
        rig.start("last_async", source).expect("start");
        let info = rig.wait_state("last_async", waiting).await;
        assert!(info.state.is_active());
        tokio::time::sleep(Duration::from_millis(20)).await;
        let info = rig.pool.get("last_async").expect("worker");
        assert_eq!(info.state, waiting, "{source}");
        assert_eq!(info.finished_at, None);
        if waiting == WorkerState::WaitingForCondition {
            rig.set_num("Ready", 1.0);
        }
        let info = rig.wait_done("last_async").await;
        assert_eq!(info.state, WorkerState::Completed, "{source}");
        assert!(info.finished_at.is_some());
        let finals = rig
            .worker_events("last_async")
            .into_iter()
            .filter(|w| w.state == WorkerState::Completed)
            .count();
        assert_eq!(finals, 1, "{source}");
    }
}

#[tokio::test(start_paused = true)]
async fn windows_line_endings_resolve_subprograms() {
    let rig = Rig::new();
    let source = "#Counter = 0\r\n\
                  M98 P2000\r\n\
                  GOTO 100\r\n\
                  O2000\r\n\
                  #Counter = #Counter + 1\r\n\
                  M99\r\n\
                  N100 M98 Passert(#Counter == 1, \"CRLF subprogram failed\")\r\n";
    rig.run_ok("crlf_subprogram", source).await;
    assert_eq!(rig.num("Counter"), 1.0);
}

/// Legacy `waitUntilFaultsOnTimeout`: the wait ends the program with the given message.
#[tokio::test(start_paused = true)]
async fn wait_until_fails_on_timeout() {
    let rig = Rig::new();
    rig.set_num("Vacuum.OK", 0.0);
    let started = tokio::time::Instant::now();
    let error = rig
        .run_failed(
            "wait_timeout",
            "M98 PwaitUntil(#Vacuum.OK == 1, 30, 5, \"Vacuum timeout\")\n#After = 1\n",
        )
        .await;
    assert!(error.contains("Vacuum timeout"), "{error}");
    assert!(started.elapsed() >= Duration::from_millis(30));
    assert!(started.elapsed() < Duration::from_millis(60));
    assert!(!rig.has("After"));
    assert!(rig
        .states("wait_timeout")
        .contains(&WorkerState::WaitingForCondition));
}
