// Prevents an extra console window on Windows in release builds.
// `deltax-pro mcp` still works there: MCP clients launch it with redirected (piped) stdio
// handles, which a GUI-subsystem process inherits and uses normally.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Command-line modes run before Tauri (and its single-instance check) starts.
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("mcp") => std::process::exit(deltax_mcp::cli_main(args)),
        Some("--version") | Some("-V") => {
            println!("Delta X Software Pro {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        _ => {}
    }
    deltax_pro_lib::run()
}
