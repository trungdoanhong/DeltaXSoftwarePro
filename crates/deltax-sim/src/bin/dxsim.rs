//! `dxsim` — run a simulated Delta X device on a TCP port and/or a pseudo-terminal, for
//! manual tests with the app, PortLab or any terminal.
//!
//! ```text
//! dxsim --model delta-x-3 --tcp 127.0.0.1:8844 --pty --time-scale 5 --homed
//! dxsim --list
//! ```
//!
//! It prints where it listens on stdout, logs every line of traffic on stderr and runs until
//! Ctrl+C.
//!
//! OWNER: sim.

use deltax_sim::{SimOptions, Simulator};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

const DEFAULT_TCP: &str = "127.0.0.1:8844";

const USAGE: &str = "\
dxsim - simulated Delta X device

Usage:
  dxsim --model <id> [--tcp <addr:port>] [--pty] [--time-scale <n>] [--homed] [--belt <mm/s>]
  dxsim --list

Options:
  --model <id>       device to simulate (see --list); options such as
                     delta-x-2?position=comma select the other reading of an open conflict
  --tcp <addr:port>  serve on this TCP address (default 127.0.0.1:8844 when --pty is not given)
  --pty              serve on a pseudo-terminal (unix); its path is printed
  --time-scale <n>   run simulated time n times faster than real time (default 1)
  --homed            start already homed
  --belt <mm/s>      conveyor/encoder only: speed of a belt moved by something else
  --list             print the model ids and exit
  --help             print this text and exit";

#[derive(Debug, Default, PartialEq)]
struct Args {
    model: Option<String>,
    tcp: Option<String>,
    pty: bool,
    time_scale: Option<f64>,
    homed: bool,
    belt: Option<f64>,
    list: bool,
    help: bool,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        let number = |name: &str, text: String| {
            text.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| format!("{name} needs a number, not {text}"))
        };
        match arg.as_str() {
            "--model" => parsed.model = Some(value("--model")?),
            "--tcp" => parsed.tcp = Some(value("--tcp")?),
            "--pty" => parsed.pty = true,
            "--time-scale" => {
                parsed.time_scale = Some(number("--time-scale", value("--time-scale")?)?);
            }
            "--homed" => parsed.homed = true,
            "--belt" => parsed.belt = Some(number("--belt", value("--belt")?)?),
            "--list" => parsed.list = true,
            "--help" | "-h" => parsed.help = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(parsed)
}

/// Prints the simulator's traffic events on stderr, one line each, with the time since start.
struct StderrLog {
    start: Instant,
    next_span: AtomicU64,
}

struct Message(String);

impl tracing::field::Visit for Message {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

impl tracing::Subscriber for StderrLog {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.target().starts_with("deltax_sim")
    }

    fn new_span(&self, _attributes: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(self.next_span.fetch_add(1, Ordering::Relaxed))
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut message = Message(String::new());
        event.record(&mut message);
        eprintln!("{:9.3}  {}", self.start.elapsed().as_secs_f64(), message.0);
    }

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("dxsim: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if args.help {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.list {
        for model in Simulator::models() {
            println!("{model}");
        }
        return ExitCode::SUCCESS;
    }
    match run(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("dxsim: {message}");
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Args) -> Result<(), String> {
    let Some(model) = args.model else {
        return Err(format!("--model is required\n\n{USAGE}"));
    };
    if cfg!(not(unix)) && args.pty {
        return Err("--pty needs a unix system; use --tcp".to_string());
    }
    let log = StderrLog {
        start: Instant::now(),
        next_span: AtomicU64::new(1),
    };
    // Only fails when a subscriber is already installed, which cannot happen here.
    let _ = tracing::subscriber::set_global_default(log);

    let options = SimOptions {
        time_scale: args.time_scale.unwrap_or(1.0),
        start_homed: args.homed,
    };
    let simulator = Simulator::spawn(&model, options).map_err(|e| e.to_string())?;
    if let Some(speed) = args.belt {
        simulator
            .set_input("belt", speed)
            .map_err(|e| format!("--belt: {e}"))?;
    }

    // Without --pty and --tcp there would be nothing to connect to: serve the default port.
    let tcp = args
        .tcp
        .or_else(|| (!args.pty).then(|| DEFAULT_TCP.to_string()));
    if let Some(addr) = tcp {
        let bound = simulator
            .serve_tcp(&addr)
            .await
            .map_err(|e| format!("cannot listen on {addr}: {e}"))?;
        println!("dxsim: {model} listening on tcp {bound}");
    }
    #[cfg(unix)]
    if args.pty {
        let path = simulator
            .serve_pty()
            .map_err(|e| format!("cannot open a pseudo-terminal: {e}"))?;
        println!("dxsim: {model} listening on pty {}", path.display());
    }
    println!("dxsim: press Ctrl+C to stop");

    tokio::signal::ctrl_c()
        .await
        .map_err(|e| format!("cannot wait for Ctrl+C: {e}"))?;
    simulator.shutdown();
    println!("dxsim: stopped");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args, String> {
        parse_args(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn parses_the_documented_command_line() {
        let args = parse(&[
            "--model",
            "delta-x-3",
            "--tcp",
            "127.0.0.1:8844",
            "--pty",
            "--time-scale",
            "5",
            "--homed",
        ])
        .unwrap();
        assert_eq!(
            args,
            Args {
                model: Some("delta-x-3".into()),
                tcp: Some("127.0.0.1:8844".into()),
                pty: true,
                time_scale: Some(5.0),
                homed: true,
                ..Args::default()
            }
        );
        assert!(parse(&["--list"]).unwrap().list);
        assert_eq!(parse(&["--belt", "-120.5"]).unwrap().belt, Some(-120.5));
    }

    #[test]
    fn rejects_bad_arguments() {
        assert!(parse(&["--model"]).is_err());
        assert!(parse(&["--time-scale", "fast"]).is_err());
        assert!(parse(&["--frobnicate"]).is_err());
    }
}
