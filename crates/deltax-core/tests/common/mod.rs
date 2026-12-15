use std::time::Duration;

/// Keep a paused, single-threaded test runtime in step with the simulated PLC.
/// The Modbus gateway polls on a separate wall-clock thread. Give it at least
/// one real millisecond per simulated millisecond, even on a fast runner.
/// A scheduling delay then holds the belt and the tool sampler together.
pub fn pace_plc() -> tokio::task::JoinHandle<()> {
    tokio::spawn(async {
        let mut last = tokio::time::Instant::now();
        loop {
            tokio::time::sleep(Duration::from_millis(1)).await;
            let now = tokio::time::Instant::now();
            std::thread::sleep(now - last);
            last = now;
        }
    })
}
