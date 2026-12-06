import { describe, expect, it } from "vitest";
import { mcpCommand, mcpInstallPrompt } from "./mcpPrompt";

const config = (command: string) => JSON.stringify({ mcpServers: { "delta-x": { command, args: ["mcp"] } } }, null, 2);

describe("the prompt that installs the app's MCP server in an AI assistant", () => {
  it("takes the app's command from the client configuration", () => {
    expect(mcpCommand(config("/Applications/Delta X Software Pro.app/Contents/MacOS/deltax-pro"))).toBe(
      "/Applications/Delta X Software Pro.app/Contents/MacOS/deltax-pro",
    );
    expect(mcpCommand(null)).toBeNull();
    expect(mcpCommand("not json")).toBeNull();
    expect(mcpCommand(JSON.stringify({ mcpServers: {} }))).toBeNull();
  });

  it("gives every client its way, with the command quoted where it has spaces", () => {
    const command = "/Applications/Delta X Software Pro.app/Contents/MacOS/deltax-pro";
    const text = mcpInstallPrompt({ lang: "en", command, windows: false });
    expect(text).toContain(`claude mcp add delta-x --scope user -- "${command}" mcp`);
    expect(text).toContain(`codex mcp add delta-x -- "${command}" mcp`);
    expect(text).toContain("~/Library/Application Support/Claude/claude_desktop_config.json");
    expect(text).toContain(`"delta-x": { "command": "${command}", "args": ["mcp"] }`);
    expect(text).toContain("get_status");
    expect(text).toContain("Never try to turn it on yourself");
    // Nothing secret: no token, no address.
    expect(text).not.toMatch(/token\s*[:=]|http:\/\//i);
  });

  it("escapes Windows paths in JSON and TOML, and names the Windows files, in the app's language", () => {
    const command = "C:\\Program Files\\Delta X Software Pro\\deltax-pro.exe";
    const text = mcpInstallPrompt({ lang: "vi", command, windows: true });
    expect(text).toContain('"command": "C:\\\\Program Files\\\\Delta X Software Pro\\\\deltax-pro.exe"');
    expect(text).toContain('command = "C:\\\\Program Files\\\\Delta X Software Pro\\\\deltax-pro.exe"');
    expect(text).toContain(`-- "${command}" mcp`);
    expect(text).toContain("%APPDATA%\\Claude\\claude_desktop_config.json");
    expect(text).toContain("Hãy cài MCP server của Delta X Software Pro");
    expect(text).toContain("Cho AI điều khiển thiết bị");
  });
});
