//! Who may do what: one row for every command of the frontend contract
//! (`src/api/commands.ts`). Every door asks this table before it makes a call: the app's own
//! window, a paired browser or pendant ([`Caller::Paired`]), an AI client and a plugin's page
//! ([`PLUGIN_CALLS`]).
//!
//! A command without a row is refused at every door, and `tests/policy.rs` fails until it has
//! one. The engine keeps its own checks (`ensure_control_allowed`, `ensure_in_app`): programs,
//! a PLC and the plugins' switch do not come through a door.

use deltax_contract::DeviceGrant::{self, *};
use deltax_contract::{Error, ErrorCode, PluginPermission, Result, Role};

/// What a person needs to make a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// Everybody: it changes nothing.
    Read,
    /// The operator: run and stop the cell, home, choose the product, leave a fault. Letting
    /// go of a held jog is here too: stopping is never refused.
    Operate,
    /// The engineer. The app's own window does not ask: there the operator screen only guards
    /// against a wrong tap.
    Engineer,
    /// The engineer, at the app's own window too.
    EngineerOnly,
    /// The engineer, or a paired device that was given the right to jog.
    EngineerOrJog,
    /// Only a paired device that was given this right (and the right to jog), whoever holds
    /// it: the pendant's own calls.
    Pendant(DeviceGrant),
    /// As [`Need::Pendant`], for releasing the motors: the right to them, or the engineer.
    PendantRelease,
    /// Only at the computer that runs the app (file dialogs, updates, AI access, the doors,
    /// what starts a program of the computer).
    Computer,
}

/// What an AI client needs to make a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ai {
    /// It looks only: always allowed.
    Read,
    /// It stops something: always allowed.
    Stop,
    /// The operator turned on "Allow AI control".
    Switch,
    /// Never: there is no tool for it, and there must be none.
    Never,
}

#[derive(Clone, Copy, Debug)]
pub struct Rule {
    pub command: &'static str,
    pub person: Need,
    pub ai: Ai,
}

/// Who asks.
#[derive(Clone, Copy, Debug)]
pub enum Caller<'a> {
    /// Someone at the app's own window.
    Window(Role),
    /// A browser or a pendant paired with the remote door, and the rights it was given.
    Paired {
        role: Role,
        grants: &'a [DeviceGrant],
    },
    /// An AI client; `allowed`: "Allow AI control" is on.
    Ai { allowed: bool },
}

const fn row(command: &'static str, person: Need, ai: Ai) -> Rule {
    Rule {
        command,
        person,
        ai,
    }
}

/// Every command, in alphabetical order. `device_action/home` is `device_action` with the
/// action Home, which an operator may send.
#[rustfmt::skip]
pub const RULES: &[Rule] = &[
    row("access_lock", Need::Read, Ai::Never),
    row("access_set_password", Need::Engineer, Ai::Never),
    row("access_status", Need::Read, Ai::Never),
    row("access_unlock", Need::Read, Ai::Never),
    row("add_device", Need::Engineer, Ai::Switch),
    row("app_info", Need::Read, Ai::Never),
    row("cell_layout", Need::Read, Ai::Never),
    row("cell_recover_device", Need::Operate, Ai::Switch),
    row("cell_reset_fault", Need::Operate, Ai::Never),
    row("cell_state", Need::Read, Ai::Read),
    row("check_operator_pin", Need::Computer, Ai::Never),
    row("check_update", Need::Computer, Ai::Never),
    row("clear_production", Need::Engineer, Ai::Never),
    row("command_status", Need::Read, Ai::Read),
    row("connect_device", Need::Engineer, Ai::Switch),
    row("connect_project_devices", Need::Operate, Ai::Never),
    row("create_program", Need::Engineer, Ai::Switch),
    row("delete_program", Need::Engineer, Ai::Switch),
    row("delete_var", Need::Engineer, Ai::Switch),
    row("device_action", Need::Engineer, Ai::Switch),
    row("device_action/home", Need::Operate, Ai::Switch),
    row("disconnect_device", Need::Engineer, Ai::Switch),
    row("dry_run", Need::Engineer, Ai::Read),
    row("export_home_board", Need::Computer, Ai::Never),
    row("export_production", Need::Computer, Ai::Never),
    row("export_project", Need::Computer, Ai::Never),
    row("file_problem_seen", Need::Engineer, Ai::Never),
    row("file_problems", Need::Read, Ai::Never),
    row("finish_program", Need::Engineer, Ai::Never),
    row("follow_start", Need::Engineer, Ai::Never),
    row("follow_stop", Need::Operate, Ai::Never),
    row("follow_target", Need::Engineer, Ai::Never),
    row("get_layout", Need::Read, Ai::Never),
    row("get_program", Need::Read, Ai::Read),
    row("get_settings", Need::Read, Ai::Never),
    row("gscript_reference", Need::Read, Ai::Read),
    row("gscript_validate", Need::Read, Ai::Read),
    row("import_program", Need::Computer, Ai::Never),
    row("install_update", Need::Computer, Ai::Never),
    row("jog_pulse", Need::EngineerOrJog, Ai::Never),
    row("jog_start", Need::EngineerOrJog, Ai::Never),
    row("jog_stop", Need::Operate, Ai::Never),
    row("line_setup", Need::Read, Ai::Never),
    row("line_status", Need::Read, Ai::Never),
    row("list_devices", Need::Read, Ai::Read),
    row("list_ports", Need::Read, Ai::Read),
    row("list_profiles", Need::Read, Ai::Read),
    row("list_programs", Need::Read, Ai::Read),
    row("list_vars", Need::Read, Ai::Read),
    row("list_workers", Need::Read, Ai::Read),
    row("log_clear", Need::Engineer, Ai::Never),
    row("log_query", Need::Read, Ai::Read),
    row("mcp_regenerate_token", Need::Computer, Ai::Never),
    row("mcp_set_allow_control", Need::Computer, Ai::Never),
    row("mcp_set_enabled", Need::Computer, Ai::Never),
    row("mcp_set_port", Need::Computer, Ai::Never),
    row("mcp_status", Need::Read, Ai::Never),
    row("mcp_tools", Need::Computer, Ai::Never),
    row("new_project", Need::Engineer, Ai::Never),
    row("open_project", Need::Engineer, Ai::Never),
    row("operator_run", Need::Operate, Ai::Never),
    row("operator_select_product", Need::Operate, Ai::Never),
    row("operator_set_value", Need::Operate, Ai::Never),
    row("operator_setup", Need::Read, Ai::Never),
    row("operator_stop", Need::Operate, Ai::Never),
    row("pendant_connect", Need::Pendant(Link), Ai::Never),
    row("pendant_disconnect", Need::Pendant(Link), Ai::Never),
    row("pendant_dry_run", Need::Pendant(Programs), Ai::Never),
    row("pendant_finish", Need::Pendant(Programs), Ai::Never),
    row("pendant_hold_motors", Need::Pendant(Motors), Ai::Never),
    row("pendant_output", Need::Pendant(Outputs), Ai::Never),
    row("pendant_read_mode", Need::Pendant(Outputs), Ai::Never),
    row("pendant_release", Need::PendantRelease, Ai::Never),
    row("pendant_review_release", Need::PendantRelease, Ai::Never),
    row("pendant_run", Need::Pendant(Programs), Ai::Never),
    row("pendant_step", Need::Pendant(Jog), Ai::Never),
    row("pendant_teach", Need::Pendant(Teach), Ai::Never),
    row("phone_answer_put", Need::Engineer, Ai::Never),
    row("phone_camera_forget", Need::Engineer, Ai::Never),
    row("phone_camera_teach", Need::Engineer, Ai::Never),
    row("phone_cameras", Need::Engineer, Ai::Never),
    row("phone_link_close", Need::Engineer, Ai::Never),
    row("phone_link_open", Need::Engineer, Ai::Never),
    row("phone_offer_take", Need::Engineer, Ai::Never),
    row("phone_pose", Need::Engineer, Ai::Never),
    row("phone_sheet_svg", Need::Engineer, Ai::Never),
    row("plugin_call", Need::Computer, Ai::Never),
    row("plugin_inspect", Need::Computer, Ai::Never),
    row("plugin_install", Need::Computer, Ai::Never),
    row("plugin_list", Need::Computer, Ai::Never),
    row("plugin_set_control", Need::Computer, Ai::Never),
    row("plugin_set_developer_mode", Need::Computer, Ai::Never),
    row("plugin_set_enabled", Need::Computer, Ai::Never),
    row("plugin_store", Need::Computer, Ai::Never),
    row("plugin_store_inspect", Need::Computer, Ai::Never),
    row("plugin_store_install", Need::Computer, Ai::Never),
    row("plugin_uninstall", Need::Computer, Ai::Never),
    row("practice_world", Need::Read, Ai::Never),
    row("practice_world_reset", Need::Engineer, Ai::Never),
    row("probe", Need::Engineer, Ai::Never),
    row("production_find_parts", Need::Read, Ai::Never),
    row("production_picture", Need::Read, Ai::Never),
    row("production_report", Need::Read, Ai::Never),
    row("production_setup", Need::Read, Ai::Never),
    row("project_info", Need::Read, Ai::Read),
    row("project_start_list", Need::Read, Ai::Never),
    row("quick_connect", Need::Engineer, Ai::Switch),
    row("recent_projects", Need::Read, Ai::Never),
    row("remote_cancel_pairing", Need::Engineer, Ai::Never),
    row("remote_remove_device", Need::Engineer, Ai::Never),
    row("remote_set_enabled", Need::Computer, Ai::Never),
    row("remote_set_grants", Need::Engineer, Ai::Never),
    row("remote_set_port", Need::Computer, Ai::Never),
    row("remote_start_pairing", Need::Engineer, Ai::Never),
    row("remote_status", Need::Engineer, Ai::Never),
    row("remove_device", Need::Engineer, Ai::Switch),
    row("rename_point", Need::Engineer, Ai::Switch),
    row("rename_program", Need::Engineer, Ai::Switch),
    row("rename_project", Need::Engineer, Ai::Never),
    row("reset_elbot_drive", Need::Engineer, Ai::Never),
    row("review_elbot_drive_reset", Need::Engineer, Ai::Never),
    row("review_elbot_home", Need::EngineerOnly, Ai::Never),
    row("review_elbot_output_mode", Need::Engineer, Ai::Never),
    row("run_program", Need::Engineer, Ai::Switch),
    row("run_project", Need::Engineer, Ai::Never),
    row("save_elbot_home", Need::EngineerOnly, Ai::Never),
    row("save_program", Need::Engineer, Ai::Switch),
    row("scan_devices", Need::Engineer, Ai::Switch),
    row("send_command", Need::Engineer, Ai::Switch),
    row("send_command_wait", Need::Engineer, Ai::Never),
    row("set_device_signals", Need::Engineer, Ai::Never),
    row("set_elbot_output_mode", Need::Engineer, Ai::Never),
    row("set_layout", Need::Engineer, Ai::Never),
    row("set_line_settings", Need::Computer, Ai::Never),
    row("set_line_setup", Need::Engineer, Ai::Never),
    row("set_operator_pin", Need::Engineer, Ai::Never),
    row("set_operator_setup", Need::Engineer, Ai::Never),
    row("set_production_setup", Need::Engineer, Ai::Never),
    row("set_program_check", Need::Engineer, Ai::Never),
    row("set_program_device", Need::Engineer, Ai::Switch),
    row("set_project_start_list", Need::Engineer, Ai::Never),
    row("set_settings", Need::Engineer, Ai::Never),
    row("set_var", Need::Engineer, Ai::Switch),
    row("start_demo", Need::Engineer, Ai::Switch),
    row("stop_all", Need::Operate, Ai::Stop),
    row("stop_all_programs", Need::Operate, Ai::Never),
    row("stop_device", Need::Operate, Ai::Stop),
    row("stop_program", Need::Operate, Ai::Stop),
    row("subscribe_events", Need::Computer, Ai::Never),
    row("tracked_objects", Need::Read, Ai::Never),
    row("unsubscribe_events", Need::Computer, Ai::Never),
    row("update_device", Need::Engineer, Ai::Switch),
    row("vision_add_kind_example", Need::Engineer, Ai::Never),
    row("vision_add_practice_part", Need::Engineer, Ai::Never),
    row("vision_allow_detector", Need::Computer, Ai::Never),
    row("vision_belt_position", Need::Read, Ai::Never),
    row("vision_camera_take_address", Need::Engineer, Ai::Never),
    row("vision_create_detector", Need::Computer, Ai::Never),
    row("vision_delete_job", Need::Engineer, Ai::Never),
    row("vision_depth_point", Need::Engineer, Ai::Never),
    row("vision_detect", Need::Engineer, Ai::Never),
    row("vision_detectors", Need::Read, Ai::Never),
    row("vision_find_board", Need::Engineer, Ai::Never),
    row("vision_find_cameras", Need::Engineer, Ai::Never),
    row("vision_frame", Need::Read, Ai::Never),
    row("vision_home", Need::Computer, Ai::Never),
    row("vision_learn_check", Need::Engineer, Ai::Never),
    row("vision_measure_belt", Need::Engineer, Ai::Never),
    row("vision_practice", Need::Engineer, Ai::Never),
    row("vision_practice_board", Need::Engineer, Ai::Never),
    row("vision_practice_layout", Need::Engineer, Ai::Never),
    row("vision_practice_part_file", Need::Read, Ai::Never),
    row("vision_practice_part_top", Need::Read, Ai::Never),
    row("vision_remove_practice_part", Need::Engineer, Ai::Never),
    row("vision_run_detector", Need::Engineer, Ai::Never),
    row("vision_save_detector_sample", Need::Engineer, Ai::Never),
    row("vision_save_job", Need::Engineer, Ai::Never),
    row("vision_set_calibration", Need::Engineer, Ai::Never),
    row("vision_set_camera_settings", Need::Engineer, Ai::Never),
    row("vision_state", Need::Read, Ai::Never),
    row("vision_step_folder", Need::Engineer, Ai::Never),
    row("vision_teach", Need::Engineer, Ai::Never),
    row("vision_train_kinds", Need::Engineer, Ai::Never),
    row("wait_until_ready", Need::Read, Ai::Never),
];

/// The calls a plugin's page (or the app's window for it) makes, and what each needs. The same
/// list as `CORE_CALLS` and `WINDOW_CALLS` in `src/features/plugins/calls.ts`.
#[rustfmt::skip]
pub const PLUGIN_CALLS: &[(&str, &[PluginPermission])] = &[
    ("control.act", &[PluginPermission::DevicesControl]),
    ("control.run", &[PluginPermission::DevicesControl]),
    ("control.state", &[PluginPermission::DevicesControl]),
    ("control.stopProgram", &[PluginPermission::DevicesControl]),
    ("devices.list", &[PluginPermission::DevicesRead]),
    ("devices.log", &[PluginPermission::DevicesRead]),
    ("files.delete", &[PluginPermission::Files]),
    ("files.list", &[PluginPermission::Files]),
    ("files.read", &[PluginPermission::Files]),
    ("files.write", &[PluginPermission::Files]),
    ("helper.fetch", &[PluginPermission::Helper]),
    ("helper.state", &[PluginPermission::Helper]),
    ("journal.picture", &[PluginPermission::CameraRead]),
    ("journal.report", &[PluginPermission::JournalRead]),
    ("net.fetch", &[PluginPermission::Network]),
    ("phone.follow", &[PluginPermission::Phone, PluginPermission::DevicesControl]),
    ("picked.export", &[PluginPermission::FilesPick, PluginPermission::Files]),
    ("picked.read", &[PluginPermission::FilesPick]),
    ("picked.write", &[PluginPermission::FilesPick]),
    ("points.save", &[PluginPermission::PointsWrite]),
    ("programs.dryRun", &[PluginPermission::ProgramsTry]),
    ("programs.save", &[PluginPermission::ProgramsWrite]),
    ("project.info", &[PluginPermission::ProjectRead]),
    ("storage.get", &[]),
    ("storage.set", &[]),
    ("variables.get", &[PluginPermission::VariablesRead]),
    ("variables.list", &[PluginPermission::VariablesRead]),
    ("variables.set", &[PluginPermission::VariablesWrite]),
    ("view.show", &[PluginPermission::ViewDraw]),
    ("vision.found", &[PluginPermission::CameraRead]),
    ("vision.jobs", &[PluginPermission::CameraRead]),
    ("vision.picture", &[PluginPermission::CameraRead]),
    ("vision.useFinder", &[PluginPermission::Helper]),
];

/// The row of `command`.
pub fn rule(command: &str) -> Option<&'static Rule> {
    RULES
        .binary_search_by(|rule| rule.command.cmp(command))
        .ok()
        .map(|at| &RULES[at])
}

/// Whether `caller` may make the call `command`; if not, the error to answer.
pub fn may(caller: &Caller, command: &str) -> Result<()> {
    let Some(rule) = rule(command) else {
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("There is no call named \"{command}\"."),
        ));
    };
    let has = |grant: DeviceGrant| match caller {
        Caller::Paired { grants, .. } => grants.contains(&Jog) && grants.contains(&grant),
        _ => false,
    };
    let engineer = matches!(
        caller,
        Caller::Window(Role::Engineer)
            | Caller::Paired {
                role: Role::Engineer,
                ..
            }
    );
    match caller {
        Caller::Window(_) => match rule.person {
            Need::EngineerOnly if !engineer => Err(needs_engineer()),
            _ => Ok(()),
        },
        Caller::Paired { .. } => {
            let allowed = match rule.person {
                Need::Read | Need::Operate => true,
                Need::Engineer | Need::EngineerOnly => engineer,
                Need::EngineerOrJog => engineer || has(Jog),
                Need::Pendant(grant) => has(grant),
                Need::PendantRelease => has(Motors) || (has(Jog) && engineer),
                Need::Computer => {
                    return Err(Error::new(
                        ErrorCode::Unsupported,
                        "This can only be done at the computer that runs the app.",
                    ))
                }
            };
            if allowed {
                Ok(())
            } else {
                Err(needs_engineer())
            }
        }
        Caller::Ai { allowed } => match rule.ai {
            Ai::Read | Ai::Stop => Ok(()),
            Ai::Switch if *allowed => Ok(()),
            Ai::Switch => Err(control_disabled()),
            Ai::Never => Err(Error::new(
                ErrorCode::ConfirmRequired,
                "Only the operator can do this, in the app.",
            )),
        },
    }
}

/// "Allow AI control" is off.
pub fn control_disabled() -> Error {
    Error::new(
        ErrorCode::ControlDisabled,
        "AI control is off. The operator can turn on \"Allow AI control\" in Settings.",
    )
}

pub fn needs_engineer() -> Error {
    Error::new(
        ErrorCode::PermissionDenied,
        "Only the engineer can do this. Enter the engineer password first.",
    )
}
