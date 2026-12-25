//! The analyzer test suite of the earlier Delta X Software, ported case by case.
//! Each test keeps the name of the case it was ported from.

use deltax_contract::{Diagnostic, Severity};
use deltax_gscript::analyze;

fn diagnostics(source: &str) -> Vec<Diagnostic> {
    analyze(source).diagnostics
}

fn codes(source: &str) -> Vec<String> {
    diagnostics(source).into_iter().map(|d| d.code).collect()
}

fn errors(source: &str) -> Vec<Diagnostic> {
    diagnostics(source)
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .collect()
}

fn warnings(source: &str) -> Vec<Diagnostic> {
    diagnostics(source)
        .into_iter()
        .filter(|d| d.severity == Severity::Warning)
        .collect()
}

#[track_caller]
fn assert_valid(source: &str) {
    let result = analyze(source);
    let found = errors(source);
    assert!(found.is_empty(), "unexpected errors {found:?}\n{source}");
    assert!(result.ok);
}

#[track_caller]
fn assert_invalid(source: &str) {
    let result = analyze(source);
    assert!(!errors(source).is_empty(), "expected an error\n{source}");
    assert!(!result.ok);
}

#[track_caller]
fn assert_has(source: &str, expected: &[&str]) {
    let found = codes(source);
    for code in expected {
        assert!(
            found.iter().any(|c| c == code),
            "missing {code} in {found:?}\n{source}"
        );
    }
}

#[test]
fn accepts_structured_tracking_program() {
    let source = r#"
N10 SELECT robot0
N20 #Owner = "robot0"
N30 M98 PcaptureAndDetect(0)
N40 M98 PclaimObject(0, #Target, #Owner, 0, 300, -100, 100, -1, 5000)
N50 IF [#Target.Found == 1] THEN
N60   G01 X[#Target.X] Y[#Target.Y] Z-120 F500
N70   M98 PcompleteObject(0, #Target.UID, #Owner)
N80 ELSE
N90   M98 Pdelay(20)
N100 ENDIF
N110 GOTO 30
"#;
    assert_valid(source);
}

#[test]
fn accepts_legacy_inline_if() {
    assert_valid(
        "N10 #Counter = 0\nN20 #Counter = #Counter + 1\nN30 IF [#Counter < 5] THEN GOTO 20\n",
    );
}

#[test]
fn accepts_plain_block_condition_used_by_bundled_scripts() {
    assert_valid(
        "SELECT robot0\n\
         LABEL LOOP\n\
         M98 PclaimObject(0,#Target,robot0,-180,180,300,450,0,30000)\n\
         IF #Target.Found == 1\n\
         \x20 M98 PcompleteObject(0,#Target.UID,robot0)\n\
         ELIF #Target.Busy == 1 THEN\n\
         \x20 M98 Pdelay(20)\n\
         ELSE\n\
         \x20 M98 Pdelay(10)\n\
         ENDIF\n\
         JUMP LOOP\n",
    );
}

#[test]
fn detects_unclosed_and_unexpected_blocks() {
    let source = "N10 ENDIF\nN20 FOR #i = 0 TO 3 STEP 1\nN30 G01 X#i\n";
    assert_invalid(source);
    assert_has(source, &["GS1205", "GS1004"]);
}

#[test]
fn detects_duplicate_and_missing_targets() {
    assert_has(
        "N10 LABEL retry\nN20 LABEL retry\nN30 JUMP missing\nN40 GOTO 999\n",
        &["GS1502", "GS1504", "GS1602"],
    );
}

#[test]
fn validates_tracking_command_arity() {
    let found = errors("N10 M98 PclaimObject(0, #Target)\nN20 M98 PcompleteObject(0, 12)\n");
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[0].code, "GS1910");
    assert_eq!(found[1].code, "GS1911");
}

#[test]
fn validates_delay_arity() {
    let found = errors("M98 Pdelay()\nM98 Pdelay(10,20)\n");
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().all(|d| d.code == "GS1912"));
    assert_valid("M98 Pdelay(#CycleDelay)\n");
}

#[test]
fn warns_about_bypassing_claim_protocol() {
    let source = "N10 #Objects.0.IsPicked = 1\n";
    assert_valid(source);
    let found = warnings(source);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(diagnostics(source)[0].code, "GS2901");
}

#[test]
fn ignores_delimiters_and_comments_inside_strings() {
    assert_valid("N10 #Message = \"text ; [ ( still text\" ; real comment ]\n");
}

#[test]
fn accepts_structured_control_flow_and_device_api() {
    assert_valid(
        "FUNCTION classify(limit)\n\
         \x20 LOCAL #i = 0\n\
         \x20 WHILE #i < #limit\n\
         \x20   #i = #i + 1\n\
         \x20   CONTINUE\n\
         \x20 ENDWHILE\n\
         \x20 SWITCH #i\n\
         \x20   CASE 3\n\
         \x20     RETURN 1\n\
         \x20   DEFAULT\n\
         \x20     RETURN 0\n\
         \x20 ENDSWITCH\n\
         ENDFUNCTION\n\
         SELECT device0\n\
         #SafeZ = -200\n\
         #PickZ = -300\n\
         M98 Psend(encoder0, \"M317\", #EncoderReply, 1000)\n\
         M98 PwaitUntil(#Vacuum.OK == 1, 500, 10, \"Vacuum timeout\")\n\
         M98 Passert(#SafeZ > #PickZ, \"Unsafe Z configuration\")\n",
    );
}

#[test]
fn rejects_invalid_control_flow_and_device_api() {
    assert_has(
        "LOCAL #outside = 1\nBREAK\nWHILE\nENDSWITCH\nM98 Psend(robot0)\nM98 PwaitUntil(#Ready)\nM98 Passert()\n",
        &[
            "GS1410", "GS1312", "GS1310", "GS1326", "GS1913", "GS1916", "GS1914",
        ],
    );
}

#[test]
fn validates_m98_targets_and_explicit_devices() {
    assert_valid("M98 P2000\nO2000\nM99\nrobot0 G0 X0\n");
    assert_has("M98 PcalimObject(0)\nrobotX G0 X0\n", &["GS1702", "GS1802"]);
}

#[test]
fn rejects_scope_crossing_transfers() {
    let rows = [
        (
            "jump into loop",
            "JUMP INNER\nFOR #i = 1 TO 2\nLABEL INNER\n#Count = 1\nENDFOR\n",
        ),
        (
            "jump out of loop",
            "LABEL OUTER\nFOR #i = 1 TO 2\nJUMP OUTER\nENDFOR\n",
        ),
        (
            "inline jump into while",
            "IF 1 THEN JUMP INNER\nWHILE 1\nLABEL INNER\nBREAK\nENDWHILE\n",
        ),
        (
            "goto into function",
            "N10 IF 1 THEN GOTO 30\nN20 FUNCTION F()\nN30 RETURN 1\nN40 ENDFUNCTION\n",
        ),
        (
            "jump out of function",
            "LABEL MAIN\nFUNCTION F()\nJUMP MAIN\nENDFUNCTION\n",
        ),
        (
            "jump between if branches",
            "IF 1\nJUMP OTHER\nELSE\nLABEL OTHER\nENDIF\n",
        ),
        (
            "jump between switch cases",
            "SWITCH 1\nCASE 1\nJUMP OTHER\nCASE 2\nLABEL OTHER\nENDSWITCH\n",
        ),
        (
            "goto into subprogram",
            "N10 GOTO 30\nN20 O2000\nN30 #X = 1\nN40 M99\n",
        ),
        (
            "jump out of subprogram",
            "LABEL MAIN\nM98 P2000\nO2000\nJUMP MAIN\nM99\n",
        ),
    ];
    for (name, source) in rows {
        assert!(
            codes(source).iter().any(|c| c == "GS1603"),
            "{name}: {:?}",
            codes(source)
        );
    }
}

#[test]
fn accepts_same_scope_transfers_and_legacy_calls() {
    assert_valid(
        "N10 LABEL OUTER\n\
         N20 IF 1 THEN GOTO 10\n\
         N30 M98 P2000\n\
         N40 O2000\n\
         N50 LABEL SUB_LOOP\n\
         N60 IF 0 THEN JUMP SUB_LOOP\n\
         N70 M99\n\
         N80 FOR #i = 1 TO 2\n\
         N90 LABEL SAME_LOOP\n\
         N100 IF 0 THEN GOTO 90\n\
         N110 ENDFOR\n\
         N120 FUNCTION F()\n\
         N130 LABEL SAME_FUNCTION\n\
         N140 IF 0 THEN JUMP SAME_FUNCTION\n\
         N150 RETURN 1\n\
         N160 ENDFUNCTION\n\
         N170 JUMP OUTER\n",
    );
}

#[test]
fn quoted_commands_are_data() {
    let source = "#Message = \"M98 Pdelay() M98 Psend() .IsPicked\"\n\
                  M98 PlogMessage(\"M98 PclaimObject()\")\n\
                  IF #Tag == \"THEN quoted text\"\n\
                  #Result = 1\n\
                  ENDIF\n";
    assert_valid(source);
    assert!(warnings(source).is_empty(), "{:?}", warnings(source));
}

/// The primitive catalog, as the reference publishes it, drives validation.
#[test]
fn primitive_catalog_drives_validation_and_editor() {
    let primitives: Vec<_> = deltax_gscript::reference()
        .into_iter()
        .filter(|item| item.category == deltax_contract::ReferenceCategory::Primitive)
        .collect();
    assert_eq!(primitives.len(), 26);
    for primitive in primitives {
        // `M98 Pname(a, b[, c])`: required and optional parameter counts from the signature.
        let signature = primitive.signature.clone();
        let completion = signature.split('(').next().unwrap_or("").to_string();
        let parameters = signature.split_once('(').map(|(_, p)| p).unwrap_or("");
        let required = parameters
            .split('[')
            .next()
            .unwrap_or("")
            .trim_end_matches(')')
            .split(',')
            .filter(|p| !p.trim().is_empty())
            .count();
        let maximum = parameters
            .replace(['[', ']', ')'], "")
            .split(',')
            .filter(|p| !p.trim().is_empty())
            .count();
        let call = |count: usize| format!("{completion}({})\n", vec!["0"; count].join(", "));
        assert_valid(&call(required));
        assert_invalid(&call(maximum + 1));
    }
    assert_invalid("m98 p_wait_until(1)\n");
    assert_invalid("M98 send(robot0,,)\n");
    assert_invalid("M98 PupdateTracking0(1,2)\n");
    assert_valid("M98 pauseCamera\nM98 PclearObjects LegacyList\n");
}

#[test]
fn rejects_inline_invalid_commands_and_function_loop_escape() {
    for source in [
        "IF 1 THEN JUMP MISSING",
        "IF 1 THEN M98 Punknown()",
        "IF 1 THEN M98 Psend(robot0)",
        "IF 1 THEN SELECT robotX",
        "IF 1 THEN robotX G0 X0",
        "IF 1 THEN CONTINUE",
        "FOR #i = 1 TO 2\nFUNCTION F()\nBREAK\nENDFUNCTION\nENDFOR\n",
    ] {
        assert_invalid(source);
    }
}

#[test]
fn validates_direct_calls_and_offers_signature_help() {
    assert_valid(
        "N10 IF [1] THEN logMessage(\"A; B, C) (D\")\n\
         N20 CaptureCamera()\n\
         N30 OpenValve(2)\n\
         N40 PickPart()\n\
         FUNCTION OpenValve(value)\n\
         RETURN #value\n\
         ENDFUNCTION\n\
         OPickPart\n\
         M99\n",
    );
    assert_invalid("IF 1 THEN missingFunction()");
    assert_has("IF 1 THEN missingFunction()", &["GS1922"]);
    assert_invalid("delay()");
    assert_invalid("delay(1) \"unexpected\"");
    assert_has("delay(1) \"unexpected\"", &["GS1921"]);
    assert_invalid("delay(1");
    assert_invalid("PickPart(1)\nOPickPart\nM99\n");
    assert_has("PickPart(1)\nOPickPart\nM99\n", &["GS1923"]);
}

#[test]
fn subprogram_boundary_ignores_early_returns() {
    assert_valid(
        "M98 P2000\nO2000\nIF 1 THEN M99\nFOR #i = 1 TO 2\nWHILE 1\nIF 1\nSWITCH #i\nCASE 1\nM99\nENDSWITCH\nENDIF\nENDWHILE\nENDFOR\nN100 M99 ; definition boundary\n#Done = 1\n",
    );
}

#[test]
fn early_return_does_not_end_subprogram_jump_scope() {
    assert_has(
        "JUMP INSIDE\nO2000\nIF 1\nM99\nENDIF\nLABEL INSIDE\nM99\n",
        &["GS1603"],
    );
}

#[test]
fn requires_final_top_level_subprogram_return() {
    assert_has("M98 P2000\nO2000\nIF 1\nM99\nENDIF\n", &["GS1704"]);
    let found = errors("Omissing\n#X = 1\nOother\nM99\n");
    assert!(
        found.iter().any(|d| d.code == "GS1704" && d.line == 1),
        "{found:?}"
    );
}

// ───────────── Not in the legacy suite: codes, positions and robustness ─────────────

/// A mistake for each code of the program's structure.
const STRUCTURAL: &[(&str, &str)] = &[
    ("G01 X(1\n", "GS1001"),
    ("G01 X1)\n", "GS1002"),
    ("#A = \"open\n", "GS1003"),
    ("IF 1\n", "GS1004"),
    ("N10 G01\nN10 G02\n", "GS1101"),
    ("IF\nENDIF\n", "GS1201"),
    ("ELSE\n", "GS1202"),
    ("IF 1\nELSE\nELSE\nENDIF\n", "GS1203"),
    ("IF 1\nELSE\nELIF 2\nENDIF\n", "GS1204"),
    ("ENDIF\n", "GS1205"),
    ("IF 1\nELIF\nENDIF\n", "GS1206"),
    ("FOR #i\nENDFOR\n", "GS1301"),
    ("ENDFOR\n", "GS1302"),
    ("WHILE\nENDWHILE\n", "GS1310"),
    ("ENDWHILE\n", "GS1311"),
    ("BREAK\n", "GS1312"),
    ("SWITCH\nENDSWITCH\n", "GS1320"),
    ("CASE 1\n", "GS1321"),
    ("SWITCH 1\nCASE\nENDSWITCH\n", "GS1322"),
    ("SWITCH 1\nDEFAULT\nCASE 1\nENDSWITCH\n", "GS1323"),
    ("DEFAULT\n", "GS1324"),
    ("SWITCH 1\nDEFAULT\nDEFAULT\nENDSWITCH\n", "GS1325"),
    ("ENDSWITCH\n", "GS1326"),
    ("FUNCTION 1x()\nENDFUNCTION\n", "GS1401"),
    (
        "FUNCTION F()\nENDFUNCTION\nFUNCTION f()\nENDFUNCTION\n",
        "GS1402",
    ),
    (
        "FUNCTION F()\nFUNCTION G()\nENDFUNCTION\nENDFUNCTION\n",
        "GS1403",
    ),
    ("ENDFUNCTION\n", "GS1404"),
    ("LOCAL #a = 1\n", "GS1410"),
    ("FUNCTION F()\nLOCAL #a.b = 1\nENDFUNCTION\n", "GS1411"),
    ("LABEL 1\n", "GS1501"),
    ("LABEL A\nLABEL a\n", "GS1502"),
    ("JUMP\n", "GS1503"),
    ("JUMP NOWHERE\n", "GS1504"),
    ("GOTO start\n", "GS1601"),
    ("GOTO 5\n", "GS1602"),
    ("O100\nM99\nO100\nM99\n", "GS1701"),
    ("M98 P300\n", "GS1702"),
    ("M98\n", "GS1703"),
    ("O100\nG01 X1\n", "GS1704"),
    ("SELECT robot\n", "GS1801"),
    ("robot G01 X1\n", "GS1802"),
    ("#A =\n", "GS1901"),
];

#[test]
fn every_structural_code_is_reported_for_its_mistake() {
    for (source, code) in STRUCTURAL {
        let found = errors(source);
        assert!(
            found.iter().any(|d| d.code == *code),
            "{code} not reported for {source:?}: {found:?}"
        );
    }
}

/// Not a legacy case: a line may chain a bounded number of `IF ... THEN`.
#[test]
fn inline_if_chains_are_limited() {
    let chain = |count: usize| format!("{}#A = 1\n", "IF 1 THEN ".repeat(count));
    for count in [1, 2, 8] {
        assert!(analyze(&chain(count)).ok, "{count}");
    }
    for count in [9, 10, 500] {
        let found = errors(&chain(count));
        assert_eq!(found.len(), 1, "{count}: {found:?}");
        assert_eq!(found[0].code, "GS1207");
        assert_eq!((found[0].line, found[0].column), (1, 1));
    }
    // The limit counts one line only.
    let source = format!("{}#B = 1\n", chain(8).repeat(3));
    assert!(analyze(&source).ok);
    assert_eq!(codes(&format!("N10 {}", chain(9))), vec!["GS1207"]);
}

/// What runs, but is worth a word.
const WARNED: &[(&str, &str)] = &[
    ("", "GS2001"),
    ("; only a comment\n", "GS2001"),
    ("N20 G01 X1\nN10 G01 X2\n", "GS2101"),
    ("#Objects.1.IsPicked = 1\n", "GS2901"),
    ("M98 PsyncConveyor\n", "GS2902"),
    ("M98 PcaptureAndDetect(0)\n", "GS2903"),
    ("#N = #cloudPointGetCount()\n", "GS2903"),
    ("#A = #GetObjectInArea(0, X_MIN=-1, X_MAX=1)\n", "GS2903"),
];

#[test]
fn warnings_do_not_block_a_program() {
    for (source, code) in WARNED {
        let result = analyze(source);
        assert!(
            result.ok,
            "{source:?} must stay valid: {:?}",
            result.diagnostics
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == *code && d.severity == Severity::Warning),
            "{code} not reported for {source:?}: {:?}",
            result.diagnostics
        );
    }
    // One warning per missing primitive, not one per use.
    let repeated = "M98 PcaptureAndDetect(0)\nM98 PcaptureAndDetect(0)\nM98 PpauseCamera\n";
    let found = warnings(repeated);
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn diagnostics_carry_one_based_positions_in_order() {
    let found = diagnostics("G01 X1\n   N20 ENDIF\n\nG01 (\n");
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!((found[0].line, found[0].column), (2, 8));
    assert_eq!(found[0].code, "GS1205");
    assert_eq!((found[1].line, found[1].column), (4, 5));
    assert_eq!(found[1].code, "GS1001");
    for diagnostic in &found {
        assert!(diagnostic.message.ends_with('.'));
    }
    // Windows and old Mac line endings count lines the same way.
    let found = diagnostics("G01 X1\r\nENDIF\rENDFOR\r\n");
    assert_eq!(found.iter().map(|d| d.line).collect::<Vec<_>>(), vec![2, 3]);
}

/// Random input never makes the analyzer panic.
#[test]
fn random_bytes_never_panic() {
    // Small deterministic generator: no dependency, same input on every run.
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let fragments: &[&str] = &[
        "IF",
        "THEN",
        "ELIF",
        "ELSE",
        "ENDIF",
        "FOR",
        "EACH",
        "IN",
        "TO",
        "STEP",
        "ENDFOR",
        "WHILE",
        "ENDWHILE",
        "BREAK",
        "CONTINUE",
        "SWITCH",
        "CASE",
        "DEFAULT",
        "ENDSWITCH",
        "FUNCTION",
        "ENDFUNCTION",
        "RETURN",
        "LOCAL",
        "LABEL",
        "JUMP",
        "GOTO",
        "SELECT",
        "SYNC",
        "M98",
        "M99",
        "N10",
        "O2000",
        "#A",
        "=",
        "==",
        "(",
        ")",
        "[",
        "]",
        "\"",
        "'",
        ";",
        ",",
        " ",
        "\n",
        "\r",
        "\t",
        "robot0",
        "robotX",
        "G01",
        "X-5",
        "Pdelay",
        "PlogMessage",
        "é",
        "漢",
        "\u{feff}",
        "\u{0}",
        "1e999",
        "-",
        "+",
        ".",
        "delay(",
        "ſ",
        "K",
    ];
    for round in 0..3000u32 {
        let mut bytes = Vec::new();
        let length = (next() % 200) as usize;
        if round % 2 == 0 {
            for _ in 0..length {
                bytes.push((next() & 0xFF) as u8);
            }
        } else {
            for _ in 0..length / 3 {
                let fragment = fragments[(next() % fragments.len() as u64) as usize];
                bytes.extend_from_slice(fragment.as_bytes());
            }
        }
        let source = String::from_utf8_lossy(&bytes);
        let result = analyze(&source);
        assert_eq!(
            result.ok,
            !result
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Error)
        );
        for diagnostic in &result.diagnostics {
            assert!(diagnostic.line >= 1 && diagnostic.column >= 1);
            assert!(diagnostic.code.starts_with("GS"));
        }
    }
    // Pathological shapes.
    let deep = format!("#A = {}1{}\n", "(".repeat(20_000), ")".repeat(20_000));
    let _ = analyze(&deep);
    let long = "IF 1 THEN ".repeat(5_000);
    assert_eq!(codes(&long), vec!["GS1207"]);
    let wide = "N1 G01 X1\n".repeat(20_000);
    assert!(analyze(&wide).diagnostics.len() >= 19_999);
}

/// The codes the two tables above do not reach.
const OTHERS: &[(&str, &str)] = &[
    ("IF 1 THEN IF 1 THEN IF 1 THEN IF 1 THEN IF 1 THEN IF 1 THEN IF 1 THEN IF 1 THEN IF 1 THEN #A = 1\n", "GS1207"),
    ("FUNCTION F(x)\nRETURN 1\nENDFUNCTION\n#A = #F(1) + 1\n", "GS1412"),
    ("FUNCTION F(x)\nRETURN 1\nENDFUNCTION\nF(1, 2)\n", "GS1413"),
    ("IF 1\nLABEL In\nENDIF\nJUMP In\n", "GS1603"),
    ("Work(1\n", "GS1921"),
    ("Work(1)\n", "GS1922"),
    ("PickPart(1)\nOPickPart\nM99\n", "GS1923"),
];

/// The app shows these sentences in Vietnamese (`src/i18n/diagnosticsVi.ts`). It picks the names
/// and numbers out of the English ones, so a changed wording must reach its test:
/// `UPDATE_FIXTURES=1 cargo test -p deltax-gscript --test analyzer_legacy` writes the list again.
#[test]
fn the_app_knows_every_message() {
    let mut lines = std::collections::BTreeSet::new();
    let mut add = |source: &str| {
        for d in diagnostics(source) {
            lines.insert(format!("{}\t{}", d.code, d.message));
        }
    };
    for (source, code) in STRUCTURAL.iter().chain(WARNED).chain(OTHERS) {
        assert_has(source, &[code]);
        add(source);
    }
    // One argument too many for each built-in command.
    for item in deltax_gscript::reference() {
        if item.category == deltax_contract::ReferenceCategory::Primitive {
            let name = item.signature.split('(').next().unwrap_or("");
            add(&format!("{name}({})\n", ["0"; 20].join(", ")));
        }
    }
    let told: Vec<&str> = lines.iter().filter_map(|l| l.split('\t').next()).collect();
    for source in [
        include_str!("../src/analyzer.rs"),
        include_str!("../src/syntax.rs"),
    ] {
        for (at, _) in source.match_indices("\"GS") {
            let code = &source[at + 1..at + 7];
            assert!(told.contains(&code), "no program here gets {code}");
        }
    }
    let text = lines.into_iter().collect::<Vec<_>>().join("\n") + "\n";
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/gscript/diagnostics.txt"
    );
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        std::fs::write(path, &text).unwrap();
    }
    let known = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    assert_eq!(
        known, text,
        "run with UPDATE_FIXTURES=1, then src/i18n/diagnosticsVi.ts"
    );
}
