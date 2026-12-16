//! Vision: finding parts in a picture and telling the robot where they are.
//!
//! ```text
//!  camera / picture file / practice scene ──▶ Frame ──▶ detect (per part: mask → blobs)
//!                                                          │
//!                         calibration (pixels → robot mm) ─┴─▶ parts in robot coordinates
//! ```
//!
//! Pure Rust, no OpenCV: the pictures a pick-and-place cell needs (parts that stand out by
//! colour or brightness on a table) do not need more, and the app stays one small binary on
//! every system.
//!
//! OWNER: vision.

pub mod belt;
pub mod belt_speed;
pub mod bin;
pub mod board;
pub mod calib;
#[cfg(feature = "camera")]
mod camera;
pub mod cell;
pub mod charuco;
pub mod codes;
pub mod detect;
pub mod document;
pub mod external;
pub mod frame;
pub mod http;
#[cfg(feature = "industrial")]
mod industrial;
pub mod inspect;
pub mod kinds;
pub mod launch;
pub mod light;
pub mod model;
pub mod ocr;
pub mod pose;
pub mod print;
pub mod scene;
mod service;
pub mod shape;
pub mod teach;
pub mod world;

pub use frame::Frame;
pub use scene::Scene;
pub use service::{
    is_depth_camera, is_industrial, is_practice_camera, BeltDrive, CameraSource, RobotAt,
    SearchFound, Sighting, TriggerCursor, VisionService, ARM_MOUNT, ARM_PRACTICE_JOB,
    ARM_Z_TOLERANCE, BELT_PRACTICE_JOB, BIN_PRACTICE_JOB, CHECKS_PRACTICE_JOB, CLEAR_PRACTICE_JOB,
    CODES_PRACTICE_JOB, GLOSSY_PRACTICE_JOB, KINDS_PRACTICE_JOB, MAX_KINDS, PRACTICE_ARM_AT,
    PRACTICE_JOB, SIM_ARM_CAMERA, SIM_BELT_CAMERA, SIM_BIN_CAMERA, SIM_CAMERA, SIM_CHECKS_CAMERA,
    SIM_CLEAR_CAMERA, SIM_CODES_CAMERA, SIM_KINDS_CAMERA, SIM_LEFT_CAMERA, SIM_RIGHT_CAMERA,
    SIM_SHAPES_CAMERA, SIM_SHINY_CAMERA, SIM_TEXT_CAMERA, TEXT_PRACTICE_JOB, WIDE_PRACTICE_JOB,
};
