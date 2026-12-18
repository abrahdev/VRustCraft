//! Pure VR/XR support for Horizon.
//!
//! This crate holds only platform-independent logic: OpenXR-to-Minecraft pose and stereo
//! projection math ([`math`]), persistent VR settings ([`config`]), Touch Plus controller
//! mapping ([`input`]) and comfort helpers ([`comfort`]). It has no FFI, no `wgpu` and no
//! Android dependency, so it builds unchanged on the host and on Android.
//!
//! The OpenXR loader/FFI, swapchain and `wgpu` stereo submission layers live in separate
//! modules (or a separate adapter crate) outside this pure layer. Graphics and input adapters
//! translate native OpenXR values into the types here and translate the results back to the
//! engine (for example to Starling's `PadState` and to its frame `Globals.view_proj`).

pub mod comfort;
pub mod config;
pub mod input;
pub mod math;

pub use comfort::{
    SnapTurnState, calibrate_floor, snap_turn_direction, teleport_arc, vignette_intensity,
};
pub use config::{ComfortConfig, ConfigError, VrConfig};
pub use input::{
    ActionBindings, Edges, GameAction, InputConfig, ParseGameActionError, VrButton, VrHand,
    VrInputFrame, action_bits, apply_radial_deadzone, look_delta, move_vector, snap_requested,
};
pub use math::{
    EYE_HEIGHT, Fov, Pose, SnapTurnAccumulator, StageWorld, asymmetric_projection,
    asymmetric_projection_zero_to_one, eye_view, floor_offset, head_pose_in_world, look_direction,
    look_yaw_pitch, smooth_turn, snap_turn, view_projection, world_from_stage, yaw_pitch_quat,
};
