//! The one table of who may do what (`deltax_core::policy`): complete, and saying what it says
//! on purpose. A command added to the frontend contract, or a method added to the engine,
//! fails here until someone decides who may use it.

use deltax_core::policy::{self, Ai, Caller, Need, PLUGIN_CALLS, RULES};
use deltax_core::{DeviceGrant, ErrorCode, Role};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Invoke names shared with the desktop or specific to a browser session.
fn contract_names() -> BTreeSet<String> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/api/commands.ts");
    let mut text = std::fs::read_to_string(path).expect("src/api/commands.ts");
    // The browser also has session-specific calls, unavailable to Tauri.
    text.push_str(include_str!("../../../src/api/remote.ts"));
    let mut names = BTreeSet::new();
    // Pendant-only calls are declared by its C client, not the web UI.
    let header = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/elbot-pendant/main/control.h"
    ))
    .unwrap();
    for line in header.lines().filter(|s| s.starts_with("#define PENDANT_")) {
        names.insert(line.split('"').nth(1).unwrap().to_owned());
    }
    let mut rest = text.as_str();
    while let Some(at) = rest.find("invoke") {
        rest = &rest[at + "invoke".len()..];
        // `invoke("name"`, `invoke<T>("name"`.
        let Some(open) = rest.find('(') else { break };
        if !rest[..open].chars().all(|c| c != '\n' && c != ';') {
            continue;
        }
        let after = rest[open + 1..].trim_start();
        if let Some(quoted) = after.strip_prefix('"') {
            if let Some(end) = quoted.find('"') {
                names.insert(quoted[..end].to_string());
            }
        }
    }
    names
}

#[test]
fn every_command_has_one_row() {
    let names = contract_names();
    assert!(names.len() > 100, "commands.ts was not read: {names:?}");
    let mut rows = BTreeSet::new();
    let mut last = "";
    for rule in RULES {
        assert!(last < rule.command, "{} is out of order", rule.command);
        last = rule.command;
        rows.insert(rule.command.to_string());
    }
    assert!(rows.remove("device_action/home"));
    let missing: Vec<_> = names.difference(&rows).collect();
    assert!(
        missing.is_empty(),
        "commands without a row in policy.rs (say who may call them): {missing:?}"
    );
    let stale: Vec<_> = rows.difference(&names).collect();
    assert!(stale.is_empty(), "rows of no command: {stale:?}");
}

/// What the operator of every paired phone can do. A change here: look twice.
#[test]
fn what_an_operator_may_do_is_a_short_list() {
    let may: Vec<_> = RULES
        .iter()
        .filter(|r| r.person == Need::Operate)
        .map(|r| r.command)
        .collect();
    assert_eq!(
        may,
        [
            "cell_recover_device",
            "cell_reset_fault",
            "connect_project_devices",
            "device_action/home",
            "follow_stop",
            "jog_stop",
            "operator_run",
            "operator_select_product",
            "operator_set_value",
            "operator_stop",
            "stop_all",
            "stop_all_programs",
            "stop_device",
            "stop_program",
        ]
    );
    let phone = Caller::Paired {
        role: Role::Operator,
        grants: &[],
    };
    for name in [
        "run_program",
        "device_action",
        "send_command",
        "set_var",
        "save_program",
        "jog_start",
        "set_program_check",
        "remote_set_grants",
        "review_elbot_home",
        "reset_elbot_drive",
    ] {
        let refused = policy::may(&phone, name).unwrap_err();
        assert_eq!(refused.code, ErrorCode::PermissionDenied, "{name}");
    }
}

/// Stopping is never refused, to anybody, at any door.
#[test]
fn everybody_may_stop() {
    let callers = [
        Caller::Window(Role::Operator),
        Caller::Paired {
            role: Role::Operator,
            grants: &[],
        },
        Caller::Ai { allowed: false },
    ];
    for caller in &callers {
        for name in ["stop_all", "stop_device", "stop_program"] {
            assert!(policy::may(caller, name).is_ok(), "{name} by {caller:?}");
        }
    }
    for name in [
        "jog_stop",
        "follow_stop",
        "operator_stop",
        "stop_all_programs",
    ] {
        assert!(policy::may(&callers[1], name).is_ok(), "{name}");
    }
}

#[test]
fn a_right_opens_only_its_calls() {
    use DeviceGrant::*;
    let calls = [
        ("pendant_step", Jog),
        ("pendant_output", Outputs),
        ("pendant_read_mode", Outputs),
        ("pendant_hold_motors", Motors),
        ("pendant_teach", Teach),
        ("pendant_connect", Link),
        ("pendant_disconnect", Link),
        ("pendant_run", Programs),
        ("pendant_dry_run", Programs),
        ("pendant_finish", Programs),
    ];
    for role in [Role::Operator, Role::Engineer] {
        for held in [Jog, Outputs, Motors, Teach, Link, Programs] {
            let caller = Caller::Paired {
                role,
                grants: &[Jog, held],
            };
            for (name, needs) in calls {
                assert_eq!(
                    policy::may(&caller, name).is_ok(),
                    needs == Jog || needs == held,
                    "{name} with {held:?} as {role:?}"
                );
            }
            // A right does nothing without Jog.
            let alone = Caller::Paired {
                role,
                grants: &[held],
            };
            for (name, needs) in calls {
                assert_eq!(
                    policy::may(&alone, name).is_ok(),
                    held == Jog && needs == Jog,
                    "{name} with only {held:?}"
                );
            }
        }
        let none = Caller::Paired { role, grants: &[] };
        for (name, _) in calls {
            assert!(policy::may(&none, name).is_err(), "{name} without rights");
        }
        let jog = Caller::Paired {
            role,
            grants: &[Jog],
        };
        assert!(policy::may(&jog, "jog_start").is_ok());
        assert_eq!(
            policy::may(&jog, "pendant_release").is_ok(),
            role == Role::Engineer
        );
    }
}

/// An AI client never changes who may do what, never opens another project and never says that
/// the cell is safe, whatever "Allow AI control" says.
#[test]
fn what_an_ai_client_may_never_do() {
    for rule in RULES {
        let name = rule.command;
        let guarded = ["mcp_", "remote_", "access_", "plugin_", "pendant_"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
            || [
                "cell_reset_fault",
                "set_settings",
                "set_line_settings",
                "open_project",
                "new_project",
                "set_program_check",
                "set_operator_pin",
                "vision_allow_detector",
            ]
            .contains(&name);
        if guarded {
            assert_eq!(rule.ai, Ai::Never, "{name}");
            let refused = policy::may(&Caller::Ai { allowed: true }, name).unwrap_err();
            assert_eq!(refused.code, ErrorCode::ConfirmRequired, "{name}");
        }
        // What an AI may do unasked changes nothing, or stops.
        if rule.ai == Ai::Stop {
            assert!(name.starts_with("stop_"), "{name}");
        }
    }
    let locked = policy::may(&Caller::Ai { allowed: false }, "run_program").unwrap_err();
    assert_eq!(locked.code, ErrorCode::ControlDisabled);
    assert!(policy::may(&Caller::Ai { allowed: true }, "run_program").is_ok());
}

#[test]
fn a_command_nobody_decided_about_is_refused_everywhere() {
    for caller in [
        Caller::Window(Role::Engineer),
        Caller::Paired {
            role: Role::Engineer,
            grants: &[],
        },
        Caller::Ai { allowed: true },
    ] {
        let refused = policy::may(&caller, "no_such_call").unwrap_err();
        assert_eq!(refused.code, ErrorCode::NotFound);
    }
}

/// The browser mock and the stand-in app of the plugin starter check a page's calls from
/// `calls.ts`: the same calls, with the same permissions.
#[test]
fn plugin_calls_are_those_of_calls_ts() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src/features/plugins/calls.ts"
    );
    let text = std::fs::read_to_string(path).unwrap();
    for (call, permissions) in PLUGIN_CALLS {
        let line = text
            .lines()
            .find(|l| l.trim().starts_with(&format!("\"{call}\":")))
            .unwrap_or_else(|| panic!("{call} is not in calls.ts"));
        let written: Vec<&str> = line.split('"').skip(3).step_by(2).collect();
        let wanted: Vec<&str> = permissions.iter().map(|p| p.as_str()).collect();
        assert_eq!(written, wanted, "{line}");
        assert_eq!(wanted.is_empty(), line.contains("null"), "{line}");
    }
    let listed = text
        .lines()
        .filter(|l| l.starts_with("  \"") && l.contains("\":"))
        .count();
    assert_eq!(listed, PLUGIN_CALLS.len(), "calls.ts lists other calls");
}

/// Public engine methods without a caller, and why that is right. Everything else takes the
/// `CommandOrigin` of whoever asks.
const NO_CALLER: &[(&str, &[&str])] = &[
    (
        "they only read",
        &[
            "access_has_password",
            "app_info",
            "cell_layout",
            "cell_state",
            "command_status",
            "control_allowed",
            "dry_run",
            "file_problems",
            "get_device",
            "get_layout",
            "get_program",
            "get_settings",
            "get_var",
            "gscript_reference",
            "gscript_validate",
            "has_motion_lease",
            "jog_readout",
            "line_setup",
            "line_status",
            "list_devices",
            "list_ports",
            "list_profiles",
            "list_programs",
            "list_vars",
            "list_workers",
            "log_query",
            "mcp_status",
            "operator_setup",
            "phone_cameras",
            "phone_pose",
            "phone_sheet_svg",
            "plugin_developer_mode",
            "plugin_inspect",
            "plugin_list",
            "plugin_may_control",
            "plugin_page",
            "plugin_store",
            "plugin_store_check",
            "plugin_store_inspect",
            "practice_world",
            "production_find_parts",
            "production_picture",
            "production_report",
            "production_setup",
            "project_info",
            "project_start_list",
            "recent_projects",
            "tracked_objects",
            "vision_belt_position",
            "vision_depth_point",
            "vision_detect",
            "vision_detectors",
            "vision_find_board",
            "vision_find_cameras",
            "vision_frame",
            "vision_home",
            "vision_measure_belt",
            "vision_practice_part_file",
            "vision_practice_part_top",
            "vision_state",
            "vision_teach",
        ],
    ),
    (
        "they stop something, or go on with a call that was checked when it started",
        &[
            "finish_program",
            "follow_stop",
            "follow_target",
            "jog_pulse",
            "jog_stop",
            "phone_link_close",
            "stop_all_programs",
            "stop_program",
        ],
    ),
    (
        "the doors and the shell use them, no caller reaches them",
        &[
            "access_check_password",
            "add_virtual_camera",
            "bus",
            "check_operator_pin",
            "data_dir",
            "flush",
            "new",
            "phone_answer_get",
            "phone_answer_put",
            "phone_offer_put",
            "phone_offer_take",
            "practice_belt_parts",
            "practice_bin_take",
            "practice_pile",
            "record_mcp_activity",
            "resync_events",
            "set_mcp_status",
            "set_plugin_store",
            "shutdown",
            "subscribe",
            "with_dirs",
            "with_links",
        ],
    ),
];

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

/// `name(arguments)` of every `pub fn` in every `impl Engine` block of the crate.
fn engine_methods() -> Vec<(String, String)> {
    let mut files = Vec::new();
    sources(
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
        &mut files,
    );
    let mut methods = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let mut rest = text.as_str();
        while let Some(at) = rest.find("\nimpl Engine {") {
            let block = &rest[at..];
            let end = block.find("\n}").unwrap_or(block.len());
            for item in block[..end].split("\n    pub ").skip(1) {
                let item = item.trim_start_matches("async ");
                let Some(signature) = item.strip_prefix("fn ") else {
                    continue;
                };
                let name_end = signature
                    .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .unwrap();
                let body = signature.find(" {").unwrap_or(signature.len());
                methods.push((
                    signature[..name_end].to_string(),
                    signature[..body].to_string(),
                ));
            }
            rest = &block[end..];
        }
    }
    methods
}

#[test]
fn every_engine_method_takes_its_caller_or_is_listed() {
    let methods = engine_methods();
    assert!(methods.len() > 150, "only {} methods found", methods.len());
    let listed: BTreeSet<&str> = NO_CALLER
        .iter()
        .flat_map(|(_, n)| n.iter().copied())
        .collect();
    let without: BTreeSet<&str> = methods
        .iter()
        .filter(|(_, signature)| !signature.contains("CommandOrigin"))
        .map(|(name, _)| name.as_str())
        .collect();
    let undecided: Vec<_> = without.difference(&listed).collect();
    assert!(
        undecided.is_empty(),
        "methods of the engine that do not say who calls: take a CommandOrigin and check it, or \
         list them with the reason: {undecided:?}"
    );
    let stale: Vec<_> = listed.difference(&without).collect();
    assert!(
        stale.is_empty(),
        "listed, but gone or with a caller now: {stale:?}"
    );
}
