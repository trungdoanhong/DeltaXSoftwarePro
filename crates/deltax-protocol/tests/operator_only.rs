//! Lines that rewrite what a device stores or how it is reached are the operator's: AI
//! clients and programs are refused, the operator's console and the app itself are not
//! (device reference, "Dangerous commands").

mod common;

use common::Rig;
use deltax_contract::{CommandOrigin, ErrorCode};

const NOT_THE_OPERATOR: [CommandOrigin; 2] = [CommandOrigin::Mcp, CommandOrigin::Api];

fn script() -> CommandOrigin {
    CommandOrigin::Script {
        program: "main".into(),
    }
}

/// (profile, line) pairs the profiles mark `operator_only`.
const OPERATOR_ONLY: &[(&str, &str)] = &[
    ("delta-x-2", "M500"),
    ("delta-x-2", "M501"),
    ("delta-x-2", "M502"),
    ("delta-x-2", "SSID:workshop"),
    ("delta-x-2", "PSWD:secret"),
    ("delta-x-2", "FEEDBACK:Done"),
    ("delta-x-3", "M500"),
    ("delta-x-3", "m501"),
    ("delta-x-3", "M502"),
    ("delta-x-3", "M43 P1 S115200"),
    ("delta-x-3", "M50 P1"),
    ("delta-x-3", "M53 192 168 1 100"),
    ("delta-x-3", "M60 A-90 B90"),
    ("delta-x-3", "FEEDBACK:Done"),
    ("x-conveyor", "M389 1"),
    ("x-conveyor", "M391 192 168 1 50"),
    ("x-conveyor", "M396"),
    ("x-conveyor", "M399"),
    ("x-encoder", "M396"),
];

#[test]
fn ai_clients_and_programs_cannot_send_stored_settings_or_network_lines() {
    for (profile, line) in OPERATOR_ONLY {
        let rig = Rig::new(profile);
        for origin in NOT_THE_OPERATOR.iter().cloned().chain([script()]) {
            match rig.raw_from(line, &origin) {
                Ok(out) => panic!("{profile}: {line:?} from {origin:?} went out as {out:?}"),
                Err(error) => {
                    assert_eq!(error.code, ErrorCode::ConfirmRequired, "{profile} {line}");
                    assert!(error.message.contains("operator"), "{}", error.message);
                }
            }
        }
    }
}

#[test]
fn the_operator_and_the_app_itself_still_can() {
    for (profile, line) in OPERATOR_ONLY {
        let rig = Rig::new(profile);
        for origin in [CommandOrigin::Manual, CommandOrigin::System] {
            let refused = rig
                .raw_from(line, &origin)
                .err()
                .filter(|e| e.code == ErrorCode::ConfirmRequired);
            assert!(
                refused.is_none(),
                "{profile}: {line:?} from {origin:?}: {refused:?}"
            );
        }
    }
}

#[test]
fn everyday_lines_are_not_held_back() {
    let cases: &[(&str, &str)] = &[
        ("delta-x-3", "Position"),
        ("delta-x-3", "M220 I0"),
        ("delta-x-3", "M206 X0 Y0 Z0"),
        ("delta-x-2", "IP"),
        ("x-conveyor", "M310 1"),
        ("x-conveyor", "M313 100"),
        ("x-conveyor", "M397"),
        ("slider-x", "M320"),
        ("generic", "M500"),
    ];
    for (profile, line) in cases {
        let rig = Rig::new(profile);
        for origin in NOT_THE_OPERATOR.iter().cloned().chain([script()]) {
            let refused = rig
                .raw_from(line, &origin)
                .err()
                .filter(|e| e.code == ErrorCode::ConfirmRequired);
            assert!(
                refused.is_none(),
                "{profile}: {line:?} from {origin:?}: {refused:?}"
            );
        }
    }
}
