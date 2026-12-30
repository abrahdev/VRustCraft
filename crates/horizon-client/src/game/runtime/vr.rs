// game-module-cfg: target_os = "android"
// game-module-visibility: pub(crate)
//! VR-first runtime inside `game`: winit-less resource loading with the boot/loading screen
//! drawn in stereo, handoff to the real `Game` + VR `Renderer`, and the OpenXR frame loop
//! driving `Game::idle` (the same `RedrawRequested` tick/render path as flat play, 20 TPS
//! pacing included) with one camera-relative `Frame` drawn to both eyes per XR frame.
//!
//! Input: head pose drives `Game` yaw/pitch (Horizon's pitch sign); the left stick moves
//! (click sprints), the right stick turns (click crouches) and selects the radial menu while
//! open, LT uses/places, RT attacks/breaks, grips cycle the hotbar, X opens the inventory, Y
//! teleports, A opens the radial menu, B jumps and Menu pauses. The per-eye draws keep
//! Horizon's world view; the current HUD/screens are rendered into the aligned OpenXR quad
//! UI layer (`run_frame_multi_ui`) and a controller aim ray drives the `horizon-vr-ui` laser
//! pointer, whose pointer events are replayed as synthetic mouse events through the existing
//! window-event route.
//!
//! Lifecycle: `Destroy`/`FrameOutcome::Exit`/errors leave the loop, save and shut the game
//! down, drop the `Renderer`/`Game` before `VrPlatformState` (actions + swapchain/session before
//! wgpu device/adapter/instance and the OpenXR runtime), and return so `android_main` drops its
//! platform info without calling `finish_and_exit`.

use super::*;
use crate::vr::camera::{NEAR_PLANE, VrRig, conservative_fov_degrees, merged_head_pose};
use crate::vr::frame::{
    VR_UI_HEIGHT, VR_UI_HEIGHT_M, VR_UI_QUAD_OFFSET, VR_UI_WIDTH, VR_UI_WIDTH_M,
    VR_UI_WRIST_BAND_HEIGHT_M, VR_UI_WRIST_HEIGHT_M, VR_UI_WRIST_WIDTH_M, VR_WRIST_BAND_PX,
    VrUiLayout, VrWristLayout,
};
use crate::vr::input::{
    HandPoses, KEY_BACK, KEY_FORWARD, KEY_JUMP, KEY_LEFT, KEY_RIGHT, KEY_SNEAK, KEY_SPRINT,
    MOUSE_ATTACK, MOUSE_USE, RetainedInput, TAP_BACK, TAP_CONFIRM, TAP_DROP, TAP_HOTBAR_NEXT,
    TAP_HOTBAR_PREV, TAP_INVENTORY, TAP_NAV_DOWN, TAP_NAV_LEFT, TAP_NAV_RIGHT, TAP_NAV_UP,
    TAP_PAUSE, VrControlOutput, VrControlState, VrInputState, pointer_events_to_window_events,
    suppressed_frame, ui_laser_input,
};
use crate::vr::runtime::{VrPlatformState, is_swapchain_state};
use crate::vr::setup::{self, SetupPhase, VrSetup, VrSetupInput};
use crate::vr::tuning::VrTuning;
use horizon_client::datapack::DataPack;
use horizon_client::hud::GuiScale;
use horizon_client::input_mode::InputMode;
use horizon_vr_ui::{
    LaserPointer, PanelSpace, PointerButton, PointerEvent, PointerModifiers, Pose as UiPose,
    StarlingScreen, UiPanel,
};
use horizon_xr::input::VrInputFrame;
use horizon_xr::math::Pose as XrPose;
use horizon_xr::{HudLockMode, VrConfig};
use horizon_xr_gpu::{EyeFrame, EyeTarget, FrameOutcome, UiQuadLayer, UiTarget};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

const KEY_BITS: [u16; 7] = [
    KEY_FORWARD,
    KEY_BACK,
    KEY_LEFT,
    KEY_RIGHT,
    KEY_JUMP,
    KEY_SNEAK,
    KEY_SPRINT,
];
/// The vanilla default keys of the held movement/jump bits (indices 0..5 in [`KEY_BITS`]).
/// They are dispatched as the mapping's default key through `mapped_key`, not as a physical
/// key through keybind translation, so a rebind of W/A/S/D/Space never makes VR inert.
const HELD_ACTION_KEYS: [Mapping; 5] = [
    Mapping::Forward,
    Mapping::Back,
    Mapping::Left,
    Mapping::Right,
    Mapping::Jump,
];
const UNCONSUMED_FRAME_ERROR: &str = "VR frame was not consumed by the game";

/// The default logical key of a vanilla action mapping (its key is an `Action::key`).
fn action_key(action: Mapping) -> KeyCode {
    action
        .key()
        .unwrap_or_else(|| panic!("{} has no keyboard default", action.name()))
}

/// The loop's side of [`EventLoopCtl`] for the VR runtime (like `HeadlessLoop`).
struct VrLoop {
    exit: Cell<bool>,
    flow: Cell<ControlFlow>,
}

impl EventLoopCtl for VrLoop {
    fn exit(&self) {
        self.exit.set(true);
    }
    fn set_control_flow(&self, flow: ControlFlow) {
        self.flow.set(flow);
    }
}

/// Android activity lifecycle folded across the VR runtime's blocking handoff and save
/// phases. `take_activity_events` polls the activity looper, which unblocks `onPause`/
/// `onStop`/`onDestroy` on the Java thread; draining between phases (and while saving)
/// keeps those callbacks from waiting on the game thread and turns `Destroy` into an abort.
struct VrLifecycle {
    destroyed: bool,
    paused: bool,
}

impl VrLifecycle {
    fn new() -> Self {
        let state = crate::android::activity_state();
        Self {
            destroyed: state.destroyed,
            paused: state.paused,
        }
    }

    fn pump(&mut self) -> crate::vr::lifecycle::ActivityEvents {
        let events = crate::android::take_activity_events();
        if events.destroyed {
            self.destroyed = true;
        }
        if events.paused || events.stopped {
            self.paused = true;
        }
        if events.resumed && !events.paused && !events.stopped {
            self.paused = false;
        }
        events
    }

    /// Drain the queue and report whether the activity has been destroyed.
    fn pump_destroyed(&mut self) -> bool {
        let _ = self.pump();
        self.destroyed
    }
}

/// One eye target's owned wgpu handles cloned for the duration of the frame, so
/// `Game::render_with` can build one `Frame` and draw both eyes from it.
#[derive(Clone)]
struct OwnedEyeTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

struct VrFrameSlot {
    eyes: Vec<EyeFrame>,
    targets: Vec<OwnedEyeTarget>,
    rig: VrRig,
    /// Head (`stage_from_head`) pose used to place the rig at the frame's camera.
    head_stage: XrPose,
    /// Controller aim/grip poses sampled for this frame, used for VR arm rendering.
    hands: HandPoses,
    /// Arm rendering mode chosen in VR settings.
    arm_mode: horizon_xr::ArmMode,
    /// `Frame::camera` of the last fully drawn frame: the rig follows game-player camera
    /// movement by this delta, keeping the roomscale offset untouched. `None` on the first
    /// frame (explicit anchor at the game camera).
    last_camera: Option<glam::DVec3>,
    /// Horizontal world displacement already applied to the player by physical roomscale
    /// this frame; subtracted from the camera delta so the rig is not moved twice.
    roomscale_applied: glam::DVec3,
    /// World-space endpoints of the active controller's laser beam for this frame, if any.
    laser: Option<([f64; 3], [f64; 3])>,
    /// Conservative symmetric vertical FOV (degrees) covering every eye's asymmetric FOV.
    culling_fov_degrees: f32,
    /// Whether `consume_vr_frame` drew this XR frame. An unconsumed frame must be
    /// aborted with empty layers instead of presenting an unrendered swapchain image.
    consumed: bool,
}

#[derive(Default)]
struct VrFrameBuffers {
    eyes: Vec<EyeFrame>,
    targets: Vec<OwnedEyeTarget>,
}

/// Owned copy of the frame's HUD/screen batch fitted for the flat VR UI quad.
struct UiFrameSnapshot {
    hud: HudBatch,
    ticks: u64,
    layout: VrUiLayout,
    /// The HUD was cropped into the wrist band of the UI texture (gameplay wrist HUD).
    wrist: bool,
    wrist_layout: Option<VrWristLayout>,
}

fn clone_hud_batch(batch: &HudBatch) -> HudBatch {
    HudBatch {
        pictures: batch.pictures.clone(),
        vertices: batch.vertices.clone(),
        scale: batch.scale,
        width: batch.width,
        height: batch.height,
        patches: batch.patches.clone(),
        blends: batch.blends.clone(),
        end_portal: batch.end_portal,
        glint_alpha: batch.glint_alpha,
        glint_colour: batch.glint_colour,
        game_time: batch.game_time,
        blur_at: batch.blur_at,
        inline_profiles: batch.inline_profiles.clone(),
    }
}

/// Clone the current frame's HUD/screen batch, fit it for the fixed UI quad texture and
/// stash it for `draw_ui` (which runs after `draw_views` in the same OpenXR frame).
fn capture_ui_snapshot(frame: &Frame<'_>) {
    let mut hud = clone_hud_batch(frame.hud);
    let layout =
        VrUiLayout::new_with_offset([hud.width, hud.height], hud.scale, current_ui_offset());
    let wrist = VR_WRIST_HUD.with(|slot| slot.get());
    let wrist_layout = wrist.then(|| VrWristLayout::new([hud.width, hud.height], hud.scale));
    if let Some(wrist_layout) = &wrist_layout {
        wrist_layout.fit_batch(&mut hud);
    } else {
        layout.fit_hud_batch(&mut hud);
    }
    VR_UI_SNAPSHOT.with(|slot| {
        *slot.borrow_mut() = Some(UiFrameSnapshot {
            hud,
            ticks: frame.ticks,
            layout,
            wrist,
            wrist_layout,
        });
    });
}

fn clear_ui_snapshot() {
    VR_UI_SNAPSHOT.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut() {
            *slot = None;
        }
    });
}

thread_local! {
    static VR_FRAME: RefCell<Option<VrFrameSlot>> = const { RefCell::new(None) };
    static VR_FRAME_BUFFERS: RefCell<VrFrameBuffers> = const {
        RefCell::new(VrFrameBuffers {
            eyes: Vec::new(),
            targets: Vec::new(),
        })
    };
    static VR_UI_SNAPSHOT: RefCell<Option<UiFrameSnapshot>> = const { RefCell::new(None) };
    /// Pointer cursor in source GUI coordinates: `[x, y, pressed]` while the laser hovers
    /// the UI panel, drawn into the UI quad texture by `draw_ui`.
    static VR_UI_CURSOR: Cell<Option<[f32; 3]>> = const { Cell::new(None) };
    /// Whether the current gameplay frame's HUD is drawn on the left wrist (Vivecraft's
    /// standing Wrist HUD mode) instead of the head-locked panel.
    static VR_WRIST_HUD: Cell<bool> = const { Cell::new(false) };
    /// Wrist hotbar slot under the laser this frame, with whether the trigger is down.
    static VR_WRIST_HOVER: Cell<Option<(u8, bool)>> = const { Cell::new(None) };
    /// Stage-space pose of the menu UI quad for the current non-gameplay screen, resolved
    /// by `VrUiInput::update_pointer` (fixed where opened or following the head).
    static VR_UI_QUAD_POSE: Cell<Option<UiPose>> = const { Cell::new(None) };
    /// Stage-space pose of the full menu UI quad attached to the left forearm (UiMode::Forearm).
    static VR_UI_ARM_QUAD: Cell<Option<UiPose>> = const { Cell::new(None) };
    /// Whether the current non-gameplay panel follows the head (computed fresh from the
    /// current eye poses in `shape_ui`, never from a previous frame).
    static VR_UI_HEAD_FOLLOW: Cell<bool> = const { Cell::new(true) };
    /// Live-editable tuning values (`vr-tuning.json`), updated by the runtime loop.
    static VR_TUNING: RefCell<VrTuning> = RefCell::new(VrTuning {
        wrist_offset: crate::vr::tuning::WRIST_OFFSET_DEFAULT,
        wrist_rotation_deg: [0.0; 3],
        ui_offset_m: VR_UI_QUAD_OFFSET,
        standing_eye_height: None,
        seated_eye_height: None,
        eye_offset_m: 0.0,
        seated_eye_offset_m: 0.0,
        world_scale_override: None,
    });
}

fn current_tuning() -> VrTuning {
    VR_TUNING.with(|slot| slot.borrow().clone())
}

fn set_tuning(tuning: VrTuning) {
    VR_TUNING.with(|slot| *slot.borrow_mut() = tuning);
}

fn current_ui_offset() -> [f32; 3] {
    VR_TUNING.with(|slot| slot.borrow().ui_offset())
}

/// The left forearm pose that owns the wrist HUD and forearm menu panel: the tracked aim
/// pose (the same orientation the floating forearm is rendered with), falling back to the
/// grip pose when aim is unavailable.
fn left_forearm_pose(poses: &HandPoses) -> crate::vr::input::HandPose {
    let aim = poses.aim(horizon_xr::VrHand::Left);
    if aim.valid {
        aim
    } else {
        poses.grip(horizon_xr::VrHand::Left)
    }
}

/// Stage-space pose of the UI panel attached rigidly to the left forearm: anchored just
/// behind the tracked controller on the forearm and rotated with the forearm pose instead
/// of billboarding to the head. The strip lies along the forearm with its front normal
/// (+Z) facing out the top/outer side (controller +Y); its long axis points toward the hand
/// (`-Z` controller) and across the forearm (`-X` controller), every in-plane axis turned
/// 180 degrees from the first pose so the strip reads upright and its slots run left to
/// right. Rolling or turning the wrist turns the whole HUD with it.
fn wrist_ui_pose(forearm: &crate::vr::input::HandPose) -> Option<UiPose> {
    if !forearm.valid {
        return None;
    }
    let tuning = current_tuning();
    let local = glam::Mat3::from_cols(-glam::Vec3::Z, -glam::Vec3::X, glam::Vec3::Y);
    let [pitch, yaw, roll] = tuning.wrist_rotation_deg.map(f32::to_radians);
    let extra = glam::Quat::from_rotation_y(yaw)
        * glam::Quat::from_rotation_x(pitch)
        * glam::Quat::from_rotation_z(roll);
    let rotation = forearm.orientation * extra * glam::Quat::from_mat3(&local);
    if !rotation.is_finite() || rotation.length_squared() <= 1.0e-12 {
        return None;
    }
    let anchor =
        forearm.position + forearm.orientation * glam::Vec3::from_array(tuning.wrist_offset);
    if !anchor.is_finite() {
        return None;
    }
    Some(UiPose::new(anchor, rotation.normalize()))
}

/// Whether the playing frame uses the wrist HUD (standing + HUD lock wrist).
fn wrist_hud_enabled(game: &Game<'_>, config: &VrConfig) -> bool {
    game.vr_playing() && config.hud_lock == HudLockMode::Wrist && !game.vr_radial_active()
}

/// RAII guard for one XR frame: dropping it (normal return, error or panic) takes the
/// slot out and releases the cloned swapchain texture/view handles before the frame ends.
struct VrFrameGuard;

impl Drop for VrFrameGuard {
    fn drop(&mut self) {
        clear_vr_frame();
    }
}

fn clear_vr_frame() {
    VR_FRAME.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut()
            && let Some(mut slot) = guard.take()
        {
            // Drop the cloned wgpu handles before recycling the vectors.
            slot.targets.clear();
            slot.eyes.clear();
            VR_FRAME_BUFFERS.with(|pool| {
                if let Ok(mut pool) = pool.try_borrow_mut() {
                    if slot.eyes.capacity() > pool.eyes.capacity() {
                        pool.eyes = slot.eyes;
                    }
                    if slot.targets.capacity() > pool.targets.capacity() {
                        pool.targets = slot.targets;
                    }
                }
            });
        }
    });
}

/// Head pose for the rig from both eye poses: mean position and slerped orientation, so
/// yaw/pitch/aiming read the merged head rather than eye 0 alone.
fn head_pose_from_eyes(eyes: &[EyeFrame]) -> XrPose {
    merged_head_pose(eyes.iter().map(|eye| eye.pose))
}

/// Conservative culling FOV covering every XR eye's asymmetric extents on the eye image's
/// aspect ratio. The per-eye draws keep their exact asymmetric projections; this is only for
/// culling/particle setup in `Game::render_with`, which happens before `consume_vr_frame`.
fn culling_fov_from_eyes(eyes: &[EyeFrame], targets: &[EyeTarget<'_>]) -> f32 {
    let aspect = targets.first().map_or(1.0, |target| {
        let width = target.texture.width() as f32;
        let height = target.texture.height().max(1) as f32;
        if width > 0.0 && height > 0.0 {
            width / height
        } else {
            1.0
        }
    });
    let mut half_tangent_h = 0.0f32;
    let mut half_tangent_v = 0.0f32;
    for eye in eyes {
        for angle in [eye.fov.angle_left, eye.fov.angle_right] {
            if angle.is_finite() {
                half_tangent_h = half_tangent_h.max(angle.tan().abs());
            }
        }
        for angle in [eye.fov.angle_up, eye.fov.angle_down] {
            if angle.is_finite() {
                half_tangent_v = half_tangent_v.max(angle.tan().abs());
            }
        }
    }
    conservative_fov_degrees(half_tangent_h.max(1.0), half_tangent_v.max(1.0), aspect)
}

fn begin_vr_frame(
    eyes: &[EyeFrame],
    targets: &[EyeTarget<'_>],
    rig: VrRig,
    head_stage: XrPose,
    hands: HandPoses,
    arm_mode: horizon_xr::ArmMode,
    last_camera: Option<glam::DVec3>,
    roomscale_applied: glam::DVec3,
    laser: Option<([f64; 3], [f64; 3])>,
) -> VrFrameGuard {
    clear_ui_snapshot();
    let culling_fov_degrees = culling_fov_from_eyes(eyes, targets);
    let (mut eye_buffer, mut target_buffer) = VR_FRAME_BUFFERS.with(|pool| {
        let mut pool = pool.borrow_mut();
        (
            std::mem::take(&mut pool.eyes),
            std::mem::take(&mut pool.targets),
        )
    });
    eye_buffer.clear();
    eye_buffer.extend_from_slice(eyes);
    target_buffer.clear();
    for target in targets {
        target_buffer.push(OwnedEyeTarget {
            texture: target.texture.clone(),
            view: target.view.clone(),
        });
    }
    VR_FRAME.with(|cell| {
        *cell.borrow_mut() = Some(VrFrameSlot {
            eyes: eye_buffer,
            targets: target_buffer,
            rig,
            head_stage,
            hands,
            arm_mode,
            last_camera,
            roomscale_applied,
            laser,
            culling_fov_degrees,
            consumed: false,
        });
    });
    VrFrameGuard
}

/// Take the frame's final rig, last camera and whether the game consumed/drew it, then
/// clean the slot.
fn finish_vr_frame(guard: VrFrameGuard) -> Option<(VrRig, Option<glam::DVec3>, bool)> {
    let result = VR_FRAME.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|slot| (slot.rig, slot.last_camera, slot.consumed))
    });
    drop(guard);
    result
}

/// Whether the current thread is inside a windowless VR frame (`Game::render_with`).
pub(super) fn frame_active() -> bool {
    VR_FRAME.with(|cell| cell.borrow().is_some())
}

/// Conservative culling FOV for the active VR frame, if any.
pub(super) fn frame_culling_fov_degrees(_aspect: f32) -> Option<f32> {
    VR_FRAME.with(|cell| cell.borrow().as_ref().map(|slot| slot.culling_fov_degrees))
}

/// Camera-relative world pose data for one controller's VR arm and held item.
#[derive(Clone, Copy, Debug)]
pub(super) struct VrHandRenderPose {
    /// Grip (hand) position in camera-relative world axes.
    pub position: glam::Vec3,
    /// Grip orientation in camera-relative world axes (item/roll frame).
    pub orientation: glam::Quat,
    /// Player shoulder on this side relative to the camera/eye.
    pub shoulder: glam::Vec3,
    /// World-to-stage scale for model dimensions (usually 1.0).
    pub scale: f32,
    /// Controller aim orientation (forearm axis for the free forearm mode).
    pub forearm_orientation: glam::Quat,
    /// Arm rendering mode from VR settings.
    pub arm_mode: horizon_xr::ArmMode,
}

/// Camera-relative world pose of one controller's grip/aim for this VR eye frame's
/// arm/item geometry. `None` when the controller is not tracked or no VR frame is active.
pub(super) fn frame_hand_render_pose(
    side: horizon_xr::VrHand,
    view_yaw_degrees: f32,
) -> Option<VrHandRenderPose> {
    VR_FRAME.with(|cell| {
        let guard = cell.borrow();
        let slot = guard.as_ref()?;
        let grip = slot.hands.grip(side);
        let aim = slot.hands.aim(side);
        // The tracked aim pose owns the hand, item and forearm orientation: the laser ray
        // uses it too, so a bow/tool held in the hand points exactly along the ray.
        let pose = if aim.valid { aim } else { grip };
        if !pose.valid {
            return None;
        }
        let transform = slot.rig.world_from_stage();
        let orientation = transform.orientation(pose.orientation).as_quat();
        let forearm_orientation = if aim.valid {
            transform.orientation(aim.orientation).as_quat()
        } else {
            orientation
        };
        // Camera-relative controller pose: the tracked head's horizontal (X/Z) position is
        // the game camera, while its vertical offset `H - C` is the free-Y physical head
        // displacement from the recenter baseline. Controller offsets from the tracked head
        // plus that `H - C` offset give the exact offset from the game camera/geometry origin.
        let head_stage = slot.head_stage.position.as_dvec3();
        let head_offset = slot.rig.head_camera_offset_for(slot.head_stage).as_dvec3();
        let relative = transform.rotation
            * ((pose.position.as_dvec3() - head_stage) * transform.scale)
            + head_offset;
        if !relative.is_finite() {
            return None;
        }
        // Player shoulders relative to the eye in the current view's horizontal body axes:
        // the character turns with the view, so shoulders follow its current yaw each frame.
        let yaw = view_yaw_degrees.to_radians();
        let right = glam::Vec3::new(-yaw.cos(), 0.0, -yaw.sin());
        let forward = glam::Vec3::new(-yaw.sin(), 0.0, yaw.cos());
        let lateral = if side == horizon_xr::VrHand::Right {
            0.26
        } else {
            -0.26
        };
        let shoulder =
            right * lateral - glam::Vec3::Y * 0.25 - forward * 0.02 + head_offset.as_vec3();
        Some(VrHandRenderPose {
            position: relative.as_vec3(),
            orientation,
            shoulder,
            scale: transform.scale as f32,
            forearm_orientation,
            arm_mode: slot.arm_mode,
        })
    })
}

/// Consume the current XR frame once from `Game::render_with`: build no frame here, just draw
/// the real `Frame` into each eye with its OpenXR view (precision-aware camera-relative
/// `view = eye_from_stage * T(W^-1(frame.camera)) * R_world^-1`).
pub(super) fn consume_vr_frame(renderer: &mut Renderer, frame: &Frame<'_>) -> Option<Result<bool>> {
    VR_FRAME.with(|cell| {
        let mut guard = cell.borrow_mut();
        let slot = guard.as_mut()?;
        if slot.consumed {
            return Some(Ok(true));
        }
        let mut rig = slot.rig;
        // The persistent rig origin follows game-driven camera movement (WASD, jump/fall,
        // teleport, knockback) by deltas; physical roomscale stays an offset inside the rig.
        // Subtract the horizontal displacement the runtime already applied to the player so
        // roomscale is not counted twice. A huge jump (teleport/dimension change) re-anchors.
        let next_camera = if frame.camera.is_finite() {
            match slot.last_camera {
                Some(previous) => {
                    let delta = frame.camera - previous;
                    if delta.is_finite() && delta.length_squared() < 24.0 * 24.0 {
                        let locomotion = delta - slot.roomscale_applied;
                        if locomotion.is_finite() {
                            rig.move_origin(locomotion);
                        }
                    } else {
                        rig.anchor_head_to_camera(slot.head_stage, frame.camera);
                    }
                }
                None => {
                    // First camera-bearing frame: the rig was anchored on focus/start; keep
                    // that anchor and only record the camera baseline.
                }
            }
            Some(frame.camera)
        } else {
            slot.last_camera
        };
        let laser = slot.laser.map(|(start, end)| {
            let start = glam::DVec3::from_array(start) - frame.camera;
            let end = glam::DVec3::from_array(end) - frame.camera;
            (
                [start.x as f32, start.y as f32, start.z as f32],
                [end.x as f32, end.y as f32, end.z as f32],
            )
        });
        renderer.set_vr_laser_line(laser);
        let mut result: Result<bool> = Ok(true);
        let world_far = (f64::from(frame.depth_far) / rig.effective_world_scale()) as f32;
        for (eye, target) in slot.eyes.iter().zip(slot.targets.iter()) {
            let eye_view = rig.eye_view(eye.pose, eye.fov, NEAR_PLANE, world_far, frame.camera);
            let view = crate::gfx::View {
                view: eye_view.view,
                projection: eye_view.projection,
                aspect: eye_view.aspect,
                tan_half_fov: eye_view.tan_half_fov,
                eye: Some(u8::try_from(eye.index).unwrap_or(0)),
            };
            match renderer.render_eye_to_view(frame, &target.texture, &target.view, view) {
                Ok(true) => {}
                Ok(false) => result = Ok(false),
                Err(error) => {
                    result = Err(format!("render_eye_to_view (eye {}): {error}", eye.index).into());
                    break;
                }
            }
        }
        // Only a fully drawn frame is presentable; a partial/refused draw leaves the frame
        // unconsumed so the XR driver aborts the swapchain image instead of showing it.
        slot.consumed = matches!(result, Ok(true));
        if slot.consumed {
            slot.rig = rig;
            slot.last_camera = next_camera;
            capture_ui_snapshot(frame);
        }
        Some(result)
    })
}

/// Controller laser pointer and spatial hit-test panel for the head-locked UI quad.
///
/// The laser ray is the active hand's aim pose; `LaserPointer` turns it into Horizon GUI
/// pointer events which are replayed as synthetic `CursorMoved`/`MouseInput`/`MouseWheel`/
/// `ModifiersChanged` window events through `Game::handle_window_event` with
/// `InputOrigin::Agent`. On focus loss, pause or gameplay (where the menu pointer is hidden)
/// `cancel` releases captured buttons and clears modifiers through the same route.
struct VrUiInput {
    laser: LaserPointer,
    panel: UiPanel,
    screen: StarlingScreen,
    layout: VrUiLayout,
    wrist_panel: UiPanel,
    wrist_screen: StarlingScreen,
    wrist_layout: VrWristLayout,
    /// Full-screen menu panel carried on the left forearm (UiMode::Forearm).
    arm_panel: UiPanel,
    /// Head pose a fixed menu panel was opened at, and the screen it belongs to.
    ui_anchor: Option<UiPose>,
    ui_screen: Option<&'static str>,
}

impl VrUiInput {
    fn new(game: &Game<'_>, eye_size: [u32; 2]) -> Self {
        let batch = HudBatch::new(eye_size, game.settings.gui_scale_inputs());
        let layout = VrUiLayout::new_with_offset(
            [batch.width, batch.height],
            batch.scale,
            current_ui_offset(),
        );
        let wrist_layout = VrWristLayout::new([batch.width, batch.height], batch.scale);
        let screen = layout.starling_screen(game.interface_origin());
        let panel = layout.panel_for_head(UiPose::IDENTITY).unwrap_or_else(|_| {
            UiPanel::world(
                1.0,
                0.5625,
                VR_UI_WIDTH,
                VR_UI_HEIGHT,
                UiPose::from_translation(glam::Vec3::new(0.0, 0.0, -1.5)),
            )
            .expect("fallback UI panel")
        });
        let wrist_panel = UiPanel::world(
            VR_UI_WRIST_WIDTH_M,
            VR_UI_WRIST_BAND_HEIGHT_M,
            VR_UI_WIDTH,
            VR_WRIST_BAND_PX[3] as u32,
            UiPose::IDENTITY,
        )
        .expect("wrist UI panel");
        let arm_panel = UiPanel::world(
            VR_UI_WRIST_WIDTH_M,
            VR_UI_WRIST_HEIGHT_M,
            VR_UI_WIDTH,
            VR_UI_HEIGHT,
            UiPose::IDENTITY,
        )
        .expect("forearm UI panel");
        Self {
            laser: LaserPointer::default(),
            panel,
            screen,
            layout,
            wrist_panel,
            wrist_screen: StarlingScreen::from_gui_size(
                [VR_WRIST_BAND_PX[2], VR_WRIST_BAND_PX[3]],
                1.0,
                [0.0, 0.0],
            ),
            wrist_layout,
            arm_panel,
            ui_anchor: None,
            ui_screen: None,
        }
    }

    /// Update the pointer mapping after a frame has been captured for the UI quad.
    fn sync_layout(
        &mut self,
        layout: VrUiLayout,
        wrist_layout: Option<VrWristLayout>,
        origin: [f32; 2],
    ) {
        self.layout = layout;
        if let Some(wrist_layout) = wrist_layout {
            self.wrist_layout = wrist_layout;
        }
        self.screen = layout.starling_screen(origin);
    }

    /// Fit the forearm menu panel to the current UI layout at `pose` (the same forearm
    /// anchor the wrist HUD uses, scaled to the full 16:9 UI quad).
    fn update_arm_panel(&mut self, pose: UiPose) {
        let layout = &self.layout;
        const ARM_UI_SCALE: f32 = VR_UI_WRIST_WIDTH_M / VR_UI_WIDTH_M;
        self.arm_panel.width_m = layout.panel_size_m[0] * ARM_UI_SCALE;
        self.arm_panel.height_m = layout.panel_size_m[1] * ARM_UI_SCALE;
        self.arm_panel.pixel_width = layout.pixel_size[0];
        self.arm_panel.pixel_height = layout.pixel_size[1];
        let local = layout.panel_offset_from_head.position - layout.quad_offset_from_head.position;
        self.arm_panel.set_space(PanelSpace::World(
            pose.compose(UiPose::from_translation(local * ARM_UI_SCALE)),
        ));
    }

    fn dispatch(
        &self,
        game: &mut Game<'_>,
        event_loop: &dyn EventLoopCtl,
        events: Vec<PointerEvent>,
    ) {
        for event in pointer_events_to_window_events(events, &self.screen) {
            game.handle_window_event(
                event_loop,
                winit::window::WindowId::dummy(),
                event,
                input_trace::InputOrigin::Agent,
            );
        }
    }

    /// Release captured pointer buttons and modifiers (focus loss, pause, skipped frames).
    fn cancel_and_dispatch(&mut self, game: &mut Game<'_>, event_loop: &dyn EventLoopCtl) {
        let events = self.laser.cancel();
        if !events.is_empty() {
            self.dispatch(game, event_loop, events);
        }
    }

    /// Advance the laser pointer for one focused frame. Menus hit-test and click the
    /// head-locked UI quad through synthetic window events. In gameplay the ray instead
    /// selects hotbar slots on the wrist strip: hovering highlights the slot and a primary
    /// (right-trigger) click chooses it. Returns whether the ray is engaged with a panel so
    /// the caller can suppress world attack/confirm presses.
    fn update_pointer(
        &mut self,
        game: &mut Game<'_>,
        event_loop: &dyn EventLoopCtl,
        head: XrPose,
        poses: &HandPoses,
        frame: &VrInputFrame,
        config: &VrConfig,
        wrist_mode: bool,
    ) -> bool {
        let head_ui = UiPose::new(head.position, head.orientation);
        let ui_offset = current_ui_offset();
        if game.vr_playing() {
            self.ui_anchor = None;
            self.ui_screen = None;
            VR_UI_QUAD_POSE.with(|cell| cell.set(None));
            VR_UI_ARM_QUAD.with(|cell| cell.set(None));
            VR_UI_HEAD_FOLLOW.with(|cell| cell.set(false));
            if wrist_mode {
                let forearm = left_forearm_pose(poses);
                if let Some(pose) = wrist_ui_pose(&forearm) {
                    self.wrist_panel.space = PanelSpace::World(pose);
                    let input = ui_laser_input(frame, poses, PointerModifiers::NONE);
                    let events = self.laser.update(
                        &mut self.wrist_panel,
                        head_ui,
                        &self.wrist_screen,
                        &input,
                    );
                    let slot = self
                        .laser
                        .hover()
                        .and_then(|hover| self.wrist_layout.hotbar_slot_at(hover.uv));
                    let pressed = self.laser.is_trigger_down();
                    VR_WRIST_HOVER.with(|cell| cell.set(slot.map(|slot| (slot, pressed))));
                    let hovered = self.laser.hover().is_some();
                    for event in &events {
                        match event {
                            PointerEvent::Down {
                                button: PointerButton::Primary,
                            } => {
                                if let Some(slot) = slot {
                                    game.vr_select_hotbar(slot as usize);
                                }
                            }
                            // A button or modifier still captured by a menu when gameplay
                            // began (the click that started/left a screen) must release
                            // through the real event route. Swallowing its Up leaves the
                            // game's physical_buttons holding it, so every later RT/LT
                            // release is ignored and attack/use sticks until a screen opens.
                            PointerEvent::Up { .. } | PointerEvent::ModifiersChanged(_) => {
                                self.dispatch(game, event_loop, vec![*event]);
                            }
                            PointerEvent::Move { .. }
                            | PointerEvent::Scroll { .. }
                            | PointerEvent::Down { .. } => {}
                        }
                    }
                    return hovered || self.laser.is_dragging();
                }
            }
            self.cancel_and_dispatch(game, event_loop);
            VR_WRIST_HOVER.with(|cell| cell.set(None));
            return false;
        }
        VR_WRIST_HOVER.with(|cell| cell.set(None));
        VR_UI_QUAD_POSE.with(|cell| cell.set(None));
        if config.ui_mode == horizon_xr::UiMode::Forearm {
            let forearm = left_forearm_pose(poses);
            if let Some(pose) = wrist_ui_pose(&forearm) {
                self.update_arm_panel(pose);
                let input = ui_laser_input(frame, poses, PointerModifiers::NONE);
                let events = self
                    .laser
                    .update(&mut self.arm_panel, head_ui, &self.screen, &input);
                let engaged = self.laser.hover().is_some() || self.laser.is_dragging();
                VR_UI_ARM_QUAD.with(|cell| cell.set(Some(pose)));
                if !events.is_empty() {
                    self.dispatch(game, event_loop, events);
                }
                return engaged;
            }
        }
        VR_UI_ARM_QUAD.with(|cell| cell.set(None));
        let follow_head = config.ui_mode == horizon_xr::UiMode::Head;
        VR_UI_HEAD_FOLLOW.with(|cell| cell.set(follow_head));
        let layout_offset = self.layout.quad_offset_from_head.position.to_array();
        if layout_offset != ui_offset {
            self.layout = VrUiLayout::new_with_offset(
                self.layout.source_gui,
                self.layout.source_scale,
                ui_offset,
            );
        }
        let screen = game.screen.id();
        let panel_head = crate::vr::frame::ui_panel_head_pose_with_offset(
            &mut self.ui_anchor,
            &mut self.ui_screen,
            screen,
            head_ui,
            follow_head,
            ui_offset,
        );
        self.layout.update_panel(&mut self.panel, panel_head);
        let quad_pose = panel_head.compose(UiPose::new(
            glam::Vec3::from_array(ui_offset),
            glam::Quat::IDENTITY,
        ));
        VR_UI_QUAD_POSE.with(|cell| cell.set(Some(quad_pose)));
        let input = ui_laser_input(frame, poses, PointerModifiers::NONE);
        let events = self
            .laser
            .update(&mut self.panel, head_ui, &self.screen, &input);
        let engaged = self.laser.hover().is_some() || self.laser.is_dragging();
        if !events.is_empty() {
            self.dispatch(game, event_loop, events);
        }
        if !follow_head && game.screen.id() != screen {
            // The click opened another screen: re-anchor the fixed panel right away for
            // this frame instead of letting the new screen inherit the old panel pose.
            let screen = game.screen.id();
            let panel_head = crate::vr::frame::ui_panel_head_pose_with_offset(
                &mut self.ui_anchor,
                &mut self.ui_screen,
                screen,
                head_ui,
                follow_head,
                ui_offset,
            );
            self.layout.update_panel(&mut self.panel, panel_head);
            let quad_pose = panel_head.compose(UiPose::new(
                glam::Vec3::from_array(ui_offset),
                glam::Quat::IDENTITY,
            ));
            VR_UI_QUAD_POSE.with(|cell| cell.set(Some(quad_pose)));
        }
        engaged
    }
}

fn clear_hud_batch(batch: &mut HudBatch) {
    batch.pictures.clear();
    batch.vertices.clear();
    batch.patches.clear();
    batch.blends.clear();
    batch.end_portal = Default::default();
    batch.glint_alpha = 0.75;
    batch.glint_colour = 0;
    batch.game_time = 0.0;
    batch.blur_at = 0;
    batch.inline_profiles.clear();
}

enum BootStep {
    Continue,
    Exit,
}

/// Fill `batch` with the current boot/loading/error screen: wordmark and setup/error card,
/// or the last console lines plus the status/progress line. Keeps the screen calm (black
/// static background, a few updating lines) while loading.
fn fill_boot_batch(
    atlas: &HudAtlas,
    batch: &mut HudBatch,
    logs: &mut Vec<String>,
    logs_at: &mut Instant,
    status_lines: &[String],
    failure: Option<&str>,
    show_logs: bool,
) {
    clear_hud_batch(batch);
    if show_logs {
        if logs_at.elapsed() >= Duration::from_millis(500) {
            *logs_at = Instant::now();
            *logs = crate::logging::recent_lines();
        }
        let tail_start = logs.len().saturating_sub(4);
        let mut display = Vec::with_capacity(logs.len() - tail_start + status_lines.len() + 8);
        display.extend(logs[tail_start..].iter().cloned());
        if failure.is_none() {
            display.extend(status_lines.iter().cloned());
        } else if let Some(failure) = failure {
            display.push("VRustCraft could not start:".to_owned());
            for line in failure.lines() {
                display.push(line.to_owned());
            }
        }
        crate::ui_theme::draw_boot(atlas, batch, &display);
    } else if let Some(failure) = failure {
        let mut display = vec!["VRustCraft could not start:".to_owned()];
        display.extend(failure.lines().map(str::to_owned));
        crate::ui_theme::draw_boot(atlas, batch, &display);
    } else {
        draw_setup_boot(atlas, batch, status_lines);
    }
}

/// Draw one boot eye frame into every eye target with the same symmetric view and
/// projection for both eyes (no per-eye asymmetric disparity). The UI path passes a static
/// black HUD (the boot text lives in the OpenXR UI quad layer); the fallback path passes
/// the boot HUD itself so the loader still works without a UI layer.
fn render_boot_eyes(
    renderer: &mut Renderer,
    rig: &mut VrRig,
    eyes: &[EyeFrame],
    targets: &[EyeTarget<'_>],
    hud: &HudBatch,
    camera: glam::DVec3,
    fov_vertical: f32,
) -> std::result::Result<(), String> {
    let Some(first_target) = targets.first() else {
        return Err("no XR targets".into());
    };
    let size = (first_target.texture.width(), first_target.texture.height());
    let mut frame = super::loading_window::loading_frame(hud);
    let head = head_pose_from_eyes(eyes);
    rig.place_head_at(head, camera);
    rig.update_head(head);
    frame.camera = camera;
    frame.eye = camera;
    frame.yaw = rig.starling_yaw_degrees();
    frame.pitch = rig.starling_pitch_degrees();
    frame.eye_rotation = [frame.yaw, frame.pitch];
    frame.fov_degrees = fov_vertical.to_degrees();
    let aspect = size.0 as f32 / size.1.max(1) as f32;
    let fov = horizon_xr::math::Fov::symmetric(fov_vertical, aspect);
    let world_far = (f64::from(frame.depth_far) / rig.effective_world_scale()) as f32;
    let eye_view = rig.eye_view(head, fov, NEAR_PLANE, world_far, camera);
    let view = crate::gfx::View {
        view: eye_view.view,
        projection: eye_view.projection,
        aspect: eye_view.aspect,
        tan_half_fov: eye_view.tan_half_fov,
        eye: Some(0),
    };
    for target in targets {
        let drawn = renderer
            .render_eye_to_view(&frame, target.texture, target.view, view)
            .map_err(|error| format!("render_eye_to_view: {error}"))?;
        if !drawn {
            return Err("render_eye_to_view did not draw the eye frame".into());
        }
    }
    Ok(())
}

/// One boot/loading frame: draws the wordmark, progress and error card in the OpenXR UI
/// quad layer (1280x720, head-locked 1.5 m ahead and lowered 12 cm like menus) while both
/// eyes receive a static black frame, so the text has no stereo disparity and never causes
/// motion sickness. Without a UI layer it falls back to drawing the boot HUD into both eyes
/// with one identical symmetric projection. When controller actions are available and logs
/// are hidden, the frame is sampled and `on_input` receives it after a focused rendered
/// frame (VR setup menu input).
#[allow(clippy::too_many_arguments)]
fn boot_frame(
    platform: &mut VrPlatformState,
    renderer: &mut Renderer,
    atlas: &HudAtlas,
    rig: &mut VrRig,
    batch_slot: &mut Option<((u32, u32), HudBatch)>,
    logs: &mut Vec<String>,
    logs_at: &mut Instant,
    status_lines: &[String],
    failure: Option<&str>,
    show_logs: bool,
    mut on_input: impl FnMut(&VrInputFrame),
) -> Result<BootStep> {
    let sampled_frame: RefCell<Option<VrInputFrame>> = RefCell::new(None);
    let focused = Cell::new(false);
    let ui_size = platform
        .frame_driver
        .ui_swapchain()
        .map(|swapchain| swapchain.resolution())
        .unwrap_or((VR_UI_WIDTH, VR_UI_HEIGHT));
    let use_ui_layer = platform.frame_driver.ui_layer_is_usable()
        && platform.frame_driver.ui_swapchain().is_some();
    let renderer_cell = RefCell::new(renderer);
    let batch_cell = RefCell::new(batch_slot);
    let outcome = {
        let VrPlatformState {
            frame_driver,
            actions,
            ..
        } = platform;
        let actions_cell = RefCell::new(actions);
        let mut hook = |session: &openxr::Session<openxr::Vulkan>,
                        _time: openxr::Time|
         -> std::result::Result<(), horizon_xr_gpu::XrGpuError> {
            if show_logs {
                // Boot/loading/error frames do not consume controller input.
                return Ok(());
            }
            let frame = match actions_cell.borrow_mut().as_mut() {
                Some(actions) => match actions.sync_and_read(session) {
                    Ok(frame) => frame,
                    Err(error) => {
                        log::warn!("VR: XR input sync failed while booting: {error}");
                        VrInputFrame::default()
                    }
                },
                None => VrInputFrame::default(),
            };
            *sampled_frame.borrow_mut() = Some(frame);
            Ok(())
        };
        let mut draw_views =
            |eyes: &[EyeFrame], targets: &[EyeTarget<'_>]| -> std::result::Result<(), String> {
                let (Some(first_eye), Some(first_target)) = (eyes.first(), targets.first()) else {
                    return Err("no XR views".into());
                };
                focused.set(first_eye.focused);
                let size = (first_target.texture.width(), first_target.texture.height());
                if size.0 == 0 || size.1 == 0 {
                    return Err(format!("eye target is empty ({}x{})", size.0, size.1));
                }
                let camera = glam::DVec3::new(0.5, 100.0, 0.5);
                let fov_vertical = first_eye.fov.vertical();
                if use_ui_layer {
                    {
                        let mut guard = batch_cell.borrow_mut();
                        let slot: &mut Option<((u32, u32), HudBatch)> = &mut **guard;
                        if !matches!(slot, Some((cached, _)) if *cached == ui_size) {
                            *slot = Some((
                                ui_size,
                                HudBatch::new(
                                    [ui_size.0, ui_size.1],
                                    GuiScale {
                                        requested: 0,
                                        unicode: false,
                                    },
                                ),
                            ));
                        }
                        let batch = &mut slot.as_mut().expect("boot UI batch").1;
                        fill_boot_batch(
                            atlas,
                            batch,
                            logs,
                            logs_at,
                            status_lines,
                            failure,
                            show_logs,
                        );
                        let layout = VrUiLayout::new_with_offset(
                            [batch.width, batch.height],
                            batch.scale,
                            current_ui_offset(),
                        );
                        layout.fit_hud_batch(batch);
                    }
                    // Only the panorama behind the UI quad: an empty HUD batch leaves the
                    // environment visible instead of covering it with an opaque black quad.
                    let clear_hud = HudBatch::scratch([size.0, size.1]);
                    let mut renderer = renderer_cell.borrow_mut();
                    render_boot_eyes(
                        &mut renderer,
                        rig,
                        eyes,
                        targets,
                        &clear_hud,
                        camera,
                        fov_vertical,
                    )?;
                } else {
                    let mut guard = batch_cell.borrow_mut();
                    let slot: &mut Option<((u32, u32), HudBatch)> = &mut **guard;
                    if !matches!(slot, Some((cached, _)) if *cached == size) {
                        *slot = Some((
                            size,
                            HudBatch::new(
                                [size.0, size.1],
                                GuiScale {
                                    requested: 0,
                                    unicode: false,
                                },
                            ),
                        ));
                    }
                    let batch = &mut slot.as_mut().expect("boot batch").1;
                    fill_boot_batch(
                        atlas,
                        batch,
                        logs,
                        logs_at,
                        status_lines,
                        failure,
                        show_logs,
                    );
                    let mut renderer = renderer_cell.borrow_mut();
                    render_boot_eyes(
                        &mut renderer,
                        rig,
                        eyes,
                        targets,
                        batch,
                        camera,
                        fov_vertical,
                    )?;
                }
                Ok(())
            };
        let mut draw_ui =
            |_eyes: &[EyeFrame], ui: &UiTarget<'_>| -> std::result::Result<(), String> {
                if !use_ui_layer {
                    return Ok(());
                }
                let [width, height] = [ui.size.0, ui.size.1];
                if (width, height) != ui_size {
                    return Err(format!(
                        "VR boot UI target is {width}x{height}, expected {}x{}",
                        ui_size.0, ui_size.1
                    ));
                }
                let guard = batch_cell.borrow_mut();
                let slot: &Option<((u32, u32), HudBatch)> = &**guard;
                let Some((_, batch)) = slot.as_ref() else {
                    return Err("VR boot UI batch was not prepared".into());
                };
                let mut renderer = renderer_cell.borrow_mut();
                renderer
                    .render_hud_to_view(batch, ui.view, [width, height], 0)
                    .map_err(|error| format!("VR boot UI render: {error}"))
            };
        let shape_ui = |eyes: &[EyeFrame]| -> Option<UiQuadLayer> {
            let head = head_pose_from_eyes(eyes);
            let position =
                head.position + head.orientation * glam::Vec3::from_array(current_ui_offset());
            UiQuadLayer::from_quat_pos(
                VR_UI_WIDTH_M,
                VR_UI_HEIGHT_M,
                [
                    head.orientation.x,
                    head.orientation.y,
                    head.orientation.z,
                    head.orientation.w,
                ],
                position.to_array(),
            )
            .ok()
        };
        if use_ui_layer {
            frame_driver.run_frame_multi_ui_with_pose(
                &mut hook,
                &mut draw_views,
                &mut draw_ui,
                shape_ui,
            )
        } else {
            frame_driver.run_frame_multi(&mut hook, &mut draw_views)
        }
    };
    if matches!(outcome, Ok(FrameOutcome::Rendered)) && focused.get() {
        if let Some(frame) = sampled_frame.into_inner() {
            on_input(&frame);
        }
    }
    match outcome {
        Ok(FrameOutcome::Rendered) => Ok(BootStep::Continue),
        Ok(FrameOutcome::Skipped) => {
            rig.reset_turn_latch();
            std::thread::sleep(Duration::from_millis(2));
            Ok(BootStep::Continue)
        }
        Ok(FrameOutcome::Exit) => Ok(BootStep::Exit),
        Err(error) if is_swapchain_state(&error) => {
            log::warn!("VR: swapchain error while loading: {error}; recreating");
            platform.recreate_swapchain()?;
            Ok(BootStep::Continue)
        }
        Err(error) => Err(format!("XR frame: {error}").into()),
    }
}

/// Draw the VR setup status text in a readable centered card over the black boot screen,
/// using the boot HUD font.
fn draw_setup_boot(atlas: &HudAtlas, batch: &mut HudBatch, lines: &[String]) {
    use crate::ui_theme::{Face, Ui, color};
    batch.fill(
        atlas,
        0.0,
        0.0,
        batch.width,
        batch.height,
        color::hex(0x000000, 255),
    );
    let mut ui = Ui::new(atlas, batch, (0.0, 0.0));
    let max_w = (ui.w * 0.74).max(280.0);
    let body_size = (ui.w / 58.0).clamp(12.0, 20.0);
    let title_size = (body_size * 1.4).clamp(16.0, 26.0);
    let mut wrapped = Vec::new();
    for (index, text) in lines.iter().enumerate() {
        let (face, size) = if index == 0 {
            (Face::Semibold, title_size)
        } else {
            (Face::Regular, body_size)
        };
        for chunk in wrap_boot_text(&ui, face, size, text, max_w) {
            wrapped.push((face, size, chunk));
        }
    }
    let line_gap = 1.38;
    let total: f32 = wrapped.iter().map(|(_, size, _)| size * line_gap).sum();
    let mut y = ((ui.h - total) / 2.0).max(14.0);
    for (index, (face, size, text)) in wrapped.into_iter().enumerate() {
        let ink = if index == 0 || face == Face::Semibold {
            color::text()
        } else {
            color::muted()
        };
        ui.text_centered(face, size, ui.w / 2.0, y, ink, &text);
        y += size * line_gap;
    }
    ui.finish();
}

/// Word-wrap `text` to `max_w` dp in the boot card font, hard-breaking a word wider than the
/// line (paths/URLs).
fn wrap_boot_text(
    ui: &crate::ui_theme::Ui<'_>,
    face: crate::ui_theme::Face,
    size: f32,
    text: &str,
    max_w: f32,
) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if ui.measure(face, size, &candidate) <= max_w {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            if ui.measure(face, size, word) <= max_w {
                line = word.to_owned();
                continue;
            }
            let mut piece = String::new();
            for ch in word.chars() {
                let next = format!("{piece}{ch}");
                if !piece.is_empty() && ui.measure(face, size, &next) > max_w {
                    lines.push(std::mem::take(&mut piece));
                }
                piece.push(ch);
            }
            if !piece.is_empty() {
                line = piece;
            }
        }
        lines.push(line);
    }
    lines
}

/// Keep showing the boot screen with a clear message until Destroy or `FrameOutcome::Exit`.
fn run_error_screen(
    platform: &mut VrPlatformState,
    renderer: &mut Renderer,
    atlas: &HudAtlas,
    config: &VrConfig,
    failure: &str,
) -> Result<()> {
    let mut rig = VrRig::from_config(config);
    let mut batch_slot = None;
    let mut logs = crate::logging::recent_lines();
    let mut logs_at = Instant::now() - Duration::from_secs(1);
    let mut lifecycle = VrLifecycle::new();
    let mut background_paused = lifecycle.paused;
    loop {
        let events = lifecycle.pump();
        if events.destroyed || lifecycle.destroyed {
            break;
        }
        if events.paused || events.stopped {
            background_paused = true;
        }
        if events.resumed {
            background_paused = false;
        }
        if background_paused != lifecycle.paused {
            background_paused = lifecycle.paused;
        }
        if background_paused {
            // Do not draw or present while the activity is paused/stopped; keep draining the
            // lifecycle queue and OpenXR session events until Resume/Exit/Destroy.
            let session_exit = platform
                .frame_driver
                .poll_session_events()
                .map_err(|error| format!("XR session events: {error}"))?;
            if matches!(session_exit, Some(FrameOutcome::Exit)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        match boot_frame(
            platform,
            renderer,
            atlas,
            &mut rig,
            &mut batch_slot,
            &mut logs,
            &mut logs_at,
            &[],
            Some(failure),
            true,
            |_| {},
        )? {
            BootStep::Continue => {}
            BootStep::Exit => break,
        }
    }
    Ok(())
}

enum LoadEnd {
    Exit,
    Ready(Box<(Loaded, UiResources)>),
}

/// How the VR-first start ended: completed (normal or error), stopped because the activity was
/// destroyed during initialisation, or OpenXR could not start (the flat display path runs).
pub(super) enum VrOutcome {
    Completed(Result<()>),
    FlatFallback(String),
    Stopped,
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic payload".to_owned()
    }
}

/// Join a finished loader worker and recover a panic message instead of leaking it.
fn join_loader(handle: &mut Option<std::thread::JoinHandle<()>>) -> Option<String> {
    handle
        .take()
        .and_then(|worker| worker.join().err().map(panic_message))
}

/// Join a worker that already finished (recovering its panic); otherwise detach it and log.
/// Used on destroy/error paths where an in-flight load cannot be cancelled safely.
fn join_if_finished<T: Send + 'static>(
    handle: &mut Option<std::thread::JoinHandle<T>>,
    name: &str,
) -> Option<T> {
    let worker = handle.take()?;
    if !worker.is_finished() {
        log::warn!("VR: {name} still running at exit; detaching");
        return None;
    }
    match worker.join() {
        Ok(value) => Some(value),
        Err(panic) => {
            log::warn!("VR: {name} panicked: {}", panic_message(panic));
            None
        }
    }
}

/// Entry from `game::run_with` when the VR activity is active: load the resources in the
/// background while drawing the boot/loading screen in stereo, then build the real renderer
/// and `Game` and run the OpenXR frame loop.
pub(super) fn run_vr(
    options: Options,
    settings: Settings,
    vanilla_root: PathBuf,
    started: Instant,
    config: VrConfig,
) -> Result<VrOutcome> {
    let outcome = crate::vr::with_platform_info(|platform_info| {
        run_vr_inner(
            platform_info,
            options,
            settings,
            vanilla_root,
            started,
            config,
        )
    })
    .unwrap_or_else(|| Err("VR: OpenXR platform info is not installed".into()));
    match outcome {
        // Keep the narrator running for the flat fallback path.
        Ok(VrOutcome::FlatFallback(error)) => Ok(VrOutcome::FlatFallback(error)),
        other => {
            super::narrator::stop();
            other
        }
    }
}

fn run_vr_inner(
    platform_info: &openxr::AndroidPlatformInfo,
    options: Options,
    mut settings: Settings,
    vanilla_root: PathBuf,
    started: Instant,
    config: VrConfig,
) -> Result<VrOutcome> {
    // VR default: temporal anti-aliasing on unless the player chose FXAA or TAA already.
    if !settings.horizon.taa && !settings.horizon.fxaa {
        settings.horizon.taa = true;
        log::info!("VR: temporal anti-aliasing enabled by default");
    }
    let mut platform = match VrPlatformState::open(platform_info, &config, &mut || {
        // Do not poll the Android looper here: if OpenXR fails and the flat winit path runs,
        // its EventLoop still needs the queued lifecycle events intact. The Java check is
        // non-consuming, and a Destroy that arrives after a successful open is drained by the
        // loading loop.
        crate::android::activity_is_finishing()
    }) {
        Ok(Some(platform)) => platform,
        Ok(None) => return Ok(VrOutcome::Stopped),
        Err(error) => {
            log::error!("VR: OpenXR could not start: {error}");
            return Ok(VrOutcome::FlatFallback(error));
        }
    };
    let (width, height) = platform.eye_size();
    log::info!(
        "VR: platform ready: eye {width}x{height}, format {:?}, config {:?}",
        platform.format(),
        config.display_mode
    );
    let mut lifecycle = VrLifecycle::new();
    if lifecycle.pump_destroyed() {
        log::info!("VR: destroyed before loading started");
        return Ok(VrOutcome::Stopped);
    }

    // The sound registry worker starts once the VR setup flow has made the resources
    // available (see below), before the resource loader, so it reads the real prepared
    // sounds instead of an empty/missing folder.
    let mut sound_registry: Option<
        std::thread::JoinHandle<horizon_client::sound_events::SoundRegistry>,
    > = None;

    // Live tuning file is loaded before boot so the loading/menu panel already uses it.
    let initial_tuning = VrTuning::load_or_create(&crate::vr::tuning::tuning_path());
    set_tuning(initial_tuning);
    let boot_atlas = HudAtlas::boot();
    let mut boot_renderer = Some(match platform.build_boot_renderer(&boot_atlas) {
        Ok(renderer) => renderer,
        Err(error) => {
            let _ = join_if_finished(&mut sound_registry, "sound registry worker");
            return Err(error.into());
        }
    });
    if lifecycle.pump_destroyed() {
        log::info!("VR: destroyed while building the boot renderer");
        let _ = join_if_finished(&mut sound_registry, "sound registry worker");
        return Ok(VrOutcome::Stopped);
    }
    let mut rig = VrRig::from_config(&config);
    rig.set_world_scale(f64::from(config.world_scale));
    rig.set_seated(config.comfort.mode.is_seated());
    if config.comfort.allow_origin_offset || config.comfort.mode.is_seated() {
        rig.set_origin_offset(config.comfort.origin_offset.as_dvec3());
    }
    let mut batch_slot = None;
    let mut logs = Vec::new();
    let mut logs_at = Instant::now() - Duration::from_secs(1);
    let mut background_paused = lifecycle.paused;

    // First start / missing resources: run the account + game-files + preparation (or import)
    // flow on the stereo boot screen until the prepared resources are usable in `vanilla_root`.
    let mut setup = if setup::resources_ready(&vanilla_root) {
        None
    } else {
        log::info!("VR: prepared resources missing; starting the VR setup flow");
        Some(VrSetup::new(
            vanilla_root.clone(),
            crate::import::inbox_dirs(),
        ))
    };
    if let Some(controller) = setup.as_mut() {
        let mut setup_input = VrSetupInput::new();
        loop {
            let events = lifecycle.pump();
            if events.destroyed || lifecycle.destroyed {
                log::info!("VR: destroyed during setup");
                return Ok(VrOutcome::Stopped);
            }
            if events.paused || events.stopped {
                background_paused = true;
                log::info!("VR: activity paused during setup");
                setup_input.reset();
            }
            if events.resumed {
                background_paused = false;
                log::info!("VR: activity resumed during setup");
            }
            if background_paused != lifecycle.paused {
                background_paused = lifecycle.paused;
            }
            if background_paused {
                let session_exit = match platform.frame_driver.poll_session_events() {
                    Ok(outcome) => matches!(outcome, Some(FrameOutcome::Exit)),
                    Err(error) => {
                        return Err(format!("XR session events: {error}").into());
                    }
                };
                if session_exit {
                    return Ok(VrOutcome::Stopped);
                }
                setup_input.reset();
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            let phase = controller.poll();
            if matches!(phase, SetupPhase::Ready) {
                log::info!("VR: setup complete; prepared resources are ready");
                break;
            }
            let lines = controller.status_lines();
            let mut action = None;
            let step = boot_frame(
                &mut platform,
                boot_renderer.as_mut().expect("boot renderer"),
                &boot_atlas,
                &mut rig,
                &mut batch_slot,
                &mut logs,
                &mut logs_at,
                &lines,
                None,
                false,
                |frame: &VrInputFrame| {
                    action = setup_input.update(&config.input, frame.clone());
                },
            )?;
            if let Some(action) = action {
                if let SetupPhase::DeviceCode { link, .. } = controller.phase().clone()
                    && action == setup::Action::Confirm
                {
                    if horizon_client::platform::open_link(&link) != Some(true) {
                        log::warn!("VR: could not open sign-in link in browser: {link}");
                    }
                } else {
                    controller.apply_action(action);
                }
                if matches!(controller.poll(), SetupPhase::Ready) {
                    log::info!("VR: setup complete; prepared resources are ready");
                    break;
                }
            }
            match step {
                BootStep::Continue => {}
                BootStep::Exit => return Ok(VrOutcome::Stopped),
            }
        }
    }
    drop(setup);

    if options.execution_role.is_client() {
        let root = vanilla_root.clone();
        match std::thread::Builder::new()
            .name("vr-sound-registry".into())
            .spawn(move || {
                // Older builds left the sounds out.
                horizon_client::preparer::complete_sounds(&root);
                horizon_client::sound_events::SoundRegistry::load(
                    &horizon_assets::resource_source::ResourceSource::directory(root),
                )
            }) {
            Ok(worker) => sound_registry = Some(worker),
            Err(error) => {
                log::warn!("VR: could not start the sound registry worker: {error}");
            }
        }
    }

    let progress = Progress::new();
    let mut handle: Option<std::thread::JoinHandle<()>> = None;
    let mut receiver = None;
    let mut failure: Option<String> = None;
    match super::startup_menu::spawn_loader(&options, &settings, &vanilla_root, started, &progress)
    {
        Ok((rx, worker)) => {
            receiver = Some(rx);
            handle = Some(worker);
        }
        Err(error) => {
            let message = error.to_string();
            log::error!("VR: could not start the resource loader: {message}");
            failure = Some(message);
        }
    }
    let mut gui: Option<UiResources> = None;
    let mut ui_root: Option<PathBuf> = None;

    let end = 'loading: loop {
        let events = lifecycle.pump();
        if events.destroyed || lifecycle.destroyed {
            break LoadEnd::Exit;
        }
        if events.paused || events.stopped {
            background_paused = true;
            log::info!("VR: activity paused while loading resources");
        }
        if events.resumed {
            background_paused = false;
            log::info!("VR: activity resumed while loading resources");
        }
        if background_paused != lifecycle.paused {
            background_paused = lifecycle.paused;
        }
        if background_paused {
            // Keep the activity lifecycle queue and OpenXR session events drained without
            // drawing/presenting the boot frame while paused/stopped; the current paused state
            // is applied to the Game at handoff.
            let session_exit = match platform.frame_driver.poll_session_events() {
                Ok(outcome) => matches!(outcome, Some(FrameOutcome::Exit)),
                Err(error) => {
                    let _ = join_if_finished(&mut handle, "resource loader");
                    let _ = join_if_finished(&mut sound_registry, "sound registry worker");
                    return Err(format!("XR session events: {error}").into());
                }
            };
            if session_exit {
                break LoadEnd::Exit;
            }
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        if let Some(rx) = receiver.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(LoaderMsg::Ui(ui, root)) => {
                        if let Some(renderer) = boot_renderer.as_mut() {
                            renderer.set_panorama_faces(ui.panorama.clone());
                        }
                        gui = Some(ui);
                        ui_root = Some(root);
                    }
                    Ok(LoaderMsg::Done(result)) => {
                        match result {
                            Ok(mut loaded) => {
                                let gui = gui.take().or_else(|| loaded.gui.take());
                                match gui {
                                    Some(gui) => {
                                        if let Some(panic) = join_loader(&mut handle) {
                                            log::warn!(
                                                "VR: resource loader panicked after publishing resources: {panic}"
                                            );
                                        }
                                        break 'loading LoadEnd::Ready(Box::new((loaded, gui)));
                                    }
                                    None => {
                                        let _ = join_loader(&mut handle);
                                        failure = Some(
                                            "the resource loader did not publish the menu bundle"
                                                .into(),
                                        );
                                        log::error!("VR: {}", failure.as_deref().unwrap_or(""));
                                    }
                                }
                            }
                            Err(error) => {
                                if let Some(panic) = join_loader(&mut handle) {
                                    log::error!("VR: resource loader panicked: {panic}");
                                }
                                log::error!("VR: resource loading failed: {error}");
                                failure = Some(error);
                            }
                        }
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if failure.is_none() {
                            let panic = join_loader(&mut handle);
                            let message = match panic {
                                Some(panic) => format!("the resource loader panicked: {panic}"),
                                None => "the resource loader stopped unexpectedly".into(),
                            };
                            log::error!("VR: {message}");
                            failure = Some(message);
                        } else {
                            let _ = join_loader(&mut handle);
                        }
                        break;
                    }
                }
            }
        }
        let status = format!(
            "{} ({:.0}%)",
            progress.line(),
            progress.fraction().clamp(0.0, 1.0) * 100.0
        );
        let step = match boot_frame(
            &mut platform,
            boot_renderer.as_mut().expect("boot renderer"),
            &boot_atlas,
            &mut rig,
            &mut batch_slot,
            &mut logs,
            &mut logs_at,
            std::slice::from_ref(&status),
            failure.as_deref(),
            true,
            |_| {},
        ) {
            Ok(step) => step,
            Err(error) => {
                let _ = join_if_finished(&mut handle, "resource loader");
                let _ = join_if_finished(&mut sound_registry, "sound registry worker");
                return Err(error);
            }
        };
        match step {
            BootStep::Continue => {}
            BootStep::Exit => break LoadEnd::Exit,
        }
    };

    let (mut loaded, gui) = match end {
        LoadEnd::Exit => {
            log::info!("VR: destroyed while loading resources");
            // Workers that already finished are joined (recovering panics); an in-flight load
            // cannot be cancelled safely and is detached for the activity teardown.
            let _ = join_if_finished(&mut handle, "resource loader");
            let _ = join_if_finished(&mut sound_registry, "sound registry worker");
            return Ok(VrOutcome::Stopped);
        }
        LoadEnd::Ready(pair) => *pair,
    };
    if lifecycle.pump_destroyed() {
        log::info!("VR: destroyed before the world renderer was built");
        let _ = join_if_finished(&mut sound_registry, "sound registry worker");
        return Ok(VrOutcome::Stopped);
    }

    // A missing/broken resource load above stayed on the error screen until Destroy/Exit;
    // here the resources are in: build the real renderer on the OpenXR device.
    let prepared_loaded = loaded.renderer_cpu.take();
    let shader_pack = shader_packs::picked_pack_shape(&settings);
    let filtering = (
        settings.file.int("textureFiltering"),
        settings.file.int("maxAnisotropyBit"),
    );
    let mut renderer = match super::loading_window::build_vr_renderer(
        &loaded.pack,
        &gui,
        prepared_loaded,
        &settings,
        shader_pack,
        filtering,
        platform.vr_gpu_init(),
    ) {
        Ok(renderer) => renderer,
        Err(error) => {
            let message = format!("world renderer: {error}");
            log::error!("VR: {message}");
            let renderer = boot_renderer.as_mut().expect("boot renderer");
            let error_result =
                run_error_screen(&mut platform, renderer, &boot_atlas, &config, &message);
            let _ = join_if_finished(&mut sound_registry, "sound registry worker");
            error_result?;
            return Ok(VrOutcome::Completed(Ok(())));
        }
    };
    drop(boot_renderer);
    if lifecycle.pump_destroyed() {
        log::info!("VR: destroyed while building the world renderer");
        let _ = join_if_finished(&mut sound_registry, "sound registry worker");
        return Ok(VrOutcome::Stopped);
    }

    let mut menu =
        match super::startup_menu::StartupMenu::new(&options, loaded.pack_error.as_deref()) {
            Ok(menu) => menu,
            Err(error) => {
                let message = format!("startup menu: {error}");
                log::error!("VR: {message}");
                let mut renderer = renderer;
                // This renderer was built with the loaded menu atlas, not `boot_atlas`.
                let error_result =
                    run_error_screen(&mut platform, &mut renderer, &gui.atlas, &config, &message);
                let _ = join_if_finished(&mut sound_registry, "sound registry worker");
                error_result?;
                return Ok(VrOutcome::Completed(Ok(())));
            }
        };
    if lifecycle.pump_destroyed() {
        log::info!("VR: destroyed before the startup menu was ready");
        let _ = join_if_finished(&mut sound_registry, "sound registry worker");
        return Ok(VrOutcome::Stopped);
    }
    let additional: Arc<[Arc<DataPack>]> = pack_finders::data_packs(&options.mods).into();
    let root = ui_root.unwrap_or_else(|| loaded.root.clone());
    menu.set_root(
        root,
        gui.source.clone(),
        &settings,
        additional,
        &gui.splashes,
    );
    // The menu read its language from the prepared root alone (`set_root`): read it again
    // with the loaded pack's layers, in the language picked in the menu.
    horizon_client::lang::set(horizon_client::lang::Language::load(
        &[&loaded.pack.source],
        &horizon_client::lang::code(),
    ));
    crate::ui_theme::reset_atlas();
    if lifecycle.pump_destroyed() {
        log::info!("VR: destroyed while setting up the startup menu");
        let _ = join_if_finished(&mut sound_registry, "sound registry worker");
        return Ok(VrOutcome::Stopped);
    }

    let audio = if options.execution_role.is_client() {
        let registry = match sound_registry.take() {
            Some(worker) => {
                // Joining can wait on a slow sound pack; drain Android lifecycle meanwhile
                // so onPause/onDestroy are not blocked behind this handoff.
                while !worker.is_finished() {
                    if lifecycle.pump_destroyed() {
                        log::info!("VR: destroyed while waiting for the sound registry");
                        drop(worker);
                        return Ok(VrOutcome::Stopped);
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                match worker.join() {
                    Ok(registry) => registry,
                    Err(panic) => {
                        log::warn!(
                            "VR: sound registry worker panicked: {}",
                            panic_message(panic)
                        );
                        horizon_client::sound_events::SoundRegistry::load(&loaded.pack.source)
                    }
                }
            }
            None => horizon_client::sound_events::SoundRegistry::load(&loaded.pack.source),
        };
        let mut audio = Audio::with_registry(&loaded.pack.source, registry);
        audio.master = settings.master_volume;
        // As Game::apply_ui_settings: the master volume is the engine's own.
        let mut volumes = settings.volumes;
        volumes[0] = 1.0;
        horizon_client::settings::set_source_volumes(volumes);
        audio.sync_volumes();
        audio
    } else {
        Audio::silent(&loaded.pack.source)
    };
    if lifecycle.pump_destroyed() {
        log::info!("VR: destroyed while creating audio");
        return Ok(VrOutcome::Stopped);
    }

    let Loaded {
        game_cpu,
        entity_models,
        renderer_cpu: _,
        root: loaded_root,
        pack_error,
        resources,
        rest_loader,
        client_applies,
        pack,
        gui: _,
    } = loaded;
    let mut options = options;
    options.resources = loaded_root;
    // StartupMenu owns the world/server choice handed over below, as on the flat loading path.
    options.world = None;
    options.server = None;
    let resources: &'static Arc<Resources> = Box::leak(Box::new(resources));
    let handoff = Instant::now();
    let Some(mut game) = start_game(
        resources,
        pack,
        gui,
        options,
        pack_error,
        audio,
        vanilla_root.clone(),
        started,
        rest_loader,
        Some(settings),
        game_cpu,
        client_applies,
        entity_models,
    )?
    else {
        return Ok(VrOutcome::Completed(Ok(())));
    };
    if lifecycle.pump_destroyed() {
        log::info!("VR: destroyed while starting the game");
        drop(game);
        return Ok(VrOutcome::Stopped);
    }
    // The HUD and screens are drawn only into the OpenXR UI quad layer for gameplay/title
    // frames; per-eye draws keep the world alone (boot/loading/error renderers keep the HUD).
    renderer.set_vr_hud_in_eye(false);
    game.renderer = Some(renderer);
    game.window = None;
    game.windowless_vr = true;
    game.world_renderer_ready = true;
    game.fullscreen = horizon_client::window::FullscreenState::new(false);
    game.panorama_rotation = Default::default();
    menu.handoff(&mut game);
    game.ui.options.vr = game.vr_options_view();
    game.input_used(InputMode::KeyboardMouse);
    game.apply_settings();
    game.previous = Instant::now();
    game.settings.file.set(
        "startedCleanly",
        horizon_client::options_file::V::Bool(true),
    );
    game.settings.save(&Game::options_path());
    game.vr_config = config.clone();
    game.ui.options.vr = game.vr_options_view();
    horizon_client::preparer::drop_downloads(&vanilla_root);
    if lifecycle.pump_destroyed() {
        log::info!("VR: destroyed during the game handoff");
        drop(game);
        drop(platform);
        return Ok(VrOutcome::Stopped);
    }
    log::info!(
        "VR: startup handoff {} ms, title/screen ready",
        handoff.elapsed().as_millis()
    );
    let result = run_game_loop(&mut platform, &mut game, config, lifecycle);
    clear_vr_frame();
    drop(game);
    drop(platform);
    Ok(VrOutcome::Completed(result))
}

fn is_unconsumed_frame_error(error: &horizon_xr_gpu::XrGpuError) -> bool {
    matches!(error, horizon_xr_gpu::XrGpuError::EyeDraw(message) if message == UNCONSUMED_FRAME_ERROR)
}

fn run_game_loop(
    platform: &mut VrPlatformState,
    game: &mut Game<'static>,
    mut config: VrConfig,
    mut lifecycle: VrLifecycle,
) -> Result<()> {
    let ctl = VrLoop {
        exit: Cell::new(false),
        flow: Cell::new(ControlFlow::Poll),
    };
    let tuning_path = crate::vr::tuning::tuning_path();
    let mut tuning = VrTuning::load_or_create(&tuning_path);
    let mut tuning_text = std::fs::read_to_string(&tuning_path).unwrap_or_default();
    let mut tuning_checked = Instant::now();
    set_tuning(tuning.clone());
    let mut rig = VrRig::from_config(&config);
    let mut applied_world_scale = tuning.world_scale_override.unwrap_or(config.world_scale);
    rig.set_world_scale(f64::from(applied_world_scale));
    rig.set_seated(config.comfort.mode.is_seated());
    if config.comfort.allow_origin_offset || config.comfort.mode.is_seated() {
        rig.set_origin_offset(config.comfort.origin_offset.as_dvec3());
    }
    let mut last_camera: Option<glam::DVec3> = None;
    let mut pending_recenter = false;
    let mut applied_eye_resolution = platform.eye_resolution_scale();
    let mut applied_refresh_hz = config.refresh_hz;
    let mut input_state = VrInputState::new();
    let mut game_input = VrGameInput::new();
    let eye_size = game
        .renderer
        .as_ref()
        .and_then(|renderer| renderer.eye_size())
        .unwrap_or([VR_UI_WIDTH, VR_UI_HEIGHT]);
    let mut ui_input = VrUiInput::new(game, eye_size);
    let hand_poses = std::rc::Rc::new(Cell::new(HandPoses::EMPTY));
    let ui_wrist_mode = Cell::new(false);
    // The hook records a freshly sampled frame in `retained`; the draw takes it or falls back
    // to the last valid frame when input sync failed. Every reset/release clears it too, so a
    // failed first sample after resume/focus recovery cannot replay stale buttons into the
    // freshly reset input edges.
    let retained_input = RefCell::new(RetainedInput::new());
    let mut was_focused = false;
    // We suspended audio/server/the screen for an unfocused or skipped frame and owe the next
    // focused frame `vr_focus_gained`.
    let mut vr_suspended = false;
    // Apply the current lifecycle state at handoff: a Pause/Stop that arrived while resources
    // were loading must not be lost (the loading loop keeps `ActivityLifecycle.paused`).
    let mut background_paused = lifecycle.paused;
    if background_paused {
        game.vr_pause_for_background();
    }
    let mut last_frame = Instant::now();
    let mut frames = 0u64;
    let mut fps_at = Instant::now();
    let mut fps_frames = 0u32;
    let mut game_error: Option<String> = None;

    loop {
        let was_paused = background_paused;
        let events = lifecycle.pump();
        if events.destroyed || lifecycle.destroyed || ctl.exit.get() {
            break;
        }
        background_paused = lifecycle.paused;
        if background_paused && !was_paused {
            reset_vr_input(
                &mut input_state,
                &mut rig,
                &mut game_input,
                &mut ui_input,
                game,
                &ctl,
                &retained_input,
            );
            game.vr_pause_for_background();
            vr_suspended = false;
            was_focused = false;
        }
        if !background_paused && was_paused {
            reset_vr_input(
                &mut input_state,
                &mut rig,
                &mut game_input,
                &mut ui_input,
                game,
                &ctl,
                &retained_input,
            );
            game.vr_resume_from_background();
            vr_suspended = false;
            last_frame = Instant::now();
        }
        if background_paused {
            // Paused/stopped: only poll OpenXR session events (never block in `xrWaitFrame` or
            // acquire/present swapchain images), sleep briefly and check Android lifecycle
            // events again so Resume/Destroy are always observed.
            match platform.frame_driver.poll_session_events() {
                Ok(Some(FrameOutcome::Exit)) => break,
                Ok(_) => {}
                Err(error) => {
                    log::error!("VR: XR session events failed while paused: {error}");
                    game_error = Some(format!("XR frame: {error}"));
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        // Horizon Settings' VR rows update `game.vr_config` live; mirror scale, seated mode,
        // calibration, eye resolution and refresh rate into the rig/runtime immediately.
        if game.vr_config != config {
            let old = std::mem::replace(&mut config, game.vr_config.clone());
            let new_world_scale = tuning.world_scale_override.unwrap_or(config.world_scale);
            if (applied_world_scale - new_world_scale).abs() > f32::EPSILON {
                applied_world_scale = new_world_scale;
                rig.set_world_scale_preserving_head(f64::from(applied_world_scale));
            }
            rig.set_seated(config.comfort.mode.is_seated());
            rig.snap_yaw_degrees = config.comfort.snap_turn_degrees;
            rig.set_origin_offset(
                if config.comfort.allow_origin_offset || config.comfort.mode.is_seated() {
                    config.comfort.origin_offset.as_dvec3()
                } else {
                    glam::DVec3::ZERO
                },
            );
            let calibration_changed = old.comfort.mode != config.comfort.mode
                || (old.comfort.standing_eye_height - config.comfort.standing_eye_height).abs()
                    > f32::EPSILON
                || (old.comfort.seated_eye_height - config.comfort.seated_eye_height).abs()
                    > f32::EPSILON
                || old.comfort.manual_calibration != config.comfort.manual_calibration
                || (old.comfort.origin_offset - config.comfort.origin_offset).length_squared()
                    > 1.0e-8;
            if calibration_changed {
                pending_recenter = true;
            }
            if (applied_eye_resolution - config.eye_resolution_scale).abs() > 1.0e-5 {
                match platform.set_eye_resolution(config.eye_resolution_scale) {
                    Ok(Some((width, height))) => {
                        applied_eye_resolution = config.eye_resolution_scale;
                        if let Some(renderer) = game.renderer.as_mut()
                            && let Err(error) = renderer.set_eye_size(width, height)
                        {
                            log::warn!(
                                "VR: eye resolution {:.2} swapchain resized to {}x{} but the renderer rejected it: {error}",
                                config.eye_resolution_scale,
                                width,
                                height
                            );
                        }
                        log::info!(
                            "VR: live eye resolution {:.2} -> {}x{}",
                            config.eye_resolution_scale,
                            width,
                            height
                        );
                    }
                    Ok(None) => {
                        applied_eye_resolution = config.eye_resolution_scale;
                    }
                    Err(error) => {
                        // Do not retry the same failing size every frame; the next change
                        // tries again.
                        applied_eye_resolution = config.eye_resolution_scale;
                        log::warn!("VR: could not apply eye resolution live: {error}");
                    }
                }
            }
            if config.refresh_hz != applied_refresh_hz {
                applied_refresh_hz = config.refresh_hz;
                platform.frame_driver.request_preferred_refresh_rate(&[
                    config.refresh_hz as f32,
                    90.0,
                    72.0,
                ]);
            }
        }
        // Live tuning file (hotbar/menu offsets, height biases, world-scale override). Poll
        // a few times per second; a changed file applies on the next frame without rebuild.
        if tuning_checked.elapsed() >= Duration::from_millis(400) {
            tuning_checked = Instant::now();
            if let Ok(text) = std::fs::read_to_string(&tuning_path)
                && text != tuning_text
            {
                tuning_text = text.clone();
                match VrTuning::parse(&text) {
                    Ok(new_tuning) => {
                        let old = std::mem::replace(&mut tuning, new_tuning);
                        set_tuning(tuning.clone());
                        log::info!(
                            "VR tuning reloaded: wrist_offset={:?} wrist_rotation_deg={:?} ui_offset_m={:?} standing={:?} seated={:?} eye_bias={:.3}/{:.3} world_scale={:?}",
                            tuning.wrist_offset,
                            tuning.wrist_rotation_deg,
                            tuning.ui_offset_m,
                            tuning.standing_eye_height,
                            tuning.seated_eye_height,
                            tuning.eye_offset_m,
                            tuning.seated_eye_offset_m,
                            tuning.world_scale_override
                        );
                        if old.standing_eye_height != tuning.standing_eye_height
                            || old.seated_eye_height != tuning.seated_eye_height
                            || (old.eye_offset_m - tuning.eye_offset_m).abs() > f32::EPSILON
                            || (old.seated_eye_offset_m - tuning.seated_eye_offset_m).abs()
                                > f32::EPSILON
                        {
                            pending_recenter = true;
                        }
                        let new_scale = tuning.world_scale_override.unwrap_or(config.world_scale);
                        if (applied_world_scale - new_scale).abs() > f32::EPSILON {
                            applied_world_scale = new_scale;
                            rig.set_world_scale_preserving_head(f64::from(applied_world_scale));
                        }
                    }
                    Err(error) => {
                        log::warn!(
                            "VR tuning {}: {error}; keeping previous values",
                            tuning_path.display()
                        );
                    }
                }
            }
        }
        let _requested_flow = ctl.flow.get();
        if let Some(error) = game.error.take() {
            game_error = Some(error.to_string());
            break;
        }
        let result = {
            let VrPlatformState {
                actions,
                frame_driver,
                ..
            } = platform;
            let game_cell = RefCell::new(&mut *game);
            let hook = |session: &openxr::Session<openxr::Vulkan>,
                        _predicted: openxr::Time|
             -> std::result::Result<(), horizon_xr_gpu::XrGpuError> {
                let sampled = match actions.as_mut() {
                    Some(actions) => {
                        let result = actions.sync_and_read(session);
                        hand_poses.set(actions.hand_poses());
                        result
                    }
                    None => {
                        hand_poses.set(HandPoses::EMPTY);
                        Ok(VrInputFrame::default())
                    }
                };
                let mut retained = retained_input.borrow_mut();
                retained.begin_sample();
                match sampled {
                    Ok(frame) => retained.sample_ok(frame),
                    Err(error) => {
                        log::warn!("VR: XR input sync failed: {error}; keeping last frame");
                    }
                }
                Ok(())
            };
            let draw = |eyes: &[EyeFrame],
                        targets: &[EyeTarget<'_>]|
             -> std::result::Result<(), String> {
                let mut game_guard = game_cell.borrow_mut();
                let game = &mut **game_guard;
                let first = eyes.first().ok_or("no XR views")?;
                let focused = first.focused;
                let now = Instant::now();
                let mut dt = now.duration_since(last_frame).as_secs_f32().clamp(0.0, 0.1);
                let head = head_pose_from_eyes(eyes);
                let mut laser_line = None;
                let mut roomscale_applied = glam::DVec3::ZERO;
                if focused {
                    // Reset on entering FOCUSED too (not only on leaving it): the sample the
                    // hook just recorded stays pending so the suppression check can see whether
                    // a control is still held, but all old edges/latches and outputs are gone.
                    if !was_focused || vr_suspended {
                        reset_vr_input_with(
                            &mut input_state,
                            &mut rig,
                            &mut game_input,
                            &mut ui_input,
                            game,
                            &ctl,
                            &retained_input,
                            false,
                        );
                        if vr_suspended {
                            game.vr_focus_gained();
                            vr_suspended = false;
                        }
                        // Entering focus/resuming: recenter the view on the character at the
                        // player's eyes (Quest recenter/system menu, pause/resume, activity).
                        rig.set_eye_height_offset(game.vr_calibrated_eye_offset(&config, &tuning));
                        if let Some(eye) = game.eye_position() {
                            rig.recenter_to_camera(
                                head,
                                glam::DVec3::from_array(eye),
                                game.yaw.to_radians(),
                            );
                        }
                        last_camera = None;
                        pending_recenter = false;
                        was_focused = true;
                        last_frame = now;
                        dt = 0.0;
                    }
                    // A runtime reference-space recenter snaps the tracked head pose: recenter
                    // the view on the character instead of carrying the stale roomscale offset.
                    {
                        let previous = rig.head_stage();
                        let moved = (head.position - previous.position).length();
                        let turned = previous.orientation.angle_between(head.orientation);
                        if (moved > 0.75 || turned > 1.4)
                            && let Some(eye) = game.eye_position()
                        {
                            rig.set_eye_height_offset(
                                game.vr_calibrated_eye_offset(&config, &tuning),
                            );
                            rig.recenter_to_camera(
                                head,
                                glam::DVec3::from_array(eye),
                                game.yaw.to_radians(),
                            );
                            last_camera = None;
                        }
                    }
                    if pending_recenter {
                        rig.set_eye_height_offset(game.vr_calibrated_eye_offset(&config, &tuning));
                        if let Some(eye) = game.eye_position() {
                            rig.recenter_to_camera(
                                head,
                                glam::DVec3::from_array(eye),
                                game.yaw.to_radians(),
                            );
                            last_camera = None;
                        }
                        pending_recenter = false;
                    }
                    // Take this frame's valid sample; on sync failure reuse the last valid frame
                    // instead of the default (which would release held controls and make flanks).
                    let frame_input = retained_input.borrow_mut().take();
                    let playing = game.vr_playing();
                    // Head pose is the merged pose of both eyes; the rig keeps a persistent
                    // origin and follows game camera locomotion by deltas in consume_vr_frame.
                    let head_before = rig.head_stage();
                    rig.update_head(head);
                    // Roomscale: move the player's body horizontally by the tracked head's
                    // world displacement so the character always follows the view (arrows,
                    // targeting and body line up with where the player stands).
                    if playing && game.player.is_some() && !config.comfort.mode.is_seated() {
                        let stage_delta =
                            head.position.as_dvec3() - head_before.position.as_dvec3();
                        let world_delta = rig.world_from_stage().displacement(stage_delta);
                        let dist2 = world_delta.x * world_delta.x + world_delta.z * world_delta.z;
                        if world_delta.x.is_finite()
                            && world_delta.z.is_finite()
                            && dist2 > 1.0e-10
                            && dist2 < 0.25
                        {
                            roomscale_applied =
                                game.vr_roomscale_move(world_delta.x, world_delta.z);
                        }
                    }
                    // Joystick turning pivots about the player body/camera (not the tracked
                    // head), keeping body, camera and physical head offset coherent.
                    let turn_pivot = game.eye_position().map(glam::DVec3::from_array);
                    rig.apply_input_if_about(
                        &frame_input,
                        &config,
                        dt,
                        playing && !game.vr_radial_active(),
                        turn_pivot,
                    );
                    input_state.update(&config.input, frame_input);
                    game.set_vr_look(rig.starling_yaw_degrees(), rig.starling_pitch_degrees());
                    let poses = hand_poses.get();
                    // Controller interactions use the right hand's aim ray (Vivecraft's
                    // default main hand), falling back to the left only when the right
                    // controller has no tracked aim pose. Left grip/trigger shortcuts
                    // (hotbar, teleport) therefore never steal the aiming hand.
                    let aim = if playing {
                        [horizon_xr::VrHand::Right, horizon_xr::VrHand::Left]
                            .into_iter()
                            .find_map(|hand| {
                                let pose = poses.aim(hand);
                                pose.valid.then(|| {
                                    crate::vr::aim::aim_from_poses(
                                        head,
                                        pose,
                                        rig.world_from_stage_rotation(),
                                        hand,
                                    )
                                })
                            })
                            .flatten()
                            .map(|mut aim| {
                                // The aim offset is relative to the tracked head; with free-Y
                                // tracking the game camera/eye sits at `H - (H-C)`, so add the
                                // vertical `H - C` offset to keep the ray on the controller.
                                aim.offset += rig.head_camera_offset_for(head).as_dvec3();
                                aim
                            })
                    } else {
                        None
                    };
                    game.set_vr_aim(aim);
                    let wrist_mode = wrist_hud_enabled(game, &config);
                    let ui_pointer_engaged = ui_input.update_pointer(
                        game,
                        &ctl,
                        head,
                        &poses,
                        input_state.frame(),
                        &config,
                        wrist_mode,
                    );
                    let cursor = if !playing {
                        ui_input.laser.hover().map(|hover| {
                            [
                                hover.screen.x,
                                hover.screen.y,
                                if ui_input.laser.is_trigger_down() {
                                    1.0
                                } else {
                                    0.0
                                },
                            ]
                        })
                    } else {
                        None
                    };
                    VR_UI_CURSOR.with(|slot| slot.set(cursor));
                    // The active controller's aim ray as a visible 3D beam: to the UI panel
                    // when hovering, else a fixed 3m guide (or 4.5m reach in gameplay).
                    laser_line = [horizon_xr::VrHand::Right, horizon_xr::VrHand::Left]
                        .into_iter()
                        .find_map(|hand| {
                            let pose = poses.aim(hand);
                            pose.valid.then_some(pose)
                        })
                        .and_then(|pose| {
                            let origin = rig.world_position(pose.position.as_dvec3());
                            let dir = rig.world_direction(pose.forward()).as_dvec3();
                            let distance = ui_input
                                .laser
                                .hover()
                                .map_or(if playing { 4.5 } else { 3.0 }, |hover| {
                                    f64::from(hover.distance_m)
                                });
                            let end = origin + dir * distance;
                            (origin.is_finite()
                                && end.is_finite()
                                && dir.is_finite()
                                && dir.length_squared() > 1e-9)
                                .then(|| (origin.to_array(), end.to_array()))
                        });
                    game_input.apply(game, &ctl, &input_state, &config, ui_pointer_engaged);
                } else {
                    // VISIBLE (session unfocused): freeze the game. Reset/suppress held input
                    // once on the transition, discard samples while unfocused, and render the
                    // last world frame without ticking the world, server or audio.
                    if was_focused || !vr_suspended {
                        reset_vr_input(
                            &mut input_state,
                            &mut rig,
                            &mut game_input,
                            &mut ui_input,
                            game,
                            &ctl,
                            &retained_input,
                        );
                        game.vr_focus_lost();
                        vr_suspended = true;
                        was_focused = false;
                    }
                    retained_input.borrow_mut().reset();
                    input_state.reset();
                    rig.reset_turn_latch();
                    ui_input.cancel_and_dispatch(game, &ctl);
                    VR_UI_CURSOR.with(|cursor| cursor.set(None));
                    VR_WRIST_HOVER.with(|cell| cell.set(None));
                    game.set_vr_aim(None);
                }
                let wrist_mode = focused && wrist_hud_enabled(game, &config);
                ui_wrist_mode.set(wrist_mode);
                VR_WRIST_HUD.with(|slot| slot.set(wrist_mode));
                let hands = hand_poses.get();
                let frame_guard = begin_vr_frame(
                    eyes,
                    targets,
                    rig,
                    head,
                    hands,
                    config.arm_mode,
                    last_camera,
                    roomscale_applied,
                    laser_line,
                );
                if focused {
                    game.idle(&ctl);
                } else {
                    game.vr_render_frozen(&ctl)
                        .map_err(|error| error.to_string())?;
                }
                let finished = finish_vr_frame(frame_guard);
                let Some((updated_rig, updated_camera, consumed)) = finished else {
                    return Err(UNCONSUMED_FRAME_ERROR.to_string());
                };
                rig = updated_rig;
                last_camera = updated_camera;
                if let Some(error) = game.error.take() {
                    return Err(error.to_string());
                }
                if !consumed {
                    // The idle step returned before rendering (a save/exit transition): abort the
                    // waited image with empty layers instead of presenting an unrendered frame.
                    return Err(UNCONSUMED_FRAME_ERROR.to_string());
                }
                if let Some((layout, wrist_layout)) = VR_UI_SNAPSHOT.with(|slot| {
                    slot.borrow()
                        .as_ref()
                        .map(|snapshot| (snapshot.layout, snapshot.wrist_layout))
                }) {
                    ui_input.sync_layout(layout, wrist_layout, game.interface_origin());
                }
                frames += 1;
                fps_frames += 1;
                let elapsed = fps_at.elapsed().as_secs_f32();
                if elapsed >= 5.0 {
                    log::info!(
                        "VR: {} frames, {:.1} fps, rig yaw {:.1}deg, game yaw/pitch {:.1}/{:.1}deg",
                        frames,
                        fps_frames as f32 / elapsed.max(0.001),
                        rig.rig_yaw.to_degrees(),
                        rig.game_yaw.to_degrees(),
                        rig.game_pitch.to_degrees()
                    );
                    fps_at = Instant::now();
                    fps_frames = 0;
                }
                Ok(())
            };
            let draw_ui = |_eyes: &[EyeFrame],
                           ui: &UiTarget<'_>|
             -> std::result::Result<(), String> {
                let snapshot = VR_UI_SNAPSHOT.with(|slot| slot.borrow_mut().take());
                let Some(snapshot) = snapshot else {
                    return Err("VR UI frame was not captured".into());
                };
                if ui.size != (VR_UI_WIDTH, VR_UI_HEIGHT) {
                    return Err(format!(
                        "VR UI target is {}x{}, expected {VR_UI_WIDTH}x{VR_UI_HEIGHT}",
                        ui.size.0, ui.size.1
                    ));
                }
                let mut game_guard = game_cell.borrow_mut();
                let game = &mut **game_guard;
                let mut hud = snapshot.hud;
                if snapshot.wrist
                    && let Some(layout) = snapshot.wrist_layout
                    && let Some((slot, _pressed)) = VR_WRIST_HOVER.with(|cell| cell.get())
                {
                    let scale = hud.scale;
                    if scale.is_finite() && scale > 0.0 {
                        let (w, h) = (layout.source_gui[0], layout.source_gui[1]);
                        let x0 = w * 0.5 - 90.0 + slot as f32 * 20.0;
                        let y0 = h - 22.0;
                        let top_left = layout.target_px_from_source_gui(glam::Vec2::new(x0, y0));
                        let bottom_right =
                            layout.target_px_from_source_gui(glam::Vec2::new(x0 + 20.0, y0 + 22.0));
                        let (gx, gy) = (top_left.x / scale, top_left.y / scale);
                        let (gw, gh) = (
                            (bottom_right.x - top_left.x) / scale,
                            (bottom_right.y - top_left.y) / scale,
                        );
                        let atlas = &game.gui.atlas;
                        let border = 2.0 / scale;
                        hud.fill(
                            atlas,
                            gx,
                            gy,
                            gw,
                            gh,
                            horizon_client::hud::rgba(255, 255, 255, 55),
                        );
                        let white = horizon_client::hud::rgba(255, 255, 255, 235);
                        hud.fill(atlas, gx, gy, gw, border, white);
                        hud.fill(atlas, gx, gy + gh - border, gw, border, white);
                        hud.fill(atlas, gx, gy, border, gh, white);
                        hud.fill(atlas, gx + gw - border, gy, border, gh, white);
                    }
                }
                if !snapshot.wrist
                    && let Some([cx, cy, pressed]) = VR_UI_CURSOR.with(|slot| slot.get())
                {
                    let layout = snapshot.layout;
                    let scale = hud.scale;
                    if scale.is_finite() && scale > 0.0 && cx.is_finite() && cy.is_finite() {
                        let px =
                            layout.content_offset_px[0] + cx * layout.source_scale * layout.zoom;
                        let py =
                            layout.content_offset_px[1] + cy * layout.source_scale * layout.zoom;
                        let (gx, gy) = (px / scale, py / scale);
                        let atlas = &game.gui.atlas;
                        let outer = 10.0 / scale;
                        let inner = 6.0 / scale;
                        let dot = 2.0 / scale;
                        hud.fill(
                            atlas,
                            gx - outer,
                            gy - outer,
                            outer * 2.0,
                            outer * 2.0,
                            horizon_client::hud::rgba(0, 0, 0, 235),
                        );
                        let ink = if pressed > 0.5 {
                            horizon_client::hud::rgba(255, 178, 40, 255)
                        } else {
                            horizon_client::hud::rgba(255, 255, 255, 255)
                        };
                        hud.fill(atlas, gx - inner, gy - inner, inner * 2.0, inner * 2.0, ink);
                        hud.fill(
                            atlas,
                            gx - dot,
                            gy - dot,
                            dot * 2.0,
                            dot * 2.0,
                            horizon_client::hud::rgba(0, 0, 0, 235),
                        );
                    }
                }
                let renderer = game
                    .renderer
                    .as_mut()
                    .ok_or_else(|| "VR UI renderer is not ready".to_string())?;
                let [width, height] = [ui.size.0, ui.size.1];
                renderer
                    .render_hud_to_view(&hud, ui.view, [width, height], snapshot.ticks)
                    .map_err(|error| format!("VR UI render: {error}"))
            };
            let shape_ui = |eyes: &[EyeFrame]| -> Option<UiQuadLayer> {
                let head = head_pose_from_eyes(eyes);
                if ui_wrist_mode.get() {
                    let poses = hand_poses.get();
                    let forearm = left_forearm_pose(&poses);
                    if let Some(pose) = wrist_ui_pose(&forearm)
                        && let Ok(layer) = UiQuadLayer::from_quat_pos(
                            VR_UI_WRIST_WIDTH_M,
                            VR_UI_WRIST_HEIGHT_M,
                            [
                                pose.orientation.x,
                                pose.orientation.y,
                                pose.orientation.z,
                                pose.orientation.w,
                            ],
                            pose.position.to_array(),
                        )
                    {
                        return Some(layer);
                    }
                }
                if let Some(pose) = VR_UI_ARM_QUAD.with(|cell| cell.get()) {
                    return UiQuadLayer::from_quat_pos(
                        VR_UI_WRIST_WIDTH_M,
                        VR_UI_WRIST_HEIGHT_M,
                        [
                            pose.orientation.x,
                            pose.orientation.y,
                            pose.orientation.z,
                            pose.orientation.w,
                        ],
                        pose.position.to_array(),
                    )
                    .ok();
                }
                let offset = glam::Vec3::from_array(current_ui_offset());
                if VR_UI_HEAD_FOLLOW.with(|cell| cell.get()) {
                    // Square-on to the current eye pose in this very frame: no cached pose
                    // from before a screen change or previous tracked frame.
                    let head_pos = head.position + head.orientation * offset;
                    return UiQuadLayer::from_quat_pos(
                        VR_UI_WIDTH_M,
                        VR_UI_HEIGHT_M,
                        [
                            head.orientation.x,
                            head.orientation.y,
                            head.orientation.z,
                            head.orientation.w,
                        ],
                        head_pos.to_array(),
                    )
                    .ok();
                }
                if let Some(pose) = VR_UI_QUAD_POSE.with(|cell| cell.get()) {
                    return UiQuadLayer::from_quat_pos(
                        VR_UI_WIDTH_M,
                        VR_UI_HEIGHT_M,
                        [
                            pose.orientation.x,
                            pose.orientation.y,
                            pose.orientation.z,
                            pose.orientation.w,
                        ],
                        pose.position.to_array(),
                    )
                    .ok();
                }
                let head_pos = head.position + head.orientation * offset;
                UiQuadLayer::from_quat_pos(
                    VR_UI_WIDTH_M,
                    VR_UI_HEIGHT_M,
                    [
                        head.orientation.x,
                        head.orientation.y,
                        head.orientation.z,
                        head.orientation.w,
                    ],
                    head_pos.to_array(),
                )
                .ok()
            };
            frame_driver.run_frame_multi_ui_with_pose(hook, draw, draw_ui, shape_ui)
        };
        match result {
            Ok(FrameOutcome::Rendered) => {}
            Ok(FrameOutcome::Skipped) => {
                // The driver does not call the input hook on skipped frames and may skip many
                // in a row (session not renderable, `should_render=false`, invalid view pose).
                // Reset/suppress once on the transition instead of every skipped frame; the
                // hook will sample the next rendered frame and held controls stay suppressed
                // until neutral. Taps already delivered on the previous drawn frame were
                // applied; a press+release wholly inside skipped frames cannot be observed
                // without the driver sampling input there (deferred to horizon-xr-gpu).
                if !vr_suspended {
                    reset_vr_input(
                        &mut input_state,
                        &mut rig,
                        &mut game_input,
                        &mut ui_input,
                        game,
                        &ctl,
                        &retained_input,
                    );
                    game.vr_focus_lost();
                    vr_suspended = true;
                    was_focused = false;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok(FrameOutcome::Exit) => break,
            Err(error) if is_unconsumed_frame_error(&error) => {
                reset_vr_input(
                    &mut input_state,
                    &mut rig,
                    &mut game_input,
                    &mut ui_input,
                    game,
                    &ctl,
                    &retained_input,
                );
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(error) if is_swapchain_state(&error) => {
                log::warn!("VR: swapchain error: {error}; recreating");
                reset_vr_input(
                    &mut input_state,
                    &mut rig,
                    &mut game_input,
                    &mut ui_input,
                    game,
                    &ctl,
                    &retained_input,
                );
                if let Err(error) = platform.recreate_swapchain() {
                    game_error = Some(error);
                    break;
                }
            }
            Err(error) => {
                log::error!("VR: XR frame failed: {error}");
                game_error = Some(format!("XR frame: {error}"));
                break;
            }
        }
    }
    ui_input.cancel_and_dispatch(game, &ctl);
    VR_UI_CURSOR.with(|cursor| cursor.set(None));
    game.set_vr_aim(None);
    clear_ui_snapshot();
    game_input.release_all(game, &ctl);
    retained_input.borrow_mut().reset();
    clear_vr_frame();
    shut_down_vr(game, &mut lifecycle);
    log::info!("VR: game loop ended after {frames} rendered frame(s)");
    if let Some(error) = game_error {
        game.error = Some(error.into());
    }
    super::narrator::stop();
    let result = write_report(game).and_then(|()| game.error.take().map_or(Ok(()), Err));
    if game.options.is_client_start() {
        game.native_client_stopped();
        game.native_game_shutting_down();
    }
    result
}

/// Drive the closing save (the same one `Game::shut_down` waits for) in polled steps while
/// draining Android lifecycle events between them, then let `shut_down` do its remaining
/// cleanup. This keeps `onPause`/`onStop`/`onDestroy` from blocking on the Java thread while a
/// VR world save is in progress on the game thread.
fn shut_down_vr(game: &mut Game<'static>, lifecycle: &mut VrLifecycle) {
    if let Err(error) = game.begin_closing_save(true) {
        log::warn!("Horizon: failed to begin the closing save: {error}");
    }
    while game.pending_save.is_some() {
        let _ = lifecycle.pump();
        match game.poll_closing_save() {
            Ok(_) => {}
            Err(error) => {
                log::warn!("Horizon: failed to save the world on exit: {error}");
                break;
            }
        }
        if game.pending_save.is_some() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    game.shut_down();
}

/// Re-arm held input, latches and retained samples after pause/resume/focus loss/skipped or
/// aborted frames. `clear_retained` is false when entering FOCUSED so the fresh sample the
/// input hook just recorded survives for neutral-control detection on the first frame.
#[allow(clippy::too_many_arguments)]
fn reset_vr_input(
    input_state: &mut VrInputState,
    rig: &mut VrRig,
    game_input: &mut VrGameInput,
    ui_input: &mut VrUiInput,
    game: &mut Game<'_>,
    event_loop: &dyn EventLoopCtl,
    retained_input: &RefCell<RetainedInput>,
) {
    reset_vr_input_with(
        input_state,
        rig,
        game_input,
        ui_input,
        game,
        event_loop,
        retained_input,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn reset_vr_input_with(
    input_state: &mut VrInputState,
    rig: &mut VrRig,
    game_input: &mut VrGameInput,
    ui_input: &mut VrUiInput,
    game: &mut Game<'_>,
    event_loop: &dyn EventLoopCtl,
    retained_input: &RefCell<RetainedInput>,
    clear_retained: bool,
) {
    input_state.reset();
    rig.reset_turn_latch();
    ui_input.cancel_and_dispatch(game, event_loop);
    VR_UI_CURSOR.with(|cursor| cursor.set(None));
    VR_WRIST_HOVER.with(|cell| cell.set(None));
    game.set_vr_aim(None);
    game_input.release_all(game, event_loop);
    game_input.suppress_until_neutral();
    if clear_retained {
        retained_input.borrow_mut().reset();
    }
}

/// VR controller -> existing game input pipeline adapter. The pure [`VrControlState`] maps
/// one sampled frame to desired controls; this adapter emits only transitions through the
/// real game actions/state (vanilla default keys bypassing physical-key keybind translation,
/// toggle state for sneak/sprint, mouse mapping state for attack/use) and releases everything
/// on focus loss/skipped frames/teardown. After a reset, `suppress` keeps every held control
/// off until the player returns every control to neutral, so a trigger held across a focus
/// loss/pause/skip cannot fire without a fresh press.
struct VrGameInput {
    state: VrControlState,
    output: VrControlOutput,
    suppress: bool,
}

impl VrGameInput {
    fn new() -> Self {
        Self {
            state: VrControlState::new(),
            output: VrControlOutput::default(),
            suppress: false,
        }
    }

    fn suppress_until_neutral(&mut self) {
        self.suppress = true;
    }

    fn set_key(
        &self,
        game: &mut Game<'_>,
        event_loop: &dyn EventLoopCtl,
        index: usize,
        down: bool,
    ) {
        match index {
            0..=4 => {
                let key = action_key(HELD_ACTION_KEYS[index]);
                game.vr_synthetic_action_input(
                    event_loop,
                    input_trace::InputOrigin::Agent,
                    key,
                    down,
                );
            }
            5 | 6 => {
                let slot = index - 5;
                // Sneak's game toggle owns its latch when `toggle_crouch` is on; sprint's
                // latch lives in VrControlState when `toggle_sprint` is on (so both cases
                // drive the game's ToggleKeys as plain held state, never double-toggling).
                let toggle_option = if slot == SNEAK {
                    game.settings.toggle_crouch
                } else {
                    false
                };
                game.vr_set_toggle_control(slot, down, toggle_option);
            }
            _ => {}
        }
    }

    fn set_mouse(
        &self,
        game: &mut Game<'_>,
        event_loop: &dyn EventLoopCtl,
        index: usize,
        down: bool,
    ) {
        let button = if index == 0 {
            MouseButton::Left
        } else {
            MouseButton::Right
        };
        game.vr_action_mouse(event_loop, button, down);
    }

    fn tap_key(game: &mut Game<'_>, event_loop: &dyn EventLoopCtl, key: KeyCode) {
        game.vr_synthetic_key_input(event_loop, input_trace::InputOrigin::Agent, key, true);
        game.vr_synthetic_key_input(event_loop, input_trace::InputOrigin::Agent, key, false);
    }

    fn tap_action_key(game: &mut Game<'_>, event_loop: &dyn EventLoopCtl, action: Mapping) {
        let key = action_key(action);
        game.vr_synthetic_action_input(event_loop, input_trace::InputOrigin::Agent, key, true);
        game.vr_synthetic_action_input(event_loop, input_trace::InputOrigin::Agent, key, false);
    }

    /// Scroll the hotbar one slot in gameplay through the existing mouse-wheel route
    /// (Vivecraft's left/right grip hotbar prev/next bindings).
    fn scroll_hotbar(game: &mut Game<'_>, event_loop: &dyn EventLoopCtl, delta: f32) {
        game.handle_window_event(
            event_loop,
            winit::window::WindowId::dummy(),
            WindowEvent::MouseWheel {
                device_id: winit::event::DeviceId::dummy(),
                delta: winit::event::MouseScrollDelta::LineDelta(0.0, delta),
                phase: winit::event::TouchPhase::Moved,
            },
            input_trace::InputOrigin::Agent,
        );
    }

    fn release_all(&mut self, game: &mut Game<'_>, event_loop: &dyn EventLoopCtl) {
        let previous = std::mem::take(&mut self.output);
        if game.vr_radial_active() {
            game.vr_radial_cancel();
        }
        game.vr_radial_stick([0.0; 2]);
        self.state.reset();
        for (index, bit) in KEY_BITS.iter().enumerate() {
            if previous.keys & bit != 0 {
                self.set_key(game, event_loop, index, false);
            }
        }
        for (index, bit) in [MOUSE_ATTACK, MOUSE_USE].iter().enumerate() {
            if previous.mouse & bit != 0 {
                self.set_mouse(game, event_loop, index, false);
            }
        }
    }

    fn apply(
        &mut self,
        game: &mut Game<'_>,
        event_loop: &dyn EventLoopCtl,
        input: &VrInputState,
        config: &VrConfig,
        ui_pointer_engaged: bool,
    ) {
        if suppressed_frame(&mut self.suppress, input.held() != 0) {
            // Stay released and consume no edges while any control is still non-neutral
            // (and on the first neutral frame, so a reset always begins at zero).
            self.state.reset();
            return;
        }
        let playing = game.vr_playing();
        let mut out = self.state.next_with_toggles(
            input,
            config,
            game.settings.toggle_crouch,
            game.settings.toggle_sprint,
            playing,
        );
        if playing {
            // A opens/holds or commits the existing radial menu; right stick selects while
            // it is open. Suppress world movement/attack until it closes.
            if input.just_pressed(horizon_xr::GameAction::Radial) {
                if game.vr_radial_active() {
                    game.vr_radial_release();
                } else {
                    game.vr_radial_open();
                }
            }
            if input.just_released(horizon_xr::GameAction::Radial) {
                game.vr_radial_release();
            }
            game.vr_radial_stick(input.frame().right_stick);
            if game.vr_radial_active() {
                out.keys = 0;
                out.mouse = 0;
            } else if input.just_pressed(horizon_xr::GameAction::Teleport) {
                game.vr_teleport_aim(config.comfort.teleport_max_distance);
            }
        } else {
            if game.vr_radial_active() {
                game.vr_radial_cancel();
            }
            game.vr_radial_stick([0.0; 2]);
        }
        // The gameplay laser on the wrist selects hotbar slots with the right trigger;
        // don't let that press also attack the world.
        if ui_pointer_engaged {
            out.mouse &= !MOUSE_ATTACK;
        }
        let previous = self.output;
        // Emit held-control transitions first (including releases when not playing), then
        // one-shot taps, so a pause tap sees the released movement state and opens the menu
        // cleanly.
        for (index, bit) in KEY_BITS.iter().enumerate() {
            let was = previous.keys & bit != 0;
            let now = out.keys & bit != 0;
            if was != now {
                self.set_key(game, event_loop, index, now);
            }
        }
        for (index, bit) in [MOUSE_ATTACK, MOUSE_USE].iter().enumerate() {
            let was = previous.mouse & bit != 0;
            let now = out.mouse & bit != 0;
            if was != now {
                self.set_mouse(game, event_loop, index, now);
            }
        }
        if out.taps & TAP_NAV_UP != 0 {
            Self::tap_key(game, event_loop, KeyCode::ArrowUp);
        }
        if out.taps & TAP_NAV_DOWN != 0 {
            Self::tap_key(game, event_loop, KeyCode::ArrowDown);
        }
        if out.taps & TAP_NAV_LEFT != 0 {
            Self::tap_key(game, event_loop, KeyCode::ArrowLeft);
        }
        if out.taps & TAP_NAV_RIGHT != 0 {
            Self::tap_key(game, event_loop, KeyCode::ArrowRight);
        }
        if out.taps & TAP_CONFIRM != 0 && !ui_pointer_engaged {
            // While the laser points at the UI panel, A and the triggers click the panel
            // through the laser instead of firing the keyboard confirm tap.
            Self::tap_key(game, event_loop, KeyCode::Enter);
        }
        if out.taps & TAP_PAUSE != 0 || out.taps & TAP_BACK != 0 {
            Self::tap_key(game, event_loop, KeyCode::Escape);
        }
        if out.taps & TAP_INVENTORY != 0 {
            Self::tap_action_key(game, event_loop, Mapping::Inventory);
        }
        if out.taps & TAP_DROP != 0 {
            Self::tap_action_key(game, event_loop, Mapping::Drop);
        }
        if out.taps & TAP_HOTBAR_NEXT != 0 {
            Self::scroll_hotbar(game, event_loop, -1.0);
        }
        if out.taps & TAP_HOTBAR_PREV != 0 {
            Self::scroll_hotbar(game, event_loop, 1.0);
        }
        self.output = out;
    }
}

impl Game<'_> {
    /// Move the local player horizontally by roomscale head displacement, collision-resolved
    /// through the same move gate as the simulated movement (blocks stop the body; the view
    /// stays anchored to the character in `consume_vr_frame`).
    pub(super) fn vr_roomscale_move(&mut self, dx: f64, dz: f64) -> glam::DVec3 {
        use horizon_client::collisions::SceneCollisions;
        let movement = Vec3::new(dx, 0.0, dz);
        if !movement.x.is_finite() || !movement.z.is_finite() {
            return glam::DVec3::ZERO;
        }
        if self.sleeping.is_some() || self.riding.is_some() {
            return glam::DVec3::ZERO;
        }
        let Some(player) = self.player.as_ref() else {
            return glam::DVec3::ZERO;
        };
        let bounds = player.bounds();
        let on_ground = player.ground.on_ground;
        let entity = player.entity_id as u32;
        let mut scene = SceneCollisions {
            world: &self.world,
            binding: self.collision,
            subject: None,
        };
        let mut gate = horizon_client::move_gate::armed(
            &self.loop_context,
            entity,
            "minecraft:player",
            horizon_world::entity_move::MoverType::SelfMovement,
            movement,
        );
        let moved = horizon_client::move_gate::scene_resolve(
            &mut gate, &mut scene, bounds, movement, 0.6, on_ground,
        )
        .unwrap_or(Vec3::ZERO);
        if !moved.x.is_finite() || !moved.z.is_finite() {
            return glam::DVec3::ZERO;
        }
        if moved.x == 0.0 && moved.z == 0.0 {
            return glam::DVec3::ZERO;
        }
        if let Some(p) = self.player.as_mut() {
            p.position.x += moved.x;
            p.position.z += moved.z;
        }
        self.previous_position.x += moved.x;
        self.previous_position.z += moved.z;
        if let Some(m) = self.player_model.as_mut() {
            m.position.x += moved.x;
            m.position.z += moved.z;
            m.previous.x += moved.x;
            m.previous.z += moved.z;
        }
        glam::DVec3::new(moved.x, 0.0, moved.z)
    }

    /// Vertical eye-height calibration offset for the current VR Player Height and mode.
    ///
    /// `Player Height` is the player's physical eye height; a taller value lowers the
    /// rendered camera (`1.62 - height`), and a shorter value raises it, so everyone gets the
    /// same in-game eye level. Seated mode uses its own height preset the same way to raise
    /// the view for comfortable seated play. Live tuning biases are added on top.
    pub(super) fn vr_calibrated_eye_offset(&self, config: &VrConfig, tuning: &VrTuning) -> f64 {
        if self.player.is_none() {
            return 0.0;
        }
        let standard = f64::from(horizon_xr::math::EYE_HEIGHT);
        let offset = if config.comfort.mode.is_seated() {
            let height = f64::from(
                tuning
                    .seated_eye_height
                    .unwrap_or(config.comfort.seated_eye_height),
            );
            standard - height
                + f64::from(tuning.seated_eye_offset_m)
                + f64::from(tuning.eye_offset_m)
        } else {
            let height = f64::from(
                tuning
                    .standing_eye_height
                    .unwrap_or(config.comfort.standing_eye_height),
            );
            standard - height + f64::from(tuning.eye_offset_m)
        };
        if offset.is_finite() {
            offset.clamp(-1.5, 1.5)
        } else {
            0.0
        }
    }

    /// Select a hotbar slot from the wrist UI laser (0..8). Queued through the same
    /// `handleKeybinds` hotbar press queue as the number keys, so vanilla selection and
    /// server sync stay authoritative.
    pub(super) fn vr_select_hotbar(&mut self, slot: usize) {
        if slot < 9 && !self.spectator() {
            self.hotbar_presses.push(slot);
        }
    }

    /// Teleport the player to the block surface under the controller aim ray (Y button).
    pub(super) fn vr_teleport_aim(&mut self, max_distance: f32) {
        if self.sleeping.is_some()
            || self.riding.is_some()
            || !max_distance.is_finite()
            || max_distance <= 0.0
        {
            return;
        }
        let Some((origin, dir)) = self.aim() else {
            return;
        };
        let Some(hit) = self.clip_ray(origin, dir, f64::from(max_distance)) else {
            return;
        };
        let destination = if hit.face == [0, 1, 0] {
            // Top face: stand on the centre of the hit block.
            [
                f64::from(hit.pos[0]) + 0.5,
                f64::from(hit.pos[1]) + 1.0 + 1.0e-3,
                f64::from(hit.pos[2]) + 0.5,
            ]
        } else {
            // Side/ceiling face: step just outside the hit surface and settle by gravity.
            let mut point = hit.point;
            for axis in 0..3 {
                point[axis] += f64::from(hit.face[axis]) * 0.55;
            }
            point[1] = f64::from(hit.pos[1]) + 1.0 + 1.0e-3;
            point
        };
        if destination.iter().all(|value| value.is_finite()) {
            self.vr_teleport_to(destination);
        }
    }

    /// Route one synthetic VR key through the same filters, screen/modal arms, hooks and
    /// post-event title settling as a real keyboard event (minus the winit `KeyEvent` fields VR
    /// never carries: no text/repeat).
    pub(super) fn vr_synthetic_key_input(
        &mut self,
        event_loop: &dyn EventLoopCtl,
        origin: input_trace::InputOrigin,
        key: KeyCode,
        pressed: bool,
    ) {
        self.vr_synthetic_input(event_loop, origin, key, pressed, false);
    }

    /// Route one synthetic VR gameplay action through the same screens/hooks as a keyboard
    /// event, but dispatch its vanilla default key directly (`mapped_key` with the mapping's
    /// default key) and never insert it into `physical_keys`/modifiers. This is what keeps VR
    /// movement/jump/inventory/drop working after the player rebinds their keys, and keeps
    /// synthetic sneak/sprint from looking like physical Shift/Control to mods or screens.
    pub(super) fn vr_synthetic_action_input(
        &mut self,
        event_loop: &dyn EventLoopCtl,
        origin: input_trace::InputOrigin,
        key: KeyCode,
        pressed: bool,
    ) {
        self.vr_synthetic_input(event_loop, origin, key, pressed, true);
    }

    fn vr_synthetic_input(
        &mut self,
        event_loop: &dyn EventLoopCtl,
        origin: input_trace::InputOrigin,
        key: KeyCode,
        pressed: bool,
        action_default: bool,
    ) {
        // The adapter labels its input Agent (like the control socket), while the clipboard is
        // available to mod key/screen hooks exactly as for a real key event.
        let _ = origin;
        // As the window path captures modifiers before handling, the hook sees the state
        // before this event (e.g. Shift's own press hook is sent without Shift yet).
        let modifiers = super::key_codes::glfw_modifiers(self.modifiers);
        let result = self.with_user_input(true, |game| {
            let result =
                game.vr_synthetic_key_input_inner(event_loop, key, pressed, action_default);
            // `handle_window_event_as` settles the title after every event, including early
            // returns from the screen arms.
            game.settle_title_mode();
            result
        });
        let action = if pressed {
            mod_api::KeyAction::Press
        } else {
            mod_api::KeyAction::Release
        };
        let raw_code =
            horizon_client::keybinds::raw_key_code(winit::keyboard::PhysicalKey::Code(key));
        self.dispatch_key_notifications(Some(key), None, raw_code, action, modifiers);
        if let Err(error) = result {
            self.error = Some(error);
            self.exit_on_error(event_loop);
        }
    }

    fn vr_synthetic_key_input_inner(
        &mut self,
        event_loop: &dyn EventLoopCtl,
        key: KeyCode,
        pressed: bool,
        action_default: bool,
    ) -> Result<()> {
        // The physical key state is updated before the inner guards, as
        // `handle_window_event_as` does before `handle_window_event_inner`. Action defaults
        // bypass it: they are game actions, not the player's physical keyboard.
        if pressed {
            if !action_default {
                self.physical_keys.insert(key);
            }
            self.last_input = Instant::now();
        } else if !action_default {
            self.physical_keys.remove(&key);
        }
        // Android's winit sends no ModifiersChanged: the held keys make them, as in Game.
        #[cfg(target_os = "android")]
        if !action_default {
            self.update_modifiers(horizon_client::input_mode::held_modifiers(
                &self.physical_keys,
            ));
        }
        #[cfg(not(target_os = "android"))]
        let _ = event_loop;
        // Loading/pack-reload/save guards mirror `handle_window_event_inner`: Escape cancels
        // a pending world entry and all other keys are ignored while a transition runs.
        if self.pending_entry.is_some() {
            if pressed && key == KeyCode::Escape {
                self.pending_entry = None;
                self.perf.cancel_world_opening();
            }
            return Ok(());
        }
        if self.integrated_starting.is_some()
            || self.pack_reload.is_some()
            || self.pending_save.is_some()
        {
            return Ok(());
        }
        super::narrator::narrate_key(&mut self.narration, key, pressed);
        if pressed && self.screen_key_pressed(key, false) {
            return Ok(());
        }
        if pressed && self.key_focus_key(event_loop, key) {
            self.screen_chars_typed(None);
            return Ok(());
        }
        if !pressed {
            if self.screen_key_released(key) {
                self.keys.remove(&key);
                if action_default {
                    self.mapped_key(key, false, false, key, Source::Pad)?;
                } else {
                    self.mapped_key_event(key, false, false)?;
                }
                return Ok(());
            }
            if self.screen == Screen::Options {
                self.ui.options.modifiers = self.modifiers().bits;
                let events = self.ui.options.key_released(&mut self.settings, key);
                self.handle_option_events(events)?;
            }
        }
        // Modal/screen arms in `handle_window_event_inner` order.
        if self.screen == Screen::Dead && self.ui.death_confirm.is_some() {
            if pressed
                && key == KeyCode::Escape
                && self
                    .ui
                    .death_confirm
                    .is_some_and(|t| t.elapsed().as_millis() >= 1000)
            {
                self.death_confirm_answer(false)?;
            }
            return Ok(());
        }
        if self.command_prompt.is_some() {
            if pressed {
                self.command_prompt_key(key);
            }
            return Ok(());
        }
        if self.link_prompt.is_some() {
            if pressed {
                match key {
                    KeyCode::Escape => self.answer_link_prompt(false),
                    KeyCode::Enter | KeyCode::NumpadEnter => self.answer_link_prompt(true),
                    _ => {}
                }
            }
            return Ok(());
        }
        if self.code_of_conduct.is_some() {
            // CodeOfConductScreen.shouldCloseOnEsc is false: Escape must not dismiss it,
            // while VR confirm (A/RT -> Enter) acknowledges the text.
            if pressed && matches!(key, KeyCode::Enter | KeyCode::NumpadEnter) {
                self.answer_code_of_conduct(true)?;
            }
            return Ok(());
        }
        if self.server_packs.prompt.is_some() {
            if pressed {
                match key {
                    KeyCode::Escape => self.answer_pack_prompt(false)?,
                    KeyCode::Enter | KeyCode::NumpadEnter => self.answer_pack_prompt(true)?,
                    _ => {}
                }
            }
            return Ok(());
        }
        if self.dialog_open() {
            if pressed {
                self.dialog_key(key, None, None)?;
            }
            return Ok(());
        }
        if self.screen == Screen::Chat && self.title.is_none() {
            if pressed {
                self.keys.insert(key);
                self.chat_key_code(key, None);
            } else {
                self.keys.remove(&key);
            }
            return Ok(());
        }
        if self.sign_edit.is_some() {
            if pressed {
                self.sign_input(Some(key), None);
            }
            return Ok(());
        }
        if self.book.is_some() {
            if pressed {
                self.book_input(Some(key), None);
            }
            return Ok(());
        }
        if pressed
            && self.screen == Screen::Creative
            && self.creative_screen.tab().search
            && !self.mod_browser_typing()
            && key != KeyCode::Escape
        {
            if self.search_tab_hotbar_key(key) {
                return Ok(());
            }
            let before = self.creative_screen.search.value.clone();
            let (ctrl, shift) = (self.has_control_down(), self.has_shift_down());
            if self.creative_screen.search.key(key, ctrl, shift) {
                if self.creative_screen.search.value != before {
                    self.creative_screen.scroll = 0.0;
                }
            } else {
                self.creative_search_edit(None);
            }
            return Ok(());
        }
        if pressed && self.recipe_search_focused() && key != KeyCode::Escape {
            self.recipe_key_code(key);
            return Ok(());
        }
        if pressed && self.mod_browser_typing() && key != KeyCode::Escape {
            self.mod_browser_key_code(key);
            return Ok(());
        }
        if pressed && self.station_typing() && key != KeyCode::Escape {
            if !self.station_key(key) {
                let backspace = key == KeyCode::Backspace;
                self.station_text(None, backspace);
            }
            return Ok(());
        }
        if self.screen == Screen::WorldOptions && key != KeyCode::Escape {
            if pressed {
                self.world_options_key_code(key, None, None);
            }
            return Ok(());
        }
        if self.screen == Screen::Win {
            self.win_key_code(key, pressed)?;
            return Ok(());
        }
        if pressed && self.screen.takes_presses() {
            match self.screen {
                Screen::Social => self.social_key_code(key),
                Screen::CommandBlock => self.command_block_key_code(key, None, None),
                Screen::DebugOptions => self.debug_options_key_code(key),
                Screen::BlockEditor => self.block_editor_key_code(key, None, None),
                _ => {}
            }
            return Ok(());
        }
        if pressed && self.screen == Screen::Options {
            self.options_key(key, None)?;
            return Ok(());
        }
        if pressed && self.screen == Screen::Paused && self.pause_menu && key != KeyCode::Escape {
            self.native_panel_key_event(key, true, false);
            self.pause_key(key)?;
            return Ok(());
        }
        if pressed && self.screen == Screen::Dead {
            self.native_panel_key_event(key, true, false);
            self.death_key(key)?;
            return Ok(());
        }
        if self.title_input_active() {
            if pressed {
                let ctrl = self.has_control_down_with_quirk();
                let shift = self.has_shift_down();
                if let Some(sound) = self
                    .title
                    .as_mut()
                    .and_then(|t| t.tab_bar_key(key, ctrl, shift))
                {
                    if sound {
                        self.audio.play_button_click();
                    }
                    return Ok(());
                }
                let (w, h) = self.gui_size();
                match key {
                    KeyCode::Enter | KeyCode::NumpadEnter => {
                        let (action, sound) = self
                            .title
                            .as_mut()
                            .map_or((Action::None, false), |t| t.confirm_key_size((w, h)));
                        self.save_title_options();
                        if sound {
                            self.audio.play_button_click();
                        }
                        self.title_action(event_loop, action)?;
                    }
                    KeyCode::Space
                        if self.title.as_mut().is_some_and(|t| {
                            !t.has_caret_field() && (t.list_focused() || t.focused_button.is_some())
                        }) =>
                    {
                        let (action, sound) = self
                            .title
                            .as_mut()
                            .map_or((Action::None, false), |t| t.confirm_key_size((w, h)));
                        self.save_title_options();
                        if sound {
                            self.audio.play_button_click();
                        }
                        self.title_action(event_loop, action)?;
                    }
                    KeyCode::Backspace
                    | KeyCode::Delete
                    | KeyCode::ArrowLeft
                    | KeyCode::ArrowRight
                    | KeyCode::Home
                    | KeyCode::End
                        if self.title.as_mut().is_some_and(|t| t.has_caret_field()) =>
                    {
                        if let Some(title) = self.title.as_mut() {
                            title.field_key(key, ctrl, shift);
                        }
                    }
                    KeyCode::ArrowLeft
                    | KeyCode::ArrowRight
                    | KeyCode::ArrowUp
                    | KeyCode::ArrowDown => {
                        if let Some(title) = self.title.as_mut() {
                            title.arrow_key(key, (w, h), shift);
                        }
                    }
                    KeyCode::Backspace => self.title_edit(None, true),
                    KeyCode::Tab => {
                        if let Some(title) = self.title.as_mut() {
                            title.tab_dir(shift, (w, h));
                        }
                    }
                    KeyCode::Escape => {
                        if let Some(title) = self.title.as_mut() {
                            title.escape();
                        }
                        self.reopen_data_packs(event_loop)?;
                        self.save_title_options();
                    }
                    KeyCode::F5 => {
                        if let Some(title) = self.title.as_mut() {
                            title.refresh_servers();
                        }
                    }
                    _ => self.title_edit(None, false),
                }
            }
            return Ok(());
        }
        if self.key_press_canceled(key, pressed, false) {
            return Ok(());
        }
        self.native_panel_key_event(key, pressed, false);
        if pressed
            && self.screen == Screen::Inventory
            && (self.merchant_key(key) || self.recipe_book_key(key))
        {
            return Ok(());
        }
        if self.screen_key_post(key, pressed, false) {
            return Ok(());
        }
        if action_default {
            self.mapped_key(key, pressed, false, key, Source::Pad)
        } else {
            self.mapped_key_event(key, pressed, false)
        }
    }

    /// Drive the game's sneak (`SNEAK`) or sprint (`SPRINT`) toggle mapping from VR without
    /// inserting a physical Shift/Control key. `toggle_option` is true only for a mapping
    /// whose latch the game owns (sneak with `toggle_crouch` on): a press flips it and a
    /// release leaves the user's toggle latched, exactly like `ToggleKeyMapping`. Otherwise
    /// the VR state already holds the desired state (raw hold or its own toggle latch), so
    /// the mapping follows `down` coherently. `Source::Pad` marks the logical key as a
    /// controller hold so `heal_hold_latches` does not clear it when no physical modifier is
    /// down.
    pub(super) fn vr_set_toggle_control(&mut self, slot: usize, down: bool, toggle_option: bool) {
        let key = [KeyCode::ShiftLeft, KeyCode::ControlLeft][slot];
        if toggle_option {
            if !down {
                return;
            }
            self.toggles.0[slot].set_down(true, true);
            self.sync_toggle(slot);
            if self.keys.raw(&key) {
                self.keys.press(key, Source::Pad);
            }
            return;
        }
        if down {
            self.toggles.0[slot].set_down(true, false);
            self.sync_toggle(slot);
            if self.keys.raw(&key) {
                self.keys.press(key, Source::Pad);
            }
        } else {
            self.toggles.0[slot].set_down(false, false);
            self.sync_toggle(slot);
            self.keys.release(&key, Source::Pad);
        }
    }

    /// Route VR RT/LT to the vanilla attack/use mouse mappings directly (bypassing mouse
    /// button rebinding and the pointer-grab click path). Mirrors the controller's
    /// `Route::Mouse` handling: play-state `extras_mouse` plus `mouse_mapping`, which keeps
    /// the user's `toggle_attack`/`toggle_use` options and the normal click queues.
    pub(super) fn vr_action_mouse(
        &mut self,
        event_loop: &dyn EventLoopCtl,
        button: MouseButton,
        down: bool,
    ) {
        let result = self.with_user_input(true, |game| {
            let playing = game.title.is_none() && game.screen == Screen::Playing;
            if playing
                && matches!(button, MouseButton::Left | MouseButton::Right)
                && (down || !game.mouse_mapping_held_elsewhere(button, Source::Pad))
            {
                game.extras_mouse(button, down);
            }
            if !down || playing {
                game.mouse_mapping(button, down, Source::Pad)?;
            }
            Ok(())
        });
        if let Err(error) = result {
            self.error = Some(error);
            self.exit_on_error(event_loop);
        }
    }

    /// Pause and save the VR world when Android pauses/stops the activity (the windowless
    /// equivalent of `ApplicationHandler::suspended`).
    pub(super) fn vr_pause_for_background(&mut self) {
        crate::diagnostics::heartbeat("suspended", || serde_json::json!({}));
        crate::diagnostics::request_flush();
        if let Some(renderer) = &mut self.renderer {
            // A VR renderer has no window surface to lose: only save its pipeline cache and
            // keep it live for OpenXR.
            renderer.save_pipeline_cache();
        }
        self.audio.suspend_output();
        self.touch_release_all();
        self.save_for_background();
    }

    /// Resume audio and world activity when Android resumes the VR activity.
    pub(super) fn vr_resume_from_background(&mut self) {
        self.audio.resume_output();
        self.saved_for_background = false;
        // Do not feed the paused interval into the next frame's clock advance.
        self.previous = Instant::now();
        // `save_for_background` paused the integrated server while out of sight; restore the
        // normal per-frame pause state immediately instead of waiting for a rendered frame.
        if let Some(server) = &self.integrated {
            server.set_paused(self.pause);
        }
    }

    /// The XR session became unfocused (`VISIBLE`) or frames are being skipped: freeze the
    /// world and silence audio without saving (full background saves still come from the
    /// Android Pause/Stop lifecycle path). `vr_render_frozen` keeps presenting the last frame.
    pub(super) fn vr_focus_lost(&mut self) {
        self.audio.suspend_output();
        if let Some(server) = &self.integrated {
            server.set_paused(true);
        }
    }

    /// The XR session came back to `FOCUSED`: undo `vr_focus_lost` and clear the elapsed time
    /// so the frozen interval is not fed into the next tick or look update.
    pub(super) fn vr_focus_gained(&mut self) {
        self.audio.resume_output();
        self.saved_for_background = false;
        self.previous = Instant::now();
        if let Some(server) = &self.integrated {
            server.set_paused(self.pause);
        }
    }

    /// Draw one frozen XR frame while the session is `VISIBLE` (unfocused): render the world,
    /// HUD and screens without running `idle`'s world tick, pads, controls or audio update.
    pub(super) fn vr_render_frozen(&mut self, _event_loop: &dyn EventLoopCtl) -> Result<()> {
        self.render_and_flip(Duration::ZERO)?;
        Ok(())
    }

    /// Align the game camera/player look with the XR head orientation. Horizon's pitch is
    /// positive looking down; the rig already negates the horizon pitch.
    pub(super) fn set_vr_look(&mut self, yaw: f32, pitch: f32) {
        if !yaw.is_finite() || !pitch.is_finite() {
            return;
        }
        self.yaw = yaw;
        self.pitch = pitch.clamp(-90.0, 90.0);
        self.view.set_rotation(self.yaw, self.pitch);
        if let Some(player) = self.player.as_mut() {
            player.yaw = self.yaw;
            player.pitch = self.pitch;
        }
        // VR: the character turns with the view immediately (body, shoulders and the third
        // person model must not lag a 45 degree turn behind the head).
        if let Some(m) = self.player_model.as_mut() {
            m.yaw = self.yaw;
            m.previous_yaw = self.yaw;
            m.body_yaw = self.yaw;
            m.previous_body_yaw = self.yaw;
            m.head_yaw = self.yaw;
            m.previous_head_yaw = self.yaw;
            m.head_pitch = self.pitch;
            m.previous_head_pitch = self.pitch;
        }
    }

    /// Whether gameplay input may act (in a world and not on a loading/pause/save screen).
    ///
    /// A book, sign editor, server pack/link/command prompt, dialog or Code of Conduct drawn
    /// over `Screen::Playing` is a menu: they keep the screen at `Playing`, so without
    /// `!screen_over_playing()` VR gameplay controls would act behind them and no confirm/back
    /// taps reached the prompt. Cursor/spatial UI for inventories, slots and the on-screen
    /// keyboard remains pending (T3b); this path only bridges keyboard/menu confirm/back.
    pub(super) fn vr_playing(&self) -> bool {
        self.title.is_none()
            && self.screen == Screen::Playing
            && self.pending_entry.is_none()
            && self.integrated_starting.is_none()
            && self.pending_save.is_none()
            && !self.screen_over_playing()
    }
}
