//! Geometry the frame builds on the CPU each time it draws: the breaking cracks (`cracks`), the sun,
//! moon and stars (`celestial_geometry`), the first-person hand and arm (`hand_geometry`,
//! `first_person_arm`) and the rain and snow around the camera (`weather_geometry`).
use super::*;

impl Game<'_> {
    /// The cracks to draw and their stage sprite's atlas origin: our own mining and the
    /// other players' (`renderBlockDestroyAnimation`: within 32 blocks of the camera, the
    /// furthest progress on each block).
    pub(super) fn cracks(&self, camera: glam::DVec3) -> Vec<([i32; 3], [f32; 2])> {
        let names = crack_stage_names(self.settings.improved_transparency);
        let mut stages: Vec<([i32; 3], u32)> = Vec::new();
        let mut add = |pos: [i32; 3], stage: u32| match stages.iter_mut().find(|c| c.0 == pos) {
            Some(c) => c.1 = c.1.max(stage),
            None => stages.push((pos, stage)),
        };
        if let Some(m) = &self.mining
            && let Some(stage) = m.stage()
        {
            add(m.pos, u32::from(stage));
        }
        let now = self.world.game_time;
        for (pos, stage, at) in self.destroying.values() {
            if now.saturating_sub(*at) <= 400 {
                add(*pos, u32::from(*stage));
            }
        }
        stages
            .into_iter()
            .filter(|(pos, _)| {
                let d = glam::DVec3::new(f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2]))
                    + 0.5
                    - camera;
                d.length_squared() <= 1024.0
            })
            .filter(|(pos, _)| {
                let state = self.world.block(pos[0], pos[1], pos[2]);
                self.res.facts().get(state).destroy_overlay
            })
            .filter_map(|(pos, stage)| {
                let name = names.get(stage as usize)?;
                let r = self.gui.atlas.sprites.get(*name)?;
                Some((pos, [r.u0, r.v0]))
            })
            .collect()
    }
    /// SkyRenderer.renderSunMoonAndStars: bodies on a frame rotated Y -90 then X by angle.
    /// Returns the sun and moon quads, and the stars' frame and brightness
    /// (the renderer keeps their geometry, built once). The bodies fade with
    /// the rain (`rainBrightness = 1 - rainLevel`, their colour's alpha).
    pub(super) fn celestial_geometry(
        &self,
        sky: &horizon_client::environment::Sky,
        rain: f32,
    ) -> (Vec<Vertex>, Option<(glam::Mat4, f32)>) {
        let body_color =
            0x00FF_FFFF | (((1.0 - rain).clamp(0.0, 1.0) * 255.0).round() as u32) << 24;
        let mut out = Vec::new();
        let atlas = &self.gui.atlas;
        let frame = |angle: f32| {
            glam::Mat4::from_rotation_y((-90.0f32).to_radians())
                * glam::Mat4::from_rotation_x(angle.to_radians())
        };
        let mut body = |name: &str, angle: f32, size: f32, moon: bool| {
            let Some(r) = atlas.sprites.get(name).copied() else {
                return;
            };
            // How brightly HDR output lets the body shine (mesher::hdr_tier):
            // the moon at the low tier, not the sun's.
            let tier = if moon {
                horizon_client::mesher::LOW
            } else {
                horizon_client::mesher::VERY_BRIGHT
            };
            let m = frame(angle);
            let corners = [(-size, -size), (size, -size), (size, size), (-size, size)];
            // buildCelestialQuad (sun) vs buildMoonPhases: the moon's UVs run
            // the other way round.
            let uv = if moon {
                [[r.u1, r.v1], [r.u0, r.v1], [r.u0, r.v0], [r.u1, r.v0]]
            } else {
                [[r.u0, r.v0], [r.u1, r.v0], [r.u1, r.v1], [r.u0, r.v1]]
            };
            for ((x, z), uv) in corners.iter().zip(uv) {
                let p = m.transform_point3(glam::Vec3::new(*x, 100.0, *z));
                out.push(Vertex {
                    normal: [0; 4],
                    pos: p.to_array(),
                    uv,
                    layer: 2 | u32::from(tier) << 16,
                    color: body_color,
                    light: 0,

                    glint_uv: [0.0, 0.0],
                });
            }
        };
        body("environment/celestial/sun", sky.sun_angle, 30.0, false);
        let phases = [
            "full_moon",
            "waning_gibbous",
            "third_quarter",
            "waning_crescent",
            "new_moon",
            "waxing_crescent",
            "first_quarter",
            "waxing_gibbous",
        ];
        let phase = phases[(self.view_day_time() / 24000).rem_euclid(8) as usize];
        body(
            &format!("environment/celestial/moon/{phase}"),
            sky.moon_angle,
            20.0,
            true,
        );
        // SkyRenderer.renderStars: the static star buffer on the same frame.
        let stars =
            (sky.star_brightness > 0.0).then(|| (frame(sky.star_angle), sky.star_brightness));
        (out, stars)
    }
    /// `renderPlayerHand` (`AvatarRenderer.renderHand`): the player's own
    /// `left` or right arm with its skin at pose `m`, in its rest pose
    /// turned 0.1 radians outwards. Mods are asked first (`RenderArmEvent`)
    /// and may draw at `m` or leave the arm out.
    pub(super) fn first_person_arm(
        &self,
        left: bool,
        m: glam::Mat4,
        light: u32,
        partial: f32,
        out: &mut Vec<Vertex>,
    ) {
        if mod_api::__private::listened(mod_api::HookId::RenderArm) {
            let eye = self.eye_position().unwrap_or_default();
            let mut draw = BlockEntityDraw::posed(
                partial,
                self.world.game_time,
                light,
                eye.map(|c| c.floor() as i32),
                m,
                horizon_client::block_entity_render::diffuse_lights(self.dim == Dim::Nether),
                std::mem::take(out),
            )
            .animated(self.animation_time());
            let mut canceled = false;
            self.native_render_arm(
                self.own_uuid(),
                self.own_entity_id(),
                left,
                &mut draw,
                &mut canceled,
            );
            *out = draw.into_vertices();
            if canceled {
                return;
            }
        }
        let slim = self.player_model.as_ref().is_some_and(|m| m.slim);
        let Some(arm) = self.res.player_arm(slim, left).as_ref() else {
            return;
        };
        // The player's own skin, as the inventory's model shows it.
        let sprites = &self.gui.atlas.sprites;
        let Some(r) = self
            .player_model
            .as_ref()
            .and_then(|m| m.skin.as_deref())
            .and_then(|skin| sprites.get(skin))
            .or_else(|| sprites.get("entity/player/wide/steve"))
            .copied()
        else {
            return;
        };
        let z_rot = if left { -0.1 } else { 0.1 };
        let pose = |p: &horizon_client::mobs::Part| {
            let mut pose = p.pose;
            pose[3] = 0.0;
            pose[4] = 0.0;
            pose[5] = if p.name == arm.name { z_rot } else { 0.0 };
            pose
        };
        horizon_client::mobs::render_model(arm, m, &pose, [r.u0, r.v0, r.u1, r.v1], light, 0, out);
    }
    /// VR arms and held items rendered as world geometry at the tracked controller grip
    /// poses: the player's skin arm (from shoulder behind the controller to the hand at the
    /// grip) plus the held item of each hand. The vertices are camera-relative world geometry
    /// appended to the frame's entity list, so they take the per-eye projection, depth,
    /// lighting and world occlusion instead of the flat first-person hand pass.
    #[cfg(target_os = "android")]
    pub(super) fn vr_hand_geometry(&mut self, alpha: f64, out: &mut Vec<Vertex>) {
        use horizon_client::first_person::{ItemPose, equip_displacement};
        use horizon_xr::VrHand;
        let start = out.len();
        let shown = self.hands_shown();
        let items = self.visible_hand_items();
        let heights = self.heights.interpolated(alpha as f32);
        let swing = self.swing.animation(alpha as f32);
        let eye = self.eye_position().unwrap_or_default();
        let light = self.world.light(
            eye[0].floor() as i32,
            eye[1].floor() as i32,
            eye[2].floor() as i32,
        );
        let packed = (u32::from(light >> 4) * 16) | ((u32::from(light & 15) * 16) << 8);
        let used_hand = self.used_hand();
        let a = alpha as f32;
        for (index, (hand, item)) in Hand::BOTH.into_iter().zip(items).enumerate() {
            if !shown[index] {
                continue;
            }
            let left = self.settings.main_hand_left != (hand == Hand::Off);
            let side = if left { VrHand::Left } else { VrHand::Right };
            let Some(pose) = super::vr::frame_hand_render_pose(side, self.yaw) else {
                continue;
            };
            // Controller grip world frame (camera-relative), unit scale: item dimensions
            // come from the per-item controller-local transform below.
            let hand_world = glam::Mat4::from_translation(pose.position)
                * glam::Mat4::from_quat(pose.orientation)
                * glam::Mat4::from_scale(glam::Vec3::splat(pose.scale));
            let attack = if self.swing.attack_hand() == hand {
                swing
            } else {
                0.0
            };
            if !self.own_invisible() {
                let slim = self.player_model.as_ref().is_some_and(|m| m.slim);
                if let Some(arm) = self.res.player_arm(slim, left).as_ref() {
                    let base = vr_arm_matrix(arm, left, &pose);
                    self.first_person_arm(left, base, packed, a, out);
                }
            }
            let Some(stack) = item else {
                continue;
            };
            let item_scale = self
                .pack
                .item_renderer
                .models
                .swap_animation_scale(&horizon_client::item_render::stack_view(&stack));
            let inverse_height = equip_displacement(heights[index], item_scale);
            let mut owner = self.player_owner(Some(&stack));
            owner.using_this_item &= used_hand == Some(hand);
            if hand == Hand::Off {
                owner.is_selected = false;
                owner.is_carried = false;
            }
            owner.fishing_cast_with_this_item =
                self.main_hand_rod() && self.cast_rod() == Some(&stack);
            let (context, seed) = if left {
                (
                    horizon_assets::item_model::DisplayContext::FirstPersonLeftHand,
                    3,
                )
            } else {
                (
                    horizon_assets::item_model::DisplayContext::FirstPersonRightHand,
                    4,
                )
            };
            let cit_hand = if hand == Hand::Off {
                horizon_client::cit::Hand::Off
            } else {
                horizon_client::cit::Hand::Main
            };
            // Resolve the model in the first-person context (for pulling/charged variants)
            // but without baking vanilla's flat-screen first-person display pose into it:
            // vr_item_local_matrix places the centered model in controller space directly.
            let state =
                self.resolve_item_in_hand_neutral(&stack, context, Some(&owner), seed, cit_hand);
            // Remove the flat first-person hand placement from item_pose: the remaining
            // swing/eat/bow motion is in controller-local hand space, placed by hand_world.
            let rest = horizon_client::first_person::item_pose(
                left,
                inverse_height,
                0.0,
                ItemPose::Using,
            );
            let animated = horizon_client::first_person::item_pose(
                left,
                inverse_height,
                attack,
                ItemPose::Swing,
            );
            let held = vr_item_local_matrix(
                left,
                &stack,
                self.items()
                    .get(&stack.item)
                    .is_some_and(|info| info.block.is_some()),
            );
            let item_matrix = hand_world * (rest.inverse() * animated) * held;
            self.submit_item_world(
                &state,
                item_matrix,
                block_entity_render::vertex_light(light),
                out,
            );
        }
        for vertex in &mut out[start..] {
            vertex.layer &= !horizon_client::gfx::OIT_ENTITY;
        }
        if out.len() > start {
            // A shader pack draws the VR arms and held items through its entity program, like
            // other world geometry, instead of Horizon's flat first-person hand pass.
            self.mark_entity(start, "");
        }
    }

    /// FirstPersonHandsAndItemsRenderer: the right arm or the held items of
    /// both hands in view space, converted to camera-relative world space,
    /// and where the arm and each item start, with the `currentRenderedItemId`
    /// a shader pack reads for them.
    pub(super) fn hand_geometry(&mut self, alpha: f64) -> (Vec<Vertex>, Vec<(u32, i32)>) {
        let mut out = Vec::new();
        let mut runs = Vec::new();
        // F1 hides both; a native HUD mode may keep the hands visible. The
        // replay player's hands remain visible in first person; freecam has
        // no player-view hand.
        if !fov::studio_draws_hand(
            self.studio.flying(),
            self.ui.hands_drawn(
                self.spectator(),
                self.sleeping.is_some(),
                self.camera_type.is_first_person(),
                self.player
                    .as_ref()
                    .is_some_and(|p| !p.health.dead_or_dying()),
                self.screen == Screen::Dead,
            ),
        ) {
            return (out, runs);
        }
        let a = alpha as f32;
        let interpolated_pitch = self.player_model.as_ref().map_or(self.pitch, |model| {
            model.previous_head_pitch + a * (self.pitch - model.previous_head_pitch)
        });
        // FirstPersonHandsAndItemsRenderer: the swing goes to the hand that
        // swings; each hand has its inverse arm height (the swap scale is 1
        // for every item but spears).
        let swing = self.swing.animation(a);
        let attacks = Hand::BOTH.map(|h| {
            if self.swing.attack_hand() == h {
                swing
            } else {
                0.0
            }
        });
        let heights = self.heights.interpolated(a);
        // The hand sway: both hands turn by a tenth of the bobs' lag.
        let to_world = self.sway.to_world(a, &self.view);
        let eye = self.eye_position().unwrap_or_default();
        let light = self.world.light(
            eye[0].floor() as i32,
            eye[1].floor() as i32,
            eye[2].floor() as i32,
        );
        let packed = (u32::from(light >> 4) * 16) | ((u32::from(light & 15) * 16) << 8);
        let shown = self.hands_shown();
        let used_hand = self.used_hand();
        let spinning = self
            .player
            .as_ref()
            .is_some_and(|p| p.auto_spin_attack_ticks > 0);
        let items = self.visible_hand_items();
        let off_hand_empty = items[1].is_none();
        // Combat feel Legacy: a sword is held up while use is held, as 1.8.9's block looked.
        // Only the picture changes: the clicks and what they send stay 26.3's.
        let legacy_block = self.pvp_legacy_look()
            && self.right
            && self.screen == Screen::Playing
            && items[0]
                .as_ref()
                .is_some_and(|s| s.item.ends_with("_sword"))
            && match used_hand {
                None => true,
                Some(Hand::Off) => items[1]
                    .as_ref()
                    .is_some_and(|s| &*s.item == "minecraft:shield"),
                Some(Hand::Main) => false,
            };
        for (i, (hand, item)) in Hand::BOTH.into_iter().zip(items).enumerate() {
            if !shown[i] {
                continue;
            }
            let scale = item.as_ref().map_or(1.0, |stack| {
                self.pack
                    .item_renderer
                    .models
                    .swap_animation_scale(&horizon_client::item_render::stack_view(stack))
            });
            let attack = attacks[i];
            let inverse_height =
                horizon_client::first_person::equip_displacement(heights[i], scale);
            let snapshot = if mod_api::__private::listened(mod_api::HookId::RenderHand) {
                item.as_ref()
                    .filter(|stack| stack.count > 0)
                    .try_into_api()
                    .ok()
            } else {
                None
            };
            let mut render = mod_api::HandRender {
                player: self.own_uuid(),
                player_entity_id: self.own_entity_id(),
                hand,
                stack: snapshot.as_ref().and_then(Option::as_ref),
                partial: a,
                interpolated_pitch,
                swing: attack,
                equip: inverse_height,
                // LightCoordsUtil.pack(block, sky), as RenderHandEvent
                // gives it, not the vertex's encoding.
                packed_light: u32::from(light & 15) << 4 | u32::from(light >> 4) << 20,
                translation: [0.0; 3],
                rotation: [0.0; 3],
                scale: 1.0,
            };
            // RenderHandEvent: the mods pose the hand, draw in it or leave vanilla's out.
            if snapshot.is_some()
                && self.render_hand_cancelled(&mut render, to_world, packed, &mut out, &mut runs)
            {
                continue;
            }
            // No mod moved the hand (always so without one): no matrices to build.
            let [x, y, z] = render.translation;
            let [pitch, yaw, roll] = render.rotation;
            let pose = [x, y, z, pitch, yaw, roll, render.scale];
            let to_world = if pose == [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0] {
                to_world
            } else {
                to_world * native_hooks::hand_pose_matrix(pose)
            };
            // The main hand on its arm, the off hand on the other one.
            let left = self.settings.main_hand_left != (hand == Hand::Off);
            // A Legacy sword held up hides the off hand's shield.
            if hand == Hand::Off && legacy_block {
                continue;
            }
            let Some(stack) = item else {
                // renderArmWithItem: only the main hand's empty arm shows,
                // on the main arm (the left one with the main hand set to
                // left), and not while the player is invisible.
                if hand == Hand::Off || self.own_invisible() {
                    continue;
                }
                // renderPlayerArm
                let m = to_world
                    * horizon_client::first_person::player_arm_pose(left, inverse_height, attack);
                runs.push((out.len() as u32, 0));
                self.first_person_arm(left, m, packed, a, &mut out);
                continue;
            };
            let item_id = self.rendered_item_id(&stack.item);
            if let Some(id) = maps::map_id(&stack) {
                use horizon_client::first_person::{MapHold, map_arm_poses, one_handed_map_pose};
                let hold = MapHold::of(hand, off_hand_empty);
                // renderOneHandedMap and renderTwoHandedMap: the arms under
                // the map, unless the player is invisible.
                if !self.own_invisible() {
                    runs.push((out.len() as u32, 0));
                    for (arm, pose) in map_arm_poses(hold, left, self.pitch, inverse_height, attack)
                    {
                        self.first_person_arm(arm, to_world * pose, packed, a, &mut out);
                    }
                }
                runs.push((out.len() as u32, item_id));
                match hold {
                    MapHold::TwoHanded => self.two_handed_map_geometry(
                        to_world,
                        attack,
                        inverse_height,
                        id,
                        packed,
                        &mut out,
                    ),
                    MapHold::OneHanded => self.held_map(
                        to_world * one_handed_map_pose(left, inverse_height, attack),
                        id,
                        packed,
                        &mut out,
                    ),
                }
                continue;
            }
            let mut owner = self.player_owner(Some(&stack));
            // The other hand may hold an equal stack: only the used
            // hand's item is in use, only the main hand's selected.
            owner.using_this_item &= used_hand == Some(hand);
            if hand == Hand::Off {
                owner.is_selected = false;
                owner.is_carried = false;
            }
            // The hand renderer's copy of the main hand stack.
            owner.fishing_cast_with_this_item =
                self.main_hand_rod() && self.cast_rod() == Some(&stack);
            let using = owner.using_this_item && owner.use_item_remaining_ticks > 0;
            let ticks_used =
                owner.use_duration as f32 - (owner.use_item_remaining_ticks as f32 - a + 1.0);
            use horizon_client::first_person::ItemPose;
            use item_use::ItemUseState;
            let state = using.then(|| self.item_use_state(&stack));
            use horizon_core::use_animation::UseAnimation;
            let pose = match state {
                Some(ItemUseState::Spear(timing)) => ItemPose::Spear {
                    timing,
                    time_held: ticks_used,
                    ticks_since_hit: self.kinetic_hit_ticks(a),
                },
                Some(ItemUseState::Other(UseAnimation::Bow)) => ItemPose::Bow { ticks_used },
                Some(ItemUseState::Other(UseAnimation::Crossbow)) | None
                    if &*stack.item == "minecraft:crossbow"
                        || state.map(ItemUseState::animation) == Some(UseAnimation::Crossbow) =>
                {
                    let charged = stack.data().is_some_and(|d| !d.charged.is_empty());
                    ItemPose::Crossbow {
                        ticks_used: (using && !charged).then_some(ticks_used),
                        charge_duration: owner.crossbow_charge_duration as f32,
                        // Only the main hand turns a charged crossbow aside.
                        charged: charged && hand == Hand::Main,
                    }
                }
                Some(ItemUseState::Other(UseAnimation::Trident)) => {
                    ItemPose::Trident { ticks_used }
                }
                // ItemUseAnimation.BRUSH: applyBrushTransform.
                Some(ItemUseState::Other(UseAnimation::Brush)) => ItemPose::Brush {
                    remaining: owner.use_item_remaining_ticks as f32,
                    partial: a,
                },
                Some(ItemUseState::Other(animation)) => item_use::use_pose(
                    animation,
                    owner.use_item_remaining_ticks as f32,
                    owner.use_duration as f32,
                    a,
                ),
                _ if spinning => ItemPose::SpinAttack,
                // ItemInHandRenderer: a STAB swing of this hand jabs.
                _ if self
                    .swing
                    .current
                    .is_some_and(|c| c.hand == hand && c.animation.kind == 2) =>
                {
                    ItemPose::Stab
                }
                _ => ItemPose::Swing,
            };
            let mut m = to_world
                * horizon_client::first_person::item_pose(left, inverse_height, attack, pose);
            // PvP & HUD's shield size (100% is vanilla's), toward the hand holding it.
            let shield_size = self.pvp_shield_size();
            if shield_size != 100 && &*stack.item == "minecraft:shield" {
                m *= glam::Mat4::from_scale(glam::Vec3::splat(f32::from(shield_size) / 100.0));
            }
            // Seeded by the player id plus the context ordinal.
            let (context, seed) = if left {
                (
                    horizon_assets::item_model::DisplayContext::FirstPersonLeftHand,
                    3,
                )
            } else {
                (
                    horizon_assets::item_model::DisplayContext::FirstPersonRightHand,
                    4,
                )
            };
            let cit_hand = if hand == Hand::Off {
                horizon_client::cit::Hand::Off
            } else {
                horizon_client::cit::Hand::Main
            };
            let state = self.resolve_item_in_hand(&stack, context, Some(&owner), seed, cit_hand);
            // Combat feel Legacy: 1.8.9's pose for a flat item drawn with vanilla's display.
            if self.pvp_legacy_look()
                && !state.layers.is_empty()
                && state
                    .layers
                    .iter()
                    .all(|l| horizon_client::first_person::is_modern_flat_display(&l.matrix, left))
                && let Some(legacy) = horizon_client::first_person::legacy_item_pose(
                    left,
                    inverse_height,
                    attack,
                    pose,
                    hand == Hand::Main && legacy_block,
                )
            {
                m = to_world * legacy;
            }
            runs.push((out.len() as u32, item_id));
            let light = self.world.light(
                eye[0].floor() as i32,
                eye[1].floor() as i32,
                eye[2].floor() as i32,
            );
            self.submit_item_world(
                &state,
                m,
                block_entity_render::vertex_light(light),
                &mut out,
            );
        }
        // The hand has its own submit storage, which never uses improved
        // transparency (`LevelRenderer` alone calls `setUseImprovedTransparency`):
        // a held player head stays classic.
        for vertex in &mut out {
            vertex.layer &= !horizon_client::gfx::OIT_ENTITY;
        }
        (out, runs)
    }
    /// WeatherEffectRenderer: rain and snow columns within the weather radius.
    pub(super) fn weather_geometry(
        &mut self,
        camera: glam::DVec3,
        alpha: f64,
    ) -> Vec<horizon_client::weather::Vertex> {
        use horizon_client::weather;
        let (intensity, _) = self.view_weather(alpha as f32);
        if intensity <= 0.0 {
            return Vec::new();
        }
        let atlas = &self.gui.atlas;
        let (Some(rain_tex), Some(snow_tex)) = (
            atlas.sprites.get("environment/rain").copied(),
            atlas.sprites.get("environment/snow").copied(),
        ) else {
            return Vec::new();
        };
        let (cx, cy, cz) = (
            camera.x.floor() as i32,
            camera.y.floor() as i32,
            camera.z.floor() as i32,
        );
        // The 32x32 direction table supports at most a 15-block radius.
        let radius = self.settings.weather_radius.clamp(0, 15);
        let eye = camera.to_array();
        let mut rain = Vec::new();
        let mut snow_vertices = Vec::new();
        // Saturation keeps extreme camera coordinates from overflowing the loop.
        for z in cz.saturating_sub(radius)..=cz.saturating_add(radius) {
            for x in cx.saturating_sub(radius)..=cx.saturating_add(radius) {
                let top = self.rain_height(x, z);
                let y0 = cy.saturating_sub(radius).max(top);
                let y1 = cy.saturating_add(radius).max(top);
                if y1 == y0 {
                    continue;
                }
                let Some(snow) = self.precipitation(x, cy, z) else {
                    continue;
                };
                let parameters = self.weather_parameters.get(x, z);
                let light = self.world.light(x, top.max(cy), z);
                let coords = i32::from(light & 15) << 4 | i32::from(light >> 4) << 20;
                // Only light brightening is needed here; UV phases stay zero.
                let lc = if snow {
                    let (block, sky) = (coords >> 4 & 15, coords >> 20 & 15);
                    ((block * 3 + 15) / 4) << 4 | ((sky * 3 + 15) / 4) << 20
                } else {
                    coords
                };
                let column = weather::Column {
                    x,
                    z,
                    bottom_y: y0,
                    top_y: y1,
                    u_offset: 0.0,
                    v_offset: 0.0,
                    light_coords: lc,
                };
                let r = if snow { snow_tex } else { rain_tex };
                let vertices = weather::vertices(
                    &column,
                    parameters,
                    snow,
                    eye,
                    radius,
                    intensity,
                    [r.u0, r.v0, r.u1 - r.u0, r.v1 - r.v0],
                );
                if snow {
                    snow_vertices.extend(vertices);
                } else {
                    rain.extend(vertices);
                }
            }
        }
        // Vanilla draws every rain column before the snow ones.
        rain.extend(snow_vertices);
        rain
    }
}

// `destroy_stage_0` .. `destroy_stage_9`: the sprite name by stage, so the
// lookup does not format a string per crack.
const DESTROY_STAGES: [&str; 10] = [
    "block/destroy_stage_0",
    "block/destroy_stage_1",
    "block/destroy_stage_2",
    "block/destroy_stage_3",
    "block/destroy_stage_4",
    "block/destroy_stage_5",
    "block/destroy_stage_6",
    "block/destroy_stage_7",
    "block/destroy_stage_8",
    "block/destroy_stage_9",
];
// `ModelBakery.DESTROY_STAGES_OIT`: with improved transparency the cracks are
// ordinary translucent quads (`OIT_CRUMBLING`) and use their own sprites.
const DESTROY_STAGES_OIT: [&str; 10] = [
    "block/destroy_oit_stage_0",
    "block/destroy_oit_stage_1",
    "block/destroy_oit_stage_2",
    "block/destroy_oit_stage_3",
    "block/destroy_oit_stage_4",
    "block/destroy_oit_stage_5",
    "block/destroy_oit_stage_6",
    "block/destroy_oit_stage_7",
    "block/destroy_oit_stage_8",
    "block/destroy_oit_stage_9",
];

/// The crack sprites drawn: with improved transparency vanilla's own OIT set.
fn crack_stage_names(improved_transparency: bool) -> &'static [&'static str; 10] {
    if improved_transparency {
        &DESTROY_STAGES_OIT
    } else {
        &DESTROY_STAGES
    }
}

/// The crack's sprite size (and stage 0's origin) the crumbling shaders read: of the set drawn,
/// as a resource pack may replace one set and not the other (a 32x pack's `destroy_stage_*`
/// beside vanilla's 16x `destroy_oit_stage_*`, #11164).
pub(super) fn crumbling_sprite(
    sprites: &std::collections::HashMap<String, horizon_client::hud::Rect>,
    improved_transparency: bool,
) -> [f32; 4] {
    sprites
        .get(crack_stage_names(improved_transparency)[0])
        .map_or([0.0; 4], |r| [r.u0, r.v0, r.u1 - r.u0, r.v1 - r.v0])
}

#[cfg(test)]
mod crumbling_sprite_tests {
    use super::*;

    #[test]
    fn the_crack_takes_the_size_of_the_set_it_draws() {
        let rect = |u0: f32, size: f32| horizon_client::hud::Rect {
            u0,
            v0: 0.0,
            u1: u0 + size,
            v1: size,
            w: 16,
            h: 16,
        };
        // A pack's 32x destroy stages beside vanilla's 16x OIT stages, in a 1024-wide atlas.
        let sprites = std::collections::HashMap::from([
            ("block/destroy_stage_0".to_owned(), rect(0.0, 32.0 / 1024.0)),
            (
                "block/destroy_oit_stage_0".to_owned(),
                rect(0.5, 16.0 / 1024.0),
            ),
        ]);
        assert_eq!(
            crumbling_sprite(&sprites, false),
            [0.0, 0.0, 32.0 / 1024.0, 32.0 / 1024.0]
        );
        assert_eq!(
            crumbling_sprite(&sprites, true),
            [0.5, 0.0, 16.0 / 1024.0, 16.0 / 1024.0]
        );
    }
}
/// Controller-local placement of a held item in VR. The item's model is resolved with
/// neutral centered geometry (`[-0.5, 0.5]`, `+X` sprite right, `+Y` up, `+Z` front) and
/// this matrix applies rotation, scale and translation directly in the controller frame
/// (`+X` right, `+Y` up, `-Z` aim/forward). `anchor` is the model's raw pixel-space point
/// (0..1) that should sit at `target`.
#[cfg(target_os = "android")]
fn vr_item_local_matrix(left: bool, stack: &ItemStack, is_block: bool) -> glam::Mat4 {
    use glam::{Mat4, Vec3, Vec4};
    use std::f32::consts::FRAC_1_SQRT_2;

    let id: &str = &stack.item;
    // Direction of the player's centre line in this controller's local frame: +X for the
    // left hand, -X for the right hand.
    let inward = if left { 1.0 } else { -1.0 };
    let basis = |x: Vec3, y: Vec3, z: Vec3| {
        Mat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), Vec4::W)
    };
    let place = |rotation: Mat4, scale: f32, anchor: Vec3, target: Vec3| {
        let model = rotation * Mat4::from_scale(Vec3::splat(scale));
        let anchored = model.transform_point3(anchor - Vec3::splat(0.5));
        Mat4::from_translation(target - anchored) * model
    };
    let rotation = |d: Vec3, e: Vec3| {
        // The textures for weapons and bows lie along the diagonal d = (X + Y) / sqrt(2);
        // e = (-X + Y) / sqrt(2) is their perpendicular in the sprite plane and n = d x e
        // the face normal. X, Y and Z are recovered from d, e and n.
        let normal = d.cross(e);
        basis(
            (d - e) * FRAC_1_SQRT_2,
            (d + e) * FRAC_1_SQRT_2,
            normal,
        )
    };
    if id == "minecraft:bow" || id.ends_with(":bow") {
        // Upright bow: the limb diagonal runs vertically, the wooden arc bulges forward
        // (-Z) and the string faces the player. The hand grips the middle of the arc, a
        // brace height ahead of the string plane.
        let rot = rotation(Vec3::Y, Vec3::NEG_Z);
        place(
            rot,
            0.50,
            Vec3::new(0.25, 0.75, 0.5),
            Vec3::new(inward * 0.035, -0.01, -0.06),
        )
    } else if id == "minecraft:crossbow" || id.ends_with(":crossbow") {
        // Horizontal crossbow: the limb axis is sideways, the stock points down the aim
        // (-Z), and the top face (+Z in the sprite) faces up toward the player's eyes.
        let rot = rotation(Vec3::X, Vec3::NEG_Z);
        place(
            rot,
            0.42,
            Vec3::new(0.65, 0.35, 0.5),
            Vec3::new(inward * 0.04, -0.015, -0.03),
        )
    } else if id.ends_with("_spear") {
        // Spears thrust down the aim (-Z), rolled up and inward so the face is visible.
        let forward = Vec3::NEG_Z;
        let roll = 30f32.to_radians();
        let normal = Vec3::new(inward * roll.sin(), roll.cos(), 0.0).normalize();
        let across = normal.cross(forward).normalize();
        let rot = rotation(forward, across);
        place(
            rot,
            0.50,
            Vec3::new(0.20, 0.20, 0.5),
            Vec3::new(inward * 0.04, -0.015, -0.015),
        )
    } else if id.ends_with("_axe") {
        // An axe is held upright with its cutting edge pointing down the aim (-Z): turn the
        // upright icon around the vertical axis so the blade faces forward instead of sideways.
        let tilt = if left { 30.0f32 } else { 60.0f32 };
        let turn = if left { 90.0f32 } else { -90.0f32 };
        let rot = Mat4::from_rotation_y(turn.to_radians())
            * Mat4::from_rotation_z(tilt.to_radians());
        place(
            rot,
            0.50,
            Vec3::new(0.20, 0.20, 0.5),
            Vec3::new(inward * 0.03, -0.03, -0.02),
        )
    } else if id.ends_with("_sword")
        || id.ends_with("_pickaxe")
        || id.ends_with("_shovel")
        || id.ends_with("_hoe")
        || id.ends_with("trident")
    {
        // Handheld tools and swords are held upright like vanilla's first-person view: the
        // icon faces the player (+Z) and its handle-to-head diagonal is turned from 45 degrees
        // to mostly up, tilted 15 degrees inward, with the grip at the palm.
        let tilt = if left { 30.0f32 } else { 60.0f32 };
        let rot = Mat4::from_rotation_z(tilt.to_radians());
        place(
            rot,
            0.50,
            Vec3::new(0.20, 0.20, 0.5),
            Vec3::new(inward * 0.03, -0.03, -0.02),
        )
    } else if id == "minecraft:torch" || id.ends_with(":torch") || id.ends_with("_torch") {
        // Torch upright in the hand, flame up and sprite facing the player.
        place(
            Mat4::IDENTITY,
            0.42,
            Vec3::new(0.5, 0.03, 0.5),
            Vec3::new(inward * 0.05, -0.06, -0.04),
        )
    } else if is_block {
        // Blocks sit just ahead of the palm, turned so a vertical corner faces the player
        // and the top is visible from above.
        let rot = Mat4::from_rotation_y(45f32.to_radians());
        place(
            rot,
            0.36,
            Vec3::new(0.5, 0.5, 0.5),
            Vec3::new(inward * 0.045, 0.01, -0.08),
        )
    } else {
        // Flat generated items sit upright facing the player, as the inventory icon.
        place(
            Mat4::IDENTITY,
            0.38,
            Vec3::new(0.5, 0.5, 0.5),
            Vec3::new(inward * 0.04, 0.01, -0.08),
        )
    }
}

/// Place a player arm model (raw model units) at the tracked controller either as a free
/// forearm following only the controller (default) or anchored from the player's shoulder
/// to the hand. Both modes use the slimmer VR arm proportions.
#[cfg(target_os = "android")]
fn vr_arm_matrix(
    arm: &horizon_client::mobs::Part,
    _left: bool,
    pose: &super::vr::VrHandRenderPose,
) -> glam::Mat4 {
    use glam::{Mat3, Mat4, Quat, Vec3};
    let hand_pos = pose.position;
    let hand_rot = pose.orientation;
    let world_scale = pose.scale;
    let scale_factor = if world_scale.is_finite() && world_scale > 0.0 {
        world_scale
    } else {
        1.0
    };
    let z_rot = if _left { -0.1 } else { 0.1 };
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for poly in &arm.polygons {
        for v in poly.vertices {
            let p = Vec3::new(v[0], v[1], v[2]);
            min = min.min(p);
            max = max.max(p);
        }
    }
    let hand_raw_m = if min.is_finite() && max.is_finite() {
        Vec3::new((min.x + max.x) * 0.5, max.y, (min.z + max.z) * 0.5) / 16.0
    } else {
        Vec3::new(0.0, 10.0 / 16.0, 0.0)
    };
    let raw_length = if min.is_finite() && max.is_finite() {
        ((max.y - min.y) / 16.0).max(0.05)
    } else {
        0.75
    };
    let pose_data = arm.pose;
    let part_t = Mat4::from_translation(Vec3::new(pose_data[0], pose_data[1], pose_data[2]) / 16.0);
    let part_r = Mat4::from_rotation_z(z_rot);
    let part_s = Mat4::from_scale(Vec3::new(pose_data[6], pose_data[7], pose_data[8]));
    let part = part_t * part_r * part_s;
    let thickness = 0.50 * scale_factor;

    if pose.arm_mode == horizon_xr::ArmMode::Forearm {
        // Free forearm: extends backwards from the tracked hand along the controller's aim
        // axis, completely independent of the player's shoulder position.
        let desired = Quat::from_mat3(&Mat3::from_cols(Vec3::X, Vec3::NEG_Z, Vec3::Y));
        let length_scale = 0.46 * scale_factor;
        return Mat4::from_translation(hand_pos)
            * Mat4::from_quat(pose.forearm_orientation)
            * Mat4::from_quat(desired)
            * Mat4::from_scale(Vec3::new(thickness, length_scale, thickness))
            * Mat4::from_translation(-hand_raw_m)
            * part.inverse();
    }

    let shoulder = pose.shoulder;
    let offset = hand_pos - shoulder;
    let distance = offset.length();
    let arm_dir = if distance.is_finite() && distance > 1.0e-4 {
        offset / distance
    } else {
        hand_rot * Vec3::NEG_Z
    };
    // Controller roll reference projected perpendicular to the shoulder-hand line.
    let mut x = hand_rot * Vec3::X;
    x -= arm_dir * x.dot(arm_dir);
    if x.length_squared() < 1.0e-4 {
        let mut y_hint = hand_rot * Vec3::Y;
        y_hint -= arm_dir * y_hint.dot(arm_dir);
        x = y_hint;
    }
    if x.length_squared() < 1.0e-4 {
        let alt = if arm_dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::Z };
        x = alt - arm_dir * alt.dot(arm_dir);
    }
    let x = x.normalize();
    let z = x.cross(arm_dir).normalize();
    let rotation = Quat::from_mat3(&Mat3::from_cols(x, arm_dir, z));
    let length_scale = if distance.is_finite() && distance > 1.0e-4 {
        (distance / raw_length).clamp(0.30, 1.45)
    } else {
        1.0
    };
    Mat4::from_translation(hand_pos)
        * Mat4::from_quat(rotation)
        * Mat4::from_scale(Vec3::new(thickness, length_scale, thickness))
        * Mat4::from_translation(-hand_raw_m)
        * part.inverse()
}
