// One prompt that makes an AI assistant (Claude Code, Codex, Claude Desktop, Cursor…) add this
// app's MCP server to itself: the stdio command `<app> mcp`, which finds the running app on its
// own (no address or token to copy). In the app's language.
// OWNER: ui-workspace.
import type { Language } from "../../api/types";

/** The server name every client lists it under. */
export const MCP_NAME = "delta-x";

/** The app's command in the ready-made client configuration (`null` when there is none). */
export function mcpCommand(clientConfig: string | null | undefined): string | null {
  if (!clientConfig) return null;
  try {
    const parsed = JSON.parse(clientConfig) as { mcpServers?: Record<string, { command?: unknown }> };
    const command = parsed.mcpServers?.[MCP_NAME]?.command;
    return typeof command === "string" && command ? command : null;
  } catch {
    return null;
  }
}

/** The prompt to paste into the AI assistant. `windows`: the app runs on Windows. */
export function mcpInstallPrompt({ lang, command, windows }: { lang: Language; command: string; windows: boolean }): string {
  const json = JSON.stringify(command);
  const quoted = `"${command}"`;
  const desktop = windows ? "%APPDATA%\\Claude\\claude_desktop_config.json" : "~/Library/Application Support/Claude/claude_desktop_config.json";
  const cursor = windows ? "%USERPROFILE%\\.cursor\\mcp.json" : "~/.cursor/mcp.json";
  const codex = windows ? "%USERPROFILE%\\.codex\\config.toml" : "~/.codex/config.toml";
  const gemini = windows ? "%USERPROFILE%\\.gemini\\settings.json" : "~/.gemini/settings.json";
  const entry = `"${MCP_NAME}": { "command": ${json}, "args": ["mcp"] }`;
  const toml = `[mcp_servers.${MCP_NAME}]\ncommand = ${json}\nargs = ["mcp"]`;
  if (lang === "vi") {
    return `Hãy cài MCP server của Delta X Software Pro (phần mềm điều khiển robot Delta X) cho chính bạn, để bạn xem và điều khiển được robot của tôi qua phần mềm đó.

Thông tin server:
- Tên: ${MCP_NAME}
- Kiểu: stdio
- Lệnh: ${command}
- Tham số: mcp
- Không cần địa chỉ, token hay biến môi trường: lệnh này tự tìm phần mềm đang mở trên máy.

Cách cài, theo ứng dụng AI bạn đang chạy:
- Claude Code: chạy \`claude mcp add ${MCP_NAME} --scope user -- ${quoted} mcp\`
- Codex: chạy \`codex mcp add ${MCP_NAME} -- ${quoted} mcp\`, hoặc thêm vào ${codex}:
  \`\`\`toml
  ${toml.split("\n").join("\n  ")}
  \`\`\`
- Claude Desktop: thêm vào mục "mcpServers" trong ${desktop}: ${entry}. Sau đó tôi phải thoát hẳn Claude Desktop và mở lại.
- Cursor: thêm vào mục "mcpServers" trong ${cursor}: ${entry}
- Gemini CLI: thêm vào mục "mcpServers" trong ${gemini}: ${entry}
- Ứng dụng khác: dùng lệnh hoặc file cấu hình MCP của chính nó, với đúng lệnh và tham số trên.

Luật:
- Sửa file cấu hình thì giữ nguyên các server khác, giữ file đúng JSON/TOML, và sao lưu file trước khi sửa. File chưa có thì tạo mới.
- Nếu bạn không tự chạy lệnh hay sửa file được (đang chat), hãy chỉ tôi từng bước, kèm đoạn cấu hình đầy đủ để tôi dán.
- Sau khi cài: nếu cần khởi động lại ứng dụng AI thì nói tôi. Khi dùng được, gọi công cụ get_status của server ${MCP_NAME} để kiểm tra, rồi cho tôi biết kết quả.
- Delta X Software Pro phải đang mở, với Cài đặt → Điều khiển bằng AI → "Cho AI kết nối" đang bật. Mặc định AI chỉ được xem; chỉ tôi mới bật được "Cho AI điều khiển thiết bị". Đừng tìm cách bật nó thay tôi.`;
  }
  return `Install the MCP server of Delta X Software Pro (the software that drives Delta X robots) for yourself, so you can see and drive my robots through it.

The server:
- Name: ${MCP_NAME}
- Type: stdio
- Command: ${command}
- Arguments: mcp
- No address, token or environment variable needed: the command finds the running app on this computer by itself.

How to install it, by the AI app you are running in:
- Claude Code: run \`claude mcp add ${MCP_NAME} --scope user -- ${quoted} mcp\`
- Codex: run \`codex mcp add ${MCP_NAME} -- ${quoted} mcp\`, or add to ${codex}:
  \`\`\`toml
  ${toml.split("\n").join("\n  ")}
  \`\`\`
- Claude Desktop: add to "mcpServers" in ${desktop}: ${entry}. Then I must quit Claude Desktop completely and open it again.
- Cursor: add to "mcpServers" in ${cursor}: ${entry}
- Gemini CLI: add to "mcpServers" in ${gemini}: ${entry}
- Another app: use its own MCP command or configuration file, with exactly this command and argument.

Rules:
- When you edit a configuration file, keep the other servers, keep the file valid JSON/TOML, and back it up first. Create it if it does not exist.
- If you cannot run commands or edit files yourself (a chat), walk me through it step by step, with the full configuration to paste.
- After installing: tell me if the AI app must be restarted. Once it works, call the get_status tool of the ${MCP_NAME} server to check, and tell me what it says.
- Delta X Software Pro must be open, with Settings → AI control → "Let AI connect" on. By default an AI can only look; only I can turn on "Allow AI to control devices". Never try to turn it on yourself.`;
}
