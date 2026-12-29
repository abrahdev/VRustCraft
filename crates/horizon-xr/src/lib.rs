//! Pure VR/XR support for Horizon.
//!
//! This crate holds only platform-independent logic: OpenXR-to-Minecraft pose and stereo
//! projection math ([`math`]), persistent VR settings ([`config`]), Touch Plus controller
//! mapping ([`input`]), comfort helpers ([`comfort`]) and locomotion/teleport policies
//! ([`locomotion`]). It has no FFI, no `wgpu` and no Android dependency, so it builds
//! unchanged on the host and on Android.
//!
//! The OpenXR loader/FFI, swapchain and `wgpu` stereo submission layers live in separate
//! modules (or a separate adapter crate) outside this pure layer. Graphics and input adapters
//! translate native OpenXR values into the types here and translate the results back to the
//! engine (for example to Starling's `PadState` and to its frame `Globals.view_proj`).

pub mod comfort;
pub mod config;
pub mod input;
pub mod locomotion;
pub mod math;

pub use comfort::{
    AUTO_CALIBRATION_DEFAULT_HEIGHT, AUTO_CALIBRATION_WINDOW_S, ComfortMode,
    FOV_REDUCTION_FULL_SPEED, FOV_REDUCTION_MIN_SCALE, FOV_REDUCTION_OFFSET_DEFAULT,
    FOV_REDUCTION_STRENGTH, SEATED_EYE_HEIGHT, SnapTurnState, WalkInPlaceConfig,
    WalkInPlaceDetector, average_height_in_window, calibrate_floor, calibrated_eye_height,
    calibrated_player_height, fov_reduction, fov_reduction_amount, fov_reduction_with,
    snap_turn_direction, teleport_arc, vignette_intensity,
};
pub use config::{
    ArmMode, ComfortConfig, ConfigError, HudLockMode, SMOOTH_TURN_DEGREES_PER_SECOND,
    SMOOTH_TURN_DEGREES_PER_TICK, SNAP_TURN_DEGREES_DEFAULT, SNAP_TURN_THRESHOLD_DEFAULT,
    TELEPORT_MAX_DISTANCE_DEFAULT, TURN_INCREMENT_OPTIONS, UiMode, VrConfig,
};
pub use input::{
    ActionBindings, DEFAULT_DEADZONE, DIGITAL_AXIS_THRESHOLD, Edges, GameAction, InputConfig,
    ParseGameActionError, ResolvedInput, VrButton, VrHand, VrInputFrame, action_bits,
    apply_axis_deadzone, apply_radial_deadzone, axis_to_digital_movement, look_axes, look_delta,
    move_vector, movement_axes, raw_look_axes, raw_movement_axes, resolve_input, snap_requested,
};
pub use locomotion::{
    DEFAULT_ACCELERATION, DEFAULT_DECELERATION, DEFAULT_SPRINT_SPEED, DEFAULT_SPRINT_THRESHOLD,
    DEFAULT_WALK_SPEED, FreeMoveMode, LocomotionConfig, LocomotionState, LocomotionStep,
    MotionHistory, RunInPlaceOutput, RunInPlaceTracker, TELEPORT_ARC_ENERGY_PER_STEP,
    TELEPORT_ARC_GRAVITY_PER_STEP, TELEPORT_ARC_MAX_STEPS, TELEPORT_ARC_SPEED_PER_STEP,
    TELEPORT_ARC_STEP_SECONDS, TELEPORT_ARC_TICK_HZ, TELEPORT_ENERGY_COST_PER_BLOCK,
    TELEPORT_ENERGY_MAX, TELEPORT_ENERGY_RECHARGE_PER_S, TELEPORT_ENERGY_RECHARGE_PER_TICK,
    TELEPORT_ENERGY_TICK_HZ, TELEPORT_EXHAUSTION_PER_BLOCK, TELEPORT_LIMIT_DOWN_DEFAULT,
    TELEPORT_LIMIT_HORIZ_DEFAULT, TELEPORT_LIMIT_UP_DEFAULT, TeleportCost, TeleportDestination,
    TeleportEnergy, TeleportError, TeleportHit, horizontal_gaze_direction, plan_teleport,
    planar_move_direction, snap_to_block_center, snap_to_block_surface, teleport_arc_vivecraft,
    teleport_arc_vivecraft_rolled, teleport_energy_cost, teleport_exhaustion, teleport_launch_axis,
    validate_teleport_destination, wants_sprint,
};
pub use math::{
    EYE_HEIGHT, Fov, Pose, SnapTurnAccumulator, StageWorld, asymmetric_projection,
    asymmetric_projection_zero_to_one, eye_view, floor_offset, head_pose_in_world, look_direction,
    look_yaw_pitch, smooth_turn, snap_turn, view_projection, world_from_stage, yaw_pitch_quat,
};
