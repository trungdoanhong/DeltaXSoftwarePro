// Prevents an extra console window on Windows in release builds.
// `deltax-pro mcp` still works there: MCP clients launch it with redirected (piped) stdio
// handles, which a GUI-subsystem process inherits and uses normally.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Command-line modes run before Tauri (and its single-instance check) starts.
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("mcp") => std::process::exit(deltax_mcp::cli_main(args)),
        // The app without a window (a Raspberry Pi without a screen): the remote door is
        // its interface.
        Some("serve") => std::process::exit(deltax_pro_lib::serve(args)),
        Some("remote") => std::process::exit(deltax_pro_lib::remote_cli(args)),
        Some("--help") | Some("-h") => {
            println!("{}", deltax_pro_lib::USAGE);
            return;
        }
        Some("--version") | Some("-V") => {
            println!("Delta X Software Pro {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        _ => {}
    }
    // WebKitGTK's DMA-BUF renderer draws a garbled window on some Linux GPUs (seen on a
    // Raspberry Pi 5 under labwc). Turn it off unless the user chose otherwise. Set here,
    // while the process still has one thread, before WebKit starts.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    deltax_pro_lib::run()
}
