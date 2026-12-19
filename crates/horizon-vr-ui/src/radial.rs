//! Pure radial menu selection: angle/deadzone mapping with angular and
//! radial hysteresis, for stick input or a controller pose ray.
//!
//! Slot `0` is at the top (`+Y`), and slots run clockwise around the circle.
//! [`RadialMenu::update`] accepts a 2D vector whose `x` is right and `y` is
//! up (a stick sample, or a pose ray's local plane offset normalized by a
//! radius); [`RadialMenu::update_ray`] intersects an aim pose with a menu
//! plane first and feeds the resulting vector to the same state machine.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::panel::{Pose, is_valid_pose};

/// Default slot count around the circle.
pub const DEFAULT_RADIAL_SLOTS: usize = 8;
/// Default radius/deadzone that enters a selection.
pub const DEFAULT_RADIAL_DEADZONE: f32 = 0.25;
/// Default radius below which an existing selection is released.
pub const DEFAULT_RADIAL_RELEASE_DEADZONE: f32 = 0.18;
/// Default angular margin (degrees) past a wedge boundary before switching.
pub const DEFAULT_RADIAL_ANGLE_HYSTERESIS_DEGREES: f32 = 5.0;

/// Errors validating a [`RadialConfig`].
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum RadialConfigError {
    #[error("radial menu needs at least one slot")]
    ZeroSlots,
    #[error("radial deadzone must be finite and within 0..=1 (got {0})")]
    InvalidDeadzone(f32),
    #[error("radial release_deadzone {release} must be finite and within 0..={deadzone}")]
    InvalidReleaseDeadzone { release: f32, deadzone: f32 },
    #[error("radial angle_hysteresis_degrees must be finite and within 0..{max} (got {value})")]
    InvalidAngleHysteresis { value: f32, max: f32 },
}

/// Tunables for a [`RadialMenu`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RadialConfig {
    /// Number of slots around the circle (`>= 1`).
    pub slots: usize,
    /// Minimum vector magnitude that enters a selection (`0..=1`).
    pub deadzone: f32,
    /// Magnitude at or below which an existing selection clears (`0..=deadzone`).
    pub release_deadzone: f32,
    /// Angular margin in degrees past a wedge boundary before switching to a
    /// neighbor; must be `0..180 / slots`.
    pub angle_hysteresis_degrees: f32,
}

impl Default for RadialConfig {
    fn default() -> Self {
        Self {
            slots: DEFAULT_RADIAL_SLOTS,
            deadzone: DEFAULT_RADIAL_DEADZONE,
            release_deadzone: DEFAULT_RADIAL_RELEASE_DEADZONE,
            angle_hysteresis_degrees: DEFAULT_RADIAL_ANGLE_HYSTERESIS_DEGREES,
        }
    }
}

impl RadialConfig {
    pub fn validate(&self) -> Result<(), RadialConfigError> {
        if self.slots == 0 {
            return Err(RadialConfigError::ZeroSlots);
        }
        if !self.deadzone.is_finite() || !(0.0..=1.0).contains(&self.deadzone) {
            return Err(RadialConfigError::InvalidDeadzone(self.deadzone));
        }
        if !self.release_deadzone.is_finite()
            || self.release_deadzone < 0.0
            || self.release_deadzone > self.deadzone
        {
            return Err(RadialConfigError::InvalidReleaseDeadzone {
                release: self.release_deadzone,
                deadzone: self.deadzone,
            });
        }
        let max_hysteresis = 180.0 / self.slots as f32;
        if !self.angle_hysteresis_degrees.is_finite()
            || self.angle_hysteresis_degrees < 0.0
            || self.angle_hysteresis_degrees >= max_hysteresis
        {
            return Err(RadialConfigError::InvalidAngleHysteresis {
                value: self.angle_hysteresis_degrees,
                max: max_hysteresis,
            });
        }
        Ok(())
    }
}

/// Radial selection state with enter/release deadzone and angular hysteresis.
#[derive(Clone, Debug)]
pub struct RadialMenu {
    config: RadialConfig,
    selected: Option<usize>,
}

impl Default for RadialMenu {
    fn default() -> Self {
        Self::new(RadialConfig::default()).expect("default radial config is valid")
    }
}

impl RadialMenu {
    /// Creates an empty radial menu after validating `config`.
    pub fn new(config: RadialConfig) -> Result<Self, RadialConfigError> {
        config.validate()?;
        Ok(Self {
            config,
            selected: None,
        })
    }

    pub fn config(&self) -> &RadialConfig {
        &self.config
    }

    /// Currently selected slot, if any.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Clears the selection (for example when closing the menu).
    pub fn reset(&mut self) {
        self.selected = None;
    }

    /// Updates the selection from a 2D direction/offset (`+X` right, `+Y` up)
    /// and returns the selected slot.
    ///
    /// Entering a selection requires `magnitude >= deadzone` (and a non-zero
    /// vector). Once selected, it is kept until `magnitude <= release_deadzone`
    /// and stays on the current slot while the direction is still within the
    /// angular hysteresis margin across a wedge boundary.
    pub fn update(&mut self, vector: Vec2) -> Option<usize> {
        let vector = if vector.is_finite() {
            vector
        } else {
            Vec2::ZERO
        };
        let magnitude = vector.length();
        let Some(current) = self.selected else {
            if magnitude > 0.0 && magnitude >= self.config.deadzone {
                self.selected = Some(self.slot_for_vector(vector));
            }
            return self.selected;
        };

        if magnitude <= self.config.release_deadzone {
            self.selected = None;
            return None;
        }

        let candidate = self.slot_for_vector(vector);
        if candidate == current {
            return self.selected;
        }
        let half_wedge = PI / self.config.slots as f32;
        let hysteresis = self.config.angle_hysteresis_degrees.to_radians();
        let theta = vector.y.atan2(vector.x);
        // Keep the current slot until the direction leaves the wedge expanded
        // by the hysteresis margin. Comparing against the current slot (rather
        // than requiring the candidate to be deep inside its own wedge) keeps
        // hysteresis around the crossed boundary from trapping or skipping
        // slots when the pointer jumps near a candidate's boundary.
        let current_distance = angular_distance(theta, self.slot_center_angle(current));
        if current_distance > half_wedge + hysteresis {
            self.selected = Some(candidate);
        }
        self.selected
    }

    /// Updates the selection from a controller aim ray intersecting the radial
    /// menu plane at `plane_pose`, normalized by `radius_m`.
    ///
    /// A ray that misses the plane, points parallel/behind, or an invalid
    /// plane/aim/radius is treated as a neutral vector (which releases the
    /// selection once below `release_deadzone`).
    pub fn update_ray(&mut self, plane_pose: Pose, aim: Pose, radius_m: f32) -> Option<usize> {
        let vector = Self::ray_vector(plane_pose, aim, radius_m).unwrap_or(Vec2::ZERO);
        self.update(vector)
    }

    /// Intersects `aim`'s forward ray with the local `z = 0` plane of
    /// `plane_pose` and returns the local `(x, y)` hit divided by `radius_m`.
    ///
    /// Returns `None` when a pose is invalid, the radius is not finite and
    /// positive, the ray is parallel/behind the plane, or the hit is not
    /// finite.
    pub fn ray_vector(plane_pose: Pose, aim: Pose, radius_m: f32) -> Option<Vec2> {
        if !is_valid_pose(plane_pose)
            || !is_valid_pose(aim)
            || !radius_m.is_finite()
            || radius_m <= 0.0
        {
            return None;
        }
        let inverse = plane_pose.inverse();
        let local_origin = inverse.transform_point(aim.position);
        let local_direction = inverse.transform_vector(aim.forward());
        if !local_origin.is_finite() || !local_direction.is_finite() {
            return None;
        }
        if local_origin.z < 0.0 || local_direction.z.abs() <= 1e-6 {
            return None;
        }
        let distance = -local_origin.z / local_direction.z;
        if !distance.is_finite() || distance < 0.0 {
            return None;
        }
        let point = local_origin + local_direction * distance;
        if !point.is_finite() {
            return None;
        }
        Some(Vec2::new(point.x / radius_m, point.y / radius_m))
    }

    fn slot_for_vector(&self, vector: Vec2) -> usize {
        let slots = self.config.slots;
        let wedge = TAU / slots as f32;
        let theta = vector.y.atan2(vector.x);
        let clockwise_from_up = (FRAC_PI_2 - theta).rem_euclid(TAU);
        let index = ((clockwise_from_up / wedge) + 0.5).floor() as usize;
        index % slots
    }

    fn slot_center_angle(&self, slot: usize) -> f32 {
        FRAC_PI_2 - slot as f32 * TAU / self.config.slots as f32
    }
}

fn angular_distance(a: f32, b: f32) -> f32 {
    let diff = (a - b + PI).rem_euclid(TAU) - PI;
    diff.abs()
}

#[cfg(test)]
mod tests {
    use glam::{Quat, Vec3};

    use super::*;

    fn direction(angle_degrees: f32, length: f32) -> Vec2 {
        let angle = angle_degrees.to_radians();
        Vec2::new(angle.cos() * length, angle.sin() * length)
    }

    #[test]
    fn default_config_is_valid_and_invalid_configs_are_rejected() {
        assert!(RadialConfig::default().validate().is_ok());
        assert!(RadialMenu::default().selected().is_none());

        for (config, label) in [
            (
                RadialConfig {
                    slots: 0,
                    ..RadialConfig::default()
                },
                "zero slots",
            ),
            (
                RadialConfig {
                    deadzone: f32::NAN,
                    ..RadialConfig::default()
                },
                "nan deadzone",
            ),
            (
                RadialConfig {
                    deadzone: -0.1,
                    ..RadialConfig::default()
                },
                "negative deadzone",
            ),
            (
                RadialConfig {
                    deadzone: 1.1,
                    ..RadialConfig::default()
                },
                "deadzone > 1",
            ),
            (
                RadialConfig {
                    release_deadzone: 0.3,
                    deadzone: 0.25,
                    ..RadialConfig::default()
                },
                "release > deadzone",
            ),
            (
                RadialConfig {
                    release_deadzone: -0.01,
                    ..RadialConfig::default()
                },
                "negative release",
            ),
            (
                RadialConfig {
                    angle_hysteresis_degrees: -1.0,
                    ..RadialConfig::default()
                },
                "negative hysteresis",
            ),
            (
                RadialConfig {
                    angle_hysteresis_degrees: 22.5,
                    ..RadialConfig::default()
                },
                "hysteresis >= half wedge (8 slots)",
            ),
            (
                RadialConfig {
                    slots: 64,
                    ..RadialConfig::default()
                },
                "default hysteresis too wide for 64 slots",
            ),
        ] {
            assert!(
                RadialMenu::new(config).is_err(),
                "config should be rejected: {label}"
            );
        }
    }

    #[test]
    fn eight_slots_are_clockwise_from_the_top() {
        let mut menu = RadialMenu::default();
        for slot in 0..8 {
            let angle = 90.0 - slot as f32 * 45.0;
            assert_eq!(
                menu.update(direction(angle, 1.0)),
                Some(slot),
                "slot {slot}"
            );
        }
        assert_eq!(
            menu.update(direction(90.0 + 0.5, 1.0)),
            Some(0),
            "just left of straight up is still the top slot"
        );
        let cases = [
            (Vec2::new(0.0, 1.0), 0usize),
            (Vec2::new(1.0, 1.0), 1),
            (Vec2::new(1.0, 0.0), 2),
            (Vec2::new(1.0, -1.0), 3),
            (Vec2::new(0.0, -1.0), 4),
            (Vec2::new(-1.0, -1.0), 5),
            (Vec2::new(-1.0, 0.0), 6),
            (Vec2::new(-1.0, 1.0), 7),
        ];
        for (vector, slot) in cases {
            menu.reset();
            assert_eq!(menu.update(vector), Some(slot), "vector {vector:?}");
        }
    }

    #[test]
    fn deadzone_enter_hold_and_release_have_hysteresis() {
        let mut menu = RadialMenu::new(RadialConfig {
            deadzone: 0.3,
            release_deadzone: 0.2,
            ..RadialConfig::default()
        })
        .unwrap();

        assert_eq!(menu.update(direction(90.0, 0.29)), None);
        assert_eq!(menu.update(direction(90.0, 0.3)), Some(0));
        assert_eq!(
            menu.update(direction(90.0, 0.25)),
            Some(0),
            "kept between release and enter deadzones"
        );
        assert_eq!(menu.update(direction(90.0, 0.2)), None);
        assert_eq!(
            menu.update(direction(90.0, 0.25)),
            None,
            "must re-cross the enter deadzone"
        );
        assert_eq!(menu.update(direction(90.0, 0.31)), Some(0));

        // Zero, non-finite and malformed vectors are neutral.
        menu.reset();
        assert_eq!(menu.update(Vec2::ZERO), None);
        assert_eq!(menu.update(Vec2::new(f32::NAN, 1.0)), None);
        assert_eq!(menu.update(Vec2::new(f32::INFINITY, 0.0)), None);
        assert_eq!(menu.update(Vec2::new(0.0, 1.0)), Some(0));
        assert_eq!(
            menu.update(Vec2::new(f32::NAN, f32::NAN)),
            None,
            "a non-finite vector is neutral and releases"
        );
    }

    #[test]
    fn angular_hysteresis_requires_crossing_the_margin() {
        let mut menu = RadialMenu::new(RadialConfig {
            deadzone: 0.2,
            release_deadzone: 0.1,
            angle_hysteresis_degrees: 5.0,
            slots: 8,
        })
        .unwrap();
        // Slot 0 centre is at 90 degrees, slot 1 at 45 degrees. The boundary
        // is 67.5 degrees; switching needs to get 5 degrees past it.
        assert_eq!(menu.update(direction(90.0, 1.0)), Some(0));
        assert_eq!(menu.update(direction(67.5, 1.0)), Some(0));
        assert_eq!(
            menu.update(direction(65.0, 1.0)),
            Some(0),
            "2.5 degrees past boundary stays on slot 0"
        );
        assert_eq!(
            menu.update(direction(62.0, 1.0)),
            Some(1),
            "7.5 degrees past boundary switches"
        );
        assert_eq!(
            menu.update(direction(65.0, 1.0)),
            Some(1),
            "returning near the boundary keeps slot 1"
        );
        assert_eq!(
            menu.update(direction(70.0, 1.0)),
            Some(1),
            "2.5 degrees back over the boundary stays on slot 1"
        );
        assert_eq!(menu.update(direction(75.0, 1.0)), Some(0));

        // With zero hysteresis, any crossing of the boundary switches.
        let mut immediate = RadialMenu::new(RadialConfig {
            angle_hysteresis_degrees: 0.0,
            ..RadialConfig::default()
        })
        .unwrap();
        assert_eq!(immediate.update(direction(90.0, 1.0)), Some(0));
        assert_eq!(immediate.update(direction(67.4, 1.0)), Some(1));
        assert_eq!(immediate.update(direction(90.0, 1.0)), Some(0));
    }

    #[test]
    fn continuous_crossings_around_the_wheel_reach_every_slot() {
        // Fine steps around the full wheel must visit every slot in order.
        let mut menu = RadialMenu::default();
        let mut visited = std::collections::BTreeSet::new();
        for step in 0..360 {
            let selection = menu.update(direction(90.0 - step as f32, 1.0));
            assert!(selection.is_some());
            visited.insert(selection.unwrap());
        }
        assert_eq!(visited.len(), 8);

        // Coarser frame-to-frame steps (36 degrees) must not get trapped in
        // the angular hysteresis band near a boundary and skip slots.
        let mut coarse = RadialMenu::default();
        let mut coarse_seen = std::collections::BTreeSet::new();
        for step in 0..11 {
            let selection = coarse.update(direction(step as f32 * 36.0, 1.0));
            coarse_seen.insert(selection.unwrap());
        }
        assert_eq!(coarse_seen.len(), 8, "visited slots: {coarse_seen:?}");

        // A held direction near a boundary switches once the margin is crossed
        // and does not stay stuck when moving onward around the wheel.
        let mut hold = RadialMenu::new(RadialConfig {
            angle_hysteresis_degrees: 5.0,
            ..RadialConfig::default()
        })
        .unwrap();
        assert_eq!(hold.update(direction(90.0, 1.0)), Some(0));
        assert_eq!(hold.update(direction(65.0, 1.0)), Some(0));
        assert_eq!(hold.update(direction(60.0, 1.0)), Some(1));
        assert_eq!(hold.update(direction(30.0, 1.0)), Some(1));
        assert_eq!(hold.update(direction(20.0, 1.0)), Some(1));
        assert_eq!(hold.update(direction(15.0, 1.0)), Some(2));
    }

    #[test]
    fn slot_count_is_configurable() {
        let mut four = RadialMenu::new(RadialConfig {
            slots: 4,
            ..RadialConfig::default()
        })
        .unwrap();
        for (angle, slot) in [(90.0, 0), (0.0, 1), (-90.0, 2), (180.0, 3)] {
            assert_eq!(four.update(direction(angle, 1.0)), Some(slot));
        }

        let mut twelve = RadialMenu::new(RadialConfig {
            slots: 12,
            angle_hysteresis_degrees: 2.0,
            ..RadialConfig::default()
        })
        .unwrap();
        for slot in 0..12 {
            let angle = 90.0 - slot as f32 * 30.0;
            assert_eq!(twelve.update(direction(angle, 1.0)), Some(slot));
        }

        let mut single = RadialMenu::new(RadialConfig {
            slots: 1,
            angle_hysteresis_degrees: 0.0,
            ..RadialConfig::default()
        })
        .unwrap();
        assert_eq!(single.update(direction(0.0, 1.0)), Some(0));
        assert_eq!(single.update(direction(200.0, 0.01)), None);
    }

    #[test]
    fn pose_ray_selects_slots_and_misses_release() {
        let mut menu = RadialMenu::default();
        let plane = Pose::IDENTITY;

        let aim = Pose::from_translation(Vec3::new(0.6, 0.6, 2.0));
        assert_eq!(menu.update_ray(plane, aim, 1.0), Some(1));

        let center = Pose::from_translation(Vec3::new(0.0, 0.0, 2.0));
        assert_eq!(menu.update_ray(plane, center, 1.0), None);

        let up = Pose::from_translation(Vec3::new(0.0, 0.8, 2.0));
        assert_eq!(menu.update_ray(plane, up, 1.0), Some(0));

        // A parallel ray or an invalid radius counts as a miss and releases.
        let parallel = Pose::new(Vec3::new(0.0, 0.8, 2.0), Quat::from_rotation_y(FRAC_PI_2));
        assert_eq!(RadialMenu::ray_vector(plane, parallel, 1.0), None);
        assert_eq!(menu.update_ray(plane, parallel, 1.0), None);
        assert_eq!(menu.update_ray(plane, up, 0.0), None);
        assert_eq!(menu.update_ray(plane, up, f32::NAN), None);

        // Rotated/translated plane: ray from its local +Z front hits local
        // (0.5, 0.5) -> up-right slot.
        let plane_pose = Pose::new(Vec3::new(1.0, 2.0, -3.0), Quat::from_rotation_y(FRAC_PI_2));
        let local_target = Vec3::new(0.5, 0.5, 0.0);
        let origin_local = Vec3::new(0.5, 0.5, 2.0);
        let aim_pose = Pose::new(
            plane_pose.transform_point(origin_local),
            plane_pose.orientation,
        );
        let vector = RadialMenu::ray_vector(plane_pose, aim_pose, 1.0).unwrap();
        assert!((vector.x - 0.5).abs() < 1e-4, "vector {vector:?}");
        assert!((vector.y - 0.5).abs() < 1e-4, "vector {vector:?}");
        assert_eq!(menu.update_ray(plane_pose, aim_pose, 1.0), Some(1));
        assert_eq!(
            plane_pose.transform_point(local_target).x,
            1.0,
            "sanity check of local target"
        );

        // Behind the plane is rejected.
        let behind = Pose::new(
            plane_pose.transform_point(Vec3::new(0.0, 0.0, -2.0)),
            plane_pose.orientation,
        );
        assert_eq!(RadialMenu::ray_vector(plane_pose, behind, 1.0), None);
    }
}
