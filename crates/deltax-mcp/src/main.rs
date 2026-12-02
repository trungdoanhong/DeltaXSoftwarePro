//! `deltax-mcp`: the stdio MCP server as a standalone development binary.
//!
//! Same code path as `<app> mcp` (the shipped entry point), without the Tauri shell:
//! `deltax-mcp` proxies to the running app, `deltax-mcp --headless` runs its own engine.

fn main() {
    std::process::exit(deltax_mcp::cli_main(std::env::args().skip(1)));
}
