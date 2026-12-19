//! VR camera rig and per-eye Starling views.
//!
//! Conventions:
//! * OpenXR stage space is right-handed, `+Y` up, `-Z` forward, in metres.
//! * Minecraft/Starling world space is right-handed with one block per metre; game yaw is
//!   `0` looking along `+Z` and increases turning right (toward `-X`).
//! * The rig is [`StageWorld`]: stage -> world is `world_from_stage(rig_yaw, translation)`.
//!   The head in world space is `world_from_stage * stage_from_head`.
//! * Starling draws camera-relative geometry: `Frame::camera` is the world point geometry
//!   offsets are measured from, so a `View::view` maps `world - camera` into eye space:
//!   `view = inverse(world_from_eye) * translate(camera_world)`.
//! * Starling's camera pitch is positive looking **down**; [`horizon_xr::math::look_yaw_pitch`]
//!   returns pitch positive looking **up**, so the game pitch is its negation.
//!
//! The view/projection pair is built here from `horizon_xr::math` (`eye_view` and
//! `asymmetric_projection`), the same matrices `horizon-xr-gpu`'s
//! `starling_eye_matrices` wraps and `Renderer::render_eye_to_view` expects. The pure
//! camera module stays available on the host without the OpenXR/wgpu bridge; only the
//! Android runtime links `horizon-xr-gpu`.

use glam::{DQuat, DVec3, Mat4, Quat, Vec3};
use horizon_xr::input::{VrInputFrame, look_axes, snap_requested};
use horizon_xr::math::{
    Fov, Pose, StageWorld, asymmetric_projection, eye_view, look_yaw_pitch, smooth_turn,
    world_from_stage,
};
use horizon_xr::{SnapTurnState, VrConfig};

/// Starling-compatible view and projection matrices for one OpenXR eye:
/// `eye_from_stage = inverse(stage_from_eye)` and the asymmetric reversed-Z projection.
pub fn starling_eye_matrices(pose: Pose, fov: Fov, near: f32, far: f32) -> (Mat4, Mat4) {
    (eye_view(pose), asymmetric_projection(fov, near, far))
}

/// Vertical FOV degrees whose symmetric screen frustum covers the asymmetric eye extents
/// (half tangents of the horizontal and vertical FOV) and the eye image's aspect ratio, with a
/// safety margin so conservative culling never clips what either eye can see.
pub fn conservative_fov_degrees(half_tangent_h: f32, half_tangent_v: f32, aspect: f32) -> f32 {
    if !half_tangent_h.is_finite() || !half_tangent_v.is_finite() {
        return 90.0;
    }
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        1.0
    };
    let horizontal_as_vertical = half_tangent_h.max(0.0) / aspect;
    let tan_half_v = half_tangent_v.max(horizontal_as_vertical).max(0.01) * 1.10;
    (2.0 * tan_half_v.atan()).to_degrees().clamp(1.0, 179.0)
}

/// The FOV degrees used for culling and particles on this frame: the conservative VR culling
/// FOV when a VR frame is active (and not a title frame), else the real camera FOV. Kept apart
/// from the real `Frame::fov_degrees` so native camera/mod/Polytone projections keep the real
/// value.
pub fn effective_culling_fov_degrees(
    fov_degrees: f32,
    title: bool,
    vr_culling_fov: Option<f32>,
) -> f32 {
    if title {
        fov_degrees
    } else {
        vr_culling_fov.unwrap_or(fov_degrees)
    }
}

/// Near plane used for the VR eye views, in metres (Starling's `NEAR_PLANE`).
pub const NEAR_PLANE: f32 = 0.05;

/// One eye's Starling view matrices plus the fields of `gfx::View`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeView {
    /// Camera-relative world to eye.
    pub view: Mat4,
    /// Reversed-Z asymmetric perspective (near at depth 1, far at 0).
    pub projection: Mat4,
    /// Width over height of this eye's image (from the OpenXR FOV tangents).
    pub aspect: f32,
    /// Vertical tangent half-scale (`(tan(up) - tan(down)) / 2`) for shaders.
    pub tan_half_fov: f32,
}

/// The VR stage placement and the last tracked head pose in world space.
#[derive(Clone, Copy, Debug)]
pub struct VrRig {
    /// Game yaw of the rig/stage in radians (turns with the right stick).
    pub rig_yaw: f32,
    /// Stage origin in world blocks/metres (kept in f64 so large worlds do not lose
    /// precision when the rig follows the player).
    pub translation: DVec3,
    /// Snap-turn step in degrees (`VrConfig::comfort.snap_turn_degrees`).
    pub snap_yaw_degrees: f32,
    /// Right-stick snap-turn hysteresis.
    snap: SnapTurnState,
    /// Head (`stage_from_head`) pose in world space, from [`Self::update_head`].
    pub head_world: Pose,
    /// Game yaw extracted from the head orientation, radians (positive right).
    pub game_yaw: f32,
    /// Game pitch extracted from the head orientation, radians (positive up).
    pub game_pitch: f32,
}

impl VrRig {
    pub fn from_config(config: &VrConfig) -> Self {
        Self {
            rig_yaw: 0.0,
            translation: DVec3::ZERO,
            snap_yaw_degrees: config.comfort.snap_turn_degrees,
            snap: SnapTurnState::new(),
            head_world: Pose::IDENTITY,
            game_yaw: 0.0,
            game_pitch: 0.0,
        }
    }

    /// The current stage-to-world placement (f32 view for the pure `horizon_xr` helpers).
    pub fn stage_world(&self) -> StageWorld {
        StageWorld::from_yaw_translation(
            self.rig_yaw,
            self.translation.as_vec3(),
            self.snap_yaw_degrees,
        )
    }

    /// Place the stage so that `stage_from_head` is at `camera_world` in the game world.
    ///
    /// The game camera (`Frame::camera`) follows the player through movement and ticks;
    /// keeping the rig anchored to it means the stage is never left at `(0, 0, 0)` and
    /// `W^-1(camera)` stays near the head, which keeps the per-eye views precise far from
    /// the origin. All of this is computed in f64.
    pub fn place_head_at(&mut self, stage_from_head: Pose, camera_world: DVec3) {
        if !camera_world.is_finite() {
            return;
        }
        // world_from_stage orientation is R_y(PI - rig_yaw).
        let rotation = DQuat::from_rotation_y(std::f64::consts::PI - f64::from(self.rig_yaw));
        let head = DVec3::new(
            f64::from(stage_from_head.position.x),
            f64::from(stage_from_head.position.y),
            f64::from(stage_from_head.position.z),
        );
        self.translation = camera_world - rotation * head;
    }

    /// Apply the rig's turn input (the stick(s) bound to `Turn`, right stick by default) for
    /// one frame.
    ///
    /// The turn axis comes from [`horizon_xr::input::look_axes`], so rebinding the stick or
    /// `Turn` in `vr.json` works the same as the default. Snap turn uses the configured
    /// hysteresis (`snap_turn_threshold` / `snap_turn_release`) and step; smooth turn integrates
    /// `smooth_turn_speed_deg_s * dt`. The turn rotates the stage about its origin for now:
    /// pivoting around the head (so a snap turn never moves the player) and locomotion with the
    /// left stick are T2.
    pub fn apply_input(&mut self, frame: &VrInputFrame, config: &VrConfig, dt: f32) {
        // `look_axes` already applies the radial deadzone and rescales the deflection to 0..=1.
        let x = look_axes(&config.input, frame)[0];
        if config.comfort.smooth_turn {
            let delta = smooth_turn(
                x,
                0.0,
                config.comfort.smooth_turn_speed_deg_s.to_radians(),
                dt,
            );
            if delta != 0.0 {
                self.turn(delta);
            }
        } else if let Some(direction) = snap_requested(
            &mut self.snap,
            x,
            config.comfort.snap_turn_threshold,
            config.comfort.snap_turn_release,
        ) {
            self.turn(direction * self.snap_yaw_degrees.to_radians());
        }
    }

    /// Rotate the stage by `delta_radians` of game yaw (positive = turn right).
    pub fn turn(&mut self, delta_radians: f32) {
        if delta_radians.is_finite() {
            self.rig_yaw = (self.rig_yaw + delta_radians).rem_euclid(std::f32::consts::TAU);
        }
    }

    /// Re-arm the snap-turn hysteresis (focus loss / skipped frames).
    pub fn reset_turn_latch(&mut self) {
        self.snap = SnapTurnState::new();
    }

    /// Record the head (`stage_from_head`) pose and derive the game yaw/pitch.
    pub fn update_head(&mut self, stage_from_head: Pose) {
        let stage = self.stage_world();
        let head_world = stage.head_pose_in_world(stage_from_head);
        // The orientation does not depend on the translation: compose the pure rotations
        // so large world coordinates cannot perturb yaw/pitch through f32 rounding.
        let orientation = stage.world_from_stage.orientation * stage_from_head.orientation;
        let (yaw, pitch) = look_yaw_pitch(orientation);
        self.head_world = head_world;
        self.game_yaw = yaw;
        self.game_pitch = pitch;
    }

    /// Game camera yaw in degrees for `Frame::yaw`.
    pub fn starling_yaw_degrees(&self) -> f32 {
        self.game_yaw.to_degrees()
    }

    /// Game camera pitch in degrees for `Frame::pitch` (positive looking down, so the
    /// horizon pitch positive up is negated).
    pub fn starling_pitch_degrees(&self) -> f32 {
        -self.game_pitch.to_degrees()
    }

    /// Build one eye's Starling view.
    ///
    /// `stage_from_eye` is the OpenXR eye pose (`EyeFrame::pose`), `camera_world` the world
    /// position of `Frame::camera` (camera-relative geometry origin). The result maps
    /// `world - camera_world` to eye space, so world geometry stays accurate far from the
    /// origin.
    pub fn eye_view(
        &self,
        stage_from_eye: Pose,
        fov: Fov,
        near: f32,
        far: f32,
        camera_world: DVec3,
    ) -> EyeView {
        let (eye_from_stage, projection) = starling_eye_matrices(stage_from_eye, fov, near, far);
        // C_stage = W^-1(C) = R_world^-1 * (C - translation), subtracted and rotated in f64.
        let rotation_inverse =
            DQuat::from_rotation_y(f64::from(self.rig_yaw) - std::f64::consts::PI);
        let c_stage = rotation_inverse * (camera_world - self.translation);
        let c_stage = Vec3::new(c_stage.x as f32, c_stage.y as f32, c_stage.z as f32);
        let rotation_inverse_f32 = Quat::from_rotation_y(self.rig_yaw - std::f32::consts::PI);
        let view = eye_from_stage
            * Mat4::from_translation(c_stage)
            * Mat4::from_quat(rotation_inverse_f32);
        let tan_left = fov.angle_left.tan();
        let tan_right = fov.angle_right.tan();
        let tan_up = fov.angle_up.tan();
        let tan_down = fov.angle_down.tan();
        let horizontal = tan_right - tan_left;
        let vertical = tan_up - tan_down;
        let (aspect, tan_half_fov) =
            if horizontal.is_finite() && vertical.is_finite() && horizontal > 0.0 && vertical > 0.0
            {
                (horizontal / vertical, vertical * 0.5)
            } else {
                (1.0, 1.0)
            };
        EyeView {
            view,
            projection,
            aspect,
            tan_half_fov,
        }
    }
}

/// World placement of a stage whose head pose is `stage_from_head`: the world position of the
/// head and its world orientation, used as `Frame::camera` and for camera yaw/pitch.
pub fn head_world(camera_world: Vec3, yaw_radians: f32) -> Pose {
    head_world_of(world_from_stage(yaw_radians, camera_world), Pose::IDENTITY)
}

fn head_world_of(stage: Pose, stage_from_head: Pose) -> Pose {
    stage * stage_from_head
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Quat, Vec3};
    use horizon_xr::GameAction;

    fn assert_vec_close(a: Vec3, b: Vec3, what: &str) {
        assert!((a - b).length() < 1e-4, "{what}: {a:?} != {b:?}");
    }

    fn assert_dvec_close(a: DVec3, b: DVec3, what: &str) {
        assert!((a - b).length() < 1e-6, "{what}: {a:?} != {b:?}");
    }

    fn assert_mat_close(a: Mat4, b: Mat4, what: &str) {
        for (index, (x, y)) in a
            .to_cols_array()
            .into_iter()
            .zip(b.to_cols_array())
            .enumerate()
        {
            assert!((x - y).abs() < 1e-4, "{what}[{index}]: {x} != {y}");
        }
    }

    #[test]
    fn game_pitch_is_negated_for_starling() {
        let config = VrConfig::default();
        let mut rig = VrRig::from_config(&config);
        // Identity OpenXR head in a yaw-0 rig faces game +Z (game yaw 0, pitch 0).
        rig.update_head(Pose::new(Vec3::new(0.0, 1.6, 0.0), Quat::IDENTITY));
        assert!(rig.game_yaw.abs() < 1e-5, "yaw {}", rig.game_yaw);
        assert!(rig.game_pitch.abs() < 1e-5, "pitch {}", rig.game_pitch);
        assert!(rig.starling_pitch_degrees().abs() < 1e-4);

        // A head looking 30 degrees up: horizon pitch positive up, Starling pitch negative.
        let stage_up = Quat::from_rotation_x(30f32.to_radians());
        rig.update_head(Pose::new(Vec3::new(0.0, 1.6, 0.0), stage_up));
        assert!(
            (rig.game_pitch.to_degrees() - 30.0).abs() < 1e-3,
            "pitch {}",
            rig.game_pitch.to_degrees()
        );
        assert!(
            (rig.starling_pitch_degrees() + 30.0).abs() < 1e-3,
            "starling pitch {}",
            rig.starling_pitch_degrees()
        );

        // A head looking 20 degrees down is positive in Starling's convention.
        let stage_down = Quat::from_rotation_x(-20f32.to_radians());
        rig.update_head(Pose::new(Vec3::new(0.0, 1.6, 0.0), stage_down));
        assert!(
            (rig.game_pitch.to_degrees() + 20.0).abs() < 1e-3,
            "pitch {}",
            rig.game_pitch.to_degrees()
        );
        assert!(
            (rig.starling_pitch_degrees() - 20.0).abs() < 1e-3,
            "starling pitch {}",
            rig.starling_pitch_degrees()
        );
    }

    #[test]
    fn stereo_views_map_camera_relative_world_points_per_eye() {
        let config = VrConfig::default();
        let mut rig = VrRig::from_config(&config);
        rig.rig_yaw = 35f32.to_radians();
        rig.translation = DVec3::new(10.0, 64.0, -5.0);

        let left = Pose::new(Vec3::new(-0.0315, 1.6, 0.0), Quat::from_rotation_y(-0.15));
        let right = Pose::new(Vec3::new(0.0315, 1.6, 0.0), Quat::from_rotation_y(-0.15));
        rig.update_head(left);
        let camera_world = rig.head_world.position.as_dvec3();
        let fov = Fov::symmetric(90f32.to_radians(), 1.0);
        let left_view = rig.eye_view(left, fov, 0.05, 512.0, camera_world);
        let right_view = rig.eye_view(right, fov, 0.05, 512.0, camera_world);

        // Both views share the projection but differ by the eye's IPD offset.
        assert_eq!(left_view.projection, right_view.projection);
        assert_ne!(left_view.view, right_view.view);

        // For each eye, a camera-relative world point maps to the same eye-space point as
        // inverse(world_from_eye) applied to the world point.
        for (eye_pose, eye_view) in [(left, left_view), (right, right_view)] {
            let world_from_eye = rig.stage_world().head_pose_in_world(eye_pose);
            let eye_from_world = horizon_xr::math::eye_view(world_from_eye);
            for relative in [
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(0.25, -0.1, -2.0),
                Vec3::new(-1.0, 0.5, 4.0),
            ] {
                let world = relative + camera_world.as_vec3();
                let got = eye_view.view.transform_point3(relative);
                let expected = eye_from_world.transform_point3(world);
                assert_vec_close(got, expected, "eye-space point");
            }
        }
    }

    #[test]
    fn snap_and_smooth_turn_rotate_the_rig() {
        let mut config = VrConfig::default();
        let step = config.comfort.snap_turn_degrees;
        let mut rig = VrRig::from_config(&config);
        let push = VrInputFrame {
            right_stick: [1.0, 0.0],
            ..Default::default()
        };
        rig.apply_input(&push, &config, 1.0 / 72.0);
        assert!(
            (rig.rig_yaw.to_degrees() - step).abs() < 1e-3,
            "snap yaw {}",
            rig.rig_yaw.to_degrees()
        );
        // Holding the stick does not repeat the snap until it is released.
        rig.apply_input(&push, &config, 1.0 / 72.0);
        assert!((rig.rig_yaw.to_degrees() - step).abs() < 1e-3);

        config.comfort.smooth_turn = true;
        config.comfort.smooth_turn_speed_deg_s = 90.0;
        let mut smooth = VrRig::from_config(&config);
        smooth.apply_input(&push, &config, 0.5);
        assert!(
            (smooth.rig_yaw.to_degrees() - 45.0).abs() < 1e-2,
            "smooth yaw {}",
            smooth.rig_yaw.to_degrees()
        );
    }

    #[test]
    fn turn_follows_the_bound_look_axes() {
        let mut config = VrConfig::default();
        let frame = VrInputFrame {
            left_stick: [1.0, 0.0],
            right_stick: [1.0, 0.0],
            ..Default::default()
        };
        // With Turn unbound, a deflected right stick does nothing.
        config.input.bindings.right_stick = None;
        let mut rig = VrRig::from_config(&config);
        rig.apply_input(&frame, &config, 1.0 / 72.0);
        assert_eq!(rig.rig_yaw, 0.0);

        // Rebinding Turn to the left stick (and Move to the right) turns from the left x axis.
        config.input.bindings.left_stick = Some(GameAction::Turn);
        config.input.bindings.right_stick = Some(GameAction::Move);
        let step = config.comfort.snap_turn_degrees;
        let mut rig = VrRig::from_config(&config);
        rig.apply_input(
            &VrInputFrame {
                left_stick: [1.0, 0.0],
                right_stick: [0.0, 0.0],
                ..Default::default()
            },
            &config,
            1.0 / 72.0,
        );
        assert!(
            (rig.rig_yaw.to_degrees() - step).abs() < 1e-3,
            "rebound snap yaw {}",
            rig.rig_yaw.to_degrees()
        );
        // Snap hysteresis still needs the stick to return to centre before another step.
        rig.apply_input(
            &VrInputFrame {
                left_stick: [1.0, 0.0],
                ..Default::default()
            },
            &config,
            1.0 / 72.0,
        );
        assert!((rig.rig_yaw.to_degrees() - step).abs() < 1e-3);
        rig.apply_input(&VrInputFrame::default(), &config, 1.0 / 72.0);
        rig.apply_input(
            &VrInputFrame {
                left_stick: [1.0, 0.0],
                ..Default::default()
            },
            &config,
            1.0 / 72.0,
        );
        assert!((rig.rig_yaw.to_degrees() - 2.0 * step).abs() < 1e-3);

        config.comfort.smooth_turn = true;
        config.comfort.smooth_turn_speed_deg_s = 90.0;
        let mut smooth = VrRig::from_config(&config);
        smooth.apply_input(
            &VrInputFrame {
                left_stick: [1.0, 0.0],
                ..Default::default()
            },
            &config,
            0.5,
        );
        assert!(
            (smooth.rig_yaw.to_degrees() - 45.0).abs() < 1e-2,
            "rebound smooth yaw {}",
            smooth.rig_yaw.to_degrees()
        );
    }

    #[test]
    fn smooth_turn_uses_the_rescaled_look_axis_once() {
        let mut config = VrConfig::default();
        config.input.deadzone = 0.2;
        config.comfort.smooth_turn = true;
        config.comfort.smooth_turn_speed_deg_s = 90.0;
        let mut rig = VrRig::from_config(&config);
        rig.apply_input(
            &VrInputFrame {
                right_stick: [0.6, 0.0],
                ..Default::default()
            },
            &config,
            0.5,
        );
        // 0.6 raw with deadzone 0.2 rescales to 0.5; 0.5 * 90 deg/s * 0.5 s = 22.5 deg.
        assert!(
            (rig.rig_yaw.to_degrees() - 22.5).abs() < 1e-2,
            "smooth yaw {}",
            rig.rig_yaw.to_degrees()
        );
    }

    #[test]
    fn head_world_preserves_stage_placement_and_look_direction() {
        let rig = VrRig {
            rig_yaw: 90f32.to_radians(),
            translation: DVec3::new(3.0, 70.0, -2.0),
            snap_yaw_degrees: 30.0,
            snap: SnapTurnState::new(),
            head_world: Pose::IDENTITY,
            game_yaw: 0.0,
            game_pitch: 0.0,
        };
        // An identity OpenXR head in stage space faces stage -Z.
        let stage_from_head = Pose::new(Vec3::new(0.0, 1.6, 0.0), Quat::IDENTITY);
        let world = rig.stage_world().head_pose_in_world(stage_from_head);
        let (yaw, pitch) = look_yaw_pitch(world.orientation);
        assert!(
            (yaw.to_degrees() - 90.0).abs() < 1e-3,
            "yaw {}",
            yaw.to_degrees()
        );
        assert!(pitch.abs() < 1e-5);
        assert_vec_close(world.position, Vec3::new(3.0, 71.6, -2.0), "head position");

        let helper = head_world(Vec3::new(3.0, 71.6, -2.0), 90f32.to_radians());
        assert_vec_close(helper.position, Vec3::new(3.0, 71.6, -2.0), "helper");
        let projection = rig
            .eye_view(
                stage_from_head,
                Fov::symmetric(70f32.to_radians(), 1.0),
                0.05,
                512.0,
                DVec3::ZERO,
            )
            .projection;
        let expected = horizon_xr::math::asymmetric_projection(
            Fov::symmetric(70f32.to_radians(), 1.0),
            0.05,
            512.0,
        );
        assert_mat_close(projection, expected, "projection");
    }

    #[test]
    fn large_world_camera_keeps_eye_precision_in_f64() {
        let config = VrConfig::default();
        let mut rig = VrRig::from_config(&config);
        rig.rig_yaw = 0.7;
        let head = Pose::new(Vec3::new(0.0, 1.6, 0.0), Quat::from_rotation_y(0.3));
        let camera = DVec3::new(30_000_000.25, 64.0, -30_000_000.75);
        rig.place_head_at(head, camera);
        rig.update_head(head);
        // The stage origin follows the camera in f64: W^-1(C) is exactly the head offset.
        let fov = Fov::symmetric(90f32.to_radians(), 1.0);
        let eye = Pose::new(Vec3::new(-0.0315, 0.0, 0.0), Quat::IDENTITY);
        let view = rig.eye_view(eye, fov, 0.05, 512.0, camera);
        // A point one block in front of the camera maps close to eye space
        // (not shifted by the millions of blocks of world offset).
        let forward = rig.head_world.forward().as_dvec3();
        let rel = (forward * 2.0).as_vec3();
        let got = view.view.transform_point3(rel);
        assert!(got.length() < 10.0, "eye-space point exploded: {got:?}");
        let mut finite = true;
        for v in got.to_array() {
            finite &= v.is_finite();
        }
        assert!(finite);
        // The camera point itself maps to the eye's local offset, not a world-sized translation.
        let origin = view.view.transform_point3(Vec3::ZERO);
        assert!(origin.length() < 10.0, "camera origin offset: {origin:?}");
        // W^-1(camera) equals the head position in stage space, computed in f64.
        let rotation = DQuat::from_rotation_y(std::f64::consts::PI - f64::from(rig.rig_yaw));
        let c_stage = rotation.conjugate() * (camera - rig.translation);
        assert_dvec_close(c_stage, DVec3::new(0.0, 1.6, 0.0), "C_stage");
    }

    #[test]
    fn conservative_fov_covers_both_axes_and_aspect() {
        let aspect = 0.9f32;
        let (half_h, half_v) = (1.15f32, 0.95f32);
        let fov = conservative_fov_degrees(half_h, half_v, aspect);
        assert!(fov > 90.0 && fov < 179.0, "{fov}");
        let tan_half_v = (fov.to_radians() * 0.5).tan();
        assert!(tan_half_v >= half_v, "vertical {tan_half_v} < {half_v}");
        assert!(
            tan_half_v * aspect >= half_h,
            "horizontal {} < {half_h}",
            tan_half_v * aspect
        );
        // A horizontal-heavy field widens the vertical cull on a narrow eye image.
        let wide = conservative_fov_degrees(2.0, 0.5, 0.8);
        let expected = 2.0f32.atan2(0.8).to_degrees() * 2.0;
        assert!(wide >= expected, "{wide} < {expected}");
        assert_eq!(conservative_fov_degrees(f32::NAN, 1.0, 1.0), 90.0);
        assert_eq!(conservative_fov_degrees(1.0, 1.0, 0.0).is_finite(), true);
    }

    #[test]
    fn culling_fov_is_separate_from_the_real_camera_fov() {
        let real = 70.0f32;
        let culling = effective_culling_fov_degrees(real, false, Some(112.0));
        assert_eq!(real, 70.0, "the real FOV must not be overwritten");
        assert_eq!(culling, 112.0);
        assert_eq!(effective_culling_fov_degrees(real, false, None), real);
        assert_eq!(effective_culling_fov_degrees(real, true, Some(112.0)), real);
    }
}
