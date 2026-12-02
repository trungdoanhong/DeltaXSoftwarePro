//! Hot-plug watching: polls the port list and tells the bus when it changed.

use crate::PortWatcher;
use deltax_contract::{Bus, CoreEvent, PortInfo, Result};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::MissedTickBehavior;

/// How often the port list is read.
pub(crate) const POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Reads the current port list (injectable for tests).
pub(crate) type Scanner = Arc<dyn Fn() -> Result<Vec<PortInfo>> + Send + Sync>;

/// Starts the polling task. The first successful scan is the baseline and is not announced;
/// every later scan that differs from the previous one emits `CoreEvent::Ports` with the
/// whole new list. A failed scan is logged once and skipped.
pub(crate) fn spawn(bus: Bus, interval: Duration, scan: Scanner) -> PortWatcher {
    let (stop, mut stopped) = watch::channel(false);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut known: Option<Vec<PortInfo>> = None;
        let mut last_error: Option<String> = None;
        loop {
            // `changed` also returns when the watcher (the sender) is gone.
            tokio::select! {
                biased;
                _ = stopped.changed() => break,
                _ = ticker.tick() => {}
            }
            // Enumeration talks to the OS and can take tens of milliseconds.
            let scan = scan.clone();
            let scanned = tokio::select! {
                biased;
                _ = stopped.changed() => break,
                scanned = tokio::task::spawn_blocking(move || scan()) => scanned,
            };
            let ports = match scanned {
                Ok(Ok(ports)) => {
                    last_error = None;
                    ports
                }
                Ok(Err(e)) => {
                    // The same failure every second would flood the log.
                    if last_error.as_deref() != Some(e.message.as_str()) {
                        tracing::warn!("port scan failed: {}", e.message);
                        last_error = Some(e.message);
                    }
                    continue;
                }
                Err(e) => {
                    tracing::warn!("port scan task failed: {e}");
                    continue;
                }
            };
            if known.as_ref() == Some(&ports) {
                continue;
            }
            if known.is_some() {
                tracing::debug!(count = ports.len(), "serial port list changed");
                bus.emit(CoreEvent::Ports {
                    ports: ports.clone(),
                });
            }
            known = Some(ports);
        }
    });
    PortWatcher { stop }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltax_contract::{Error, ErrorCode, PortKind};
    use parking_lot::Mutex;
    use tokio::sync::broadcast::error::TryRecvError;

    const TICK: Duration = Duration::from_millis(10);

    fn port(name: &str) -> PortInfo {
        PortInfo {
            name: name.into(),
            label: name.into(),
            kind: PortKind::Usb,
            ..PortInfo::default()
        }
    }

    /// A scanner that plays `script` one entry per scan, then repeats the last list forever.
    /// The returned counter tells how many scans ran.
    fn scripted(script: Vec<Result<Vec<PortInfo>>>) -> (Scanner, Arc<Mutex<usize>>) {
        let last = script
            .iter()
            .rev()
            .find_map(|step| step.clone().ok())
            .unwrap_or_default();
        let steps = Mutex::new(script.into_iter());
        let scans = Arc::new(Mutex::new(0usize));
        let counter = scans.clone();
        let scanner: Scanner = Arc::new(move || {
            *counter.lock() += 1;
            steps.lock().next().unwrap_or_else(|| Ok(last.clone()))
        });
        (scanner, scans)
    }

    async fn wait_for_scans(scans: &Mutex<usize>, at_least: usize) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while *scans.lock() < at_least {
            assert!(
                tokio::time::Instant::now() < deadline,
                "the watcher stopped scanning"
            );
            tokio::time::sleep(TICK).await;
        }
    }

    #[tokio::test]
    async fn emits_only_changes_after_the_baseline() {
        let bus = Bus::new();
        let mut events = bus.subscribe();
        let (scanner, scans) = scripted(vec![
            Err(Error::new(ErrorCode::Io, "enumeration failed")),
            Ok(vec![port("A")]),            // baseline: silent
            Ok(vec![port("A")]),            // unchanged
            Ok(vec![port("A"), port("B")]), // + B
            Err(Error::new(ErrorCode::Io, "boom")),
            Ok(vec![port("A"), port("B")]), // unchanged
            Ok(vec![port("B")]),            // - A
            Ok(vec![]),                     // - B
        ]);
        let watcher = spawn(bus.clone(), TICK, scanner);
        // Two scans past the script: everything it produced has been compared.
        wait_for_scans(&scans, 10).await;
        drop(watcher);

        let mut seen = Vec::new();
        loop {
            match events.try_recv() {
                Ok(CoreEvent::Ports { ports }) => seen.push(ports),
                Ok(other) => panic!("unexpected event {other:?}"),
                Err(TryRecvError::Empty) => break,
                Err(e) => panic!("bus error: {e}"),
            }
        }
        assert_eq!(
            seen,
            vec![vec![port("A"), port("B")], vec![port("B")], vec![]]
        );
    }

    #[tokio::test]
    async fn a_changed_description_counts_as_a_change() {
        let bus = Bus::new();
        let mut events = bus.subscribe();
        let mut renamed = port("A");
        renamed.label = "Delta X (A)".into();
        let (scanner, scans) = scripted(vec![Ok(vec![port("A")]), Ok(vec![renamed.clone()])]);
        let _watcher = spawn(bus.clone(), TICK, scanner);
        wait_for_scans(&scans, 4).await;
        assert_eq!(
            events.try_recv().ok(),
            Some(CoreEvent::Ports {
                ports: vec![renamed]
            })
        );
        assert!(events.try_recv().is_err());
    }

    #[tokio::test]
    async fn stops_when_dropped() {
        let bus = Bus::new();
        let (scanner, scans) = scripted(vec![Ok(vec![port("A")])]);
        let watcher = spawn(bus, TICK, scanner);
        wait_for_scans(&scans, 3).await;
        drop(watcher);
        // A scan that was already running may still finish.
        tokio::time::sleep(TICK * 5).await;
        let after_stop = *scans.lock();
        tokio::time::sleep(TICK * 20).await;
        assert_eq!(*scans.lock(), after_stop, "the watcher kept scanning");
    }
}
