// AI control (MCP) of the mock backend: status with working switches, a fake token, a
// ready-to-paste client configuration, the tool list and fake activity for development.
// OWNER: ui-workspace.

import type { McpActivity, McpStatus, McpToolSummary } from "../../types";

/** The tools of the real server (`deltax_mcp::tools()`), copied from it: read tools, the two
 *  STOP tools (always allowed) and the control tools. Regenerate when the server changes. */
export const MOCK_TOOLS: McpToolSummary[] = [
  { name: "add_device", description: "Add a device to the project without connecting it. Say how it is reached: port (serial), host + tcp_port (network) or simulated: true. The app assigns the id (robot0, conveyor0…). To add and connect in one step use quick_connect, or start_demo for a simulated device.", control: true },
  { name: "connect_device", description: "Connect a device of the project: opens its link, checks what answers and reads its identity. Connecting only asks questions; it never moves or resumes a robot. A robot must then be homed (home) before it moves.", control: true },
  { name: "conveyor_move_to", description: "Move a conveyor belt to an absolute position in mm (position mode), at an optional speed.", control: true },
  { name: "conveyor_run", description: "Run a conveyor belt at a signed speed in mm/s (velocity mode). Speed 0 stops the belt. The belt keeps running after this call returns.", control: true },
  { name: "conveyor_set_mode", description: "Choose how a conveyor is controlled: velocity (conveyor_run), position (conveyor_move_to), output, input (its own inputs) or manual (the knob on the device).", control: true },
  { name: "create_program", description: "Create a program in the project from a name and a GScript text. Returns its id (derived from the name) and whether the text is valid. device sets the device used by lines without a device prefix.", control: true },
  { name: "delete_program", description: "Delete a program and its file from the project. This cannot be undone. Refused while the program runs.", control: true },
  { name: "delete_variable", description: "Delete a variable. Programs that read it afterwards see it as unset.", control: true },
  { name: "disconnect_device", description: "Disconnect a device: cancels what is queued for it and closes its link. The device stays in the project.", control: true },
  { name: "dry_run", description: "Try a GScript text (source) or a saved program (program) on a simulated twin of the cell, without moving anything: a copy of the project in which every robot, conveyor, encoder, slider and I/O module the simulators can play is a simulator, homed and where the real one stands when the real one is homed (see homed). Its clock runs as fast as the computer allows: minutes of a program take a moment, and the report gives the cycle time. Returns how it ended (completed, failed, faulted, invalid, timeLimit, tooSlow) with the error and its line, the simulated time, each robot's travel (start, end, the box the tool stayed in, distance, how often the tool came on on a Delta X 2 or 3, time moving, and its path when asked), the lines each device was sent, the errors devices answered, what the program printed and the variables it changed. The app, its project and its devices are left as they were. Not played: real cameras and external detectors (practice cameras and picture files are), the PLC door, the emergency-stop signal, devices without a simulator, and collisions with anything in the cell: check heights against the cell yourself. One dry run at a time.", control: false },
  { name: "encoder_auto_report", description: "Make an encoder report its position by itself every interval_ms milliseconds (0 turns the reports off). The reports appear in read_log and update get_device.", control: true },
  { name: "encoder_read", description: "Ask an encoder for its position and return it. It sends a question to the device, so it needs AI control; get_device shows the last reported value without asking.", control: true },
  { name: "encoder_reset", description: "Set an encoder's position back to 0.", control: true },
  { name: "get_cell", description: "The cell's safety state: mode (ready, autoRunning, stopping, faulted, recovering), the fault with its cause, the quarantined devices and the programs holding the cell in Auto. A fault is reset only by the operator in the app.", control: false },
  { name: "get_command", description: "Look up a command by id: its state (queued, sent, done, failed, timedOut, cancelled), the reply lines and the error. Recent commands of every origin are kept.", control: false },
  { name: "get_device", description: "One device in full, plus what its model can do (axes, workspace, motion limits, tools, number of inputs and outputs). The state is what the app last knew: read_position and read_inputs ask the device itself.", control: false },
  { name: "get_program", description: "Read a program: its GScript text, revision, default device and the state of its latest run.", control: false },
  { name: "get_project", description: "The open project: name, folder, how many devices, programs and variables it has, and the recently opened projects. Projects are opened and created only by the operator in the app.", control: false },
  { name: "get_status", description: "Start here. One call for the whole picture: app version and mode, the open project, every device with its connection and state (homed, stopped, position, quarantined), the cell mode and fault, running programs, safety settings, and whether AI control is allowed.", control: false },
  { name: "get_variable", description: "Read one variable by name (without the # sigil).", control: false },
  { name: "gscript_reference", description: "The GScript language reference: keywords, built-in commands and functions, each with its signature, a summary and an example. With profile or device it also lists the firmware commands of that device model (G-codes, M-codes, text commands). Narrow it with category and query.", control: false },
  { name: "gscript_validate", description: "Check a GScript text (source) or a saved program (program) without running it. Returns every problem with its code, line and column. Errors (GS1xxx) block running; warnings (GS2xxx) do not.", control: false },
  { name: "home", description: "Home a robot or a slider and wait until it is done. Homing is required before any motion, and it is the only thing that lets a robot move again after a stop: it resumes the firmware, finds the home position, and sets absolute mode and the app's cautious motion parameters. The machine moves: make sure the user wants that.", control: true },
  { name: "jog", description: "Move a robot by a signed step along one axis, relative to where it is, and wait until it is done. Refused when the step would leave the workspace.", control: true },
  { name: "list_devices", description: "Every device of the project with its full state: configuration, connection, identity read from the device, command queue, and the live state (robot: homed, stopped, position, motion parameters, tool, inputs/outputs; conveyor; encoder; slider).", control: false },
  { name: "list_ports", description: "List the serial ports of this computer (name, USB product, ids) and which device of the project uses each. Nothing is sent to any port.", control: false },
  { name: "list_profiles", description: "List the device models the app knows (profiles): id, kind, axes, workspace, motion limits, tools, inputs/outputs, and whether the simulator can play it. Use the id with add_device, quick_connect, start_demo and gscript_reference.", control: false },
  { name: "list_programs", description: "List the programs of the project: id, name, file, default device, revision, and the state of each one's latest run.", control: false },
  { name: "list_variables", description: "List the project's variables (the #names programs read and write), optionally only those starting with a prefix. Each has a type (number, text, bool, point2, point3, matrix, list, map), a value and whether it is saved with the project.", control: false },
  { name: "move_to", description: "Move a robot in a straight line to a position (mm) and wait until it is there. Axes you leave out keep their value; relative: true treats the values as offsets. get_device shows the workspace: a target outside it is refused before anything is sent.", control: true },
  { name: "quick_connect", description: "Connect whatever is on a serial port (port) or network address (host + tcp_port) in one step: asks the device what it is, adds it to the project and connects it. A device of the project already bound to that link is reused. Pass profile to skip the question (needed for a Slider X).", control: true },
  { name: "read_inputs", description: "Ask a device for the current value of every input its model has, and return them. It sends questions to the device, so it needs AI control; get_device shows the last known values without asking.", control: true },
  { name: "read_log", description: "Read the device log: every line sent (tx) and received (rx), with app notes (info, error), who sent it (manual, script:<program>, mcp, system) and the command id. With after_seq it returns the lines after that cursor, oldest first: pass the returned nextAfterSeq to read only what is new. Without it, the newest lines. Filter by device and by text.", control: false },
  { name: "read_position", description: "Ask a robot where it is and return the position it reports. It sends a question to the device, so it needs AI control; get_device shows the last known position without asking.", control: true },
  { name: "recover_device", description: "Reconnect a device that was quarantined after a timeout or a lost connection (disconnect, then connect). The cell stays faulted afterwards: only the operator can reset the fault, in the app.", control: true },
  { name: "remove_device", description: "Remove a device from the project (it is disconnected first). Programs that name it will fail until it exists again.", control: true },
  { name: "rename_program", description: "Rename a program. Its id changes with the name; the new id is returned. Refused while the program runs.", control: true },
  { name: "run_program", description: "Start a saved program and return at once with its run state. The program moves real devices: validate it first and make sure the user wants it to run. Follow it with wait_for_program, stop it with stop_program. While it runs the cell is in Auto and manual motion is refused.", control: true },
  { name: "run_program_and_wait", description: "Start a saved program and wait until it ends (or timeout_ms passes). Returns the verdict like wait_for_program: final state, the line it ended on, the error, and the last lines the program printed. The program moves real devices: validate it first and make sure the user wants it to run. When the wait times out the program is still running: wait_for_program keeps waiting, stop_program ends it.", control: true },
  { name: "save_program", description: "Replace the text of a program. Pass expected_revision (from get_program) so that the save is refused instead of overwriting changes the user made meanwhile. Returns the new revision and whether the text is valid. A program that is running keeps running the text it started with.", control: true },
  { name: "scan_devices", description: "Ask every free serial port what is on it, like the app's start screen does: sends only the identification questions (IsDelta, IsXConveyor…). Returns each port with the device found. Opening a port can restart some boards, so this needs AI control; it sends nothing when the operator turned automatic probing off.", control: true },
  { name: "select_end_effector", description: "Tell the robot which tool is mounted (none, vacuum, gripper, pen, laser, custom), so that set_end_effector sends the right command.", control: true },
  { name: "send_command", description: "Send one raw line to a device (a G-code such as \"G01 X10 Z-300\", or a text command such as \"Position\") and wait until the device has finished it. Returns the command record with every reply line. gscript_reference with the device's profile lists the commands the firmware understands. Prefer the typed tools (home, jog, move_to…) when one fits. Lines that change what the device stores or how it is reached (M500, network and Wi-Fi setup, FEEDBACK:…) are the operator's and fail with confirmRequired.", control: true },
  { name: "set_end_effector", description: "Switch a robot's tool on or off (vacuum, gripper, pen, laser), with an optional level for tools that have one.", control: true },
  { name: "set_motion", description: "Set a robot's default motion parameters for the following moves: feed (mm/s), accel (mm/s²), jerk, start and end speed. Values above the model's limits are refused; get_device shows the limits and the cautious values the app applies when homing.", control: true },
  { name: "set_motors", description: "Enable or release a robot's motors. Released motors let the arms be moved by hand and lose the position: the robot must be homed again.", control: true },
  { name: "set_output", description: "Set one output of a device: 0 or 1 for a digital output, a level for an analog (PWM) output.", control: true },
  { name: "set_program_device", description: "Set the device a program uses for lines without a device prefix (\"G01 X10\" instead of \"robot0 G01 X10\"). Leave device out to clear it.", control: true },
  { name: "set_variable", description: "Create or change a variable. Running programs see the new value at once, so this can steer a program (for example a flag it waits on). By default an existing variable keeps the way it is stored and a new one is saved with the project.", control: true },
  { name: "slider_move_to", description: "Move a slider to an absolute position in mm and wait until it is there, with optional speed and acceleration. Home the slider first (home).", control: true },
  { name: "slider_release", description: "Release a slider's motor so that the carriage can be moved by hand. The slider must be homed again afterwards.", control: true },
  { name: "start_demo", description: "Add and connect a simulated device (default: a Delta X 3 robot). It behaves like the real firmware but moves nothing, so it is always safe for trying commands and programs. Like a real robot it starts un-homed: call home.", control: true },
  { name: "stop_all", description: "STOP everything now: every device and every running program. Always allowed, with AI control on or off, in every cell mode. Afterwards robots take only questions until they are homed again (home). This is a software stop, not an emergency stop.", control: false },
  { name: "stop_device", description: "STOP one device now: cancels everything queued for it and sends the firmware stop ahead of the queue. Always allowed, with AI control on or off. Afterwards a robot takes only questions until it is homed again (home). This is a software stop, not an emergency stop.", control: false },
  { name: "stop_program", description: "Stop one running program. The devices it was using are stopped too, so its robot takes only questions until it is homed again. Always allowed, with AI control on or off. To stop everything at once use stop_all.", control: false },
  { name: "update_device", description: "Change a device of the project: name, auto-connect, safe Z, mounted tool, and — only while it is disconnected — its profile or link. Only the fields you pass change.", control: true },
  { name: "wait_for_program", description: "Wait until a program's run ends, or until timeout_ms passes, and return the verdict: final state (completed, failed, faulted, stopped), the line it ended on, the error, and the last lines the program printed. A program that failed is reported as a tool error with the same details. It only watches: the program keeps running when the wait times out.", control: false },
];

/** Like the real server: 64 hexadecimal characters. */
export function makeToken(random: () => number = Math.random): string {
  let token = "";
  for (let i = 0; i < 64; i++) token += Math.floor(random() * 16).toString(16);
  return token;
}

export function serverUrl(port: number): string {
  return `http://127.0.0.1:${port}/mcp`;
}

/** Where the app's binary is in a macOS install; the real shell passes its own path. */
export const MOCK_EXE = "/Applications/Delta X Software Pro.app/Contents/MacOS/deltax-pro";

/** What the operator pastes into an AI client's MCP configuration. The client starts
 *  `<app> mcp`, which forwards to the running app; no address or token goes in it. */
export function clientConfig(exe: string = MOCK_EXE): string {
  return JSON.stringify({ mcpServers: { "delta-x": { command: exe, args: ["mcp"] } } }, null, 2);
}

export interface McpStored {
  enabled: boolean;
  allowControl: boolean;
  port: number;
  token: string | null;
}

/** The status the core would report for these stored switches. */
export function statusFrom(stored: McpStored): McpStatus {
  const live = stored.enabled && stored.token != null;
  return {
    enabled: stored.enabled,
    running: live,
    allowControl: stored.allowControl,
    port: stored.port,
    url: live ? serverUrl(stored.port) : null,
    token: live ? stored.token : null,
    clientConfig: live ? clientConfig() : null,
    lastError: null,
  };
}

const FAKE_CALLS: Omit<McpActivity, "ts">[] = [
  { tool: "get_status", summary: "cell ready, 1 device connected", ok: true, control: false },
  { tool: "list_devices", summary: "1 device", ok: true, control: false },
  { tool: "list_variables", summary: "12 variables", ok: true, control: false },
  { tool: "gscript_validate", summary: "no problems in 24 lines", ok: true, control: false },
  { tool: "send_command", summary: "send_command robot0 \"G01 X20 Y-10 Z-320\" → Ok", ok: true, control: true },
  { tool: "run_program", summary: "pick-place started", ok: true, control: true },
  { tool: "send_command", summary: "refused: AI control is off", ok: false, control: true },
  { tool: "get_program", summary: "pick-place (24 lines)", ok: true, control: false },
];

let fakeIndex = 0;

/** Next entry of a believable sequence of AI tool calls. */
export function nextFakeActivity(ts: number, allowControl: boolean): McpActivity {
  const call = FAKE_CALLS[fakeIndex++ % FAKE_CALLS.length];
  if (call.control && !allowControl) {
    return { ...call, ts, ok: false, summary: "refused: AI control is off" };
  }
  if (call.control && !call.ok) return { ...call, ts, ok: true, summary: "M03 S1 → ok" };
  return { ...call, ts };
}
