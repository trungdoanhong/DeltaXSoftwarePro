//! Keep the app on time while it drives devices.
//!
//! An operating system slows an app it thinks nobody is using: macOS "App Nap" stretches the
//! timers of an app whose window is covered while the user is away (a 3 s timeout fired after
//! 8 s, a cell running for 20 minutes lost a fifth of its parts and then faulted), and
//! Windows slows background processes in the same spirit (EcoQoS, coarse timers). While a
//! device is connected the app tells the system it is doing work the user asked for and that
//! is latency critical; while the cell runs programs, the computer must not fall asleep
//! either (the display may). With nothing connected the app is an ordinary app again.

use deltax_core::{CellMode, ConnectionState, Engine};
use std::sync::Arc;
use std::time::Duration;

/// How often the devices and the cell are looked at.
const CHECK_EVERY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Need {
    /// Nothing connected: the system may slow the app down.
    Nothing,
    /// A device is connected: no slowing down.
    OnTime,
    /// Programs are running: no slowing down, and no sleep of the computer.
    OnTimeAndAwake,
}

fn need(engine: &Engine) -> Need {
    if matches!(
        engine.cell_state().mode,
        CellMode::AutoRunning | CellMode::Stopping | CellMode::Recovering
    ) {
        return Need::OnTimeAndAwake;
    }
    let connected = engine
        .list_devices()
        .iter()
        .any(|d| d.connection != ConnectionState::Disconnected);
    if connected {
        Need::OnTime
    } else {
        Need::Nothing
    }
}

/// Watch the engine on a thread of its own for the life of the app.
pub fn watch(engine: Arc<Engine>) {
    let spawned = std::thread::Builder::new()
        .name("awake".into())
        .spawn(move || {
            let mut hold = platform::Hold::new();
            let mut current = Need::Nothing;
            loop {
                let wanted = need(&engine);
                if wanted != current {
                    tracing::info!(?wanted, "asking the system to keep the app on time");
                    hold.set(wanted);
                    current = wanted;
                }
                std::thread::sleep(CHECK_EVERY);
            }
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "cannot watch for devices to keep the app on time");
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::Need;
    use objc2::rc::Retained;
    use objc2::runtime::{NSObjectProtocol, ProtocolObject};
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

    /// The activity macOS was told about, ended when replaced.
    pub struct Hold {
        activity: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    }

    impl Hold {
        pub fn new() -> Self {
            Self { activity: None }
        }

        pub fn set(&mut self, need: Need) {
            let info = NSProcessInfo::processInfo();
            if let Some(activity) = self.activity.take() {
                // SAFETY: `activity` is what `beginActivityWithOptions_reason` returned.
                unsafe { info.endActivity(&activity) };
            }
            let options = match need {
                Need::Nothing => return,
                Need::OnTime => {
                    NSActivityOptions::UserInitiatedAllowingIdleSystemSleep
                        | NSActivityOptions::LatencyCritical
                }
                Need::OnTimeAndAwake => {
                    NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical
                }
            };
            let reason = NSString::from_str("Driving robots and conveyors");
            self.activity = Some(info.beginActivityWithOptions_reason(options, &reason));
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::Need;
    use windows_sys::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, ProcessPowerThrottling, SetProcessInformation,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        PROCESS_POWER_THROTTLING_STATE,
    };

    /// Windows keeps the settings itself; `set` always runs on the watching thread, which
    /// `SetThreadExecutionState` needs.
    pub struct Hold;

    impl Hold {
        pub fn new() -> Self {
            Self
        }

        pub fn set(&mut self, need: Need) {
            let throttling = PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
            let state = PROCESS_POWER_THROTTLING_STATE {
                Version: 1,
                // Taking control with the bits off turns slowing down off; giving control
                // back lets Windows decide again.
                ControlMask: if need == Need::Nothing { 0 } else { throttling },
                StateMask: 0,
            };
            // SAFETY: a valid structure of the size given, for this process.
            let ok = unsafe {
                SetProcessInformation(
                    GetCurrentProcess(),
                    ProcessPowerThrottling,
                    &state as *const _ as *const core::ffi::c_void,
                    std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
                )
            };
            if ok == 0 {
                tracing::warn!("Windows refused to stop slowing the app down");
            }
            let execution = if need == Need::OnTimeAndAwake {
                ES_CONTINUOUS | ES_SYSTEM_REQUIRED
            } else {
                ES_CONTINUOUS
            };
            // SAFETY: plain flags.
            unsafe { SetThreadExecutionState(execution) };
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod platform {
    use super::Need;

    /// Nothing to ask for on this system.
    pub struct Hold;

    impl Hold {
        pub fn new() -> Self {
            Self
        }

        pub fn set(&mut self, _need: Need) {}
    }
}
