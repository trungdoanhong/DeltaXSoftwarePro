//! Command line of `<app> mcp` and of the `deltax-mcp` dev binary.

use crate::server::VERSION;
use crate::stdio::{is_app_dir, run_headless, run_proxy, HeadlessOptions};
use deltax_core::APP_NAME;
use std::path::PathBuf;
use std::time::Duration;

const HELP: &str = "\
Delta X Software Pro MCP server (stdio): lets AI assistants see and, when the operator
allows it, control the app.

USAGE:
    <app> mcp [OPTIONS]

By default it works through the running app: tool calls act in the app's window. Turn on
the AI control server in the app (Settings → AI control) first. While the app is closed,
the tools are listed and every call says what to do.

OPTIONS:
    --headless          Run the app's engine inside this process, without the window
                        (scripts, CI). Never while the app is open on the same data dir.
    --data-dir <DIR>    Data dir to use (default: the app's own).
    --allow-control     With --headless and a --data-dir of your own: allow control tools
                        for this run. The app's data dir keeps the operator's choice.
    -V, --version       Print the version.
    -h, --help          Print this help.

stdout carries MCP only; logs go to stderr (RUST_LOG=debug for more).";

#[derive(Debug, Default, PartialEq)]
struct Options {
    headless: bool,
    data_dir: Option<PathBuf>,
    allow_control: bool,
}

enum Parsed {
    Run(Options),
    Exit(i32),
}

fn parse(args: impl Iterator<Item = String>) -> Parsed {
    let mut options = Options::default();
    let mut args = args.peekable();
    // `<app> mcp …` passes what follows `mcp`; the dev binary may get it too.
    if args.peek().map(String::as_str) == Some("mcp") {
        args.next();
    }
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--headless" => options.headless = true,
            "--allow-control" => options.allow_control = true,
            "--data-dir" => match args.next() {
                Some(dir) => options.data_dir = Some(PathBuf::from(dir)),
                None => return Parsed::Exit(usage_error("--data-dir needs a folder")),
            },
            other if other.starts_with("--data-dir=") => {
                options.data_dir = Some(PathBuf::from(&other["--data-dir=".len()..]));
            }
            "-V" | "--version" => {
                println!("deltax-mcp {VERSION}");
                return Parsed::Exit(0);
            }
            "-h" | "--help" => {
                println!("{HELP}");
                return Parsed::Exit(0);
            }
            other => return Parsed::Exit(usage_error(&format!("unknown argument \"{other}\""))),
        }
    }
    if options.allow_control && !options.headless {
        return Parsed::Exit(usage_error(
            "--allow-control works only with --headless: the app's own setting decides otherwise",
        ));
    }
    Parsed::Run(options)
}

pub(crate) fn run(args: impl Iterator<Item = String>) -> i32 {
    let options = match parse(args) {
        Parsed::Run(options) => options,
        Parsed::Exit(code) => return code,
    };
    init_logging();
    let Some(data_dir) = options
        .data_dir
        .clone()
        .or_else(deltax_core::default_data_dir)
    else {
        eprintln!("mcp: cannot find the {APP_NAME} data folder; pass --data-dir");
        return 1;
    };
    let private_dir = !is_app_dir(&data_dir);
    if options.allow_control && !private_dir {
        eprintln!(
            "mcp: --allow-control needs a --data-dir of your own; on the app's data dir only the operator allows AI control (Settings → AI control)"
        );
        return 2;
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("deltax-mcp")
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("mcp: cannot start the runtime: {e}");
            return 1;
        }
    };
    let served = runtime.block_on(async {
        if options.headless {
            run_headless(HeadlessOptions {
                data_dir,
                private_dir,
                allow_control: options.allow_control,
            })
            .await
        } else {
            run_proxy(data_dir).await
        }
    });
    let code = match served {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("mcp: {e}");
            1
        }
    };
    // tokio's stdin reader is a blocking thread that cannot be interrupted.
    runtime.shutdown_timeout(Duration::from_millis(500));
    code
}

fn usage_error(message: &str) -> i32 {
    eprintln!("mcp: {message}\n\n{HELP}");
    2
}

/// stderr only: stdout is the MCP channel.
fn init_logging() {
    use tracing_subscriber::EnvFilter;
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn,rmcp=off"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> impl Iterator<Item = String> {
        list.iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .into_iter()
    }

    fn options(list: &[&str]) -> Option<Options> {
        match parse(args(list)) {
            Parsed::Run(options) => Some(options),
            Parsed::Exit(_) => None,
        }
    }

    #[test]
    fn arguments() {
        assert_eq!(options(&[]), Some(Options::default()));
        assert_eq!(options(&["mcp"]), Some(Options::default()));
        let headless = options(&[
            "mcp",
            "--headless",
            "--data-dir",
            "/tmp/x",
            "--allow-control",
        ])
        .unwrap();
        assert!(headless.headless && headless.allow_control);
        assert_eq!(headless.data_dir, Some(PathBuf::from("/tmp/x")));
        assert_eq!(
            options(&["--data-dir=/a"]).unwrap().data_dir,
            Some(PathBuf::from("/a"))
        );
        assert!(options(&["--allow-control"]).is_none());
        assert!(options(&["--data-dir"]).is_none());
        assert!(options(&["--bogus"]).is_none());
    }
}
