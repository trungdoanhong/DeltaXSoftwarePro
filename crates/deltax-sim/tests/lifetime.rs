//! `open_link` lifetime: the device behind the link is created for that link and ends when
//! the host closes or drops it.
//!
//! The end of a device is only visible in its log, so this file installs a log collector for
//! the whole test process. It holds a single test on purpose.

mod common;

use common::*;
use deltax_sim::{open_link, SimOptions};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Collects what the simulator logs.
struct Log(Arc<Mutex<Vec<String>>>);

struct Message(String);

impl tracing::field::Visit for Message {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

impl tracing::Subscriber for Log {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.target().starts_with("deltax_sim")
    }

    fn new_span(&self, _attributes: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut message = Message(String::new());
        event.record(&mut message);
        self.0.lock().expect("log").push(message.0);
    }

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

#[tokio::test(start_paused = true)]
async fn open_link_device_ends_when_its_link_closes() {
    let log = Arc::new(Mutex::new(Vec::new()));
    tracing::subscriber::set_global_default(Log(log.clone())).expect("the only subscriber");
    let logged = |text: &str| log.lock().expect("log").iter().any(|line| line == text);
    let pause = |millis| tokio::time::sleep(Duration::from_millis(millis));

    let mut host = Host::new(open_link("slider-x", SimOptions::default()).unwrap());
    assert_eq!(host.description(), "simulator slider-x");
    host.exchange("M321 60", "Ok").await;
    // Traffic is logged, and the device is still there a minute later although nobody
    // holds a `Simulator` handle.
    assert!(logged("#1 -> M321 60"));
    assert!(logged("#1 <- Ok"));
    pause(60_000).await;
    host.exchange("M321 70", "Ok").await;
    assert!(!logged("simulator slider-x stopped"));
    // The host closes its link: nothing is left that could reach the device, so it ends.
    host.close().await;
    pause(500).await;
    assert!(logged("link #1 detached"));
    assert!(logged("simulator slider-x stopped"));

    // Dropping the link without closing it has the same effect.
    let host = Host::new(open_link("x-encoder", SimOptions::default()).unwrap());
    pause(500).await;
    assert!(!logged("simulator x-encoder stopped"));
    drop(host);
    pause(500).await;
    assert!(logged("simulator x-encoder stopped"));

    // A model that does not exist starts nothing.
    assert!(open_link("delta-x-9", SimOptions::default()).is_err());
    assert!(!logged("simulator delta-x-9 stopped"));
}
