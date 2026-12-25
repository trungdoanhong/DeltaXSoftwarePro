use std::time::Duration;

/// Keep a paused, single-threaded test runtime in step with the simulated PLC.
/// The Modbus gateway polls on a separate wall-clock thread. Give it at least
/// one real millisecond per simulated millisecond, even on a fast runner.
/// A scheduling delay then holds the belt and the tool sampler together.
#[allow(dead_code)]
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

/// Someone at the app says that the program was checked on the machine: the robots of these
/// tests are simulators on a TCP port, real ones to the app.
#[allow(dead_code)]
pub fn tick(engine: &deltax_core::Engine, program: &str, device: &str) {
    let revision = engine
        .get_program(program)
        .expect("a program")
        .meta
        .revision;
    engine
        .set_program_check(
            program,
            true,
            Some(device.to_string()),
            revision,
            deltax_core::CommandOrigin::Manual,
        )
        .expect("ticked");
}

/// Starting it is refused until someone has checked it.
#[allow(dead_code)]
pub fn refused_until_checked(engine: &deltax_core::Engine, program: &str, device: &str) {
    let options = deltax_core::RunOptions {
        default_device: Some(device.to_string()),
        from_line: None,
    };
    let refused = engine
        .run_program(program, options, deltax_core::CommandOrigin::Manual)
        .expect_err("not checked yet");
    assert_eq!(refused.code, deltax_core::ErrorCode::ConfirmRequired);
}
