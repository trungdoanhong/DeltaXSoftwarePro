// AI control (MCP) of the mock backend: status with working switches, a fake token, a
// ready-to-paste client configuration, the tool list and fake activity for development.
// OWNER: ui-workspace.

import type { McpActivity, McpStatus, McpToolSummary } from "../../types";
import tools from "./mcpTools.json";

/** The tools of the real server, as `crates/deltax-mcp/tests/tool_list.rs` writes them. */
export const MOCK_TOOLS: McpToolSummary[] = tools;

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
