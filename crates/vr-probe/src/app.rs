//! OpenXR + raw Vulkan 1.1 multiview "hello VR" probe.
//!
//! One multiview render pass draws a gradient sky, a procedural grid floor and four lit cubes
//! into the two layers of the OpenXR swapchain. Each eye gets its own pose, asymmetric projection
//! and `gl_ViewIndex` camera from the OpenXR `locate_views` result.

#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::io::Cursor;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use ash::vk::{self, Handle};
use ash::{Device, Entry as VkEntry, Instance as VkInstance};
use bytemuck::Zeroable;
use glam::{Mat4, Quat, Vec3};
use openxr as xr;

const APP_NAME: &str = "VRustCraft";
const VIEW_TYPE: xr::ViewConfigurationType = xr::ViewConfigurationType::PRIMARY_STEREO;
const VIEW_COUNT: u32 = 2;
const PIPELINE_DEPTH: usize = 2;
const NEAR_PLANE: f32 = 0.05;
const FAR_PLANE: f32 = 100.0;
/// Downward world offset used when STAGE is unavailable and the probe falls back to LOCAL
/// (LOCAL's origin is at the initial head position, STAGE's origin is on the floor).
const LOCAL_FALLBACK_OFFSET_Y: f32 = -1.6;
const TOUCH_PROFILE: &str = "/interaction_profiles/oculus/touch_controller";
const TOUCH_PLUS_PROFILE: &str = "/interaction_profiles/meta/touch_controller_plus";
const MOVE_SPEED_METRES_PER_SECOND: f32 = 1.5;
const SNAP_TURN_DEGREES: f32 = 30.0;
const STICK_TURN_PRESS: f32 = 0.65;
const STICK_TURN_RELEASE: f32 = 0.30;
const STICK_MOVE_DEADZONE: f32 = 0.15;

const SKY_VERT: &[u8] = include_bytes!("shaders/sky.vert.spv");
const SKY_FRAG: &[u8] = include_bytes!("shaders/sky.frag.spv");
const FLOOR_VERT: &[u8] = include_bytes!("shaders/floor.vert.spv");
const FLOOR_FRAG: &[u8] = include_bytes!("shaders/floor.frag.spv");
const CUBE_VERT: &[u8] = include_bytes!("shaders/cube.vert.spv");
const CUBE_FRAG: &[u8] = include_bytes!("shaders/cube.frag.spv");
const MARKER_VERT: &[u8] = include_bytes!("shaders/marker.vert.spv");
const MARKER_FRAG: &[u8] = include_bytes!("shaders/marker.frag.spv");
/// Two hand cubes plus the placed-block sandbox, 36 vertices each.
const MAX_PLACED_BLOCKS: usize = 32;
const MAX_MARKER_VERTICES: usize = (2 + MAX_PLACED_BLOCKS) * 36;
const BLOCK_HALF: f32 = 0.075;
const BLOCK_GRID: f32 = 0.2;
const BLOCK_REACH: f32 = 10.0;
const TRIGGER_PRESS: f32 = 0.65;
const TRIGGER_RELEASE: f32 = 0.45;
const BLOCK_PALETTE: [[f32; 4]; 6] = [
    [0.92, 0.30, 0.28, 1.0],
    [0.95, 0.75, 0.25, 1.0],
    [0.35, 0.82, 0.42, 1.0],
    [0.25, 0.62, 0.95, 1.0],
    [0.72, 0.40, 0.95, 1.0],
    [0.95, 0.95, 0.95, 1.0],
];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SceneUniforms {
    /// Column-major per eye: matches std140 `mat4 view_proj[2]`.
    view_proj: [[f32; 16]; 2],
    inv_view_proj: [[f32; 16]; 2],
    eye_pos: [[f32; 4]; 2],
    /// x = time in seconds.
    params: [f32; 4],
}

const _: () = assert!(size_of::<SceneUniforms>() == 304);

/// Locomotion rig: places the OpenXR stage inside the scene.
///
/// `scene_from_stage = T(position) * R_y(yaw) * T(floor_lift)`. `floor_lift` is zero for STAGE
/// (floor already at y = 0) and lifts the initial eye height above y = 0 in the LOCAL fallback.
struct RigState {
    yaw: f32,
    position: Vec3,
    floor_lift: Vec3,
    anim_time: f32,
    paused: bool,
}

impl RigState {
    fn new(floor_lift: Vec3) -> Self {
        Self {
            yaw: 0.0,
            position: Vec3::ZERO,
            floor_lift,
            anim_time: 0.0,
            paused: false,
        }
    }

    fn scene_from_stage(&self) -> Mat4 {
        Mat4::from_translation(self.position)
            * Mat4::from_rotation_y(self.yaw)
            * Mat4::from_translation(self.floor_lift)
    }

    fn reset(&mut self) {
        self.yaw = 0.0;
        self.position = Vec3::ZERO;
    }

    /// Rotates the world about the player's current head instead of the stage origin, so a
    /// snap turn never swings the player through the room when they are not standing at its
    /// centre.
    fn snap_turn_about_head(&mut self, head_stage: Vec3, delta_radians: f32) {
        let head_scene = self.scene_from_stage().transform_point3(head_stage);
        self.yaw += delta_radians;
        let rotated_head =
            Mat4::from_rotation_y(self.yaw).transform_vector3(head_stage + self.floor_lift);
        self.position = head_scene - rotated_head;
    }
}

impl SceneUniforms {
    /// Builds per-eye uniforms from two views. The monoscopic `arraySize = 1` fallback passes
    /// view 0 for both eyes: the swapchain has only one image, so both eyes must sample that
    /// same rendering rather than two different poses/FOVs.
    fn from_views(views: [&xr::View; 2], rig: &RigState, time: f32) -> Self {
        let mut uniforms = SceneUniforms::zeroed();
        let scene_from_stage = rig.scene_from_stage();
        for (eye, view) in views.into_iter().enumerate() {
            let position = Vec3::new(
                view.pose.position.x,
                view.pose.position.y,
                view.pose.position.z,
            );
            let orientation = {
                let q = view.pose.orientation;
                let quat = Quat::from_xyzw(q.x, q.y, q.z, q.w);
                if quat.length_squared() > 1e-8 {
                    quat.normalize()
                } else {
                    Quat::IDENTITY
                }
            };
            // world_from_eye = scene_from_stage * stage_from_eye; the view matrix is its inverse.
            let world_from_eye =
                scene_from_stage * Mat4::from_rotation_translation(orientation, position);
            let view_matrix = world_from_eye.inverse();
            let projection = projection_from_fov(view.fov, NEAR_PLANE, FAR_PLANE);
            let view_proj = projection * view_matrix;
            uniforms.view_proj[eye] = view_proj.to_cols_array();
            uniforms.inv_view_proj[eye] = view_proj.inverse().to_cols_array();

            // Eye position in scene coordinates (floor at y = 0).
            let eye_position = scene_from_stage.transform_point3(position);
            uniforms.eye_pos[eye] = [eye_position.x, eye_position.y, eye_position.z, 1.0];
        }
        uniforms.params = [time, 0.0, 0.0, 0.0];
        uniforms
    }
}

struct InputFrame {
    /// Deadzoned left stick: x right, y forward.
    movement: [f32; 2],
    /// Signed snap turn in radians for this frame, zero when none fired.
    snap_turn_radians: f32,
    right_trigger: f32,
    reset_rig: bool,
    toggle_pause: bool,
    /// Right trigger press edge: place a block where the right aim ray hits the floor.
    place_block: bool,
    /// Left trigger press edge: remove the most recently placed block.
    remove_block: bool,
    /// Right aim pose (stage coordinates) for placing blocks.
    right_aim: Option<(Vec3, Quat)>,
    /// Left/right grip poses in stage space while the controllers are tracked.
    hands: [Option<(Vec3, Quat)>; 2],
}

fn pose_to_glam(pose: xr::Posef) -> Option<(Vec3, Quat)> {
    let position = Vec3::new(pose.position.x, pose.position.y, pose.position.z);
    let q = pose.orientation;
    let raw = Quat::from_xyzw(q.x, q.y, q.z, q.w);
    if !position.is_finite() || !raw.is_finite() || raw.length_squared() <= 1e-8 {
        return None;
    }
    Some((position, raw.normalize()))
}

/// Converts a located action pose only when both its position and orientation are tracked.
fn located_pose(location: xr::SpaceLocation) -> Option<(Vec3, Quat)> {
    let valid = xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::ORIENTATION_VALID;
    if !location.location_flags.contains(valid) {
        return None;
    }
    pose_to_glam(location.pose)
}

/// Analog trigger/stick values must be finite; NaN/Inf from a bad driver becomes zero.
fn unit_analog(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Oculus Touch action set: left stick moves the rig, right stick snap-turns, right trigger
/// speeds up the cube animation, A resets the rig and B pauses/resumes the animation.
struct XrInput {
    action_set: xr::ActionSet,
    move_action: xr::Action<xr::Vector2f>,
    turn_action: xr::Action<xr::Vector2f>,
    trigger_action: xr::Action<f32>,
    left_trigger_action: xr::Action<f32>,
    reset_action: xr::Action<bool>,
    pause_action: xr::Action<bool>,
    left_grip_action: xr::Action<xr::Posef>,
    right_grip_action: xr::Action<xr::Posef>,
    right_aim_action: xr::Action<xr::Posef>,
    left_grip_space: xr::Space,
    right_grip_space: xr::Space,
    right_aim_space: xr::Space,
    snap_latched: bool,
    pause_latched: bool,
    reset_latched: bool,
    right_trigger_latched: bool,
    left_trigger_latched: bool,
}

impl XrInput {
    fn new(
        instance: &xr::Instance,
        session: &xr::Session<xr::Vulkan>,
        touch_plus: bool,
    ) -> Result<Self, String> {
        let action_set = instance
            .create_action_set("gameplay", "VRustCraft probe gameplay", 0)
            .map_err(|error| format!("xrCreateActionSet: {error}"))?;
        let move_action = action_set
            .create_action::<xr::Vector2f>("move", "Move with left stick", &[])
            .map_err(|error| format!("xrCreateAction(move): {error}"))?;
        let turn_action = action_set
            .create_action::<xr::Vector2f>("turn", "Snap turn with right stick", &[])
            .map_err(|error| format!("xrCreateAction(turn): {error}"))?;
        let trigger_action = action_set
            .create_action::<f32>("trigger", "Right trigger", &[])
            .map_err(|error| format!("xrCreateAction(trigger): {error}"))?;
        let left_trigger_action = action_set
            .create_action::<f32>("left_trigger", "Left trigger (remove block)", &[])
            .map_err(|error| format!("xrCreateAction(left_trigger): {error}"))?;
        let reset_action = action_set
            .create_action::<bool>("reset", "Recenter rig (A)", &[])
            .map_err(|error| format!("xrCreateAction(reset): {error}"))?;
        let pause_action = action_set
            .create_action::<bool>("pause", "Pause animation (B)", &[])
            .map_err(|error| format!("xrCreateAction(pause): {error}"))?;
        let left_grip_action = action_set
            .create_action::<xr::Posef>("left_grip", "Left grip pose", &[])
            .map_err(|error| format!("xrCreateAction(left_grip): {error}"))?;
        let right_grip_action = action_set
            .create_action::<xr::Posef>("right_grip", "Right grip pose", &[])
            .map_err(|error| format!("xrCreateAction(right_grip): {error}"))?;
        let right_aim_action = action_set
            .create_action::<xr::Posef>("right_aim", "Right aim pose", &[])
            .map_err(|error| format!("xrCreateAction(right_aim): {error}"))?;

        let path = |path: &str| {
            instance
                .string_to_path(path)
                .map_err(|error| format!("xrStringToPath({path}): {error}"))
        };
        let bindings = [
            xr::Binding::new(&move_action, path("/user/hand/left/input/thumbstick")?),
            xr::Binding::new(&turn_action, path("/user/hand/right/input/thumbstick")?),
            xr::Binding::new(
                &trigger_action,
                path("/user/hand/right/input/trigger/value")?,
            ),
            xr::Binding::new(&reset_action, path("/user/hand/right/input/a/click")?),
            xr::Binding::new(&pause_action, path("/user/hand/right/input/b/click")?),
            xr::Binding::new(&left_grip_action, path("/user/hand/left/input/grip/pose")?),
            xr::Binding::new(
                &right_grip_action,
                path("/user/hand/right/input/grip/pose")?,
            ),
            xr::Binding::new(
                &left_trigger_action,
                path("/user/hand/left/input/trigger/value")?,
            ),
            xr::Binding::new(&right_aim_action, path("/user/hand/right/input/aim/pose")?),
        ];
        instance
            .suggest_interaction_profile_bindings(path(TOUCH_PROFILE)?, &bindings)
            .map_err(|error| format!("xrSuggestInteractionProfileBindings(touch): {error}"))?;
        if touch_plus {
            // The classic Oculus Touch profile above is the fallback; a runtime that lists the
            // extension but rejects one of the newer profile's paths must not abort startup.
            if let Err(error) =
                instance.suggest_interaction_profile_bindings(path(TOUCH_PLUS_PROFILE)?, &bindings)
            {
                log::warn!(
                    "xrSuggestInteractionProfileBindings(touch_plus): {error}; relying on Oculus Touch profile"
                );
            }
        }
        session
            .attach_action_sets(&[&action_set])
            .map_err(|error| format!("xrAttachSessionActionSets: {error}"))?;
        let left_grip_space = left_grip_action
            .create_space(session, xr::Path::NULL, xr::Posef::IDENTITY)
            .map_err(|error| format!("xrCreateActionSpace(left_grip): {error}"))?;
        let right_grip_space = right_grip_action
            .create_space(session, xr::Path::NULL, xr::Posef::IDENTITY)
            .map_err(|error| format!("xrCreateActionSpace(right_grip): {error}"))?;
        let right_aim_space = right_aim_action
            .create_space(session, xr::Path::NULL, xr::Posef::IDENTITY)
            .map_err(|error| format!("xrCreateActionSpace(right_aim): {error}"))?;
        log::info!(
            "Controller action set attached (move/turn/trigger/reset/pause/aim+grip poses; oculus_touch=true, touch_plus={touch_plus})"
        );
        Ok(Self {
            action_set,
            move_action,
            turn_action,
            trigger_action,
            left_trigger_action,
            reset_action,
            pause_action,
            left_grip_action,
            right_grip_action,
            right_aim_action,
            left_grip_space,
            right_grip_space,
            right_aim_space,
            snap_latched: false,
            pause_latched: false,
            reset_latched: false,
            right_trigger_latched: false,
            left_trigger_latched: false,
        })
    }

    fn sync(&self, session: &xr::Session<xr::Vulkan>) -> Result<(), String> {
        session
            .sync_actions(&[xr::ActiveActionSet::new(&self.action_set)])
            .map_err(|error| format!("xrSyncActions: {error}"))
    }

    /// Called when focus is lost/not drawn and on READY/STOPPING transitions: arm the edge
    /// latches so a press that happened while the system menu was up (or across a session
    /// transition without an intermediate frame) cannot fire as a stale edge on return.
    fn blur(&mut self) {
        self.snap_latched = true;
        self.pause_latched = true;
        self.reset_latched = true;
        self.right_trigger_latched = true;
        self.left_trigger_latched = true;
    }

    fn read(
        &mut self,
        session: &xr::Session<xr::Vulkan>,
        space: &xr::Space,
        predicted_display_time: xr::Time,
    ) -> Result<InputFrame, String> {
        let move_state = self
            .move_action
            .state(session, xr::Path::NULL)
            .map_err(|error| format!("xrGetActionStateVector2f(move): {error}"))?;
        let turn_state = self
            .turn_action
            .state(session, xr::Path::NULL)
            .map_err(|error| format!("xrGetActionStateVector2f(turn): {error}"))?;
        let trigger_state = self
            .trigger_action
            .state(session, xr::Path::NULL)
            .map_err(|error| format!("xrGetActionStateFloat(trigger): {error}"))?;
        let left_trigger_state = self
            .left_trigger_action
            .state(session, xr::Path::NULL)
            .map_err(|error| format!("xrGetActionStateFloat(left_trigger): {error}"))?;
        let reset_state = self
            .reset_action
            .state(session, xr::Path::NULL)
            .map_err(|error| format!("xrGetActionStateBoolean(reset): {error}"))?;
        let pause_state = self
            .pause_action
            .state(session, xr::Path::NULL)
            .map_err(|error| format!("xrGetActionStateBoolean(pause): {error}"))?;

        let stick_axis = |value: f32| -> f32 {
            if value.is_finite() {
                value.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        };
        let raw_move = if move_state.is_active {
            [
                stick_axis(move_state.current_state.x),
                stick_axis(move_state.current_state.y),
            ]
        } else {
            [0.0, 0.0]
        };
        // Radial deadzone with the remaining travel rescaled and clamped to unit length so a
        // diagonal stick push is never faster than a cardinal one (shared with horizon-xr).
        let movement = horizon_xr::input::apply_radial_deadzone(raw_move, STICK_MOVE_DEADZONE);

        let turn_x = if turn_state.is_active {
            stick_axis(turn_state.current_state.x)
        } else {
            0.0
        };
        let mut snap_turn_radians = 0.0;
        if turn_x.abs() >= STICK_TURN_PRESS {
            if !self.snap_latched {
                self.snap_latched = true;
                // Stick right (positive x) turns the viewer right: rotate the world left.
                snap_turn_radians = -turn_x.signum() * SNAP_TURN_DEGREES.to_radians();
            }
        } else if turn_x.abs() <= STICK_TURN_RELEASE {
            self.snap_latched = false;
        }

        // B toggles pause and A resets the rig on the press edge only, not on every frame the
        // button is held.
        let pause_down = pause_state.is_active && pause_state.current_state;
        let toggle_pause = pause_down && !self.pause_latched;
        self.pause_latched = pause_down;
        let reset_down = reset_state.is_active && reset_state.current_state;
        let reset_rig = reset_down && !self.reset_latched;
        self.reset_latched = reset_down;

        // Controller grip poses in the reference space. An inactive action or a failed locate
        // simply hides that hand for this frame.
        let locate_hand = |active: bool, grip_space: &xr::Space| -> Option<(Vec3, Quat)> {
            if !active {
                return None;
            }
            grip_space
                .locate(space, predicted_display_time)
                .ok()
                .and_then(located_pose)
        };
        let left_active = self
            .left_grip_action
            .is_active(session, xr::Path::NULL)
            .unwrap_or(false);
        let right_active = self
            .right_grip_action
            .is_active(session, xr::Path::NULL)
            .unwrap_or(false);
        let right_trigger = if trigger_state.is_active {
            unit_analog(trigger_state.current_state)
        } else {
            0.0
        };
        let left_trigger = if left_trigger_state.is_active {
            unit_analog(left_trigger_state.current_state)
        } else {
            0.0
        };
        // Trigger press edges with hysteresis: one block placed/removed per squeeze.
        let mut place_block = false;
        if right_trigger >= TRIGGER_PRESS {
            if !self.right_trigger_latched {
                self.right_trigger_latched = true;
                place_block = true;
            }
        } else if right_trigger <= TRIGGER_RELEASE {
            self.right_trigger_latched = false;
        }
        let mut remove_block = false;
        if left_trigger >= TRIGGER_PRESS {
            if !self.left_trigger_latched {
                self.left_trigger_latched = true;
                remove_block = true;
            }
        } else if left_trigger <= TRIGGER_RELEASE {
            self.left_trigger_latched = false;
        }

        let right_aim = self
            .right_aim_action
            .is_active(session, xr::Path::NULL)
            .unwrap_or(false)
            .then(|| {
                self.right_aim_space
                    .locate(space, predicted_display_time)
                    .ok()
                    .and_then(located_pose)
            })
            .flatten();

        let hands = [
            locate_hand(left_active, &self.left_grip_space),
            locate_hand(right_active, &self.right_grip_space),
        ];

        Ok(InputFrame {
            movement,
            snap_turn_radians,
            right_trigger,
            reset_rig,
            toggle_pause,
            place_block,
            remove_block,
            right_aim,
            hands,
        })
    }
}

/// Asymmetric OpenXR FOV to a Vulkan clip-space projection (depth 0..1, Vulkan Y flip).
///
/// The asymmetric projection itself is shared with Starling's VR path in `horizon-xr`; it emits
/// OpenXR's Y-up clip space, so the probe left-multiplies by a Y reflection for Vulkan's
/// top-left viewport convention.
fn projection_from_fov(fov: xr::Fovf, near: f32, far: f32) -> Mat4 {
    let fov = horizon_xr::math::Fov {
        angle_left: fov.angle_left,
        angle_right: fov.angle_right,
        angle_up: fov.angle_up,
        angle_down: fov.angle_down,
    };
    Mat4::from_scale(Vec3::new(1.0, -1.0, 1.0))
        * horizon_xr::math::asymmetric_projection_zero_to_one(fov, near, far)
}

/// Per-frame vertex for a controller cube in scene coordinates.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MarkerVertex {
    position: [f32; 3],
    color: [f32; 4],
}

const MARKER_ATTR_OFFSETS: [u32; 2] = [0, 12];

/// Appends one solid-coloured cube of half-extent `half` at `center` with world rotation `rot`.
fn push_marker_cube(
    out: &mut Vec<MarkerVertex>,
    center: Vec3,
    rot: Quat,
    half: f32,
    color: [f32; 4],
) {
    let h = half;
    let faces: [[[f32; 3]; 4]; 6] = [
        [[h, -h, -h], [h, h, -h], [h, h, h], [h, -h, h]],
        [[-h, -h, h], [-h, h, h], [-h, h, -h], [-h, -h, -h]],
        [[-h, h, -h], [-h, h, h], [h, h, h], [h, h, -h]],
        [[-h, -h, h], [-h, -h, -h], [h, -h, -h], [h, -h, h]],
        [[h, -h, h], [h, h, h], [-h, h, h], [-h, -h, h]],
        [[-h, -h, -h], [-h, h, -h], [h, h, -h], [h, -h, -h]],
    ];
    for corners in faces {
        for index in [0usize, 1, 2, 0, 2, 3] {
            let p = center + rot * Vec3::from(corners[index]);
            out.push(MarkerVertex {
                position: p.to_array(),
                color,
            });
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PlacedBlock {
    center: Vec3,
    color: [f32; 4],
}

#[derive(Default)]
struct Sandbox {
    blocks: Vec<PlacedBlock>,
    next_color: usize,
}

impl Sandbox {
    /// Casts a ray in scene coordinates onto the floor plane y = 0, snaps the hit to the 0.2 m
    /// grid inside a ±6 m square and places a block resting on the floor there (centre y =
    /// BLOCK_HALF). Returns false when the ray points up, is out of reach, is non-finite, or hits
    /// an occupied cell.
    fn place_from_ray(&mut self, origin: Vec3, direction: Vec3) -> bool {
        if !origin.is_finite() || !direction.is_finite() || direction.y >= -1e-4 {
            return false;
        }
        let t = (0.0 - origin.y) / direction.y;
        if !(0.0..=BLOCK_REACH).contains(&t) {
            return false;
        }
        let hit = origin + direction * t;
        if !hit.is_finite() {
            return false;
        }
        let x = (hit.x / BLOCK_GRID).round() * BLOCK_GRID;
        let z = (hit.z / BLOCK_GRID).round() * BLOCK_GRID;
        if !x.is_finite() || !z.is_finite() || x.abs() > 6.0 + 1e-3 || z.abs() > 6.0 + 1e-3 {
            return false;
        }
        let center = Vec3::new(x, BLOCK_HALF, z);
        if self.blocks.iter().any(|block| {
            (block.center.x - x).abs() < BLOCK_GRID * 0.5
                && (block.center.z - z).abs() < BLOCK_GRID * 0.5
        }) {
            return false;
        }
        let color = BLOCK_PALETTE[self.next_color % BLOCK_PALETTE.len()];
        self.next_color = self.next_color.wrapping_add(1);
        if self.blocks.len() >= MAX_PLACED_BLOCKS {
            self.blocks.remove(0);
        }
        self.blocks.push(PlacedBlock { center, color });
        true
    }

    fn remove_last(&mut self) -> bool {
        self.blocks.pop().is_some()
    }
}

/// Controller cubes at the grip poses (stage coordinates), moved into scene space by `rig`.
/// The left hand is cyan and the right hand orange, matching the two sides of the probe.
/// Placed blocks are appended as axis-aligned cubes.
fn build_marker_vertices(
    hands: &[Option<(Vec3, Quat)>; 2],
    rig: &RigState,
    blocks: &[PlacedBlock],
) -> Vec<MarkerVertex> {
    let scene_from_stage = rig.scene_from_stage();
    let rig_rotation = Quat::from_rotation_y(rig.yaw);
    let colors = [[0.25, 0.85, 1.0, 1.0], [1.0, 0.55, 0.20, 1.0]];
    let mut out = Vec::with_capacity(MAX_MARKER_VERTICES);
    for (hand, color) in hands.iter().zip(colors) {
        let Some((stage_position, stage_rotation)) = hand else {
            continue;
        };
        let center = scene_from_stage.transform_point3(*stage_position);
        // Grip cubes sit slightly ahead of the controller origin along the grip's -Z.
        let forward = rig_rotation * (*stage_rotation * Vec3::NEG_Z);
        push_marker_cube(
            &mut out,
            center + forward * 0.05,
            rig_rotation * *stage_rotation,
            0.035,
            color,
        );
    }
    for block in blocks.iter().take(MAX_PLACED_BLOCKS) {
        push_marker_cube(
            &mut out,
            block.center,
            Quat::IDENTITY,
            BLOCK_HALF,
            block.color,
        );
    }
    out
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CubeVertex {
    local: [f32; 3],
    normal: [f32; 3],
    center: [f32; 3],
    phase: f32,
    scale: f32,
    color: [f32; 4],
}

const CUBE_ATTR_OFFSETS: [u32; 6] = [0, 12, 24, 36, 40, 44];

fn build_cube_vertices() -> Vec<CubeVertex> {
    // center, scale, phase, color
    let cubes: [([f32; 3], f32, f32, [f32; 4]); 5] = [
        ([-1.25, 0.85, -2.3], 1.0, 0.0, [0.15, 0.75, 0.95, 1.0]),
        ([0.0, 0.80, -2.9], 1.1, 1.3, [0.95, 0.45, 0.15, 1.0]),
        ([1.30, 0.80, -2.1], 0.85, 2.4, [0.85, 0.25, 0.70, 1.0]),
        ([0.35, 0.35, -1.45], 0.55, 3.7, [0.55, 0.95, 0.35, 1.0]),
        ([0.0, 1.45, -5.0], 1.5, 4.9, [0.85, 0.88, 1.0, 1.0]),
    ];

    // Each face: normal, corners (unit cube, centre at origin).
    let h = 0.5f32;
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        (
            [1.0, 0.0, 0.0],
            [[h, -h, -h], [h, h, -h], [h, h, h], [h, -h, h]],
        ),
        (
            [-1.0, 0.0, 0.0],
            [[-h, -h, h], [-h, h, h], [-h, h, -h], [-h, -h, -h]],
        ),
        (
            [0.0, 1.0, 0.0],
            [[-h, h, -h], [-h, h, h], [h, h, h], [h, h, -h]],
        ),
        (
            [0.0, -1.0, 0.0],
            [[-h, -h, h], [-h, -h, -h], [h, -h, -h], [h, -h, h]],
        ),
        (
            [0.0, 0.0, 1.0],
            [[h, -h, h], [h, h, h], [-h, h, h], [-h, -h, h]],
        ),
        (
            [0.0, 0.0, -1.0],
            [[-h, -h, -h], [-h, h, -h], [h, h, -h], [h, -h, -h]],
        ),
    ];
    let indices = [0usize, 1, 2, 0, 2, 3];

    let mut vertices = Vec::with_capacity(cubes.len() * 36);
    for &(center, scale, phase, color) in &cubes {
        for &(normal, corners) in &faces {
            for &index in &indices {
                vertices.push(CubeVertex {
                    local: corners[index],
                    normal,
                    center,
                    phase,
                    scale,
                    color,
                });
            }
        }
    }
    vertices
}

fn build_floor_vertices() -> Vec<[f32; 3]> {
    let s = 30.0f32;
    vec![
        [-s, 0.0, -s],
        [s, 0.0, -s],
        [s, 0.0, s],
        [-s, 0.0, -s],
        [s, 0.0, s],
        [-s, 0.0, s],
    ]
}

struct Pipelines {
    sky: vk::Pipeline,
    floor: vk::Pipeline,
    cube: vk::Pipeline,
    marker: vk::Pipeline,
}

struct RenderResources {
    descriptor_set_layout: vk::DescriptorSetLayout,
    pipeline_layout: vk::PipelineLayout,
    descriptor_pool: vk::DescriptorPool,
    descriptor_sets: [vk::DescriptorSet; PIPELINE_DEPTH],
    uniform_buffers: [vk::Buffer; PIPELINE_DEPTH],
    uniform_memories: [vk::DeviceMemory; PIPELINE_DEPTH],
    uniform_mapped: [*mut u8; PIPELINE_DEPTH],
    cube_buffer: vk::Buffer,
    cube_memory: vk::DeviceMemory,
    cube_vertex_count: u32,
    floor_buffer: vk::Buffer,
    floor_memory: vk::DeviceMemory,
    /// Per-frame-in-flight mapped storage for the controller cubes (scene coordinates).
    marker_buffers: [vk::Buffer; PIPELINE_DEPTH],
    marker_memories: [vk::DeviceMemory; PIPELINE_DEPTH],
    marker_mapped: [*mut u8; PIPELINE_DEPTH],
    command_pool: vk::CommandPool,
    command_buffers: [vk::CommandBuffer; PIPELINE_DEPTH],
    fences: [vk::Fence; PIPELINE_DEPTH],
}

impl RenderResources {
    unsafe fn destroy(self, device: &Device) {
        unsafe {
            let _ = device.device_wait_idle();
            for slot in 0..PIPELINE_DEPTH {
                device.unmap_memory(self.uniform_memories[slot]);
                device.destroy_buffer(self.uniform_buffers[slot], None);
                device.free_memory(self.uniform_memories[slot], None);
                device.unmap_memory(self.marker_memories[slot]);
                device.destroy_buffer(self.marker_buffers[slot], None);
                device.free_memory(self.marker_memories[slot], None);
                device.destroy_fence(self.fences[slot], None);
            }
            device.destroy_buffer(self.cube_buffer, None);
            device.free_memory(self.cube_memory, None);
            device.destroy_buffer(self.floor_buffer, None);
            device.free_memory(self.floor_memory, None);
            device.destroy_command_pool(self.command_pool, None);
            device.destroy_descriptor_pool(self.descriptor_pool, None);
            device.destroy_pipeline_layout(self.pipeline_layout, None);
            device.destroy_descriptor_set_layout(self.descriptor_set_layout, None);
        }
    }
}

struct SwapchainState {
    handle: xr::Swapchain<xr::Vulkan>,
    multiview: bool,
    resolution: vk::Extent2D,
    render_pass: vk::RenderPass,
    pipelines: Pipelines,
    /// One depth target per swapchain image: frames in flight use different colour images, so a
    /// single shared depth image would be written by two submissions at once. Each framebuffer
    /// below pairs its colour image with its own depth view.
    depth_images: Vec<vk::Image>,
    depth_memories: Vec<vk::DeviceMemory>,
    depth_views: Vec<vk::ImageView>,
    color_views: Vec<vk::ImageView>,
    framebuffers: Vec<vk::Framebuffer>,
}

impl SwapchainState {
    fn destroy(self, device: &Device) {
        unsafe {
            let _ = device.device_wait_idle();
            for framebuffer in self.framebuffers {
                device.destroy_framebuffer(framebuffer, None);
            }
            for view in self.color_views {
                device.destroy_image_view(view, None);
            }
            for view in self.depth_views {
                device.destroy_image_view(view, None);
            }
            for image in self.depth_images {
                device.destroy_image(image, None);
            }
            for memory in self.depth_memories {
                device.free_memory(memory, None);
            }
            device.destroy_pipeline(self.pipelines.sky, None);
            device.destroy_pipeline(self.pipelines.floor, None);
            device.destroy_pipeline(self.pipelines.cube, None);
            device.destroy_pipeline(self.pipelines.marker, None);
            device.destroy_render_pass(self.render_pass, None);
            // Destroy the OpenXR swapchain after the Vulkan views/framebuffers that refer to its
            // images are gone.
            drop(self.handle);
        }
    }
}

/// Android activity lifecycle flags written by the event-polling callback in `lib.rs` and read
/// by the probe loop at checkpoints between long or blocking operations.
#[derive(Debug, Default)]
pub struct AndroidLifecycle {
    destroyed: AtomicBool,
    paused: AtomicBool,
    /// Bumped by every pause and resume event so a Pause+Resume pair delivered in one poll
    /// still rearms the input latches.
    rearm_epoch: AtomicU64,
}

impl AndroidLifecycle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn destroy(&self) {
        self.destroyed.store(true, Ordering::Release);
    }

    pub fn on_pause(&self) {
        self.paused.store(true, Ordering::Release);
        self.rearm_epoch.fetch_add(1, Ordering::AcqRel);
    }

    pub fn on_resume(&self) {
        self.paused.store(false, Ordering::Release);
        self.rearm_epoch.fetch_add(1, Ordering::AcqRel);
    }

    pub fn is_destroyed(&self) -> bool {
        self.destroyed.load(Ordering::Acquire)
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn rearm_epoch(&self) -> u64 {
        self.rearm_epoch.load(Ordering::Acquire)
    }
}

/// Tracks Android pause state and consumes pause/resume rearm epochs independently of the
/// final paused value, so Pause+Resume in a single poll still re-arms the latches once.
#[derive(Default)]
struct PauseState {
    paused: bool,
    seen_rearm_epoch: u64,
}

impl PauseState {
    fn paused(&self) -> bool {
        self.paused
    }

    /// Updates from the lifecycle flags and returns true when input latches must be re-armed.
    fn update(&mut self, lifecycle: &AndroidLifecycle) -> bool {
        self.paused = lifecycle.is_paused();
        let epoch = lifecycle.rearm_epoch();
        if epoch == self.seen_rearm_epoch {
            false
        } else {
            self.seen_rearm_epoch = epoch;
            true
        }
    }
}

/// Calls the Android event poller before long or blocking work and exposes the shared
/// lifecycle flags without owning them.
struct ActivityPoller<'a> {
    lifecycle: &'a AndroidLifecycle,
    poll: &'a mut dyn FnMut(),
}

impl ActivityPoller<'_> {
    fn poll(&mut self) {
        if self.lifecycle.is_destroyed() {
            return;
        }
        (self.poll)();
    }

    /// Polls pending activity events and reports whether the activity is being destroyed.
    fn destroyed(&mut self) -> bool {
        self.poll();
        self.lifecycle.is_destroyed()
    }

    fn is_destroyed(&self) -> bool {
        self.lifecycle.is_destroyed()
    }

    /// Re-arms input latches on every pause/resume event so a held button across an Android
    /// pause cannot fire as a fresh edge, even if Pause+Resume arrive before this checkpoint.
    fn sync_pause(&self, input: &mut XrInput, pause_state: &mut PauseState) {
        if pause_state.update(self.lifecycle) {
            input.blur();
        }
    }
}

/// Destroys the raw Vulkan device/instance on every exit path, including an early abort during
/// startup when Android destroys the activity. Declared before the OpenXR objects so it drops
/// after them, preserving the shutdown order.
#[derive(Default)]
struct VulkanCleanup {
    device: Option<Device>,
    instance: Option<VkInstance>,
}

impl VulkanCleanup {
    fn arm_instance(&mut self, instance: VkInstance) {
        debug_assert!(self.instance.is_none());
        self.instance = Some(instance);
    }

    fn arm_device(&mut self, device: Device) {
        debug_assert!(self.device.is_none());
        self.device = Some(device);
    }

    unsafe fn destroy(&mut self) {
        if let Some(device) = self.device.take() {
            unsafe {
                let _ = device.device_wait_idle();
                device.destroy_device(None);
            }
        }
        if let Some(instance) = self.instance.take() {
            unsafe {
                instance.destroy_instance(None);
            }
        }
    }
}

impl Drop for VulkanCleanup {
    fn drop(&mut self) {
        unsafe {
            self.destroy();
        }
    }
}

/// Runs the OpenXR probe until the runtime exits, a fatal error occurs, or Android is destroying
/// the activity (which must stop using the JVM/activity pointers before returning from
/// `android_main`). `poll_android_events` is called before long or blocking operations so
/// activity lifecycle events stay responsive throughout startup and rendering.
pub fn run(
    platform_info: &(impl xr::PlatformInfo + ?Sized),
    lifecycle: &AndroidLifecycle,
    mut poll_android_events: impl FnMut(),
) -> Result<(), String> {
    log::info!("VRustCraft OpenXR probe starting");

    let mut vk_cleanup = VulkanCleanup::default();
    let mut activity = ActivityPoller {
        lifecycle,
        poll: &mut poll_android_events,
    };
    macro_rules! bail_if_activity_destroyed {
        () => {
            if activity.destroyed() {
                log::info!("Android activity destroyed during startup; aborting probe");
                return Ok(());
            }
        };
    }
    bail_if_activity_destroyed!();

    // SAFETY: `platform_info` is valid for the loader on this thread (Android JVM/activity).
    let entry = unsafe { xr::Entry::load(platform_info) }
        .map_err(|error| format!("loading libopenxr_loader.so: {error:?}"))?;

    let available = entry
        .enumerate_extensions()
        .map_err(|error| format!("enumerate_extensions: {error}"))?;
    log::info!(
        "OpenXR extensions: khr_vulkan_enable2={}, khr_vulkan_enable={}, khr_vulkan_swapchain_format_list={}, khr_android_create_instance={}",
        available.khr_vulkan_enable2,
        available.khr_vulkan_enable,
        available.khr_vulkan_swapchain_format_list,
        {
            #[cfg(target_os = "android")]
            {
                available.khr_android_create_instance
            }
            #[cfg(not(target_os = "android"))]
            {
                false
            }
        }
    );

    if !available.khr_vulkan_enable2 {
        return Err("OpenXR runtime does not support XR_KHR_vulkan_enable2".into());
    }
    #[cfg(target_os = "android")]
    if !available.khr_android_create_instance {
        return Err("OpenXR runtime does not support XR_KHR_android_create_instance".into());
    }

    let mut enabled_extensions = xr::ExtensionSet::default();
    enabled_extensions.khr_vulkan_enable2 = true;
    #[cfg(target_os = "android")]
    {
        enabled_extensions.khr_android_create_instance = true;
    }
    // Enabling the runtime's preferred swapchain format list is optional; the high-level
    // bindings do not expose the chain struct, so we only note/enable it when present.
    if available.khr_vulkan_swapchain_format_list {
        enabled_extensions.khr_vulkan_swapchain_format_list = true;
    }
    // Optional Quest extension: lets the probe request the 72 Hz VR profile at startup.
    // Every accessor checks its own `.expect(...)` on this flag, so only enable it when available.
    enabled_extensions.fb_display_refresh_rate = available.fb_display_refresh_rate;
    // Quest 3's Touch Plus controllers advertise their own profile in addition to the classic
    // Oculus Touch profile; enabling the extension lets us suggest both.
    enabled_extensions.meta_touch_controller_plus = available.meta_touch_controller_plus;

    bail_if_activity_destroyed!();
    let xr_instance = entry
        .create_instance(
            &xr::ApplicationInfo {
                application_name: APP_NAME,
                application_version: 1,
                engine_name: APP_NAME,
                engine_version: 1,
                api_version: xr::Version::new(1, 0, 0),
            },
            &enabled_extensions,
            &[],
            platform_info,
        )
        .map_err(|error| format!("xrCreateInstance: {error}"))?;

    match xr_instance.properties() {
        Ok(properties) => log::info!(
            "OpenXR runtime: {} {}",
            properties.runtime_name,
            properties.runtime_version
        ),
        Err(error) => log::warn!("xrGetInstanceProperties: {error}"),
    }

    bail_if_activity_destroyed!();
    let system = xr_instance
        .system(xr::FormFactor::HEAD_MOUNTED_DISPLAY)
        .map_err(|error| format!("xrGetSystem(HEAD_MOUNTED_DISPLAY): {error}"))?;
    if let Ok(system_properties) = xr_instance.system_properties(system) {
        log::info!(
            "OpenXR system: {} (vendor {:x}), orientation_tracking={}, position_tracking={}",
            system_properties.system_name,
            system_properties.vendor_id,
            system_properties.tracking_properties.orientation_tracking,
            system_properties.tracking_properties.position_tracking
        );
    }

    let blend_modes = xr_instance
        .enumerate_environment_blend_modes(system, VIEW_TYPE)
        .map_err(|error| format!("enumerate_environment_blend_modes: {error}"))?;
    let blend_mode = blend_modes
        .iter()
        .copied()
        .find(|mode| *mode == xr::EnvironmentBlendMode::OPAQUE)
        .or_else(|| blend_modes.first().copied())
        .ok_or_else(|| "OpenXR runtime reported no environment blend modes".to_string())?;
    log::info!("Environment blend mode: {blend_mode:?}");

    // --- Vulkan instance/device via XR_KHR_vulkan_enable2 ---
    bail_if_activity_destroyed!();
    let requirements = xr_instance
        .graphics_requirements::<xr::Vulkan>(system)
        .map_err(|error| format!("xrGetGraphicsRequirementsKHR: {error}"))?;
    log::info!(
        "Vulkan requirements: min {}, max {}",
        requirements.min_api_version_supported,
        requirements.max_api_version_supported
    );
    let wanted = xr::Version::new(1, 1, 0);
    let vk_api_version = if wanted < requirements.min_api_version_supported {
        requirements.min_api_version_supported
    } else {
        wanted
    };
    if vk_api_version > requirements.max_api_version_supported {
        return Err(format!(
            "OpenXR runtime cannot provide Vulkan 1.1 multiview (min {}, max {})",
            requirements.min_api_version_supported, requirements.max_api_version_supported
        ));
    }
    let vk_target_version = vk::make_api_version(
        0,
        vk_api_version.major() as u32,
        vk_api_version.minor() as u32,
        0,
    );

    bail_if_activity_destroyed!();
    // SAFETY: loading the system Vulkan loader is required to create the OpenXR graphics session.
    let vk_entry =
        unsafe { VkEntry::load() }.map_err(|error| format!("loading Vulkan: {error}"))?;
    let get_instance_proc_addr: xr::sys::platform::VkGetInstanceProcAddr = unsafe {
        #[allow(clippy::missing_transmute_annotations)]
        std::mem::transmute(vk_entry.static_fn().get_instance_proc_addr)
    };

    let vk_app_info = vk::ApplicationInfo::default()
        .application_name(c"VRustCraft")
        .application_version(1)
        .engine_name(c"VrustCraftProbe")
        .engine_version(1)
        .api_version(vk_target_version);

    bail_if_activity_destroyed!();
    let vk_instance_raw = {
        let create_info = vk::InstanceCreateInfo::default().application_info(&vk_app_info);
        let created = unsafe {
            xr_instance.create_vulkan_instance(
                system,
                get_instance_proc_addr,
                &create_info as *const _ as *const _,
            )
        }
        .map_err(|error| format!("xrCreateVulkanInstanceKHR: {error}"))?;
        created.map_err(|code| format!("vkCreateInstance failed: {code}"))?
    };
    // SAFETY: `vk_instance_raw` was just created through the OpenXR runtime with the Vulkan
    // loader's getInstanceProcAddr and is destroyed through this wrapper at shutdown.
    let vk_instance = unsafe {
        VkInstance::load(
            vk_entry.static_fn(),
            vk::Instance::from_raw(vk_instance_raw as _),
        )
    };
    vk_cleanup.arm_instance(vk_instance.clone());

    let vk_physical_device = unsafe {
        let raw = xr_instance
            .vulkan_graphics_device(system, vk_instance.handle().as_raw() as _)
            .map_err(|error| format!("xrGetVulkanGraphicsDeviceKHR: {error}"))?;
        vk::PhysicalDevice::from_raw(raw as _)
    };

    let vk_props = unsafe { vk_instance.get_physical_device_properties(vk_physical_device) };
    let device_name = vk_props
        .device_name_as_c_str()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "unknown".into());
    log::info!(
        "Vulkan device: {} (type {}, api {}.{}.{})",
        device_name,
        vk_props.device_type.as_raw(),
        vk::api_version_major(vk_props.api_version),
        vk::api_version_minor(vk_props.api_version),
        vk::api_version_patch(vk_props.api_version)
    );
    if vk_props.api_version < vk_target_version {
        return Err(format!(
            "Vulkan device api {:?} is older than required {:?}",
            vk_props.api_version, vk_target_version
        ));
    }
    let queue_family_index = unsafe {
        vk_instance
            .get_physical_device_queue_family_properties(vk_physical_device)
            .into_iter()
            .enumerate()
            .find_map(|(index, info)| {
                if info.queue_flags.contains(vk::QueueFlags::GRAPHICS) && info.queue_count > 0 {
                    Some(index as u32)
                } else {
                    None
                }
            })
    }
    .ok_or_else(|| "Vulkan device has no graphics queue family".to_string())?;
    log::info!("Vulkan queue family: {queue_family_index}");

    let queue_priorities = [1.0f32];
    let queue_infos = [vk::DeviceQueueCreateInfo::default()
        .queue_family_index(queue_family_index)
        .queue_priorities(&queue_priorities)];

    bail_if_activity_destroyed!();
    let vk_device_raw = {
        let mut multiview_features = vk::PhysicalDeviceMultiviewFeatures::default().multiview(true);
        let create_info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queue_infos)
            .push_next(&mut multiview_features);
        let created = unsafe {
            xr_instance.create_vulkan_device(
                system,
                get_instance_proc_addr,
                vk_physical_device.as_raw() as _,
                &create_info as *const _ as *const _,
            )
        }
        .map_err(|error| format!("xrCreateVulkanDeviceKHR: {error}"))?;
        created.map_err(|code| format!("vkCreateDevice failed: {code}"))?
    };
    // SAFETY: created through OpenXR with Vulkan 1.1 + multiview; destroyed at shutdown.
    let vk_device = unsafe {
        Device::load(
            vk_instance.fp_v1_0(),
            vk::Device::from_raw(vk_device_raw as _),
        )
    };
    let queue = unsafe { vk_device.get_device_queue(queue_family_index, 0) };
    let mem_props =
        unsafe { vk_instance.get_physical_device_memory_properties(vk_physical_device) };
    vk_cleanup.arm_device(vk_device.clone());

    // --- OpenXR session ---
    bail_if_activity_destroyed!();
    let (session, mut frame_waiter, mut frame_stream) = unsafe {
        xr_instance.create_session::<xr::Vulkan>(
            system,
            &xr::vulkan::SessionCreateInfo {
                instance: vk_instance.handle().as_raw() as _,
                physical_device: vk_physical_device.as_raw() as _,
                device: vk_device.handle().as_raw() as _,
                queue_family_index,
                queue_index: 0,
            },
        )
    }
    .map_err(|error| format!("xrCreateSession: {error}"))?;

    // Quest 3 defaults to its own refresh profile unless the app asks for one. Request the 72 Hz
    // VR profile when XR_FB_display_refresh_rate is available; a runtime refusal is non-fatal.
    if available.fb_display_refresh_rate {
        match session.enumerate_display_refresh_rates() {
            Ok(rates) => {
                let target = 72.0f32;
                if rates.iter().any(|rate| (*rate - target).abs() < 0.5) {
                    match session.request_display_refresh_rate(target) {
                        Ok(()) => log::info!(
                            "Requested display refresh rate {target} Hz (offered: {rates:?})"
                        ),
                        Err(error) => log::warn!("xrRequestDisplayRefreshRateFB(72): {error}"),
                    }
                } else {
                    log::info!(
                        "Runtime does not offer 72 Hz (offered: {rates:?}); keeping its default"
                    );
                }
            }
            Err(error) => log::warn!("xrEnumerateDisplayRefreshRatesFB: {error}"),
        }
    }

    // Oculus Touch controls: left stick moves the rig, right stick snap-turns, right trigger
    // speeds the cube animation, A recentres, B pauses.
    bail_if_activity_destroyed!();
    let mut input = XrInput::new(&xr_instance, &session, available.meta_touch_controller_plus)?;

    bail_if_activity_destroyed!();
    let (space, used_stage) =
        match session.create_reference_space(xr::ReferenceSpaceType::STAGE, xr::Posef::IDENTITY) {
            Ok(space) => (space, true),
            Err(error) => {
                log::warn!("STAGE reference space unavailable ({error}); falling back to LOCAL");
                let space = session
                    .create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY)
                    .map_err(|error| format!("xrCreateReferenceSpace(LOCAL): {error}"))?;
                (space, false)
            }
        };
    // STAGE places the origin on the floor; LOCAL places it at the initial head position, so
    // lift the stage by the nominal eye height to put the scene floor under the viewer.
    let floor_lift = if used_stage {
        Vec3::ZERO
    } else {
        Vec3::new(0.0, -LOCAL_FALLBACK_OFFSET_Y, 0.0)
    };
    log::info!(
        "Reference space: {}",
        if used_stage {
            "STAGE"
        } else {
            "LOCAL (fallback)"
        }
    );

    bail_if_activity_destroyed!();
    let render = unsafe { create_render_resources(&vk_device, &mem_props, queue_family_index) }?;

    // --- Main loop ---
    let mut session_state = xr::SessionState::UNKNOWN;
    let mut session_running = false;
    let mut swapchain_state: Option<SwapchainState> = None;
    let mut frame_slot = 0usize;
    let mut event_storage = xr::EventDataBuffer::new();
    let mut rig = RigState::new(floor_lift);
    let mut sandbox = Sandbox::default();
    let mut last_input_time = Instant::now();
    let mut pause_state = PauseState::default();

    'main: loop {
        // Poll Android lifecycle events from the android_main thread. On activity destruction
        // leave the loop and shut down OpenXR/Vulkan before returning, rather than letting the
        // activity pointers in `platform_info` dangle under a still-running render loop.
        activity.poll();
        if activity.is_destroyed() {
            log::info!("Android activity destroyed; exiting probe loop");
            break 'main;
        }
        activity.sync_pause(&mut input, &mut pause_state);
        loop {
            match xr_instance.poll_event(&mut event_storage) {
                Ok(Some(event)) => match event {
                    xr::Event::SessionStateChanged(changed) => {
                        let state = changed.state();
                        log::info!("OpenXR session state: {state:?}");
                        // Leaving focus (even if no non-focused frame arrives before the next
                        // focused one) re-arms every edge latch so a press made behind a system
                        // overlay cannot fire as a stale edge.
                        if (session_state == xr::SessionState::FOCUSED
                            && state != xr::SessionState::FOCUSED)
                            || (state == xr::SessionState::FOCUSED
                                && session_state != xr::SessionState::FOCUSED)
                        {
                            input.blur();
                        }
                        session_state = state;
                        match state {
                            xr::SessionState::READY => {
                                // Rearm latches before resuming the session; no edge from
                                // before a STOPPING/READY transition may survive into the first
                                // resumed frame.
                                input.blur();
                                if !session_running {
                                    if let Err(error) = session.begin(VIEW_TYPE) {
                                        log::error!("xrBeginSession: {error}");
                                        break 'main;
                                    }
                                    session_running = true;
                                }
                            }
                            xr::SessionState::STOPPING => {
                                input.blur();
                                if session_running {
                                    if let Err(error) = session.end() {
                                        log::error!("xrEndSession: {error}");
                                    }
                                    session_running = false;
                                }
                                // Swapchain images belong to the session side; release our
                                // views/framebuffers and the handle while it still exists.
                                if let Some(swapchain) = swapchain_state.take() {
                                    swapchain.destroy(&vk_device);
                                }
                            }
                            xr::SessionState::EXITING => break 'main,
                            xr::SessionState::LOSS_PENDING => {
                                log::warn!("OpenXR session loss pending (EXITING/LOSS_PENDING)");
                                break 'main;
                            }
                            _ => {}
                        }
                    }
                    xr::Event::InstanceLossPending(_) => {
                        log::warn!("OpenXR instance loss pending");
                        break 'main;
                    }
                    xr::Event::EventsLost(lost) => {
                        log::warn!("lost {} OpenXR events", lost.lost_event_count());
                    }
                    _ => {}
                },
                Ok(None) => break,
                Err(error) => {
                    log::error!("xrPollEvent: {error}");
                    break 'main;
                }
            }
        }

        if !session_running {
            std::thread::sleep(std::time::Duration::from_millis(50));
            continue;
        }

        // `xrWaitFrame` blocks until the next frame; poll first so queued pause/destroy events
        // are handled before waiting on the runtime.
        if activity.destroyed() {
            log::info!("Android activity destroyed; exiting probe loop");
            break 'main;
        }
        activity.sync_pause(&mut input, &mut pause_state);
        let frame_state = match frame_waiter.wait() {
            Ok(state) => state,
            Err(error) => {
                log::error!("xrWaitFrame: {error}");
                break 'main;
            }
        };
        if let Err(error) = frame_stream.begin() {
            log::error!("xrBeginFrame: {error}");
            break 'main;
        }
        // Action state is only valid between xrBeginFrame and xrEndFrame; sync every frame,
        // including frames that end up not rendering because the runtime did not ask for one.
        if let Err(error) = input.sync(&session) {
            log::error!("{error}");
            input.blur();
            let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
            break 'main;
        }

        // Only `should_render` gates drawing: VISIBLE frames are still presented (the runtime
        // asks for them while a system overlay is up), but input actions are only applied while
        // FOCUSED below. A frame that is not rendered keeps the lifecycle and re-arms all
        // latches so buttons pressed while the system menu was up cannot fire stale edges.
        if !frame_state.should_render {
            input.blur();
            if let Err(error) =
                frame_stream.end(frame_state.predicted_display_time, blend_mode, &[])
            {
                log::error!("xrEndFrame: {error}");
                break 'main;
            }
            continue;
        }

        if swapchain_state.is_none() {
            match unsafe {
                create_swapchain_state(
                    &xr_instance,
                    &session,
                    system,
                    &vk_instance,
                    vk_physical_device,
                    &vk_device,
                    &mem_props,
                    &render,
                    &mut activity,
                )
            } {
                Ok(Some(swapchain)) => {
                    log::info!(
                        "Swapchain: {}x{}, multiview={} (arraySize {})",
                        swapchain.resolution.width,
                        swapchain.resolution.height,
                        swapchain.multiview,
                        if swapchain.multiview { VIEW_COUNT } else { 1 }
                    );
                    swapchain_state = Some(swapchain);
                }
                Ok(None) => {
                    log::info!("Android activity destroyed while creating swapchain");
                    input.blur();
                    let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
                    break 'main;
                }
                Err(error) => {
                    log::error!("swapchain creation failed: {error}");
                    input.blur();
                    let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
                    break 'main;
                }
            }
        }

        let swapchain = swapchain_state.as_mut().expect("swapchain created above");
        // Acquire and wait for the image first, then sample views/input as late as possible,
        // just before uploading uniforms and rendering. Poll activity events before acquiring
        // and before the blocking wait so queued pause/destroy events are not delayed.
        if activity.destroyed() {
            log::info!("Android activity destroyed; exiting probe loop");
            input.blur();
            let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
            break 'main;
        }
        activity.sync_pause(&mut input, &mut pause_state);
        let image_index = match swapchain.handle.acquire_image() {
            Ok(index) => index,
            Err(error) => {
                log::error!("xrAcquireSwapchainImage: {error}");
                input.blur();
                let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
                continue;
            }
        };
        match wait_swapchain_image_polling(&swapchain.handle, &mut activity) {
            Ok(true) => {}
            Ok(false) => {
                log::info!("Android activity destroyed while waiting for swapchain image");
                input.blur();
                let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
                break 'main;
            }
            Err(error) => {
                // The image was never successfully waited on, so it must not be released.
                log::error!("{error}");
                input.blur();
                let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
                break 'main;
            }
        }
        match unsafe { wait_frame_slot(&vk_device, &render, frame_slot, &mut activity) } {
            Ok(true) => {}
            Ok(false) => {
                log::info!("Android activity destroyed while waiting for frame slot");
                input.blur();
                let _ = release_swapchain_image(&swapchain.handle);
                let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
                break 'main;
            }
            Err(error) => {
                log::error!("{error}");
                input.blur();
                let _ = release_swapchain_image(&swapchain.handle);
                let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
                break 'main;
            }
        }
        if activity.destroyed() {
            log::info!("Android activity destroyed; exiting probe loop");
            input.blur();
            let _ = release_swapchain_image(&swapchain.handle);
            let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
            break 'main;
        }
        activity.sync_pause(&mut input, &mut pause_state);

        let (view_flags, views) =
            match session.locate_views(VIEW_TYPE, frame_state.predicted_display_time, &space) {
                Ok(result) => result,
                Err(error) => {
                    log::error!("xrLocateViews: {error}");
                    input.blur();
                    let _ = release_swapchain_image(&swapchain.handle);
                    let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
                    continue;
                }
            };
        if views.len() != VIEW_COUNT as usize {
            log::warn!("xrLocateViews returned {} views (expected 2)", views.len());
            input.blur();
            let _ = release_swapchain_image(&swapchain.handle);
            let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
            continue;
        }
        if !view_flags.contains(xr::ViewStateFlags::ORIENTATION_VALID)
            || !view_flags.contains(xr::ViewStateFlags::POSITION_VALID)
        {
            // Tracking is momentarily invalid (headset off, tracking loss): submit no layer
            // rather than drawing from a stale or garbage pose.
            log::debug!("view pose invalid ({view_flags:?}); skipping frame");
            input.blur();
            let _ = release_swapchain_image(&swapchain.handle);
            let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
            continue;
        }

        // Read controller state only after the frame is known to be drawable, so a tracking-loss
        // frame cannot consume a trigger/snap/pause edge that would never be applied. The read
        // also runs in VISIBLE so edge latches track the buttons; only FOCUSED applies actions.
        // In VISIBLE the rig and animation stay frozen at their last focused state while the
        // frame still renders at the current tracked head pose.
        // `dt` is clamped so a long pause cannot teleport the player on the first frame back.
        let input_frame = match input.read(&session, &space, frame_state.predicted_display_time) {
            Ok(frame) => frame,
            Err(error) => {
                log::error!("{error}");
                input.blur();
                let _ = release_swapchain_image(&swapchain.handle);
                let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
                continue;
            }
        };
        let focused = session_state == xr::SessionState::FOCUSED && !pause_state.paused();
        let now = Instant::now();
        let dt = now
            .saturating_duration_since(last_input_time)
            .as_secs_f32()
            .clamp(0.0, 0.1);
        last_input_time = now;
        if focused {
            if input_frame.reset_rig {
                rig.reset();
            }
            if input_frame.toggle_pause {
                rig.paused = !rig.paused;
            }
            let (sin_yaw, cos_yaw) = rig.yaw.sin_cos();
            let forward = Vec3::new(-sin_yaw, 0.0, -cos_yaw);
            let right = Vec3::new(cos_yaw, 0.0, -sin_yaw);
            rig.position += (forward * input_frame.movement[1] + right * input_frame.movement[0])
                * (MOVE_SPEED_METRES_PER_SECOND * dt);
            rig.position.y = 0.0;
            if !rig.paused {
                rig.anim_time += dt * (1.0 + 2.0 * input_frame.right_trigger);
            }

            if input_frame.snap_turn_radians != 0.0 {
                let head = views[0].pose.position;
                rig.snap_turn_about_head(
                    Vec3::new(head.x, head.y, head.z),
                    input_frame.snap_turn_radians,
                );
            }

            // Block building: left trigger removes the last block; right trigger places one
            // where the right aim ray hits the floor. The aim pose is in stage space, so move
            // its origin and direction into scene space with the current (post-snap) rig.
            if input_frame.remove_block {
                sandbox.remove_last();
            }
            if input_frame.place_block
                && let Some((aim_position, aim_rotation)) = input_frame.right_aim
            {
                let origin = rig.scene_from_stage().transform_point3(aim_position);
                let direction = Quat::from_rotation_y(rig.yaw) * (aim_rotation * Vec3::NEG_Z);
                if direction.length_squared() > 1e-6
                    && sandbox.place_from_ray(origin, direction.normalize())
                {
                    log::debug!("placed block ({} total)", sandbox.blocks.len());
                }
            }
        }

        let multiview = swapchain.multiview;
        // Monoscopic fallback (arraySize = 1): one swapchain image cannot hold separate eye
        // views, so both eyes use view 0's pose/FOV and view 0's uniforms (no stereo parallax)
        // instead of submitting two different projections over the same image.
        let eye_one_view = if multiview { &views[1] } else { &views[0] };
        let uniforms = SceneUniforms::from_views([&views[0], eye_one_view], &rig, rig.anim_time);
        // Controller and block cubes are built in scene space after any snap turn.
        let marker_vertices = build_marker_vertices(&input_frame.hands, &rig, &sandbox.blocks);

        let render_result = unsafe {
            render_frame(
                &vk_device,
                queue,
                swapchain,
                &render,
                frame_slot,
                image_index,
                &uniforms,
                &marker_vertices,
            )
        };
        if let Err(error) = render_result {
            log::error!("render_frame: {error}");
            input.blur();
            let _ = release_swapchain_image(&swapchain.handle);
            let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
            break 'main;
        }
        if let Err(error) = release_swapchain_image(&swapchain.handle) {
            log::error!("{error}");
            input.blur();
            let _ = frame_stream.end(frame_state.predicted_display_time, blend_mode, &[]);
            break 'main;
        }

        let rect = xr::Rect2Di {
            offset: xr::Offset2Di { x: 0, y: 0 },
            extent: xr::Extent2Di {
                width: swapchain.resolution.width as i32,
                height: swapchain.resolution.height as i32,
            },
        };
        let layer_views = [
            xr::CompositionLayerProjectionView::new()
                .pose(views[0].pose)
                .fov(views[0].fov)
                .sub_image(
                    xr::SwapchainSubImage::new()
                        .swapchain(&swapchain.handle)
                        .image_array_index(0)
                        .image_rect(rect),
                ),
            xr::CompositionLayerProjectionView::new()
                .pose(if multiview {
                    views[1].pose
                } else {
                    views[0].pose
                })
                .fov(if multiview {
                    views[1].fov
                } else {
                    views[0].fov
                })
                .sub_image(
                    xr::SwapchainSubImage::new()
                        .swapchain(&swapchain.handle)
                        .image_array_index(if multiview { 1 } else { 0 })
                        .image_rect(rect),
                ),
        ];
        let layer = xr::CompositionLayerProjection::new()
            .space(&space)
            .views(&layer_views);
        if let Err(error) =
            frame_stream.end(frame_state.predicted_display_time, blend_mode, &[&layer])
        {
            log::error!("xrEndFrame(projection): {error}");
            input.blur();
            break 'main;
        }

        frame_slot = (frame_slot + 1) % PIPELINE_DEPTH;
    }

    // --- Shutdown (OpenXR objects before Vulkan device) ---
    if session_running && let Err(error) = session.end() {
        log::error!("xrEndSession: {error}");
    }
    if let Some(swapchain) = swapchain_state.take() {
        swapchain.destroy(&vk_device);
    }
    unsafe {
        render.destroy(&vk_device);
        // OpenXR handles reference the Vulkan device/instance and the action set is attached to
        // the session: release all of them before destroying the Vulkan objects.
        drop(input);
        drop((frame_stream, frame_waiter, space, session));
        drop(xr_instance);
        vk_cleanup.destroy();
    }
    log::info!("VRustCraft probe exited cleanly");
    Ok(())
}

unsafe fn create_swapchain_state(
    xr_instance: &xr::Instance,
    session: &xr::Session<xr::Vulkan>,
    system: xr::SystemId,
    vk_instance: &VkInstance,
    vk_physical_device: vk::PhysicalDevice,
    vk_device: &Device,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    render: &RenderResources,
    activity: &mut ActivityPoller<'_>,
) -> Result<Option<SwapchainState>, String> {
    if activity.destroyed() {
        return Ok(None);
    }
    let formats = session
        .enumerate_swapchain_formats()
        .map_err(|error| format!("enumerate_swapchain_formats: {error}"))?;
    log::info!("OpenXR swapchain formats: {formats:?}");
    let format = choose_swapchain_format(&formats)?;

    let view_configs = xr_instance
        .enumerate_view_configuration_views(system, VIEW_TYPE)
        .map_err(|error| format!("enumerate_view_configuration_views: {error}"))?;
    if view_configs.len() != VIEW_COUNT as usize {
        return Err(format!(
            "expected 2 views for PRIMARY_STEREO, runtime returned {}",
            view_configs.len()
        ));
    }
    let width = view_configs[0]
        .recommended_image_rect_width
        .min(view_configs[1].recommended_image_rect_width);
    let height = view_configs[0]
        .recommended_image_rect_height
        .min(view_configs[1].recommended_image_rect_height);
    if width == 0 || height == 0 {
        return Err(format!("invalid recommended view size {width}x{height}"));
    }
    let resolution = vk::Extent2D { width, height };
    if activity.destroyed() {
        return Ok(None);
    }

    let create_swapchain = |array_size: u32| {
        session.create_swapchain(&xr::SwapchainCreateInfo {
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                | xr::SwapchainUsageFlags::SAMPLED,
            format: format.as_raw() as _,
            sample_count: 1,
            width,
            height,
            face_count: 1,
            array_size,
            mip_count: 1,
        })
    };
    let (handle, array_size, multiview) = match create_swapchain(VIEW_COUNT) {
        Ok(handle) => {
            log::info!("OpenXR swapchain created with arraySize {VIEW_COUNT} (multiview stereo)");
            (handle, VIEW_COUNT, true)
        }
        Err(error) => {
            log::warn!(
                "OpenXR swapchain arraySize {VIEW_COUNT} failed ({error}); retrying arraySize 1"
            );
            match create_swapchain(1) {
                Ok(handle) => {
                    log::warn!(
                        "OpenXR swapchain created with arraySize 1; stereo parallax is disabled (mono fallback)"
                    );
                    (handle, 1, false)
                }
                Err(second) => {
                    return Err(format!(
                        "swapchain arraySize {VIEW_COUNT}: {error}; arraySize 1: {second}"
                    ));
                }
            }
        }
    };
    let depth_format = [
        vk::Format::D32_SFLOAT,
        vk::Format::D24_UNORM_S8_UINT,
        vk::Format::D16_UNORM,
    ]
    .into_iter()
    .find(|&candidate| {
        let properties = unsafe {
            vk_instance.get_physical_device_format_properties(vk_physical_device, candidate)
        };
        properties
            .optimal_tiling_features
            .contains(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT)
    })
    .ok_or_else(|| "no supported depth attachment format".to_string())?;

    if activity.destroyed() {
        return Ok(None);
    }
    let render_pass = unsafe { create_render_pass(vk_device, format, depth_format, multiview) }?;
    if activity.destroyed() {
        unsafe {
            vk_device.destroy_render_pass(render_pass, None);
        }
        return Ok(None);
    }
    let pipelines = unsafe { create_pipelines(vk_device, render_pass, render.pipeline_layout) }?;

    let raw_images = handle
        .enumerate_images()
        .map_err(|error| format!("enumerate_images: {error}"))?;
    if raw_images.is_empty() {
        return Err("OpenXR swapchain has no images".into());
    }

    // One depth target per swapchain colour image (see `SwapchainState`). Frames in flight may
    // use different colour images concurrently, so they must never share one depth image.
    let mut depth_images = Vec::with_capacity(raw_images.len());
    let mut depth_memories = Vec::with_capacity(raw_images.len());
    let mut depth_views = Vec::with_capacity(raw_images.len());
    for _ in 0..raw_images.len() {
        let depth_image = unsafe {
            vk_device
                .create_image(
                    &vk::ImageCreateInfo::default()
                        .image_type(vk::ImageType::TYPE_2D)
                        .format(depth_format)
                        .extent(vk::Extent3D {
                            width,
                            height,
                            depth: 1,
                        })
                        .mip_levels(1)
                        .array_layers(array_size)
                        .samples(vk::SampleCountFlags::TYPE_1)
                        .tiling(vk::ImageTiling::OPTIMAL)
                        .usage(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT)
                        .sharing_mode(vk::SharingMode::EXCLUSIVE)
                        .initial_layout(vk::ImageLayout::UNDEFINED),
                    None,
                )
                .map_err(|error| format!("create depth image: {error:?}"))?
        };
        let depth_requirements = unsafe { vk_device.get_image_memory_requirements(depth_image) };
        let depth_memory_type = find_memory_type(
            mem_props,
            depth_requirements.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )?;
        let depth_memory = unsafe {
            vk_device
                .allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(depth_requirements.size)
                        .memory_type_index(depth_memory_type),
                    None,
                )
                .map_err(|error| format!("allocate depth memory: {error:?}"))?
        };
        unsafe {
            vk_device
                .bind_image_memory(depth_image, depth_memory, 0)
                .map_err(|error| format!("bind depth memory: {error:?}"))?;
        }
        let depth_view = unsafe {
            vk_device
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(depth_image)
                        .view_type(vk::ImageViewType::TYPE_2D_ARRAY)
                        .format(depth_format)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::DEPTH,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: array_size,
                        }),
                    None,
                )
                .map_err(|error| format!("create depth image view: {error:?}"))?
        };
        depth_images.push(depth_image);
        depth_memories.push(depth_memory);
        depth_views.push(depth_view);
    }

    let mut color_views = Vec::with_capacity(raw_images.len());
    let mut framebuffers = Vec::with_capacity(raw_images.len());
    for (index, raw_image) in raw_images.into_iter().enumerate() {
        let image = vk::Image::from_raw(raw_image);
        let color_view = unsafe {
            vk_device
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D_ARRAY)
                        .format(format)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: array_size,
                        }),
                    None,
                )
                .map_err(|error| format!("create swapchain image view: {error:?}"))?
        };
        let attachments = [color_view, depth_views[index]];
        let framebuffer = unsafe {
            vk_device
                .create_framebuffer(
                    &vk::FramebufferCreateInfo::default()
                        .render_pass(render_pass)
                        .attachments(&attachments)
                        .width(width)
                        .height(height)
                        .layers(1),
                    None,
                )
                .map_err(|error| format!("create framebuffer: {error:?}"))?
        };
        color_views.push(color_view);
        framebuffers.push(framebuffer);
    }

    log::info!(
        "Swapchain ready: format {}, depth {}, {} images",
        format.as_raw(),
        depth_format.as_raw(),
        framebuffers.len()
    );

    Ok(Some(SwapchainState {
        handle,
        multiview,
        resolution,
        render_pass,
        pipelines,
        depth_images,
        depth_memories,
        depth_views,
        color_views,
        framebuffers,
    }))
}

fn choose_swapchain_format(formats: &[u32]) -> Result<vk::Format, String> {
    for candidate in [vk::Format::B8G8R8A8_SRGB, vk::Format::R8G8B8A8_SRGB] {
        if formats.contains(&(candidate.as_raw() as u32)) {
            return Ok(candidate);
        }
    }
    formats
        .first()
        .map(|&raw| vk::Format::from_raw(raw as i32))
        .ok_or_else(|| "OpenXR runtime reported no swapchain formats".to_string())
}

unsafe fn create_render_pass(
    device: &Device,
    color_format: vk::Format,
    depth_format: vk::Format,
    multiview: bool,
) -> Result<vk::RenderPass, String> {
    let color_attachment = vk::AttachmentDescription::default()
        .format(color_format)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
    let depth_attachment = vk::AttachmentDescription::default()
        .format(depth_format)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::DONT_CARE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
    let attachments = [color_attachment, depth_attachment];

    let color_refs = [vk::AttachmentReference {
        attachment: 0,
        layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
    }];
    let depth_ref = vk::AttachmentReference {
        attachment: 1,
        layout: vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
    };
    let subpass = vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color_refs)
        .depth_stencil_attachment(&depth_ref);
    let subpasses = [subpass];

    let dependency = vk::SubpassDependency {
        src_subpass: vk::SUBPASS_EXTERNAL,
        dst_subpass: 0,
        src_stage_mask: vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
            | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
            | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
        dst_stage_mask: vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
            | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
            | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
        src_access_mask: vk::AccessFlags::COLOR_ATTACHMENT_WRITE
            | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
        dst_access_mask: vk::AccessFlags::COLOR_ATTACHMENT_WRITE
            | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
            | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
        dependency_flags: vk::DependencyFlags::empty(),
    };
    let dependencies = [dependency];

    if multiview {
        let view_masks = [0b11u32];
        let correlation_masks = [0b11u32];
        let mut multiview_info = vk::RenderPassMultiviewCreateInfo::default()
            .view_masks(&view_masks)
            .correlation_masks(&correlation_masks);
        let create_info = vk::RenderPassCreateInfo::default()
            .attachments(&attachments)
            .subpasses(&subpasses)
            .dependencies(&dependencies)
            .push_next(&mut multiview_info);
        unsafe {
            device
                .create_render_pass(&create_info, None)
                .map_err(|error| format!("create_render_pass (multiview): {error:?}"))
        }
    } else {
        let create_info = vk::RenderPassCreateInfo::default()
            .attachments(&attachments)
            .subpasses(&subpasses)
            .dependencies(&dependencies);
        unsafe {
            device
                .create_render_pass(&create_info, None)
                .map_err(|error| format!("create_render_pass (mono fallback): {error:?}"))
        }
    }
}

unsafe fn create_pipelines(
    device: &Device,
    render_pass: vk::RenderPass,
    pipeline_layout: vk::PipelineLayout,
) -> Result<Pipelines, String> {
    let sky_vertex_input = vk::PipelineVertexInputStateCreateInfo::default();

    let floor_binding = [vk::VertexInputBindingDescription::default()
        .binding(0)
        .stride(size_of::<[f32; 3]>() as u32)
        .input_rate(vk::VertexInputRate::VERTEX)];
    let floor_attributes = [vk::VertexInputAttributeDescription::default()
        .location(0)
        .binding(0)
        .format(vk::Format::R32G32B32_SFLOAT)
        .offset(0)];
    let floor_vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&floor_binding)
        .vertex_attribute_descriptions(&floor_attributes);

    let cube_binding = [vk::VertexInputBindingDescription::default()
        .binding(0)
        .stride(size_of::<CubeVertex>() as u32)
        .input_rate(vk::VertexInputRate::VERTEX)];
    let cube_attributes = [
        vk::VertexInputAttributeDescription::default()
            .location(0)
            .binding(0)
            .format(vk::Format::R32G32B32_SFLOAT)
            .offset(CUBE_ATTR_OFFSETS[0]),
        vk::VertexInputAttributeDescription::default()
            .location(1)
            .binding(0)
            .format(vk::Format::R32G32B32_SFLOAT)
            .offset(CUBE_ATTR_OFFSETS[1]),
        vk::VertexInputAttributeDescription::default()
            .location(2)
            .binding(0)
            .format(vk::Format::R32G32B32_SFLOAT)
            .offset(CUBE_ATTR_OFFSETS[2]),
        vk::VertexInputAttributeDescription::default()
            .location(3)
            .binding(0)
            .format(vk::Format::R32_SFLOAT)
            .offset(CUBE_ATTR_OFFSETS[3]),
        vk::VertexInputAttributeDescription::default()
            .location(4)
            .binding(0)
            .format(vk::Format::R32_SFLOAT)
            .offset(CUBE_ATTR_OFFSETS[4]),
        vk::VertexInputAttributeDescription::default()
            .location(5)
            .binding(0)
            .format(vk::Format::R32G32B32A32_SFLOAT)
            .offset(CUBE_ATTR_OFFSETS[5]),
    ];
    let cube_vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&cube_binding)
        .vertex_attribute_descriptions(&cube_attributes);

    let marker_binding = [vk::VertexInputBindingDescription::default()
        .binding(0)
        .stride(size_of::<MarkerVertex>() as u32)
        .input_rate(vk::VertexInputRate::VERTEX)];
    let marker_attributes = [
        vk::VertexInputAttributeDescription::default()
            .location(0)
            .binding(0)
            .format(vk::Format::R32G32B32_SFLOAT)
            .offset(MARKER_ATTR_OFFSETS[0]),
        vk::VertexInputAttributeDescription::default()
            .location(1)
            .binding(0)
            .format(vk::Format::R32G32B32A32_SFLOAT)
            .offset(MARKER_ATTR_OFFSETS[1]),
    ];
    let marker_vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&marker_binding)
        .vertex_attribute_descriptions(&marker_attributes);

    let sky = unsafe {
        create_pipeline(
            device,
            render_pass,
            pipeline_layout,
            SKY_VERT,
            SKY_FRAG,
            &sky_vertex_input,
            false,
        )?
    };
    let floor = unsafe {
        create_pipeline(
            device,
            render_pass,
            pipeline_layout,
            FLOOR_VERT,
            FLOOR_FRAG,
            &floor_vertex_input,
            true,
        )?
    };
    let cube = unsafe {
        create_pipeline(
            device,
            render_pass,
            pipeline_layout,
            CUBE_VERT,
            CUBE_FRAG,
            &cube_vertex_input,
            true,
        )?
    };
    let marker = unsafe {
        create_pipeline(
            device,
            render_pass,
            pipeline_layout,
            MARKER_VERT,
            MARKER_FRAG,
            &marker_vertex_input,
            true,
        )?
    };
    Ok(Pipelines {
        sky,
        floor,
        cube,
        marker,
    })
}

unsafe fn create_pipeline(
    device: &Device,
    render_pass: vk::RenderPass,
    pipeline_layout: vk::PipelineLayout,
    vert_spv: &[u8],
    frag_spv: &[u8],
    vertex_input: &vk::PipelineVertexInputStateCreateInfo<'_>,
    depth_test: bool,
) -> Result<vk::Pipeline, String> {
    let vert_code = ash::util::read_spv(&mut Cursor::new(vert_spv))
        .map_err(|error| format!("read_spv(vertex): {error}"))?;
    let frag_code = ash::util::read_spv(&mut Cursor::new(frag_spv))
        .map_err(|error| format!("read_spv(fragment): {error}"))?;
    let vert_module = unsafe {
        device
            .create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(&vert_code),
                None,
            )
            .map_err(|error| format!("create vertex shader module: {error:?}"))?
    };
    let frag_module = unsafe {
        device
            .create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(&frag_code),
                None,
            )
            .map_err(|error| format!("create fragment shader module: {error:?}"))?
    };

    let main_name = c"main";
    let stages = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vert_module)
            .name(main_name),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(frag_module)
            .name(main_name),
    ];
    let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport_state = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::NONE)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    let multisample = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(depth_test)
        .depth_write_enable(depth_test)
        .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL);
    let color_attachment = vk::PipelineColorBlendAttachmentState::default()
        .blend_enable(false)
        .src_color_blend_factor(vk::BlendFactor::ONE)
        .dst_color_blend_factor(vk::BlendFactor::ZERO)
        .color_blend_op(vk::BlendOp::ADD)
        .src_alpha_blend_factor(vk::BlendFactor::ONE)
        .dst_alpha_blend_factor(vk::BlendFactor::ZERO)
        .alpha_blend_op(vk::BlendOp::ADD)
        .color_write_mask(
            vk::ColorComponentFlags::R
                | vk::ColorComponentFlags::G
                | vk::ColorComponentFlags::B
                | vk::ColorComponentFlags::A,
        );
    let blend_attachments = [color_attachment];
    let color_blend =
        vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_attachments);
    let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic_state =
        vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

    let pipeline_info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(vertex_input)
        .input_assembly_state(&input_assembly)
        .viewport_state(&viewport_state)
        .rasterization_state(&rasterization)
        .multisample_state(&multisample)
        .depth_stencil_state(&depth_stencil)
        .color_blend_state(&color_blend)
        .dynamic_state(&dynamic_state)
        .layout(pipeline_layout)
        .render_pass(render_pass)
        .subpass(0);

    let result = unsafe {
        device
            .create_graphics_pipelines(vk::PipelineCache::null(), &[pipeline_info], None)
            .map(|pipelines| pipelines[0])
            .map_err(|(_, error)| format!("create_graphics_pipelines: {error:?}"))
    };
    unsafe {
        device.destroy_shader_module(vert_module, None);
        device.destroy_shader_module(frag_module, None);
    }
    result
}

unsafe fn create_render_resources(
    device: &Device,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    queue_family_index: u32,
) -> Result<RenderResources, String> {
    let binding = vk::DescriptorSetLayoutBinding::default()
        .binding(0)
        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
        .descriptor_count(1)
        .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT);
    let bindings = [binding];
    let descriptor_set_layout = unsafe {
        device
            .create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )
            .map_err(|error| format!("create descriptor set layout: {error:?}"))?
    };
    let set_layouts = [descriptor_set_layout];
    let pipeline_layout = unsafe {
        device
            .create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().set_layouts(&set_layouts),
                None,
            )
            .map_err(|error| format!("create pipeline layout: {error:?}"))?
    };

    let pool_sizes = [vk::DescriptorPoolSize {
        ty: vk::DescriptorType::UNIFORM_BUFFER,
        descriptor_count: PIPELINE_DEPTH as u32,
    }];
    let descriptor_pool = unsafe {
        device
            .create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(PIPELINE_DEPTH as u32)
                    .pool_sizes(&pool_sizes),
                None,
            )
            .map_err(|error| format!("create descriptor pool: {error:?}"))?
    };
    let allocate_layouts = [descriptor_set_layout; PIPELINE_DEPTH];
    let allocated = unsafe {
        device
            .allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(descriptor_pool)
                    .set_layouts(&allocate_layouts),
            )
            .map_err(|error| format!("allocate descriptor sets: {error:?}"))?
    };
    let descriptor_sets = [allocated[0], allocated[1]];

    let (uniform_buffers, uniform_memories, uniform_mapped) = unsafe {
        let (b0, m0, p0) = create_host_buffer(
            device,
            mem_props,
            size_of::<SceneUniforms>() as u64,
            vk::BufferUsageFlags::UNIFORM_BUFFER,
        )?;
        let (b1, m1, p1) = create_host_buffer(
            device,
            mem_props,
            size_of::<SceneUniforms>() as u64,
            vk::BufferUsageFlags::UNIFORM_BUFFER,
        )?;
        ([b0, b1], [m0, m1], [p0, p1])
    };
    for slot in 0..PIPELINE_DEPTH {
        let buffer_info = [vk::DescriptorBufferInfo {
            buffer: uniform_buffers[slot],
            offset: 0,
            range: size_of::<SceneUniforms>() as u64,
        }];
        let writes = [vk::WriteDescriptorSet::default()
            .dst_set(descriptor_sets[slot])
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
            .buffer_info(&buffer_info)];
        unsafe { device.update_descriptor_sets(&writes, &[]) };
    }

    let cube_vertices = build_cube_vertices();
    let cube_bytes: &[u8] = bytemuck::cast_slice(&cube_vertices);
    let (cube_buffer, cube_memory) = unsafe {
        let (buffer, memory, mapped) = create_host_buffer(
            device,
            mem_props,
            cube_bytes.len() as u64,
            vk::BufferUsageFlags::VERTEX_BUFFER,
        )?;
        std::ptr::copy_nonoverlapping(cube_bytes.as_ptr(), mapped, cube_bytes.len());
        device.unmap_memory(memory);
        (buffer, memory)
    };

    let floor_vertices = build_floor_vertices();
    let floor_bytes: &[u8] = bytemuck::cast_slice(&floor_vertices);
    let (floor_buffer, floor_memory) = unsafe {
        let (buffer, memory, mapped) = create_host_buffer(
            device,
            mem_props,
            floor_bytes.len() as u64,
            vk::BufferUsageFlags::VERTEX_BUFFER,
        )?;
        std::ptr::copy_nonoverlapping(floor_bytes.as_ptr(), mapped, floor_bytes.len());
        device.unmap_memory(memory);
        (buffer, memory)
    };

    let marker_size = (MAX_MARKER_VERTICES * size_of::<MarkerVertex>()) as u64;
    let (marker_buffers, marker_memories, marker_mapped) = unsafe {
        let (b0, m0, p0) = create_host_buffer(
            device,
            mem_props,
            marker_size,
            vk::BufferUsageFlags::VERTEX_BUFFER,
        )?;
        let (b1, m1, p1) = create_host_buffer(
            device,
            mem_props,
            marker_size,
            vk::BufferUsageFlags::VERTEX_BUFFER,
        )?;
        ([b0, b1], [m0, m1], [p0, p1])
    };

    let command_pool = unsafe {
        device
            .create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(queue_family_index)
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )
            .map_err(|error| format!("create command pool: {error:?}"))?
    };
    let allocated_commands = unsafe {
        device
            .allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(command_pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(PIPELINE_DEPTH as u32),
            )
            .map_err(|error| format!("allocate command buffers: {error:?}"))?
    };
    let command_buffers = [allocated_commands[0], allocated_commands[1]];
    let fences = unsafe {
        [
            device
                .create_fence(
                    &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                    None,
                )
                .map_err(|error| format!("create fence: {error:?}"))?,
            device
                .create_fence(
                    &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                    None,
                )
                .map_err(|error| format!("create fence: {error:?}"))?,
        ]
    };

    Ok(RenderResources {
        descriptor_set_layout,
        pipeline_layout,
        descriptor_pool,
        descriptor_sets,
        uniform_buffers,
        uniform_memories,
        uniform_mapped,
        cube_buffer,
        cube_memory,
        cube_vertex_count: cube_vertices.len() as u32,
        floor_buffer,
        floor_memory,
        marker_buffers,
        marker_memories,
        marker_mapped,
        command_pool,
        command_buffers,
        fences,
    })
}

unsafe fn create_host_buffer(
    device: &Device,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    size: vk::DeviceSize,
    usage: vk::BufferUsageFlags,
) -> Result<(vk::Buffer, vk::DeviceMemory, *mut u8), String> {
    let buffer = unsafe {
        device
            .create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(usage)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )
            .map_err(|error| format!("create buffer: {error:?}"))?
    };
    let requirements = unsafe { device.get_buffer_memory_requirements(buffer) };
    let memory_type = find_memory_type(
        mem_props,
        requirements.memory_type_bits,
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
    )?;
    let memory = unsafe {
        device
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(memory_type),
                None,
            )
            .map_err(|error| format!("allocate buffer memory: {error:?}"))?
    };
    unsafe {
        device
            .bind_buffer_memory(buffer, memory, 0)
            .map_err(|error| format!("bind buffer memory: {error:?}"))?;
    }
    let mapped = unsafe {
        device
            .map_memory(memory, 0, requirements.size, vk::MemoryMapFlags::empty())
            .map_err(|error| format!("map buffer memory: {error:?}"))? as *mut u8
    };
    Ok((buffer, memory, mapped))
}

fn find_memory_type(
    properties: &vk::PhysicalDeviceMemoryProperties,
    type_filter: u32,
    required: vk::MemoryPropertyFlags,
) -> Result<u32, String> {
    for index in 0..properties.memory_type_count as usize {
        let memory_type = properties.memory_types[index];
        if (type_filter & (1 << index)) != 0 && memory_type.property_flags.contains(required) {
            return Ok(index as u32);
        }
    }
    Err(format!(
        "no Vulkan memory type for flags {}",
        required.as_raw()
    ))
}

const ACTIVITY_WAIT_POLL_NANOS: i64 = 10_000_000;
const FENCE_WAIT_POLL_NANOS: u64 = 10_000_000;

/// Waits until the acquired swapchain image is writable, polling Android events between short
/// timeouts. The high-level `openxr` wrapper marks the image as waited even on
/// `XR_TIMEOUT_EXPIRED`, so this calls the raw entry point to keep the wait interruptible.
/// Returns `Ok(false)` when the activity was destroyed while waiting.
fn wait_swapchain_image_polling(
    swapchain: &xr::Swapchain<xr::Vulkan>,
    activity: &mut ActivityPoller<'_>,
) -> Result<bool, String> {
    let fp = swapchain.instance().fp();
    let info = xr::sys::SwapchainImageWaitInfo {
        ty: xr::sys::SwapchainImageWaitInfo::TYPE,
        next: std::ptr::null(),
        timeout: xr::Duration::from_nanos(ACTIVITY_WAIT_POLL_NANOS),
    };
    loop {
        if activity.destroyed() {
            return Ok(false);
        }
        let result = unsafe { (fp.wait_swapchain_image)(swapchain.as_raw(), &info) };
        if result == xr::sys::Result::SUCCESS {
            return Ok(true);
        }
        if result == xr::sys::Result::TIMEOUT_EXPIRED {
            continue;
        }
        return Err(format!("xrWaitSwapchainImage: {result}"));
    }
}

/// Releases the oldest acquired swapchain image through the raw entry point matching
/// `wait_swapchain_image_polling`.
fn release_swapchain_image(swapchain: &xr::Swapchain<xr::Vulkan>) -> Result<(), String> {
    let fp = swapchain.instance().fp();
    let info = xr::sys::SwapchainImageReleaseInfo {
        ty: xr::sys::SwapchainImageReleaseInfo::TYPE,
        next: std::ptr::null(),
    };
    let result = unsafe { (fp.release_swapchain_image)(swapchain.as_raw(), &info) };
    if result == xr::sys::Result::SUCCESS {
        Ok(())
    } else {
        Err(format!("xrReleaseSwapchainImage: {result}"))
    }
}

/// Waits until the previous submission using `slot` has finished, before views/input are
/// sampled for the new frame. Waits in short slices so Android events are polled while blocked;
/// returns `Ok(false)` when the activity was destroyed while waiting.
unsafe fn wait_frame_slot(
    device: &Device,
    render: &RenderResources,
    slot: usize,
    activity: &mut ActivityPoller<'_>,
) -> Result<bool, String> {
    loop {
        if activity.destroyed() {
            return Ok(false);
        }
        unsafe {
            match device.wait_for_fences(&[render.fences[slot]], true, FENCE_WAIT_POLL_NANOS) {
                Ok(()) => return Ok(true),
                Err(vk::Result::TIMEOUT) => continue,
                Err(error) => return Err(format!("wait_for_fences: {error:?}")),
            }
        }
    }
}

unsafe fn render_frame(
    device: &Device,
    queue: vk::Queue,
    swapchain: &SwapchainState,
    render: &RenderResources,
    slot: usize,
    image_index: u32,
    uniforms: &SceneUniforms,
    markers: &[MarkerVertex],
) -> Result<(), String> {
    unsafe {
        device
            .reset_fences(&[render.fences[slot]])
            .map_err(|error| format!("reset_fences: {error:?}"))?;

        let uniform_bytes = bytemuck::bytes_of(uniforms);
        std::ptr::copy_nonoverlapping(
            uniform_bytes.as_ptr(),
            render.uniform_mapped[slot],
            uniform_bytes.len(),
        );
        let marker_count = markers.len().min(MAX_MARKER_VERTICES);
        if marker_count > 0 {
            let marker_bytes: &[u8] = bytemuck::cast_slice(&markers[..marker_count]);
            debug_assert!(marker_bytes.len() <= MAX_MARKER_VERTICES * size_of::<MarkerVertex>());
            std::ptr::copy_nonoverlapping(
                marker_bytes.as_ptr(),
                render.marker_mapped[slot],
                marker_bytes.len(),
            );
        }

        let command_buffer = render.command_buffers[slot];
        device
            .reset_command_buffer(command_buffer, vk::CommandBufferResetFlags::empty())
            .map_err(|error| format!("reset_command_buffer: {error:?}"))?;
        device
            .begin_command_buffer(
                command_buffer,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .map_err(|error| format!("begin_command_buffer: {error:?}"))?;

        let clear_values = [
            vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: [0.02, 0.03, 0.06, 1.0],
                },
            },
            vk::ClearValue {
                depth_stencil: vk::ClearDepthStencilValue {
                    depth: 1.0,
                    stencil: 0,
                },
            },
        ];
        let render_area = vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent: swapchain.resolution,
        };
        let render_pass_begin = vk::RenderPassBeginInfo::default()
            .render_pass(swapchain.render_pass)
            .framebuffer(swapchain.framebuffers[image_index as usize])
            .render_area(render_area)
            .clear_values(&clear_values);
        device.cmd_begin_render_pass(
            command_buffer,
            &render_pass_begin,
            vk::SubpassContents::INLINE,
        );

        let viewport = vk::Viewport {
            x: 0.0,
            y: 0.0,
            width: swapchain.resolution.width as f32,
            height: swapchain.resolution.height as f32,
            min_depth: 0.0,
            max_depth: 1.0,
        };
        let scissors = [vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent: swapchain.resolution,
        }];
        device.cmd_set_viewport(command_buffer, 0, &[viewport]);
        device.cmd_set_scissor(command_buffer, 0, &scissors);
        device.cmd_bind_descriptor_sets(
            command_buffer,
            vk::PipelineBindPoint::GRAPHICS,
            render.pipeline_layout,
            0,
            &[render.descriptor_sets[slot]],
            &[],
        );

        // Sky: one fullscreen triangle (multiview broadcasts it to both layers).
        device.cmd_bind_pipeline(
            command_buffer,
            vk::PipelineBindPoint::GRAPHICS,
            swapchain.pipelines.sky,
        );
        device.cmd_draw(command_buffer, 3, 1, 0, 0);

        // Grid floor.
        device.cmd_bind_pipeline(
            command_buffer,
            vk::PipelineBindPoint::GRAPHICS,
            swapchain.pipelines.floor,
        );
        device.cmd_bind_vertex_buffers(command_buffer, 0, &[render.floor_buffer], &[0]);
        device.cmd_draw(command_buffer, 6, 1, 0, 0);

        // Rotating/bobbing cubes.
        device.cmd_bind_pipeline(
            command_buffer,
            vk::PipelineBindPoint::GRAPHICS,
            swapchain.pipelines.cube,
        );
        device.cmd_bind_vertex_buffers(command_buffer, 0, &[render.cube_buffer], &[0]);
        device.cmd_draw(command_buffer, render.cube_vertex_count, 1, 0, 0);

        // Controller cubes (one per tracked hand) after the scene geometry.
        if marker_count > 0 {
            device.cmd_bind_pipeline(
                command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                swapchain.pipelines.marker,
            );
            device.cmd_bind_vertex_buffers(command_buffer, 0, &[render.marker_buffers[slot]], &[0]);
            device.cmd_draw(command_buffer, marker_count as u32, 1, 0, 0);
        }

        device.cmd_end_render_pass(command_buffer);
        device
            .end_command_buffer(command_buffer)
            .map_err(|error| format!("end_command_buffer: {error:?}"))?;

        let command_buffers = [command_buffer];
        let submits = [vk::SubmitInfo::default().command_buffers(&command_buffers)];
        device
            .queue_submit(queue, &submits, render.fences[slot])
            .map_err(|error| format!("queue_submit: {error:?}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec4;

    fn symmetric_fov(half_vertical_radians: f32, aspect: f32) -> xr::Fovf {
        let half_horizontal = (half_vertical_radians.tan() * aspect).atan();
        xr::Fovf {
            angle_left: -half_horizontal,
            angle_right: half_horizontal,
            angle_up: half_vertical_radians,
            angle_down: -half_vertical_radians,
        }
    }

    #[test]
    fn projection_maps_near_to_zero_far_to_one_and_flips_vulkan_y() {
        let projection = projection_from_fov(symmetric_fov(0.7, 1.0), 0.1, 50.0);
        let near = projection * Vec4::new(0.0, 0.0, -0.1, 1.0);
        let far = projection * Vec4::new(0.0, 0.0, -50.0, 1.0);
        assert!((near.z / near.w).abs() < 1e-5);
        assert!((far.z / far.w - 1.0).abs() < 1e-5);
        // A point above the eye axis must land at negative NDC y for Vulkan's top-left viewport.
        let up = projection * Vec4::new(0.0, 0.5, -2.0, 1.0);
        assert!(up.y / up.w < 0.0);
    }

    #[test]
    fn asymmetric_fov_shifts_center_towards_the_wider_side() {
        let fov = xr::Fovf {
            angle_left: -0.9,
            angle_right: 0.4,
            angle_up: 0.6,
            angle_down: -0.6,
        };
        let projection = projection_from_fov(fov, 0.1, 100.0);
        // The optical axis is +x in OpenXR's frame: the frustum extends farther left, so the
        // scene centre shifts right in clip space.
        let axis = projection * Vec4::new(0.0, 0.0, -1.0, 1.0);
        assert!(axis.x / axis.w > 0.0);
    }

    #[test]
    fn snap_turn_rotates_about_the_head_so_it_stays_in_place() {
        let mut rig = RigState::new(Vec3::new(0.0, 1.6, 0.0));
        let head = Vec3::new(0.4, 1.65, -0.3);
        let before = rig.scene_from_stage().transform_point3(head);
        rig.snap_turn_about_head(head, -30.0f32.to_radians());
        let after = rig.scene_from_stage().transform_point3(head);
        assert!((rig.yaw + 30.0f32.to_radians()).abs() < 1e-6);
        assert!(
            (before - after).length() < 1e-5,
            "head moved from {before:?} to {after:?}"
        );
    }

    #[test]
    fn local_fallback_lifts_the_scene_floor_below_the_initial_head() {
        let rig = RigState::new(Vec3::new(0.0, 1.6, 0.0));
        let head_scene = rig.scene_from_stage().transform_point3(Vec3::ZERO);
        assert!((head_scene.y - 1.6).abs() < 1e-6);
        let floor_scene = rig
            .scene_from_stage()
            .transform_point3(Vec3::new(0.0, -1.6, 0.0));
        assert!(floor_scene.y.abs() < 1e-6);
    }

    #[test]
    fn controller_markers_emit_one_cube_per_tracked_hand_with_rigid_rig() {
        let rig = RigState::new(Vec3::ZERO);
        let hands = [
            Some((Vec3::new(0.25, 1.25, -0.35), Quat::IDENTITY)),
            Some((Vec3::new(-0.25, 1.20, -0.30), Quat::IDENTITY)),
        ];
        let markers = build_marker_vertices(&hands, &rig, &[]);
        assert_eq!(markers.len(), MAX_MARKER_VERTICES - MAX_PLACED_BLOCKS * 36);
        // Every cube's 36 vertices average to its centre (corners are symmetric).
        for (cube, expected_center) in markers
            .chunks_exact(36)
            .zip([Vec3::new(0.25, 1.25, -0.40), Vec3::new(-0.25, 1.20, -0.35)])
        {
            let mean = cube
                .iter()
                .fold(Vec3::ZERO, |acc, v| acc + Vec3::from(v.position))
                / 36.0;
            assert!(
                (mean - expected_center).length() < 1e-5,
                "{mean:?} vs {expected_center:?}"
            );
        }
        let only_left = [hands[0], None];
        assert_eq!(build_marker_vertices(&only_left, &rig, &[]).len(), 36);
        assert!(build_marker_vertices(&[None, None], &rig, &[]).is_empty());
    }

    fn placing_sandbox() -> Sandbox {
        Sandbox::default()
    }

    #[test]
    fn blocks_place_on_the_snapped_floor_grid_and_respect_reach_and_occupancy() {
        let mut sandbox = placing_sandbox();
        // From eye height 1.6 looking down at 45 degrees, the ray hits the floor ~1.5 m ahead.
        let origin = Vec3::new(0.0, 1.6, 0.0);
        let direction = Vec3::new(0.0, -0.7071, -0.7071);
        assert!(sandbox.place_from_ray(origin, direction));
        assert_eq!(sandbox.blocks.len(), 1);
        let block = sandbox.blocks[0];
        assert!((block.center.y - BLOCK_HALF).abs() < 1e-6);
        assert!((block.center.x / BLOCK_GRID).fract().abs() < 1e-4);
        assert!((block.center.z / BLOCK_GRID).fract().abs() < 1e-4);
        // Same cell again is refused.
        assert!(!sandbox.place_from_ray(origin, direction));
        // A ray pointing up never places.
        assert!(!sandbox.place_from_ray(origin, Vec3::Y));
        // Beyond reach never places.
        let far = Vec3::new(0.0, 30.0, 0.0);
        assert!(!sandbox.place_from_ray(far, direction));
        // Non-finite poses/rays are refused instead of creating a NaN block.
        assert!(!sandbox.place_from_ray(Vec3::new(f32::NAN, 1.6, 0.0), direction));
        assert!(!sandbox.place_from_ray(origin, Vec3::new(0.0, f32::NAN, -1.0)));
        assert_eq!(sandbox.blocks.len(), 1);
        assert!(sandbox.remove_last());
        assert!(sandbox.blocks.is_empty());
        assert!(!sandbox.remove_last());
    }

    #[test]
    fn pause_and_resume_in_same_poll_still_rearms_latches() {
        let lifecycle = AndroidLifecycle::new();
        let mut poll_calls = 0;
        let mut poll = || {
            poll_calls += 1;
            if poll_calls == 1 {
                // Both events arrive before the next checkpoint sees the lifecycle state.
                lifecycle.on_pause();
                lifecycle.on_resume();
            }
        };
        let mut activity = ActivityPoller {
            lifecycle: &lifecycle,
            poll: &mut poll,
        };
        let mut pause_state = PauseState::default();
        assert!(!pause_state.update(&lifecycle));
        assert!(!activity.destroyed());
        assert_eq!(poll_calls, 1);
        assert!(!lifecycle.is_paused());
        // Pause+Resume leaves `paused` false but must still rearm the latches exactly once.
        assert!(pause_state.update(&lifecycle));
        assert!(!pause_state.paused());
        assert!(!pause_state.update(&lifecycle));

        lifecycle.on_pause();
        assert!(pause_state.update(&lifecycle));
        assert!(pause_state.paused());
        assert!(!pause_state.update(&lifecycle));
        lifecycle.on_resume();
        assert!(pause_state.update(&lifecycle));
        assert!(!pause_state.paused());
    }

    #[test]
    fn activity_poller_stops_polling_after_destroy() {
        let lifecycle = AndroidLifecycle::new();
        let poll_calls = std::cell::Cell::new(0u32);
        let mut poll = || {
            poll_calls.set(poll_calls.get() + 1);
            if poll_calls.get() == 1 {
                lifecycle.destroy();
            }
        };
        let mut activity = ActivityPoller {
            lifecycle: &lifecycle,
            poll: &mut poll,
        };
        assert!(activity.destroyed());
        assert_eq!(poll_calls.get(), 1);
        // Destroy stays latched and no further poll_events calls are made.
        assert!(activity.destroyed());
        activity.poll();
        assert_eq!(poll_calls.get(), 1);
    }

    #[test]
    fn block_count_is_capped_and_oldest_blocks_are_recycled() {
        let mut sandbox = placing_sandbox();
        let origin = Vec3::new(0.0, 1.6, 0.0);
        for i in 0..(MAX_PLACED_BLOCKS + 4) {
            // Distinct snapped cells within the 6 m sandbox: 8 columns by 5 rows.
            let target = Vec3::new(
                ((i % 8) as f32 - 3.5) * 0.4,
                0.0,
                -(1.6 + (i / 8) as f32 * 0.4),
            );
            let direction = (target - origin).normalize();
            assert!(sandbox.place_from_ray(origin, direction), "block {i}");
        }
        assert_eq!(sandbox.blocks.len(), MAX_PLACED_BLOCKS);
    }
}
