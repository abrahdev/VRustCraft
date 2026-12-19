//! Pure VR world interaction logic for Horizon.
//!
//! This crate is the reusable, engine-independent layer for T4 (VR world interaction). It
//! depends only on `glam`, `serde` and `thiserror`: no OpenXR, `wgpu`, Android or gameplay
//! crate is linked here, so it builds unchanged on the host and on Android.
//!
//! * [`raycast`]: voxel DDA raycasting ([`VoxelRay`] -> [`RayHit`], [`BlockFace`]) and
//!   hand/head target selection with per-source reach and a click cooldown.
//! * [`interaction`]: the VR action state machine ([`InteractState`],
//!   [`InteractMachine`]), trigger/grip hysteresis, adjacent-face placement
//!   (`block + normal`), player/entity AABB overlap checks and placement/breaking
//!   cooldowns, emitting [`WorldAction`] values.
//! * [`hands`]: hand/controller pose tracking, a deterministic two-bone arm IK solver
//!   (shoulder, elbow, hand with configurable upper/lower lengths) and two-handed grip
//!   distance/orientation utilities.
//!
//! # Integration with Starling (`horizon-client` / `Game`)
//!
//! The crate deliberately keeps all engine-specific work behind small adapters in
//! `crates/horizon-client/src/vr/` (and `game/`):
//!
//! 1. **Rays.** Build controller and head poses from the OpenXR aim/grip/head poses and
//!    [`horizon_xr::math`] (`StageWorld`, `head_pose_in_world`, `Pose::forward`). A
//!    [`HandPose`] uses the same OpenXR convention as [`horizon_xr::math::Pose`]: `-Z` is
//!    forward, `+Y` up and `+X` right, with one block equal to one metre. Create
//!    [`VoxelRay::new`] from the world-space origin and forward direction; the hand ray
//!    uses [`DEFAULT_HAND_REACH`](raycast::DEFAULT_HAND_REACH) and the HMD gaze fallback
//!    ray uses [`DEFAULT_HEAD_REACH`](raycast::DEFAULT_HEAD_REACH), both 4.5 blocks
//!    (vanilla survival block reach), and entity targeting uses
//!    [`DEFAULT_ENTITY_REACH`](raycast::DEFAULT_ENTITY_REACH) (3.0 blocks). All are
//!    configurable via [`TargetConfig`] for creative/override reach. [`TargetSelector`]
//!    prefers the hand hit in reach by default (configurable via [`AimPriority`] for
//!    nearest-distance or head priority) and gates clicks with its cooldown.
//! 2. **World lookup.** [`VoxelRay::raycast`] / [`raycast_voxels`] take a
//!    `FnMut([i32; 3]) -> bool` closure, so the adapter queries Starling's `World` /
//!    chunk storage for the block state at the integer block position and returns whether
//!    it is solid/outlined (non-air, with a collision or selection shape, matching
//!    vanilla's block clip rules). The origin voxel is checked first (a solid origin
//!    reports a distance-0 hit); otherwise the DDA walks voxel boundaries and does not
//!    depend on the world representation.
//! 3. **Input and actions.** Feed the analog trigger/grip values for the active hand
//!    (for example from `horizon_xr::input::VrInputFrame::trigger`/`grip`) into
//!    [`GestureInput`] and call [`InteractMachine::update`] once per game tick with the
//!    elapsed seconds, the selected [`RayHit`] as `target`, whether the held item places a
//!    block, and the player/entity [`Aabb`] blockers from the world. The machine emits at
//!    most one [`WorldAction`] per call.
//! 4. **`WorldAction` -> `Game`.** Never mutate the world from this crate; translate the
//!    returned action through the existing gameplay paths so vanilla rules, inventory,
//!    sounds, statistics and multiplayer synchronization stay authoritative:
//!    * `WorldAction::Break(block)` -> `Game`'s existing block-breaking/mining path
//!      (`break_block`/attack mining; on LAN or a dedicated server, the existing
//!      server-authoritative action path) so tool speed, harvest checks and protection
//!      apply.
//!    * `WorldAction::Place { block, pos }` -> `Game`'s existing block placement/use path
//!      (`use_hand` with the held block item, or equivalent placement helper); `block` is
//!      the targeted block whose face was hit and `pos == block + normal` is the adjacent
//!      cell. Let `Game` re-check reach, replaceable blocks, inventory, block state and
//!      entity collisions before committing, and let LAN/dedicated paths broadcast it.
//!    * `WorldAction::Use(block)` -> `Game`'s `use_hand` interaction path for doors,
//!      buttons, levers, containers and other right-click block behavior.
//!    * `WorldAction::UseItem` -> `Game`'s item-use path when there is no block target
//!      (eating, bow, shield, etc.; disable through
//!      [`InteractConfig::allow_item_use`] if the adapter wants block-only use).
//!
//!    Entity attacks and roomscale swing mining remain in the gameplay adapter and reuse
//!    `Game::attack`; this crate supplies the block ray, reach selection and AABB data.
//! 5. **Arm rendering.** [`HandTracker`] holds left/right [`HandPose`]s and computes
//!    [`ArmPose`]s (shoulder, elbow, hand) with [`solve_two_bone`] for the first-person
//!    arm meshes; [`two_hand_grip`] provides the midpoint, distance and orientation for
//!    two-handed items.

pub mod hands;
pub mod interaction;
pub mod raycast;

pub use hands::{
    ArmConfig, ArmPose, HandPose, HandSide, HandTracker, MAX_POSE_COORDINATE,
    MIN_TWO_HAND_DISTANCE, TwoHandGrip, solve_two_bone, two_hand_distance, two_hand_grip,
    two_hand_midpoint, two_hand_orientation,
};
pub use interaction::{
    Aabb, DEFAULT_BREAK_COOLDOWN, DEFAULT_BREAK_HOLD_TIME, DEFAULT_PLACE_COOLDOWN,
    DEFAULT_PRESS_THRESHOLD, DEFAULT_RELEASE_THRESHOLD, DEFAULT_USE_INTERVAL, GestureEdges,
    GestureHysteresis, GestureInput, InteractConfig, InteractMachine, InteractState,
    InteractionFrame, PlacementError, WorldAction, is_unit_cardinal, placement_position,
    validate_placement,
};
pub use raycast::{
    AimPriority, AimSource, BlockFace, DEFAULT_CLICK_COOLDOWN, DEFAULT_ENTITY_REACH,
    DEFAULT_HAND_REACH, DEFAULT_HEAD_REACH, RayHit, SelectedTarget, TargetConfig, TargetSelector,
    VoxelRay, raycast_voxels, select_target,
};
