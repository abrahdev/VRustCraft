//! Minimal title/boot Starling frame for the VR-first driver.
//!
//! T1 draws the boot wordmark and console on the stereo eye targets before the game world
//! loads. It mirrors `game/runtime/loading_window.rs`'s `loading_frame` with no world geometry;
//! when the real loading/`Game` path is wired into the XR driver (T1 handoff/T2), this becomes
//! the frame of a real `Game::render_with` instead.

use glam::{Quat, Vec3};
use horizon_client_render::gfx::Frame;
use horizon_client_render::hud::{Blend, HudBatch};
use horizon_vr_ui::{PanelSpace, Pose as UiPose, StarlingScreen, UiPanel};

/// Pixel size of the flat UI texture rendered into the spatial quad layer. The original
/// 1280x720 target looked best on Quest; higher resolutions and linear filtering made the
/// menus look worse in the headset.
pub const VR_UI_WIDTH: u32 = 1280;
pub const VR_UI_HEIGHT: u32 = 720;
/// Physical size of the head-locked UI quad, in metres (16:9, matching the pixel size).
pub const VR_UI_WIDTH_M: f32 = 1.6;
pub const VR_UI_HEIGHT_M: f32 = 0.9;
/// Distance from the head to the UI quad along head-local `-Z`, in metres.
pub const VR_UI_DISTANCE_M: f32 = 1.5;
/// Physical size of the wrist HUD quad (16:9, same swapchain texture); the cropped HUD band
/// occupies the centred 4:1 strip of that texture, so the visible wrist panel is about
/// 0.36 m x 0.09 m on the left forearm.
pub const VR_UI_WRIST_WIDTH_M: f32 = 0.36;
pub const VR_UI_WRIST_HEIGHT_M: f32 = 0.2025;
/// Destination pixel band inside the UI texture where the wrist HUD is drawn.
pub const VR_WRIST_BAND_PX: [f32; 4] = [0.0, 200.0, 1280.0, 320.0];
/// Physical height of the visible wrist HUD strip, in metres.
pub const VR_UI_WRIST_BAND_HEIGHT_M: f32 = 0.09;
/// Downward offset of the head-locked UI from eye level, in metres.
pub const VR_UI_DOWN_OFFSET_M: f32 = 0.12;
/// Quad centre pose relative to the head: lowered a little so menus sit comfortably
/// below the horizon without looking up.
pub const VR_UI_QUAD_OFFSET: [f32; 3] = [0.0, -VR_UI_DOWN_OFFSET_M, -VR_UI_DISTANCE_M];
/// Quad orientation in `VIEW` space (identity: facing the viewer).
pub const VR_UI_QUAD_ORIENTATION: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Layout of the flat VR UI texture, derived from the current eye-frame HUD batch so the
/// same Starling GUI layout can be drawn into the quad and hit-tested with the laser.
///
/// The eye frame's HUD batch is laid out for the per-eye target size (GUI coordinates and
/// `HudBatch::scale`). The UI texture is fixed at [`VR_UI_WIDTH`] x [`VR_UI_HEIGHT`]
/// (`VR_UI_WIDTH_M` x `VR_UI_HEIGHT_M` metres). This layout uniformly fits the source GUI
/// into the UI texture (letterboxing it), centers it, and describes the physical sub-quad
/// covered by the fitted content so the laser panel covers exactly the drawn UI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VrUiLayout {
    /// Source GUI extent in GUI pixels (`HudBatch::width`/`height`).
    pub source_gui: [f32; 2],
    /// Source physical pixels per GUI pixel (`HudBatch::scale`).
    pub source_scale: f32,
    /// UI swapchain/quad pixel size.
    pub pixel_size: [u32; 2],
    /// Physical UI quad size in metres.
    pub quad_size_m: [f32; 2],
    /// Quad centre pose relative to the head (`VIEW` space).
    pub quad_offset_from_head: UiPose,
    /// Uniform scale from source physical pixels to UI target pixels.
    pub zoom: f32,
    /// Top-left offset of the fitted content inside the UI target, in target pixels.
    pub content_offset_px: [f32; 2],
    /// Fitted content extent inside the UI target, in target pixels.
    pub content_size_px: [f32; 2],
    /// Physical size (metres) of the fitted content rectangle (laser hit-test panel).
    pub panel_size_m: [f32; 2],
    /// Hit-test panel centre pose relative to the head (`VIEW` space).
    pub panel_offset_from_head: UiPose,
}

impl VrUiLayout {
    /// Compute the UI layout for a HUD batch laid out at `source_gui` GUI pixels with
    /// `source_scale` physical pixels per GUI pixel.
    pub fn new(source_gui: [f32; 2], source_scale: f32) -> Self {
        Self::new_with_offset(source_gui, source_scale, VR_UI_QUAD_OFFSET)
    }

    /// [`Self::new`] with a live-tunable head-space quad offset `[x, y, z]` in metres.
    pub fn new_with_offset(source_gui: [f32; 2], source_scale: f32, offset: [f32; 3]) -> Self {
        let offset = if offset.iter().all(|v| v.is_finite()) {
            offset
        } else {
            VR_UI_QUAD_OFFSET
        };
        let source_scale = if source_scale.is_finite() && source_scale > 0.0 {
            source_scale
        } else {
            1.0
        };
        let source_gui = [
            if source_gui[0].is_finite() && source_gui[0] > 0.0 {
                source_gui[0]
            } else {
                1.0
            },
            if source_gui[1].is_finite() && source_gui[1] > 0.0 {
                source_gui[1]
            } else {
                1.0
            },
        ];
        let source_px = [source_gui[0] * source_scale, source_gui[1] * source_scale];
        let target = [VR_UI_WIDTH as f32, VR_UI_HEIGHT as f32];
        let mut zoom = (target[0] / source_px[0]).min(target[1] / source_px[1]);
        if !zoom.is_finite() || zoom <= 0.0 {
            zoom = 1.0;
        }
        let content_size_px = [source_px[0] * zoom, source_px[1] * zoom];
        let content_offset_px = [
            (target[0] - content_size_px[0]) * 0.5,
            (target[1] - content_size_px[1]) * 0.5,
        ];
        let panel_size_m = [
            (content_size_px[0] / target[0] * VR_UI_WIDTH_M).clamp(
                horizon_vr_ui::MIN_QUAD_SIZE_M,
                horizon_vr_ui::MAX_QUAD_SIZE_M,
            ),
            (content_size_px[1] / target[1] * VR_UI_HEIGHT_M).clamp(
                horizon_vr_ui::MIN_QUAD_SIZE_M,
                horizon_vr_ui::MAX_QUAD_SIZE_M,
            ),
        ];
        let center_px = [
            content_offset_px[0] + content_size_px[0] * 0.5,
            content_offset_px[1] + content_size_px[1] * 0.5,
        ];
        let local_x = (center_px[0] / target[0] - 0.5) * VR_UI_WIDTH_M;
        let local_y = (0.5 - center_px[1] / target[1]) * VR_UI_HEIGHT_M;
        let quad_offset_from_head = UiPose::new(Vec3::from_array(offset), Quat::IDENTITY);
        let panel_offset_from_head = quad_offset_from_head
            .compose(UiPose::from_translation(Vec3::new(local_x, local_y, 0.0)));
        Self {
            source_gui,
            source_scale,
            pixel_size: [VR_UI_WIDTH, VR_UI_HEIGHT],
            quad_size_m: [VR_UI_WIDTH_M, VR_UI_HEIGHT_M],
            quad_offset_from_head,
            zoom,
            content_offset_px,
            content_size_px,
            panel_size_m,
            panel_offset_from_head,
        }
    }

    /// Starling pointer layout for the source GUI grid (maps panel UV to the same GUI
    /// cursor coordinates the game's `interface_point` produces for `origin`).
    pub fn starling_screen(&self, origin: [f32; 2]) -> StarlingScreen {
        StarlingScreen::from_gui_size(self.source_gui, self.source_scale, origin)
    }

    /// Build a world-space hit-test panel covering the fitted content for `head`.
    pub fn panel_for_head(&self, head: UiPose) -> Result<UiPanel, horizon_vr_ui::PanelError> {
        UiPanel::world(
            self.panel_size_m[0],
            self.panel_size_m[1],
            self.pixel_size[0],
            self.pixel_size[1],
            head.compose(self.panel_offset_from_head),
        )
    }

    /// Update an existing hit-test panel to the fitted content rectangle and `head` pose.
    pub fn update_panel(&self, panel: &mut UiPanel, head: UiPose) {
        panel.width_m = self.panel_size_m[0];
        panel.height_m = self.panel_size_m[1];
        panel.pixel_width = self.pixel_size[0];
        panel.pixel_height = self.pixel_size[1];
        panel.set_space(PanelSpace::World(head.compose(self.panel_offset_from_head)));
    }

    /// Transform a source-layout HUD batch in place so the renderer can draw it 1:1 into
    /// the UI texture at [`VR_UI_WIDTH`] x [`VR_UI_HEIGHT`] (with `HudRenderer::zoom == 1`):
    /// vertices are uniformly scaled by [`Self::zoom`] and shifted by
    /// [`Self::content_offset_px`]; GUI-depth scissor rectangles (stored in source physical
    /// pixels) are scaled and shifted into target pixels.
    pub fn fit_hud_batch(&self, batch: &mut HudBatch) {
        let scale = if batch.scale.is_finite() && batch.scale > 0.0 {
            batch.scale
        } else {
            1.0
        };
        let offset_gui = [
            self.content_offset_px[0] / scale,
            self.content_offset_px[1] / scale,
        ];
        for vertex in &mut batch.vertices {
            vertex.pos[0] = vertex.pos[0] * self.zoom + offset_gui[0];
            vertex.pos[1] = vertex.pos[1] * self.zoom + offset_gui[1];
        }
        for (_, blend) in &mut batch.blends {
            if let Blend::Depth(rect) | Blend::DepthGlint(rect) = blend {
                rect[0] = (rect[0] as f32 * self.zoom + self.content_offset_px[0])
                    .round()
                    .max(0.0) as u32;
                rect[1] = (rect[1] as f32 * self.zoom + self.content_offset_px[1])
                    .round()
                    .max(0.0) as u32;
                rect[2] = (rect[2] as f32 * self.zoom).round().max(0.0) as u32;
                rect[3] = (rect[3] as f32 * self.zoom).round().max(0.0) as u32;
            }
        }
    }

    /// Crop and scale a gameplay HUD batch to the wrist band of the UI texture (see
    /// [`VrWristLayout::fit_batch`]).
    pub fn fit_wrist_batch(batch: &mut HudBatch) {
        let layout = VrWristLayout::new([batch.width, batch.height], batch.scale);
        layout.fit_batch(batch);
    }
}

/// Mapping between the source HUD GUI and the wrist strip drawn into the UI texture.
///
/// The wrist quad uses the same UI swapchain but only draws the bottom HUD band into
/// [`VR_WRIST_BAND_PX`]. This layout performs that crop/scale and maps ray hits back to the
/// source GUI coordinates so wrist hotbar slots can be selected with the laser.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VrWristLayout {
    pub source_gui: [f32; 2],
    pub source_scale: f32,
    /// Top-left and size of the cropped HUD band in source GUI pixels.
    pub band_origin_gui: [f32; 2],
    pub band_size_gui: [f32; 2],
    pub zoom: f32,
    /// Destination placement inside the local 1280x320 band strip.
    pub dest_origin_px: [f32; 2],
    pub content_size_px: [f32; 2],
}

impl VrWristLayout {
    pub fn new(source_gui: [f32; 2], source_scale: f32) -> Self {
        let source_scale = if source_scale.is_finite() && source_scale > 0.0 {
            source_scale
        } else {
            1.0
        };
        let width = if source_gui[0].is_finite() && source_gui[0] > 0.0 {
            source_gui[0]
        } else {
            1.0
        };
        let height = if source_gui[1].is_finite() && source_gui[1] > 0.0 {
            source_gui[1]
        } else {
            1.0
        };
        let band_h = (height * 0.18).clamp(48.0, 72.0);
        let band_w = (band_h * 4.0).min(width);
        let band_origin_gui = [(width - band_w) * 0.5, height - band_h];
        let band_px = [band_w * source_scale, band_h * source_scale];
        let dest = [VR_WRIST_BAND_PX[2], VR_WRIST_BAND_PX[3]];
        let zoom = (dest[0] / band_px[0]).min(dest[1] / band_px[1]);
        let content_size_px = [band_px[0] * zoom, band_px[1] * zoom];
        let dest_origin_px = [
            (dest[0] - content_size_px[0]) * 0.5,
            (dest[1] - content_size_px[1]) * 0.5,
        ];
        Self {
            source_gui: [width, height],
            source_scale,
            band_origin_gui,
            band_size_gui: [band_w, band_h],
            zoom,
            dest_origin_px,
            content_size_px,
        }
    }

    pub fn fit_batch(&self, batch: &mut HudBatch) {
        let scale = self.source_scale;
        let global = [VR_WRIST_BAND_PX[0], VR_WRIST_BAND_PX[1]];
        let offset_gui = [
            (self.dest_origin_px[0] + global[0]) / scale - self.band_origin_gui[0] * self.zoom,
            (self.dest_origin_px[1] + global[1]) / scale - self.band_origin_gui[1] * self.zoom,
        ];
        let band_px_origin = [
            self.band_origin_gui[0] * scale,
            self.band_origin_gui[1] * scale,
        ];
        for vertex in &mut batch.vertices {
            vertex.pos[0] = vertex.pos[0] * self.zoom + offset_gui[0];
            vertex.pos[1] = vertex.pos[1] * self.zoom + offset_gui[1];
        }
        for (_, blend) in &mut batch.blends {
            if let Blend::Depth(rect) | Blend::DepthGlint(rect) = blend {
                rect[0] = ((rect[0] as f32 - band_px_origin[0]) * self.zoom
                    + self.dest_origin_px[0]
                    + global[0])
                    .round()
                    .max(0.0) as u32;
                rect[1] = ((rect[1] as f32 - band_px_origin[1]) * self.zoom
                    + self.dest_origin_px[1]
                    + global[1])
                    .round()
                    .max(0.0) as u32;
                rect[2] = (rect[2] as f32 * self.zoom).round().max(0.0) as u32;
                rect[3] = (rect[3] as f32 * self.zoom).round().max(0.0) as u32;
            }
        }
    }

    /// Source HUD GUI point under a UV hit on the visible wrist strip.
    pub fn source_gui_from_uv(&self, uv: glam::Vec2) -> glam::Vec2 {
        let local_px = glam::Vec2::new(uv.x * VR_WRIST_BAND_PX[2], uv.y * VR_WRIST_BAND_PX[3]);
        let band_origin_px = glam::Vec2::from_array(self.band_origin_gui) * self.source_scale;
        let source_px =
            band_origin_px + (local_px - glam::Vec2::from_array(self.dest_origin_px)) / self.zoom;
        source_px / self.source_scale
    }

    /// UI target pixel for a source HUD GUI point.
    pub fn target_px_from_source_gui(&self, gui: glam::Vec2) -> glam::Vec2 {
        let local = (gui - glam::Vec2::from_array(self.band_origin_gui))
            * (self.source_scale * self.zoom)
            + glam::Vec2::from_array(self.dest_origin_px);
        local + glam::Vec2::new(VR_WRIST_BAND_PX[0], VR_WRIST_BAND_PX[1])
    }

    /// Hotbar slot 0..8 under a UV hit on the wrist strip, if any.
    pub fn hotbar_slot_at(&self, uv: glam::Vec2) -> Option<u8> {
        if !uv.is_finite() {
            return None;
        }
        let gui = self.source_gui_from_uv(uv);
        let center = self.source_gui[0] * 0.5;
        let bottom = self.source_gui[1];
        if gui.y < bottom - 22.0 || gui.y > bottom + 0.5 {
            return None;
        }
        let relative = gui.x - (center - 90.0);
        if !(0.0..180.0).contains(&relative) {
            return None;
        }
        let slot = (relative / 20.0).floor() as u8;
        (slot < 9).then_some(slot)
    }
}

/// The boot/title frame: black clear, title panorama and the HUD batch, nothing in the world.
pub fn boot_frame(hud: &HudBatch) -> Frame<'_> {
    Frame {
        weather: &[],
        weather_time: crate::weather::Time::new(0, 0.0),
        camera: glam::DVec3::new(0.5, 100.0, 0.5),
        yaw: 0.0,
        pitch: 10.0,
        fov_degrees: 85.0,
        eye: glam::DVec3::new(0.5, 100.0, 0.5),
        eye_rotation: [0.0, 10.0],
        first_person: true,
        bob: glam::Mat4::IDENTITY,
        spin: glam::Mat4::IDENTITY,
        sky: crate::environment::Sky::default(),
        shadow_scene_revision: (0, 0),
        shadow_cache: false,
        distance: 12.0,
        detail_distance: 12.0,
        depth_far: 1000.0,
        underwater: false,
        water_plane: None,
        cave_culling: false,
        title: true,
        sky_blocked: false,
        skybox: false,
        end_sky: false,
        end_sky_sprite: None,
        boss_world_fog: false,
        environment_fog: None,
        water_fog: [0.0; 3],
        fog: None,
        dark_disc: false,
        outline: Vec::new(),
        outline_after_terrain: false,
        outline_high_contrast: false,
        pvp: Default::default(),
        debug_lines: &[],
        debug_lines_on_top: &[],
        debug_crosshair: &[],
        hud,
        glint_alpha: 0.75,
        glint_ticks: 0.0,
        nether_lighting: false,
        entities: &[],
        static_block_entities: &[],
        visible_static_block_entity_sections: &[],
        static_block_entity_stats: Default::default(),
        entity_motion: &[],
        entity_motion_posed: &[],
        entity_spans: &[],
        skin: None,
        glowing: &[],
        dynamic_lights: &[],
        colored_lights: &[],
        emissive_layers: &[],
        clouds: None,
        lightning: Default::default(),
        additive: &[],
        see_through: &[],
        world_primitives: Default::default(),
        shadow_only: &[],
        celestial: &[],
        stars: None,
        hand: &[],
        hand_items: &[],
        hand_fov_degrees: 70.0,
        screen: &[],
        pack: Default::default(),
        border: None,
        game_time: 0.0,
        shader_game_time: 0.0,
        end_portal_sprites: [[0.0; 4]; 2],
        crumbling_sprite: [0.0; 4],
        ticks: 0,
        darkness: (0.0, 0.0),
        night_vision: 0.0,
        block_flicker: 0.0,
        boss_darken: 0.0,
        chunk_fade: 0.0,
        post_effects: crate::post_chain::Request::none(),
        menu_blur: None,
        menu_blur_cache: false,
    }
}

/// Choose the head pose a menu panel is placed against for this frame.
///
/// With `follow_head` the panel tracks the current head every frame (Vivecraft's
/// `menuAlwaysFollowFace`, and forced in seated mode). Otherwise the panel stays anchored
/// where the screen was opened: a new `screen` re-anchors in front of the current head,
/// while the same screen keeps its stored opening pose.
pub fn ui_panel_head_pose(
    anchor: &mut Option<UiPose>,
    anchored_screen: &mut Option<&'static str>,
    screen: &'static str,
    head: UiPose,
    follow_head: bool,
) -> UiPose {
    ui_panel_head_pose_with_offset(
        anchor,
        anchored_screen,
        screen,
        head,
        follow_head,
        VR_UI_QUAD_OFFSET,
    )
}

/// [`ui_panel_head_pose`] with the live-tunable head-space panel offset.
pub fn ui_panel_head_pose_with_offset(
    anchor: &mut Option<UiPose>,
    anchored_screen: &mut Option<&'static str>,
    screen: &'static str,
    head: UiPose,
    follow_head: bool,
    quad_offset: [f32; 3],
) -> UiPose {
    let quad_offset = if quad_offset.iter().all(|v| v.is_finite()) {
        quad_offset
    } else {
        VR_UI_QUAD_OFFSET
    };
    if follow_head {
        *anchor = Some(head);
        *anchored_screen = Some(screen);
        return head;
    }
    if *anchored_screen != Some(screen) || anchor.is_none() {
        // The panel center is in front of the opening gaze, lowered like the
        // head-following panel, with only the opening yaw (no pitch or roll).
        let upright = upright_panel_pose(head.position, head);
        let offset = upright.orientation * Vec3::from_array(quad_offset);
        *anchor = Some(UiPose::new(head.position + offset, upright.orientation));
        *anchored_screen = Some(screen);
    }
    let fixed = anchor.unwrap_or(head);
    // Keep the panel center fixed in the world while turning it upright around the vertical
    // axis to face the current viewer position (no pitch or roll, no perspective skew from
    // leaning/tilting the head).
    fixed_panel_head_pose(fixed.position, head, quad_offset)
}

/// Virtual head pose whose fixed offset lands on `center`: the panel stays at `center` in
/// the world, upright and yawed to face `viewer`, with zero pitch and roll.
pub fn fixed_panel_head_pose(center: Vec3, viewer: UiPose, quad_offset: [f32; 3]) -> UiPose {
    let panel = upright_panel_pose(center, viewer);
    let offset = panel.orientation * Vec3::from_array(quad_offset);
    UiPose::new(center - offset, panel.orientation)
}

/// Upright panel pose at `position` whose +Z face points at `viewer` horizontally, keeping
/// only the viewer's yaw (zero pitch and roll). Non-finite vectors fall back to identity.
pub fn upright_panel_pose(position: Vec3, viewer: UiPose) -> UiPose {
    let to_viewer = Vec3::new(
        viewer.position.x - position.x,
        0.0,
        viewer.position.z - position.z,
    );
    let yaw = if to_viewer.length_squared() > 1e-8 {
        to_viewer.x.atan2(to_viewer.z)
    } else {
        let forward = viewer.orientation * Vec3::NEG_Z;
        if forward.length_squared() > 1e-8 {
            (-forward.x).atan2(-forward.z)
        } else {
            0.0
        }
    };
    let orientation = if yaw.is_finite() {
        Quat::from_rotation_y(yaw)
    } else {
        Quat::IDENTITY
    };
    UiPose::new(
        if position.is_finite() {
            position
        } else {
            Vec3::ZERO
        },
        orientation,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Quat, Vec3};
    use horizon_vr_ui::HitTestParams;

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn ui_layout_fits_source_gui_and_describes_the_quad_panel() {
        let layout = VrUiLayout::new([400.0, 300.0], 2.0);
        assert_eq!(layout.pixel_size, [VR_UI_WIDTH, VR_UI_HEIGHT]);
        assert_eq!(layout.quad_size_m, [VR_UI_WIDTH_M, VR_UI_HEIGHT_M]);
        let target_zoom = VR_UI_HEIGHT as f32 / 600.0;
        assert_close(layout.zoom, target_zoom);
        assert_close(layout.content_size_px[0], 800.0 * target_zoom);
        assert_close(layout.content_size_px[1], VR_UI_HEIGHT as f32);
        assert_close(
            layout.content_offset_px[0],
            (VR_UI_WIDTH as f32 - 800.0 * target_zoom) * 0.5,
        );
        assert_close(layout.content_offset_px[1], 0.0);
        // The 4:3 content is letterboxed in the 16:9 quad and centred.
        assert_close(layout.panel_size_m[0], 1.2);
        assert_close(layout.panel_size_m[1], VR_UI_HEIGHT_M);
        assert_close(layout.panel_offset_from_head.position.x, 0.0);
        assert_close(
            layout.panel_offset_from_head.position.y,
            -VR_UI_DOWN_OFFSET_M,
        );
        assert_close(layout.panel_offset_from_head.position.z, -1.5);

        // A 16:9 source fills the whole quad.
        let full = VrUiLayout::new([1280.0, 720.0], 1.0);
        assert_close(full.zoom, VR_UI_WIDTH as f32 / 1280.0);
        assert_eq!(full.content_offset_px, [0.0, 0.0]);
        assert_close(full.panel_size_m[0], VR_UI_WIDTH_M);
        assert_close(full.panel_size_m[1], VR_UI_HEIGHT_M);

        // Cursor mapping matches the game's local GUI coordinates for a non-zero origin.
        let screen = layout.starling_screen([10.0, 5.0]);
        assert_eq!(
            screen.uv_to_gui(glam::Vec2::new(0.5, 0.5)),
            glam::Vec2::new(190.0, 145.0)
        );
        assert_eq!(
            screen.gui_to_window(screen.uv_to_gui(glam::Vec2::new(0.5, 0.5))),
            glam::Vec2::new(400.0, 300.0)
        );
    }

    #[test]
    fn head_locked_panel_pose_follows_the_head_and_center_ray_hits_center() {
        let layout = VrUiLayout::new([400.0, 300.0], 2.0);
        let head = UiPose::new(Vec3::new(0.0, 1.6, 0.0), Quat::IDENTITY);
        let mut panel = layout.panel_for_head(head).unwrap();
        let pose = panel.resolved_pose(head);
        assert!((pose.position - Vec3::new(0.0, 1.6 - VR_UI_DOWN_OFFSET_M, -1.5)).length() < 1e-5);

        let head_forward = Vec3::NEG_Z;
        let center_dir = (pose.position - head.position).normalize();
        let hit = panel
            .hit_test(head, head.position, center_dir, HitTestParams::default())
            .unwrap();
        assert_close(hit.distance_m, (pose.position - head.position).length());
        assert!((hit.uv - glam::Vec2::splat(0.5)).length() < 1e-5);
        let gui = layout.starling_screen([0.0, 0.0]).uv_to_gui(hit.uv);
        assert!((gui - glam::Vec2::new(200.0, 150.0)).length() < 1e-4);
        assert!(!hit.clipped);
        // The forward gaze now meets the panel above its centre (the panel sits lower).
        let forward_hit = panel
            .hit_test(head, head.position, head_forward, HitTestParams::default())
            .expect("forward gaze still intersects the lowered panel");
        assert_close(forward_hit.uv.x, 0.5);
        assert!(
            forward_hit.uv.y < 0.5,
            "lowered panel centre is below the gaze ray (v {})",
            forward_hit.uv.y
        );

        // A yawed head moves the lowered head-locked panel with it.
        let yawed = UiPose::new(
            Vec3::new(1.0, 1.6, 2.0),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        );
        layout.update_panel(&mut panel, yawed);
        let pose = panel.resolved_pose(yawed);
        let expected = yawed.compose(UiPose::from_translation(Vec3::new(
            VR_UI_QUAD_OFFSET[0],
            VR_UI_QUAD_OFFSET[1],
            VR_UI_QUAD_OFFSET[2],
        )));
        assert!((pose.position - expected.position).length() < 1e-5);
        let center_dir = (pose.position - yawed.position).normalize();
        let hit = panel
            .hit_test(yawed, yawed.position, center_dir, HitTestParams::default())
            .unwrap();
        assert!((hit.uv - glam::Vec2::splat(0.5)).length() < 1e-5);
        assert_close(hit.distance_m, (pose.position - yawed.position).length());
    }

    #[test]
    fn wrist_batch_maps_the_bottom_hud_band_into_the_wrist_strip() {
        let mut batch = HudBatch::scratch([1280, 720]);
        let (scale, width, height) = (batch.scale, batch.width, batch.height);
        let band_h = (height * 0.18).clamp(48.0, 72.0);
        let band_w = (band_h * 4.0).min(width);
        let left = (width - band_w) * 0.5;
        let top = height - band_h;
        batch.quad(
            [
                [left, top],
                [left + band_w, top],
                [left + band_w, height],
                [left, height],
            ],
            [[0.0, 0.0]; 4],
            0xffff_ffff,
        );
        batch.quad(
            [[0.0, 0.0], [width, 0.0], [width, 10.0], [0.0, 10.0]],
            [[0.0, 0.0]; 4],
            0xffff_ffff,
        );
        VrUiLayout::fit_wrist_batch(&mut batch);
        assert_eq!(batch.vertices.len(), 12);
        for vertex in &batch.vertices[..6] {
            let px = vertex.pos[0] * scale;
            let py = vertex.pos[1] * scale;
            let [bx, by, bw, bh] = VR_WRIST_BAND_PX;
            assert!(
                px >= bx - 1.0 && px <= bx + bw + 1.0,
                "bottom-band x {px} outside wrist strip"
            );
            assert!(
                py >= by - 1.0 && py <= by + bh + 1.0,
                "bottom-band y {py} outside wrist strip"
            );
        }
        // Content above the source band maps above the wrist strip and is clipped away.
        let top_y = batch.vertices[6].pos[1] * scale;
        assert!(top_y < VR_WRIST_BAND_PX[1], "top y {top_y}");
    }

    #[test]
    fn wrist_layout_maps_panel_uv_to_hotbar_slots() {
        let layout = VrWristLayout::new([640.0, 360.0], 2.0);
        let uv_at = |gui: glam::Vec2| {
            let px = layout.target_px_from_source_gui(gui);
            glam::Vec2::new(
                (px.x - VR_WRIST_BAND_PX[0]) / VR_WRIST_BAND_PX[2],
                (px.y - VR_WRIST_BAND_PX[1]) / VR_WRIST_BAND_PX[3],
            )
        };
        let (w, h) = (layout.source_gui[0], layout.source_gui[1]);
        for slot in 0..9u8 {
            let x = w * 0.5 - 80.0 + slot as f32 * 20.0;
            let uv = uv_at(glam::Vec2::new(x, h - 11.0));
            assert!(uv.x >= 0.0 && uv.x <= 1.0, "slot {slot} u {}", uv.x);
            assert!(uv.y >= 0.0 && uv.y <= 1.0, "slot {slot} v {}", uv.y);
            assert_eq!(layout.hotbar_slot_at(uv), Some(slot));
        }
        assert_eq!(layout.hotbar_slot_at(glam::Vec2::new(0.5, 0.1)), None);
        assert_eq!(layout.hotbar_slot_at(glam::Vec2::new(f32::NAN, 0.5)), None);
    }

    #[test]
    fn fit_hud_batch_scales_vertices_and_depth_clips_into_the_ui_target() {
        let mut batch = HudBatch::scratch([800, 600]);
        assert_eq!([batch.width, batch.height], [400.0, 300.0]);
        assert_eq!(batch.scale, 2.0);
        let layout = VrUiLayout::new([batch.width, batch.height], batch.scale);
        batch.quad(
            [[10.0, 20.0], [30.0, 20.0], [30.0, 40.0], [10.0, 40.0]],
            [[0.0, 0.0]; 4],
            0xffff_ffff,
        );
        batch.blends.push((0..6, Blend::Depth([10, 20, 30, 40])));
        let expected_first = [
            10.0 * layout.zoom + layout.content_offset_px[0] / 2.0,
            20.0 * layout.zoom + layout.content_offset_px[1] / 2.0,
        ];
        layout.fit_hud_batch(&mut batch);
        assert_eq!(batch.vertices.len(), 6);
        assert_close(batch.vertices[0].pos[0], expected_first[0]);
        assert_close(batch.vertices[0].pos[1], expected_first[1]);
        assert_close(
            batch.vertices[1].pos[0],
            expected_first[0] + 20.0 * layout.zoom,
        );
        assert_close(batch.vertices[1].pos[1], expected_first[1]);
        match batch.blends[0].1 {
            Blend::Depth(rect) => {
                assert_eq!(
                    rect,
                    [
                        (10.0 * layout.zoom + layout.content_offset_px[0]).round() as u32,
                        (20.0 * layout.zoom + layout.content_offset_px[1]).round() as u32,
                        (30.0 * layout.zoom).round() as u32,
                        (40.0 * layout.zoom).round() as u32,
                    ]
                );
            }
            other => panic!("expected depth blend, got {other:?}"),
        }
        // The source GUI layout metadata is kept for pointer mapping.
        assert_eq!([batch.width, batch.height], [400.0, 300.0]);
        assert_eq!(batch.scale, 2.0);
    }
    #[test]
    fn menus_stay_fixed_when_opened_and_track_the_head_only_when_chosen() {
        let open = UiPose::new(Vec3::new(0.0, 1.6, 0.0), Quat::IDENTITY);
        let turned = UiPose::new(Vec3::new(0.5, 1.6, 1.0), Quat::from_rotation_y(1.2));
        let mut anchor = None;
        let mut screen = None;
        let first = ui_panel_head_pose(&mut anchor, &mut screen, "inventory", open, false);
        assert_eq!(first, open);
        // Same screen: the composed panel center stays fixed while turning upright to face
        // the head, and its normal stays horizontal.
        let panel_center =
            |pose: UiPose| pose.position + pose.orientation * Vec3::from_array(VR_UI_QUAD_OFFSET);
        let first_center = panel_center(first);
        let again = ui_panel_head_pose(&mut anchor, &mut screen, "inventory", turned, false);
        assert!((panel_center(again) - first_center).length() < 1e-5);
        assert!(again.orientation.is_finite());
        let normal = again.orientation * Vec3::Z;
        assert!(normal.y.abs() < 1e-5, "panel normal tilted: {normal:?}");
        // Turning the head does not move the panel center.
        let turned_other = UiPose::new(Vec3::new(-0.4, 1.5, 0.3), turned.orientation);
        let again2 = ui_panel_head_pose(&mut anchor, &mut screen, "inventory", turned_other, false);
        assert!((panel_center(again2) - first_center).length() < 1e-5);
        // A new screen anchors a new fixed panel in front of the current head (upright yaw,
        // lowered by the shared offset).
        let options = ui_panel_head_pose(&mut anchor, &mut screen, "options", turned, false);
        let yaw = upright_panel_pose(turned.position, turned);
        let expected = turned.position + yaw.orientation * Vec3::from_array(VR_UI_QUAD_OFFSET);
        assert!((panel_center(options) - expected).length() < 1e-5);
        // Follow-head mode tracks the current head pose exactly every frame.
        let follow1 = ui_panel_head_pose(&mut anchor, &mut screen, "inventory", open, true);
        assert_eq!(follow1, open);
        let follow2 = ui_panel_head_pose(&mut anchor, &mut screen, "inventory", turned, true);
        assert_eq!(follow2, turned);
    }

    #[test]
    fn upright_panel_discards_head_pitch_and_roll() {
        let tilted = UiPose::new(
            Vec3::new(0.0, 1.6, 0.0),
            Quat::from_rotation_y(0.6) * Quat::from_rotation_x(0.5) * Quat::from_rotation_z(0.4),
        );
        let panel = upright_panel_pose(Vec3::new(0.0, 1.6, -1.5), tilted);
        let normal = panel.orientation * Vec3::Z;
        assert!(normal.y.abs() < 1e-5, "normal has pitch/roll: {normal:?}");
        // The front face points at the viewer.
        let to_viewer = (tilted.position - panel.position).normalize();
        assert!(normal.dot(to_viewer) > 0.999);
    }
}
