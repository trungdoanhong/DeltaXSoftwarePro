//! Fixed limits of the device runtime. Everything a user may change lives in
//! `SafetySettings`; these are the bounds the runtime itself needs to stay responsive.

use std::time::Duration;

/// Device log ring size (lines, all devices together).
pub(crate) const LOG_CAPACITY: usize = 50_000;
/// `LogQuery.limit == 0`.
pub(crate) const LOG_PAGE_DEFAULT: usize = 500;
pub(crate) const LOG_PAGE_MAX: usize = 10_000;
/// Finished commands kept for `command(id)`.
pub(crate) const HISTORY_CAPACITY: usize = 2_000;
/// Commands one device may have waiting; more are refused with `busy`.
pub(crate) const QUEUE_LIMIT: usize = 1_000;

/// Opening a link (the opener has its own limits; this is the backstop).
pub(crate) const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// One line written to a link.
pub(crate) const WRITE_TIMEOUT: Duration = Duration::from_millis(1_000);
/// Closing a link.
pub(crate) const CLOSE_TIMEOUT: Duration = Duration::from_millis(400);

/// How long the handshake is retried: a board may reset and print a banner when its port
/// opens, and miss the first attempts.
pub(crate) const HANDSHAKE_BUDGET: Duration = Duration::from_secs(3);
/// A handshake that got no answer is sent again after this long.
pub(crate) const HANDSHAKE_RETRY_EVERY: Duration = Duration::from_millis(1_000);
/// When connecting a known serial profile, allow one more query on the same open port.
/// Some boards are still booting at the usual last attempt (about two seconds).
pub(crate) const SERIAL_HANDSHAKE_BUDGET: Duration =
    HANDSHAKE_BUDGET.saturating_add(HANDSHAKE_RETRY_EVERY);
/// Shortest / longest wait for one handshake attempt, whatever the profile says.
pub(crate) const HANDSHAKE_TRY_MIN: Duration = Duration::from_millis(20);
pub(crate) const HANDSHAKE_TRY_MAX: Duration = Duration::from_secs(5);
/// After a handshake that needed several attempts, stray duplicate replies are swallowed
/// for this long.
pub(crate) const HANDSHAKE_DRAIN: Duration = Duration::from_millis(150);

/// After a stop: the line must be quiet this long before new commands are accepted…
pub(crate) const SETTLE_QUIET: Duration = Duration::from_millis(300);
/// …but never longer than this in total (a device with automatic reports is never quiet).
pub(crate) const SETTLE_MAX: Duration = Duration::from_millis(1_000);
/// Longest a stop call waits for its stop lines and settle window.
pub(crate) const STOP_WAIT: Duration = Duration::from_millis(2_500);

/// Longest `disconnect` waits for the session task before it is aborted.
pub(crate) const DISCONNECT_WAIT: Duration = Duration::from_millis(1_500);
/// Grace period for an aborted session task to finish its cleanup.
pub(crate) const ABORT_WAIT: Duration = Duration::from_millis(200);

/// `shutdown`: time for the stop lines to reach the devices, then for the links to close.
pub(crate) const SHUTDOWN_STOP_WAIT: Duration = Duration::from_millis(500);
pub(crate) const SHUTDOWN_CLOSE_WAIT: Duration = Duration::from_millis(1_000);

/// Minimum spacing of `device` events for one device (bursts are coalesced).
pub(crate) const DEVICE_EVENT_INTERVAL: Duration = Duration::from_millis(50);

/// Hold-to-jog (safety rule 10).
pub(crate) const JOG_HEARTBEAT_MS: u64 = 450;
pub(crate) const JOG_MAX_MS: u64 = 30_000;
/// While the firmware jogs, where the machine is is asked about this often, so the readout
/// and the 3D view follow it.
pub(crate) const FIRMWARE_JOG_LOOK_MS: u64 = 100;
/// How fast a held joint of an arm turns when the caller names no speed (degrees/s).
pub(crate) const JOINT_JOG_DEG_S: f64 = 10.0;
/// One jog segment lasts about this long at the jog feed, so a released button stops soon.
pub(crate) const JOG_SEGMENT_SECONDS: f64 = 0.1;
/// Longest single jog segment (mm), whatever the feed.
pub(crate) const JOG_SEGMENT_MAX_MM: f64 = 50.0;
/// Feed assumed for sizing segments when neither the request, the device state nor the
/// profile gives one (mm/s).
pub(crate) const JOG_FALLBACK_FEED: f64 = 20.0;

/// Follow (the robot after the mouse): one segment lasts about this long, so the robot is
/// never more than this behind the target's planner, nor this ahead of a released button.
pub(crate) const FOLLOW_SEGMENT_SECONDS: f64 = 0.1;
/// Follow acceleration (mm/s²): the speed changes by at most 40 mm/s from one segment to
/// the next, about the start speed a Delta X 2 uses for every move anyway.
pub(crate) const FOLLOW_ACCEL: f64 = 400.0;
/// A follow that turns the tool (a six-axis arm): at most this fast (degrees/s), and the turn
/// speed changes by at most this much per second (degrees/s²). Slower than a move: a turn
/// swings the tool's far end round.
pub(crate) const FOLLOW_TURN_TOP: f64 = 45.0;
pub(crate) const FOLLOW_TURN_ACCEL: f64 = 180.0;
/// A turn smaller than this (degrees) is not made: the phone's own wobble.
pub(crate) const FOLLOW_TURN_MIN: f64 = 0.2;
