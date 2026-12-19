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

/// Pixel size of the flat UI texture rendered into the spatial quad layer.
pub const VR_UI_WIDTH: u32 = 1280;
pub const VR_UI_HEIGHT: u32 = 720;
/// Physical size of the head-locked UI quad, in metres (16:9, matching the pixel size).
pub const VR_UI_WIDTH_M: f32 = 1.6;
pub const VR_UI_HEIGHT_M: f32 = 0.9;
/// Distance from the head to the UI quad along head-local `-Z`, in metres.
pub const VR_UI_DISTANCE_M: f32 = 1.5;
/// Quad centre pose in the head-locked `VIEW` space (`UiQuadSpace::View`).
pub const VR_UI_QUAD_OFFSET: [f32; 3] = [0.0, 0.0, -VR_UI_DISTANCE_M];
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
        let quad_offset_from_head = UiPose::new(
            Vec3::new(
                VR_UI_QUAD_OFFSET[0],
                VR_UI_QUAD_OFFSET[1],
                VR_UI_QUAD_OFFSET[2],
            ),
            Quat::IDENTITY,
        );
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
        assert_close(layout.zoom, 1.2);
        assert_close(layout.content_size_px[0], 960.0);
        assert_close(layout.content_size_px[1], 720.0);
        assert_close(layout.content_offset_px[0], 160.0);
        assert_close(layout.content_offset_px[1], 0.0);
        // The 4:3 content is letterboxed in the 16:9 quad and centred.
        assert_close(layout.panel_size_m[0], 1.2);
        assert_close(layout.panel_size_m[1], VR_UI_HEIGHT_M);
        assert_close(layout.panel_offset_from_head.position.x, 0.0);
        assert_close(layout.panel_offset_from_head.position.y, 0.0);
        assert_close(layout.panel_offset_from_head.position.z, -1.5);

        // A 16:9 source fills the whole quad.
        let full = VrUiLayout::new([1280.0, 720.0], 1.0);
        assert_close(full.zoom, 1.0);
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
        assert!((pose.position - Vec3::new(0.0, 1.6, -1.5)).length() < 1e-5);

        let hit = panel
            .hit_test(
                head,
                Vec3::new(0.0, 1.6, 0.0),
                Vec3::NEG_Z,
                HitTestParams::default(),
            )
            .unwrap();
        assert_close(hit.distance_m, 1.5);
        assert!((hit.uv - glam::Vec2::splat(0.5)).length() < 1e-5);
        let gui = layout.starling_screen([0.0, 0.0]).uv_to_gui(hit.uv);
        assert!((gui - glam::Vec2::new(200.0, 150.0)).length() < 1e-4);
        assert!(!hit.clipped);

        // A yawed head moves the head-locked panel with it: the head's own forward ray
        // still hits the centre.
        let yawed = UiPose::new(
            Vec3::new(1.0, 1.6, 2.0),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        );
        layout.update_panel(&mut panel, yawed);
        let pose = panel.resolved_pose(yawed);
        let expected = yawed.compose(UiPose::from_translation(Vec3::new(0.0, 0.0, -1.5)));
        assert!((pose.position - expected.position).length() < 1e-5);
        let hit = panel
            .hit_test(
                yawed,
                yawed.position,
                yawed.transform_vector(Vec3::NEG_Z),
                HitTestParams::default(),
            )
            .unwrap();
        assert!((hit.uv - glam::Vec2::splat(0.5)).length() < 1e-5);
        assert_close(hit.distance_m, 1.5);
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
        assert_close(batch.vertices[1].pos[0], expected_first[0] + 24.0);
        assert_close(batch.vertices[1].pos[1], expected_first[1]);
        match batch.blends[0].1 {
            Blend::Depth(rect) => {
                assert_eq!(rect, [172, 24, 36, 48]);
            }
            other => panic!("expected depth blend, got {other:?}"),
        }
        // The source GUI layout metadata is kept for pointer mapping.
        assert_eq!([batch.width, batch.height], [400.0, 300.0]);
        assert_eq!(batch.scale, 2.0);
    }
}
