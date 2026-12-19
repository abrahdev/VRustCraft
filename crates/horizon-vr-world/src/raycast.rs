//! Voxel DDA raycasting and hand/head block target selection.
//!
//! The raycast walks the voxel grid with the Amanatides-Woo DDA. The cell containing
//! the origin is checked first: if it is solid, the hit is at the origin (distance 0)
//! on the face opposite the ray's dominant direction. Otherwise only cells entered
//! after crossing faces are tested. It handles negative and zero direction components
//! and breaks exact axis ties deterministically in X, then Y, then Z order. Directions
//! are normalized internally, so [`RayHit::distance`] and [`VoxelRay::max_distance`]
//! are measured in world units (blocks/metres).

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Default survival block reach of a controller/hand aim ray, in blocks.
pub const DEFAULT_HAND_REACH: f32 = 4.5;
/// Default survival block reach of the HMD/head gaze fallback ray, in blocks.
pub const DEFAULT_HEAD_REACH: f32 = 4.5;
/// Default survival entity interaction reach, in blocks.
pub const DEFAULT_ENTITY_REACH: f32 = 3.0;
/// Default click cooldown for [`TargetSelector`], in seconds.
pub const DEFAULT_CLICK_COOLDOWN: f32 = 0.2;

/// Relative tolerance used when comparing DDA entry distances against `max_distance`.
const DISTANCE_TOLERANCE: f64 = 1.0e-6;

/// Safety cap for a single traversal; even a huge reach cannot spin forever.
const MAX_DDA_STEPS: u32 = 1_000_000;

/// A cardinal block face, named by its outward normal in Minecraft convention
/// (`North = -Z`, `South = +Z`, `West = -X`, `East = +X`, `Down = -Y`, `Up = +Y`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockFace {
    West,
    East,
    Down,
    Up,
    North,
    South,
}

impl BlockFace {
    pub const ALL: [BlockFace; 6] = [
        BlockFace::West,
        BlockFace::East,
        BlockFace::Down,
        BlockFace::Up,
        BlockFace::North,
        BlockFace::South,
    ];

    /// Outward normal of the face, pointing from the block toward the ray origin.
    pub const fn normal(self) -> [i32; 3] {
        match self {
            BlockFace::West => [-1, 0, 0],
            BlockFace::East => [1, 0, 0],
            BlockFace::Down => [0, -1, 0],
            BlockFace::Up => [0, 1, 0],
            BlockFace::North => [0, 0, -1],
            BlockFace::South => [0, 0, 1],
        }
    }

    /// Returns the face with a unit cardinal normal, or `None` for any other vector.
    pub const fn from_normal(normal: [i32; 3]) -> Option<Self> {
        match normal {
            [-1, 0, 0] => Some(BlockFace::West),
            [1, 0, 0] => Some(BlockFace::East),
            [0, -1, 0] => Some(BlockFace::Down),
            [0, 1, 0] => Some(BlockFace::Up),
            [0, 0, -1] => Some(BlockFace::North),
            [0, 0, 1] => Some(BlockFace::South),
            _ => None,
        }
    }

    /// The face on the opposite side of the block.
    pub const fn opposite(self) -> Self {
        match self {
            BlockFace::West => BlockFace::East,
            BlockFace::East => BlockFace::West,
            BlockFace::Down => BlockFace::Up,
            BlockFace::Up => BlockFace::Down,
            BlockFace::North => BlockFace::South,
            BlockFace::South => BlockFace::North,
        }
    }
}

/// A voxel ray in world space.
///
/// `direction` need not be unit length; [`VoxelRay::new`] normalizes a valid direction
/// and [`VoxelRay::raycast`] normalizes again if the fields were built directly.
/// `max_distance` is measured in blocks/metres along the normalized direction.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct VoxelRay {
    pub origin: Vec3,
    pub direction: Vec3,
    pub max_distance: f32,
}

impl VoxelRay {
    /// Builds a ray with a normalized direction; an invalid (zero/non-finite) direction
    /// becomes zero so [`VoxelRay::raycast`] returns `None`.
    pub fn new(origin: Vec3, direction: Vec3, max_distance: f32) -> Self {
        Self {
            origin,
            direction: normalize_direction(direction).unwrap_or(Vec3::ZERO),
            max_distance,
        }
    }

    /// Casts the ray through the voxel grid, returning the first solid voxel entered.
    ///
    /// `is_solid` is queried first with the block containing `origin`; if that block is
    /// solid, the hit is reported at distance `0` with the cardinal face opposite the
    /// ray's dominant direction (ties resolve in X, then Y, then Z order). Otherwise the
    /// DDA tests each cell reached after crossing a face. At an exact boundary crossing
    /// on two or three axes simultaneously, the axis tie resolves in X, then Y, then Z
    /// order (each crossing consumes a DDA step at the same distance).
    ///
    /// A hit at distance `d` is accepted when `d <= max_distance` within a small
    /// floating-point tolerance; [`RayHit::distance`] is clamped to `max_distance` so it
    /// never exceeds the requested reach. Invalid origin/direction or a non-positive or
    /// non-finite `max_distance` returns `None`.
    pub fn raycast(&self, mut is_solid: impl FnMut([i32; 3]) -> bool) -> Option<RayHit> {
        if !self.origin.is_finite() || !self.max_distance.is_finite() || self.max_distance <= 0.0 {
            return None;
        }
        let direction = normalize_direction(self.direction)?;
        let origin = [
            f64::from(self.origin.x),
            f64::from(self.origin.y),
            f64::from(self.origin.z),
        ];
        let dir = [
            f64::from(direction.x),
            f64::from(direction.y),
            f64::from(direction.z),
        ];

        let mut voxel = [0i64; 3];
        let mut lower = [0.0f64; 3];
        for axis in 0..3 {
            let floored = origin[axis].floor();
            if !floored.is_finite()
                || floored < f64::from(i32::MIN)
                || floored > f64::from(i32::MAX)
            {
                return None;
            }
            voxel[axis] = floored as i64;
            lower[axis] = floored;
        }

        let origin_block = [voxel[0] as i32, voxel[1] as i32, voxel[2] as i32];
        if is_solid(origin_block) {
            let mut dominant = 0usize;
            let mut dominant_abs = dir[0].abs();
            for axis in 1..3 {
                let abs = dir[axis].abs();
                if abs > dominant_abs {
                    dominant_abs = abs;
                    dominant = axis;
                }
            }
            let positive = dir[dominant] > 0.0;
            let (normal, face) = match dominant {
                0 if positive => ([-1, 0, 0], BlockFace::West),
                0 => ([1, 0, 0], BlockFace::East),
                1 if positive => ([0, -1, 0], BlockFace::Down),
                1 => ([0, 1, 0], BlockFace::Up),
                _ if positive => ([0, 0, -1], BlockFace::North),
                _ => ([0, 0, 1], BlockFace::South),
            };
            return Some(RayHit {
                block: origin_block,
                normal,
                distance: 0.0,
                face,
            });
        }

        let mut step = [0i64; 3];
        let mut t_max = [f64::INFINITY; 3];
        let mut t_delta = [f64::INFINITY; 3];
        for axis in 0..3 {
            if dir[axis] > 0.0 {
                step[axis] = 1;
                t_max[axis] = (lower[axis] + 1.0 - origin[axis]) / dir[axis];
                t_delta[axis] = 1.0 / dir[axis];
            } else if dir[axis] < 0.0 {
                step[axis] = -1;
                let component = -dir[axis];
                t_max[axis] = (origin[axis] - lower[axis]) / component;
                t_delta[axis] = 1.0 / component;
            }
        }

        let max_distance = f64::from(self.max_distance);
        let limit = max_distance + DISTANCE_TOLERANCE * max_distance.max(1.0);
        let mut steps = 0u32;
        loop {
            // Deterministic tie-break: X, then Y, then Z. Strict comparisons keep the
            // earlier axis when distances are exactly equal.
            let mut axis = 0usize;
            let mut best = t_max[0];
            if t_max[1] < best {
                axis = 1;
                best = t_max[1];
            }
            if t_max[2] < best {
                axis = 2;
                best = t_max[2];
            }
            if !best.is_finite() || best > limit {
                return None;
            }
            steps = steps.saturating_add(1);
            if steps > MAX_DDA_STEPS {
                return None;
            }
            let next = voxel[axis] + step[axis];
            if next < i64::from(i32::MIN) || next > i64::from(i32::MAX) {
                return None;
            }
            voxel[axis] = next;
            let block = [voxel[0] as i32, voxel[1] as i32, voxel[2] as i32];
            if is_solid(block) {
                let (normal, face) = match (axis, step[axis]) {
                    (0, 1) => ([-1, 0, 0], BlockFace::West),
                    (0, -1) => ([1, 0, 0], BlockFace::East),
                    (1, 1) => ([0, -1, 0], BlockFace::Down),
                    (1, -1) => ([0, 1, 0], BlockFace::Up),
                    (2, 1) => ([0, 0, -1], BlockFace::North),
                    (2, -1) => ([0, 0, 1], BlockFace::South),
                    _ => return None,
                };
                let distance = best.clamp(0.0, max_distance) as f32;
                return Some(RayHit {
                    block,
                    normal,
                    distance,
                    face,
                });
            }
            t_max[axis] += t_delta[axis];
        }
    }
}

/// Free-function form of [`VoxelRay::raycast`].
pub fn raycast_voxels(ray: &VoxelRay, is_solid: impl FnMut([i32; 3]) -> bool) -> Option<RayHit> {
    ray.raycast(is_solid)
}

/// The first solid voxel hit by a [`VoxelRay`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RayHit {
    /// Integer block coordinates of the hit voxel.
    pub block: [i32; 3],
    /// Outward normal of the entered face, pointing toward the ray origin.
    pub normal: [i32; 3],
    /// Distance along the normalized ray from the origin to the entered face.
    pub distance: f32,
    /// Cardinal face corresponding to [`RayHit::normal`].
    pub face: BlockFace,
}

impl RayHit {
    /// The block position adjacent to the hit face (`block + normal`), checked for
    /// `i32` overflow.
    pub fn adjacent(&self) -> Option<[i32; 3]> {
        Some([
            self.block[0].checked_add(self.normal[0])?,
            self.block[1].checked_add(self.normal[1])?,
            self.block[2].checked_add(self.normal[2])?,
        ])
    }
}

/// Which aim ray produced the selected target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AimSource {
    Hand,
    Head,
}

/// Which ray wins when both the hand ray and the head ray hit within reach.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AimPriority {
    /// Pick the hit with the smallest actual distance along its ray; exact ties prefer
    /// the hand ray.
    Nearest,
    /// Prefer a hand-ray hit within reach (the default), regardless of the head hit's
    /// distance; fall back to the head ray only when the hand ray misses.
    #[default]
    Hand,
    /// Always prefer a head-ray hit within reach, regardless of the hand hit's distance.
    Head,
}

/// Reach and click-cooldown configuration for [`TargetSelector`].
///
/// Defaults follow vanilla survival reach: 4.5 blocks for block targeting (both the
/// hand aim ray and the head/eye fallback) and 3.0 blocks for entities. By default the
/// hand aim ray wins when both rays hit (`AimPriority::Hand`) so HMD gaze cannot steal
/// manual aim; set `aim_priority` to `Nearest` or `Head` to override. Set the reach
/// fields explicitly to override survival reach (for example creative mode reach or a
/// server-specific limit).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TargetConfig {
    /// Maximum hand-ray reach in blocks.
    pub hand_reach: f32,
    /// Maximum head/eye-ray fallback reach in blocks.
    pub head_reach: f32,
    /// Maximum entity interaction reach in blocks (for adapters that target entities).
    pub entity_reach: f32,
    /// Minimum seconds between [`TargetSelector::try_click`] successes.
    pub click_cooldown: f32,
    /// Which aim ray wins when both rays hit within reach.
    pub aim_priority: AimPriority,
}

impl Default for TargetConfig {
    fn default() -> Self {
        Self {
            hand_reach: DEFAULT_HAND_REACH,
            head_reach: DEFAULT_HEAD_REACH,
            entity_reach: DEFAULT_ENTITY_REACH,
            click_cooldown: DEFAULT_CLICK_COOLDOWN,
            aim_priority: AimPriority::Hand,
        }
    }
}

impl TargetConfig {
    /// Sanitizes non-finite/negative values back to safe defaults.
    pub fn sanitize(&mut self) {
        self.hand_reach = sanitize_non_negative(self.hand_reach, DEFAULT_HAND_REACH);
        self.head_reach = sanitize_non_negative(self.head_reach, DEFAULT_HEAD_REACH);
        self.entity_reach = sanitize_non_negative(self.entity_reach, DEFAULT_ENTITY_REACH);
        self.click_cooldown = sanitize_non_negative(self.click_cooldown, DEFAULT_CLICK_COOLDOWN);
    }

    /// Sanitized copy of this configuration.
    pub fn sanitized(mut self) -> Self {
        self.sanitize();
        self
    }
}

/// A target picked by [`select_target`] or [`TargetSelector`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SelectedTarget {
    pub hit: RayHit,
    pub source: AimSource,
}

/// Selects a target block from the hand ray and the head ray.
///
/// Each ray is clipped to its configured reach (`hand_reach` / `head_reach`, and also
/// to the ray's own `max_distance`). With [`AimPriority::Hand`] (the default), a
/// hand-ray hit within reach wins even when the head ray hits something closer, and
/// the head ray is a fallback only when the hand ray misses. [`AimPriority::Nearest`]
/// picks the hit with the smallest actual distance along its ray and prefers the hand
/// ray on exact distance ties. [`AimPriority::Head`] forces a head hit to win when in
/// reach.
pub fn select_target(
    hand_ray: Option<VoxelRay>,
    head_ray: Option<VoxelRay>,
    mut config: TargetConfig,
    mut is_solid: impl FnMut([i32; 3]) -> bool,
) -> Option<SelectedTarget> {
    config.sanitize();
    let mut cast = |ray: Option<VoxelRay>, reach: f32, source: AimSource| {
        let ray = ray.and_then(|ray| clipped_ray(ray, reach))?;
        let hit = ray.raycast(&mut is_solid)?;
        Some(SelectedTarget { hit, source })
    };
    match config.aim_priority {
        AimPriority::Hand => {
            if let Some(hit) = cast(hand_ray, config.hand_reach, AimSource::Hand) {
                return Some(hit);
            }
            cast(head_ray, config.head_reach, AimSource::Head)
        }
        AimPriority::Head => {
            if let Some(hit) = cast(head_ray, config.head_reach, AimSource::Head) {
                return Some(hit);
            }
            cast(hand_ray, config.hand_reach, AimSource::Hand)
        }
        AimPriority::Nearest => {
            let hand = cast(hand_ray, config.hand_reach, AimSource::Hand);
            let head = cast(head_ray, config.head_reach, AimSource::Head);
            match (hand, head) {
                (Some(hand), Some(head)) => {
                    if hand.hit.distance <= head.hit.distance {
                        Some(hand)
                    } else {
                        Some(head)
                    }
                }
                (Some(hand), None) => Some(hand),
                (None, Some(head)) => Some(head),
                (None, None) => None,
            }
        }
    }
}

/// Hand/head target selector with a click cooldown.
///
/// Selection prefers a hand-ray hit in reach by default (see [`select_target`] and
/// [`TargetConfig::aim_priority`]). Call [`TargetSelector::advance`] with the frame
/// delta every update, then [`TargetSelector::select`] for the current highlight target
/// or [`TargetSelector::try_click`] to act on a click. A successful click arms the
/// configured cooldown; clicks while the cooldown is active are ignored and do not
/// extend it.
#[derive(Clone, Debug, PartialEq)]
pub struct TargetSelector {
    config: TargetConfig,
    click_cooldown_remaining: f32,
}

impl Default for TargetSelector {
    fn default() -> Self {
        Self::new(TargetConfig::default())
    }
}

impl TargetSelector {
    pub fn new(mut config: TargetConfig) -> Self {
        config.sanitize();
        Self {
            config,
            click_cooldown_remaining: 0.0,
        }
    }

    pub fn config(&self) -> TargetConfig {
        self.config
    }

    /// Replaces the configuration (sanitized); an active cooldown keeps counting down.
    pub fn set_config(&mut self, mut config: TargetConfig) {
        config.sanitize();
        self.config = config;
    }

    /// Seconds left before another click is accepted.
    pub fn click_cooldown_remaining(&self) -> f32 {
        self.click_cooldown_remaining
    }

    /// Whether [`TargetSelector::try_click`] can currently succeed.
    pub fn is_click_ready(&self) -> bool {
        self.click_cooldown_remaining <= 0.0
    }

    /// Clears the click cooldown immediately.
    pub fn reset_click_cooldown(&mut self) {
        self.click_cooldown_remaining = 0.0;
    }

    /// Advances the click cooldown by `dt` seconds; invalid or negative values are ignored.
    pub fn advance(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.click_cooldown_remaining = (self.click_cooldown_remaining - dt).max(0.0);
        if self.click_cooldown_remaining <= 1.0e-6 {
            self.click_cooldown_remaining = 0.0;
        }
    }

    /// Current target without touching the click cooldown.
    pub fn select(
        &self,
        hand_ray: Option<VoxelRay>,
        head_ray: Option<VoxelRay>,
        is_solid: impl FnMut([i32; 3]) -> bool,
    ) -> Option<SelectedTarget> {
        select_target(hand_ray, head_ray, self.config, is_solid)
    }

    /// Selects a target and starts the click cooldown if the cooldown is ready.
    ///
    /// Returns `None` while the cooldown is active or when no ray hits; a miss does not
    /// start the cooldown.
    pub fn try_click(
        &mut self,
        hand_ray: Option<VoxelRay>,
        head_ray: Option<VoxelRay>,
        is_solid: impl FnMut([i32; 3]) -> bool,
    ) -> Option<SelectedTarget> {
        if !self.is_click_ready() {
            return None;
        }
        let target = select_target(hand_ray, head_ray, self.config, is_solid)?;
        self.click_cooldown_remaining = self.config.click_cooldown;
        Some(target)
    }
}

fn clipped_ray(mut ray: VoxelRay, reach: f32) -> Option<VoxelRay> {
    if !ray.max_distance.is_finite() || !reach.is_finite() {
        return None;
    }
    let max_distance = ray.max_distance.min(reach);
    if !max_distance.is_finite() || max_distance <= 0.0 {
        return None;
    }
    ray.max_distance = max_distance;
    Some(ray)
}

fn sanitize_non_negative(value: f32, default: f32) -> f32 {
    if value.is_finite() && value >= 0.0 {
        value
    } else {
        default
    }
}

fn normalize_direction(direction: Vec3) -> Option<Vec3> {
    if !direction.is_finite() {
        return None;
    }
    let length_squared = direction.length_squared();
    if length_squared.is_finite() && length_squared > 1.0e-12 {
        let normalized = direction / length_squared.sqrt();
        if normalized.is_finite() {
            return Some(normalized);
        }
    }
    let max = direction
        .x
        .abs()
        .max(direction.y.abs())
        .max(direction.z.abs());
    if max.is_finite() && max > 0.0 {
        let scaled = direction / max;
        let length = scaled.length();
        if length.is_finite() && length > 0.0 {
            let normalized = scaled / length;
            if normalized.is_finite() {
                return Some(normalized);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(a: f32, b: f32, eps: f32, what: &str) {
        assert!((a - b).abs() <= eps, "{what}: {a} != {b} (eps {eps})");
    }

    fn solid_at(blocks: &[[i32; 3]]) -> impl Fn([i32; 3]) -> bool + Copy + '_ {
        move |block| blocks.contains(&block)
    }

    #[test]
    fn raycast_walks_the_grid_along_positive_axes() {
        let origin = Vec3::new(0.5, 0.5, 0.5);
        let x = VoxelRay::new(origin, Vec3::new(5.0, 0.0, 0.0), 10.0);
        let hit = x.raycast(solid_at(&[[2, 0, 0]])).expect("x hit");
        assert_eq!(hit.block, [2, 0, 0]);
        assert_eq!(hit.normal, [-1, 0, 0]);
        assert_eq!(hit.face, BlockFace::West);
        assert_close(hit.distance, 1.5, 1e-5, "x distance");
        assert_eq!(hit.adjacent(), Some([1, 0, 0]));

        let y = VoxelRay::new(origin, Vec3::new(0.0, 1.0, 0.0), 10.0);
        let hit = y.raycast(solid_at(&[[0, 2, 0]])).expect("y hit");
        assert_eq!(hit.block, [0, 2, 0]);
        assert_eq!(hit.normal, [0, -1, 0]);
        assert_eq!(hit.face, BlockFace::Down);
        assert_close(hit.distance, 1.5, 1e-5, "y distance");

        let z = VoxelRay::new(origin, Vec3::new(0.0, 0.0, 1.0), 10.0);
        let hit = z.raycast(solid_at(&[[0, 0, 2]])).expect("z hit");
        assert_eq!(hit.block, [0, 0, 2]);
        assert_eq!(hit.normal, [0, 0, -1]);
        assert_eq!(hit.face, BlockFace::North);
        assert_close(hit.distance, 1.5, 1e-5, "z distance");

        // Non-unit directions are normalized, so distance is still in blocks.
        let non_unit = VoxelRay::new(origin, Vec3::new(3.0, 0.0, 0.0), 10.0);
        let hit = non_unit
            .raycast(solid_at(&[[2, 0, 0]]))
            .expect("scaled dir");
        assert_close(hit.distance, 1.5, 1e-5, "normalized distance");
    }

    #[test]
    fn raycast_handles_negative_directions_and_diagonals() {
        let origin = Vec3::new(2.5, 2.5, 2.5);

        let west = VoxelRay::new(origin, Vec3::new(-1.0, 0.0, 0.0), 10.0);
        let hit = west.raycast(solid_at(&[[0, 2, 2]])).expect("west hit");
        assert_eq!(hit.block, [0, 2, 2]);
        assert_eq!(hit.normal, [1, 0, 0]);
        assert_eq!(hit.face, BlockFace::East);
        assert_close(hit.distance, 1.5, 1e-5, "west distance");

        let down = VoxelRay::new(origin, Vec3::new(0.0, -1.0, 0.0), 10.0);
        let hit = down.raycast(solid_at(&[[2, 1, 2]])).expect("down hit");
        assert_eq!(hit.block, [2, 1, 2]);
        assert_eq!(hit.normal, [0, 1, 0]);
        assert_eq!(hit.face, BlockFace::Up);
        assert_close(hit.distance, 0.5, 1e-5, "down distance");

        let north = VoxelRay::new(origin, Vec3::new(0.0, 0.0, -1.0), 10.0);
        let hit = north.raycast(solid_at(&[[2, 2, 0]])).expect("north hit");
        assert_eq!(hit.block, [2, 2, 0]);
        assert_eq!(hit.normal, [0, 0, 1]);
        assert_eq!(hit.face, BlockFace::South);
        assert_close(hit.distance, 1.5, 1e-5, "north distance");

        // Diagonal negative direction in the XZ plane.
        let diagonal = VoxelRay::new(Vec3::new(2.5, 0.5, 2.5), Vec3::new(-1.0, 0.0, -1.0), 10.0);
        let hit = diagonal
            .raycast(solid_at(&[[1, 0, 1]]))
            .expect("diagonal hit");
        assert_eq!(hit.block, [1, 0, 1]);
        // X and Z boundaries are crossed at the same distance; X steps first, then Z,
        // so the reported face is the Z face entered last at that tie distance.
        assert_eq!(hit.face, BlockFace::South);
        assert_eq!(hit.normal, [0, 0, 1]);
        assert_close(hit.distance, 0.5 * 2.0f32.sqrt(), 1e-5, "diagonal distance");
    }

    #[test]
    fn raycast_respects_max_distance() {
        let origin = Vec3::new(0.5, 0.5, 0.5);
        let hit_face_distance = 2.5;
        let solid = solid_at(&[[3, 0, 0]]);

        let miss = VoxelRay::new(origin, Vec3::X, 2.4);
        assert_eq!(miss.raycast(solid), None);
        let exact = VoxelRay::new(origin, Vec3::X, hit_face_distance);
        let hit = exact.raycast(solid).expect("exact reach");
        assert_eq!(hit.block, [3, 0, 0]);
        assert_close(hit.distance, hit_face_distance, 1e-5, "reach distance");
        assert!(VoxelRay::new(origin, Vec3::X, 2.6).raycast(solid).is_some());

        // No solid voxel in range returns None.
        assert_eq!(VoxelRay::new(origin, Vec3::X, 1.0).raycast(solid), None);
        // Invalid rays and reaches are rejected.
        assert_eq!(VoxelRay::new(origin, Vec3::X, 0.0).raycast(solid), None);
        assert_eq!(VoxelRay::new(origin, Vec3::X, -1.0).raycast(solid), None);
        assert_eq!(
            VoxelRay::new(origin, Vec3::X, f32::INFINITY).raycast(solid),
            None
        );
        assert_eq!(
            VoxelRay::new(origin, Vec3::X, f32::NAN).raycast(solid),
            None
        );
        assert_eq!(VoxelRay::new(origin, Vec3::ZERO, 10.0).raycast(solid), None);
        assert_eq!(
            VoxelRay::new(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::X, 10.0).raycast(solid),
            None
        );
        // The cell containing the origin is checked first, so a solid origin hits at 0.
        let origin_hit = VoxelRay::new(origin, Vec3::X, 10.0)
            .raycast(solid_at(&[[0, 0, 0]]))
            .expect("solid origin hit");
        assert_eq!(origin_hit.block, [0, 0, 0]);
        assert_eq!(origin_hit.distance, 0.0);
        assert_eq!(origin_hit.normal, [-1, 0, 0]);
        assert_eq!(origin_hit.face, BlockFace::West);
    }

    #[test]
    fn raycast_reports_origin_voxel_with_coherent_face_when_starting_inside_solid() {
        let origin = Vec3::new(2.5, 3.5, 4.5);
        let solid = solid_at(&[[2, 3, 4]]);
        let hit = VoxelRay::new(origin, Vec3::new(1.0, -0.4, 0.0), 10.0)
            .raycast(solid)
            .expect("origin solid hit");
        assert_eq!(hit.block, [2, 3, 4]);
        assert_eq!(hit.distance, 0.0);
        // Dominant +X direction: entry face normal points back along -X.
        assert_eq!(hit.normal, [-1, 0, 0]);
        assert_eq!(hit.face, BlockFace::West);
        assert_eq!(hit.adjacent(), Some([1, 3, 4]));

        // Dominant -Y direction: normal points up (+Y).
        let down = VoxelRay::new(origin, Vec3::new(0.0, -1.0, 0.0), 10.0)
            .raycast(solid)
            .expect("origin solid hit downward");
        assert_eq!(down.distance, 0.0);
        assert_eq!(down.normal, [0, 1, 0]);
        assert_eq!(down.face, BlockFace::Up);

        // Dominant -Z direction: normal points south (+Z).
        let north = VoxelRay::new(origin, Vec3::new(0.0, 0.0, -1.0), 10.0)
            .raycast(solid)
            .expect("origin solid hit north");
        assert_eq!(north.normal, [0, 0, 1]);
        assert_eq!(north.face, BlockFace::South);

        // Equal components break deterministically toward X.
        let tie = VoxelRay::new(origin, Vec3::new(1.0, 1.0, 0.0), 10.0)
            .raycast(solid)
            .expect("origin solid tie hit");
        assert_eq!(tie.normal, [-1, 0, 0]);
        assert_eq!(tie.face, BlockFace::West);

        // A positive max_distance is still required even for an origin hit.
        assert_eq!(VoxelRay::new(origin, Vec3::X, 0.0).raycast(solid), None);
        // When the origin block is not solid, the DDA enters the next cell normally.
        let next = VoxelRay::new(origin, Vec3::X, 10.0)
            .raycast(solid_at(&[[3, 3, 4]]))
            .expect("cell entered after origin");
        assert_eq!(next.block, [3, 3, 4]);
        assert_close(next.distance, 0.5, 1e-5, "next cell distance");
    }

    #[test]
    fn raycast_breaks_exact_axis_ties_in_x_y_z_order() {
        // Moving +X +Y from the centre of [0,0,0]: both boundaries at x=1 and y=1 are
        // crossed at t=0.5. X wins the tie and is stepped first.
        let ray = VoxelRay::new(Vec3::new(0.5, 0.5, 0.5), Vec3::new(1.0, 1.0, 0.0), 5.0);
        let both = [[1, 0, 0], [0, 1, 0]];
        let half_diagonal = 0.5 * 2.0f32.sqrt();
        let hit = ray.raycast(solid_at(&both)).expect("x tie hit");
        assert_eq!(hit.block, [1, 0, 0]);
        assert_eq!(hit.normal, [-1, 0, 0]);
        assert_eq!(hit.face, BlockFace::West);
        assert_close(hit.distance, half_diagonal, 1e-5, "tie distance");

        // The diagonal cell entered after the x step is reported at the same distance.
        let diagonal = ray
            .raycast(solid_at(&[[1, 1, 0]]))
            .expect("diagonal tie hit");
        assert_eq!(diagonal.block, [1, 1, 0]);
        assert_eq!(diagonal.normal, [0, -1, 0]);
        assert_eq!(diagonal.face, BlockFace::Down);
        assert_close(
            diagonal.distance,
            half_diagonal,
            1e-5,
            "diagonal tie distance",
        );

        // Y beats Z when X has no component.
        let yz = VoxelRay::new(Vec3::new(0.5, 0.5, 0.5), Vec3::new(0.0, 1.0, 1.0), 5.0);
        let hit = yz
            .raycast(solid_at(&[[0, 1, 0], [0, 0, 1]]))
            .expect("y tie hit");
        assert_eq!(hit.block, [0, 1, 0]);
        assert_eq!(hit.normal, [0, -1, 0]);
        assert_eq!(hit.face, BlockFace::Down);
    }

    #[test]
    fn target_selection_picks_nearest_hit_with_deterministic_tie_and_priority_override() {
        let config = TargetConfig {
            hand_reach: 4.0,
            head_reach: 3.0,
            entity_reach: 3.0,
            click_cooldown: 0.2,
            aim_priority: AimPriority::Nearest,
        };
        let origin = Vec3::new(0.5, 0.5, 0.5);
        let hand = VoxelRay::new(origin, Vec3::X, 10.0);
        let head = VoxelRay::new(origin, Vec3::Z, 10.0);

        // Hand hits block at x=2 (distance 1.5); head hits closer block at z=1
        // (distance 0.5). The closer head target wins despite the hand ray priority.
        let head_closer = [[2, 0, 0], [0, 0, 1]];
        let selected = select_target(Some(hand), Some(head), config, solid_at(&head_closer))
            .expect("nearest head target");
        assert_eq!(selected.source, AimSource::Head);
        assert_eq!(selected.hit.block, [0, 0, 1]);
        assert_close(selected.hit.distance, 0.5, 1e-5, "head distance");

        // Hand closer than head: hand target wins.
        let hand_closer = [[1, 0, 0], [0, 0, 3]];
        let selected = select_target(Some(hand), Some(head), config, solid_at(&hand_closer))
            .expect("nearest hand target");
        assert_eq!(selected.source, AimSource::Hand);
        assert_eq!(selected.hit.block, [1, 0, 0]);
        assert_close(selected.hit.distance, 0.5, 1e-5, "hand distance");

        // Equal distances deterministically prefer the hand ray.
        let tie = [[1, 0, 0], [0, 0, 1]];
        let selected =
            select_target(Some(hand), Some(head), config, solid_at(&tie)).expect("tie target");
        assert_eq!(selected.source, AimSource::Hand);
        assert_eq!(selected.hit.block, [1, 0, 0]);

        // Priority can be overridden per config: Hand wins even against a closer head
        // hit, and Head wins even against a closer hand hit.
        let hand_priority = TargetConfig {
            aim_priority: AimPriority::Hand,
            ..config
        };
        let selected = select_target(
            Some(hand),
            Some(head),
            hand_priority,
            solid_at(&head_closer),
        )
        .expect("forced hand target");
        assert_eq!(selected.source, AimSource::Hand);
        assert_eq!(selected.hit.block, [2, 0, 0]);

        let head_priority = TargetConfig {
            aim_priority: AimPriority::Head,
            ..config
        };
        let selected = select_target(
            Some(hand),
            Some(head),
            head_priority,
            solid_at(&hand_closer),
        )
        .expect("forced head target");
        assert_eq!(selected.source, AimSource::Head);
        assert_eq!(selected.hit.block, [0, 0, 3]);

        // Hand target beyond its reach: the head ray is used.
        let far_hand = VoxelRay::new(origin, Vec3::X, 10.0);
        let far_solid = [[5, 0, 0], [0, 0, 1]];
        let selected = select_target(Some(far_hand), Some(head), config, solid_at(&far_solid))
            .expect("head fallback");
        assert_eq!(selected.source, AimSource::Head);
        assert_eq!(selected.hit.block, [0, 0, 1]);

        // Both rays miss within their reach.
        assert_eq!(
            select_target(Some(hand), Some(head), config, |_| false),
            None
        );
        assert_eq!(select_target(None, None, config, |_| true), None);

        // Reach is clipped by both the config and the ray's own max_distance.
        let short_head = VoxelRay::new(origin, Vec3::Z, 0.4);
        let selected = select_target(
            Some(VoxelRay::new(origin, Vec3::X, 0.5)),
            Some(short_head),
            config,
            solid_at(&[[6, 0, 0], [0, 0, 1]]),
        );
        assert_eq!(selected, None);
    }

    #[test]
    fn target_config_defaults_match_vanilla_survival_and_stay_configurable() {
        let config = TargetConfig::default();

        // Default aim priority is Hand: manual aim wins even when the head ray hits a
        // closer block at the same origin. Nearest remains available as an override.
        let priority_origin = Vec3::new(0.5, 0.5, 0.5);
        let hand = VoxelRay::new(priority_origin, Vec3::X, 10.0);
        let head = VoxelRay::new(priority_origin, Vec3::Z, 10.0);
        let both = solid_at(&[[2, 0, 0], [0, 0, 1]]);
        let selected = select_target(Some(hand), Some(head), config, both)
            .expect("default hand priority target");
        assert_eq!(selected.source, AimSource::Hand);
        assert_eq!(selected.hit.block, [2, 0, 0]);
        let nearest = TargetConfig {
            aim_priority: AimPriority::Nearest,
            ..config
        };
        let selected =
            select_target(Some(hand), Some(head), nearest, both).expect("nearest override");
        assert_eq!(selected.source, AimSource::Head);
        assert_eq!(selected.hit.block, [0, 0, 1]);

        // Survival block reach: a block at 4.3 blocks is reachable by both default rays.
        let in_reach_origin = Vec3::new(0.7, 0.5, 0.5);
        let in_reach_solid = solid_at(&[[5, 0, 0]]);
        let hand_hit = select_target(
            Some(VoxelRay::new(in_reach_origin, Vec3::X, 10.0)),
            None,
            config,
            in_reach_solid,
        )
        .expect("survival hand reach");
        assert_eq!(hand_hit.source, AimSource::Hand);
        assert_close(hand_hit.hit.distance, 4.3, 1e-5, "survival hand distance");
        let head_hit = select_target(
            None,
            Some(VoxelRay::new(in_reach_origin, Vec3::X, 10.0)),
            config,
            in_reach_solid,
        )
        .expect("survival head reach");
        assert_eq!(head_hit.source, AimSource::Head);
        assert_close(head_hit.hit.distance, 4.3, 1e-5, "survival head distance");

        // A block at 4.8 blocks is outside survival block reach for both rays.
        let far_origin = Vec3::new(0.2, 0.5, 0.5);
        let far_hand = VoxelRay::new(far_origin, Vec3::X, 10.0);
        let far_head = VoxelRay::new(far_origin, Vec3::X, 10.0);
        let far_solid = solid_at(&[[5, 0, 0]]);
        assert_eq!(select_target(Some(far_hand), None, config, far_solid), None);
        assert_eq!(select_target(None, Some(far_head), config, far_solid), None);

        // Overriding head_reach to 5.0 makes the 4.8-block head hit reachable.
        let head_override = TargetConfig {
            head_reach: 5.0,
            ..config
        };
        let head_hit = select_target(None, Some(far_head), head_override, far_solid)
            .expect("head reach override");
        assert_eq!(head_hit.source, AimSource::Head);
        assert_eq!(head_hit.hit.block, [5, 0, 0]);
        assert_close(head_hit.hit.distance, 4.8, 1e-5, "head override distance");
        // The hand ray remains at survival reach unless it is also overridden.
        assert_eq!(
            select_target(Some(far_hand), None, head_override, far_solid),
            None
        );

        // Explicit overrides (creative reach or server limits) still work and are not
        // clamped by sanitization.
        let creative = TargetConfig {
            hand_reach: 5.0,
            head_reach: 5.0,
            entity_reach: 5.0,
            ..config
        }
        .sanitized();
        assert_eq!(creative.entity_reach, 5.0);
        let hit =
            select_target(Some(far_hand), None, creative, far_solid).expect("creative hand reach");
        assert_eq!(hit.source, AimSource::Hand);
        assert_eq!(hit.hit.block, [5, 0, 0]);
        assert_close(hit.hit.distance, 4.8, 1e-5, "creative reach distance");

        // Entity reach is config-only in this crate (no entity raycast), but its default
        // stays vanilla survival 3.0 and overrides are preserved.
        assert_eq!(config.entity_reach, 3.0);
        assert_eq!(
            TargetConfig {
                entity_reach: 4.0,
                ..config
            }
            .sanitized()
            .entity_reach,
            4.0
        );
    }

    #[test]
    fn target_selector_enforces_click_cooldown() {
        let config = TargetConfig {
            hand_reach: 5.0,
            head_reach: 4.5,
            entity_reach: 3.0,
            click_cooldown: 0.25,
            aim_priority: AimPriority::Nearest,
        };
        let mut selector = TargetSelector::new(config);
        assert!(selector.is_click_ready());
        assert_eq!(selector.click_cooldown_remaining(), 0.0);

        let ray = VoxelRay::new(Vec3::new(0.5, 0.5, 0.5), Vec3::X, 10.0);
        let solid = solid_at(&[[2, 0, 0]]);

        // A miss does not consume the click cooldown.
        assert_eq!(selector.try_click(Some(ray), None, |_| false), None);
        assert!(selector.is_click_ready());

        let first = selector
            .try_click(Some(ray), None, solid)
            .expect("first click");
        assert_eq!(first.hit.block, [2, 0, 0]);
        assert_eq!(first.source, AimSource::Hand);
        assert_close(
            selector.click_cooldown_remaining(),
            0.25,
            1e-6,
            "cooldown after click",
        );
        assert!(!selector.is_click_ready());
        // Clicking during the cooldown is ignored and does not extend it.
        assert_eq!(selector.try_click(Some(ray), None, solid), None);
        assert_close(
            selector.click_cooldown_remaining(),
            0.25,
            1e-6,
            "cooldown unchanged",
        );
        // Selection for the highlight still works while the cooldown runs.
        assert!(selector.select(Some(ray), None, solid).is_some());

        selector.advance(0.1);
        assert_eq!(selector.try_click(Some(ray), None, solid), None);
        assert_close(
            selector.click_cooldown_remaining(),
            0.15,
            1e-6,
            "cooldown after 0.1 s",
        );
        selector.advance(f32::NAN);
        selector.advance(-1.0);
        assert_close(
            selector.click_cooldown_remaining(),
            0.15,
            1e-6,
            "invalid advance ignored",
        );
        selector.advance(0.15);
        assert!(selector.is_click_ready());
        assert!(selector.try_click(Some(ray), None, solid).is_some());
        selector.reset_click_cooldown();
        assert!(selector.is_click_ready());

        // Invalid config values sanitize back to defaults.
        let bad = TargetConfig {
            hand_reach: -1.0,
            head_reach: f32::NAN,
            entity_reach: f32::INFINITY,
            click_cooldown: -5.0,
            aim_priority: AimPriority::Hand,
        };
        assert_eq!(bad.sanitized(), TargetConfig::default());
    }

    #[test]
    fn clipped_ray_rejects_non_finite_distances_and_reaches() {
        let ray_with = |max_distance| VoxelRay {
            origin: Vec3::new(0.5, 0.5, 0.5),
            direction: Vec3::X,
            max_distance,
        };
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0] {
            assert_eq!(clipped_ray(ray_with(bad), 5.0), None, "ray max {bad}");
        }
        for bad_reach in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0] {
            assert_eq!(
                clipped_ray(ray_with(10.0), bad_reach),
                None,
                "reach {bad_reach}"
            );
        }
        let clipped = clipped_ray(ray_with(10.0), 4.0).expect("reach clip");
        assert_eq!(clipped.max_distance, 4.0);
        let clipped = clipped_ray(ray_with(2.0), 4.0).expect("ray clip");
        assert_eq!(clipped.max_distance, 2.0);
    }

    #[test]
    fn target_selection_ignores_rays_with_non_finite_max_distance() {
        let origin = Vec3::new(0.5, 0.5, 0.5);
        let config = TargetConfig {
            hand_reach: 5.0,
            head_reach: 4.5,
            entity_reach: 3.0,
            click_cooldown: 0.2,
            aim_priority: AimPriority::Nearest,
        };
        let nan_hand = VoxelRay::new(origin, Vec3::X, f32::NAN);
        let head = VoxelRay::new(origin, Vec3::Z, 10.0);
        let solid = [[2, 0, 0], [0, 0, 1]];
        assert_eq!(
            select_target(Some(nan_hand), None, config, solid_at(&[[2, 0, 0]])),
            None
        );
        let selected = select_target(Some(nan_hand), Some(head), config, solid_at(&solid))
            .expect("head fallback when hand max_distance is NaN");
        assert_eq!(selected.source, AimSource::Head);
        assert_eq!(selected.hit.block, [0, 0, 1]);
        let inf_hand = VoxelRay::new(origin, Vec3::X, f32::INFINITY);
        assert_eq!(
            select_target(Some(inf_hand), None, config, solid_at(&[[2, 0, 0]])),
            None
        );
    }

    #[test]
    fn block_face_maps_to_and_from_normals() {
        for face in BlockFace::ALL {
            let normal = face.normal();
            assert_eq!(BlockFace::from_normal(normal), Some(face));
            assert_eq!(face.opposite().normal(), normal.map(|value| -value));
        }
        assert_eq!(BlockFace::from_normal([1, 1, 0]), None);
        assert_eq!(BlockFace::from_normal([0, 0, 0]), None);
        assert_eq!(BlockFace::from_normal([2, 0, 0]), None);
    }
}
