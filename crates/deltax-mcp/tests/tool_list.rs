//! The browser preview shows the same AI tools as the app: `src/api/mock/project/mcpTools.json`
//! is what this crate serves. After a change of the tools:
//!
//! ```text
//! UPDATE_FIXTURES=1 cargo test -p deltax-mcp --test tool_list
//! ```

#[test]
fn the_browser_preview_lists_the_tools_this_build_serves() {
    let rows: Vec<String> = deltax_mcp::tools()
        .iter()
        .map(|tool| format!("  {}", serde_json::to_string(tool).unwrap()))
        .collect();
    let built = format!("[\n{}\n]\n", rows.join(",\n"));
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src/api/mock/project/mcpTools.json"
    );
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        std::fs::write(path, built).unwrap();
        return;
    }
    let text = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        text.replace("\r\n", "\n") == built,
        "{path} is out of date; run UPDATE_FIXTURES=1 cargo test -p deltax-mcp --test tool_list"
    );
}
