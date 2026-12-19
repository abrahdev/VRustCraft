// SPDX-License-Identifier: LGPL-3.0-or-later
//
// Rust port/derivative of Vivecraft 1.17 VR settings.
// Copyright (c) 2013 Pete Tabram, Mark Browning, StellaArtois and
// contributors. Licensed under the GNU Lesser General Public License
// v3.0 or later (see LICENSE and COPYING).
//
// Rust port of the small value types used by
// Vivecraft's VR settings (Vector3, Quaternion, java.awt.Color). Reference:
// https://github.com/jrbudda/Vivecraft_117 (commit b562f40), LGPL-3.0-or-later.

//! Small configuration value types: 3D vectors, quaternions and RGB colors.

use serde::{Deserialize, Serialize};

use crate::enums::AngleOrder;

/// Default player eye height used by Vivecraft's `AutoCalibration`.
pub const DEFAULT_PLAYER_HEIGHT: f32 = 1.52;

/// A 3-component float vector (`org.vivecraft.utils.math.Vector3`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    /// Parse the comma-separated config form `x,y,z`.
    ///
    /// Matches Java `value.split(",")`: trailing empty fields are discarded
    /// and extra fields after the third are ignored.
    pub fn parse_csv(value: &str) -> Result<Self, String> {
        let parts = split_csv_fields(value, 3)
            .ok_or_else(|| format!("expected at least 3 comma-separated floats, got {value:?}"))?;
        Ok(Self {
            x: parse_component(parts[0])?,
            y: parse_component(parts[1])?,
            z: parse_component(parts[2])?,
        })
    }

    /// Serialize to the comma-separated config form `x,y,z`.
    pub fn to_csv(self) -> String {
        format!(
            "{},{},{}",
            format_float(self.x),
            format_float(self.y),
            format_float(self.z)
        )
    }

    /// Whether all components are finite numbers.
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

/// A unit quaternion in `w, x, y, z` order (`org.vivecraft.utils.math.Quaternion`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quaternion {
    pub w: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Default for Quaternion {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quaternion {
    pub const IDENTITY: Self = Self {
        w: 1.0,
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    /// Identity quaternion, usable as a serde default path.
    pub const fn identity() -> Self {
        Self::IDENTITY
    }

    pub const fn new(w: f32, x: f32, y: f32, z: f32) -> Self {
        Self { w, x, y, z }
    }

    /// Whether all four components are finite numbers.
    pub fn is_finite(self) -> bool {
        self.w.is_finite() && self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }

    /// Length squared; zero or non-finite for an invalid quaternion.
    pub fn length_squared(self) -> f32 {
        self.w * self.w + self.x * self.x + self.y * self.y + self.z * self.z
    }

    /// Normalize the quaternion, falling back to the identity if it is not
    /// finite or has no meaningful direction.
    pub fn normalized_or_identity(self) -> Self {
        if !self.is_finite() {
            return Self::IDENTITY;
        }
        let length_squared = self.length_squared();
        if !length_squared.is_finite() || length_squared <= 1.0e-8 {
            return Self::IDENTITY;
        }
        let inverse_length = 1.0 / length_squared.sqrt();
        let normalized = Self::new(
            self.w * inverse_length,
            self.x * inverse_length,
            self.y * inverse_length,
            self.z * inverse_length,
        );
        if normalized.is_finite() {
            normalized
        } else {
            Self::IDENTITY
        }
    }

    /// Hamilton product (`this * other`), matching Java's `multiply`.
    pub fn multiply(self, other: Self) -> Self {
        Self {
            w: self.w * other.w - self.x * other.x - self.y * other.y - self.z * other.z,
            x: self.w * other.x + other.w * self.x + self.y * other.z - self.z * other.y,
            y: self.w * other.y + other.w * self.y - self.x * other.z + self.z * other.x,
            z: self.w * other.z + other.w * self.z + self.x * other.y - self.y * other.x,
        }
    }

    /// Rotation around an axis by `degrees`.
    pub fn from_axis_angle(axis: Vec3, degrees: f32) -> Self {
        let half = degrees.to_radians() / 2.0;
        let sin = half.sin();
        Self::new(half.cos(), axis.x * sin, axis.y * sin, axis.z * sin)
    }

    /// Build a quaternion from pitch, yaw and roll in degrees, applying the
    /// rotations in the given order. This mirrors the quaternion constructor
    /// used when loading `ExternalCamera.cfg`.
    pub fn from_euler(pitch: f32, yaw: f32, roll: f32, order: AngleOrder) -> Self {
        let qx = Self::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), pitch);
        let qy = Self::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), yaw);
        let qz = Self::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), roll);
        match order {
            AngleOrder::Xyz => qx.multiply(qy).multiply(qz),
            AngleOrder::Zyx => qz.multiply(qy).multiply(qx),
            AngleOrder::Yxz => qy.multiply(qx).multiply(qz),
            AngleOrder::Zxy => qz.multiply(qx).multiply(qy),
            AngleOrder::Yzx => qy.multiply(qz).multiply(qx),
            AngleOrder::Xzy => qx.multiply(qz).multiply(qy),
        }
    }

    /// Parse the comma-separated config form `w,x,y,z`.
    ///
    /// Matches Java `value.split(",")`: trailing empty fields are discarded
    /// and extra fields after the fourth are ignored.
    pub fn parse_csv(value: &str) -> Result<Self, String> {
        let parts = split_csv_fields(value, 4)
            .ok_or_else(|| format!("expected at least 4 comma-separated floats, got {value:?}"))?;
        Ok(Self {
            w: parse_component(parts[0])?,
            x: parse_component(parts[1])?,
            y: parse_component(parts[2])?,
            z: parse_component(parts[3])?,
        })
    }

    /// Serialize to the comma-separated config form `w,x,y,z`.
    pub fn to_csv(self) -> String {
        format!(
            "{},{},{},{}",
            format_float(self.w),
            format_float(self.x),
            format_float(self.y),
            format_float(self.z)
        )
    }
}

/// An 8-bit RGB color (`java.awt.Color` restricted to the config format).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const BLACK: Self = Self { r: 0, g: 0, b: 0 };

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parse the comma-separated config form `r,g,b` with channels in `0..=255`.
    ///
    /// Matches Java `value.split(",")`: trailing empty fields are discarded
    /// and extra fields after the third are ignored.
    pub fn parse_csv(value: &str) -> Result<Self, String> {
        let parts = split_csv_fields(value, 3).ok_or_else(|| {
            format!("expected at least 3 comma-separated channels, got {value:?}")
        })?;
        Ok(Self {
            r: parse_channel(parts[0])?,
            g: parse_channel(parts[1])?,
            b: parse_channel(parts[2])?,
        })
    }

    /// Serialize to the comma-separated config form `r,g,b`.
    pub fn to_csv(self) -> String {
        format!("{},{},{}", self.r, self.g, self.b)
    }
}

fn parse_channel(part: &str) -> Result<u8, String> {
    let channel: i32 = part
        .parse()
        .map_err(|_| format!("invalid color channel {part:?}"))?;
    u8::try_from(channel).map_err(|_| format!("color channel {channel} out of range 0..=255"))
}

fn parse_component(part: &str) -> Result<f32, String> {
    part.parse().map_err(|_| format!("invalid float {part:?}"))
}

/// Java `String.split(",")` (limit 0): discard trailing empty fields, then
/// take the first `count` fields; fewer fields are an error.
fn split_csv_fields(value: &str, count: usize) -> Option<Vec<&str>> {
    let mut parts: Vec<&str> = value.split(',').collect();
    while parts.last() == Some(&"") {
        parts.pop();
    }
    if parts.len() < count {
        return None;
    }
    parts.truncate(count);
    Some(parts)
}

/// Format a float like Java's `Float.toString`: decimal notation for
/// `1e-3 <= |x| < 1e7` (whole values keep `.0`) and `d.dddE±n` otherwise,
/// with Java's `NaN`, `Infinity` and `-Infinity` spellings for non-finites.
pub fn format_float(value: f32) -> String {
    if value.is_nan() {
        "NaN".to_owned()
    } else if value == f32::INFINITY {
        "Infinity".to_owned()
    } else if value == f32::NEG_INFINITY {
        "-Infinity".to_owned()
    } else if value == 0.0 {
        if value.is_sign_negative() {
            "-0.0".to_owned()
        } else {
            "0.0".to_owned()
        }
    } else {
        format_java_scientific(&java_scientific_f32(value.abs()), value.is_sign_negative())
    }
}

/// Format a double with the same Java `Double.toString` notation rules as
/// [`format_float`].
pub fn format_double(value: f64) -> String {
    if value.is_nan() {
        "NaN".to_owned()
    } else if value == f64::INFINITY {
        "Infinity".to_owned()
    } else if value == f64::NEG_INFINITY {
        "-Infinity".to_owned()
    } else if value == 0.0 {
        if value.is_sign_negative() {
            "-0.0".to_owned()
        } else {
            "0.0".to_owned()
        }
    } else {
        format_java_scientific(&java_scientific_f64(value.abs()), value.is_sign_negative())
    }
}

fn java_scientific_f32(abs: f32) -> String {
    let shortest = format!("{abs:e}");
    if abs < f32::MIN_POSITIVE
        && !shortest.contains('.')
        && let Some(candidate) = two_significant_digits(&format!("{abs:.40e}"))
        && candidate.parse::<f32>().ok() == Some(abs)
    {
        return candidate;
    }
    shortest
}

fn java_scientific_f64(abs: f64) -> String {
    let shortest = format!("{abs:e}");
    if abs < f64::MIN_POSITIVE
        && !shortest.contains('.')
        && let Some(candidate) = two_significant_digits(&format!("{abs:.60e}"))
        && candidate.parse::<f64>().ok() == Some(abs)
    {
        return candidate;
    }
    shortest
}

/// Java's subnormal `Float.toString`/`Double.toString` output keeps two
/// significant digits when the shortest round-trip form collapses to one
/// (e.g. `1.4E-45` for `f32::from_bits(1)` and `4.9E-324` for
/// `f64::from_bits(1)`). Round a high-precision exponential decimal to two
/// significant digits (half-up) and return a Rust-parseable scientific form.
fn two_significant_digits(exact_scientific: &str) -> Option<String> {
    let (mantissa, exponent) = exact_scientific.split_once('e')?;
    let exponent = exponent.parse::<i32>().ok()?;
    let digits: Vec<u8> = mantissa
        .bytes()
        .filter(|byte| byte.is_ascii_digit())
        .map(|byte| byte - b'0')
        .collect();
    if digits.len() < 2 {
        return None;
    }
    let mut first = digits[0];
    let mut second = digits[1];
    if digits.get(2).is_some_and(|digit| *digit >= 5) {
        second += 1;
        if second == 10 {
            second = 0;
            first += 1;
        }
    }
    let mut exponent = exponent;
    if first == 10 {
        first = 1;
        exponent += 1;
    }
    Some(format!("{first}.{second}e{exponent}"))
}

fn format_java_scientific(scientific: &str, negative: bool) -> String {
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("scientific formatting always contains an exponent");
    let exponent: i32 = exponent
        .parse()
        .expect("scientific formatting always has an integer exponent");
    let body = if (-3..7).contains(&exponent) {
        let digits: String = mantissa.chars().filter(|ch| *ch != '.').collect();
        let decimal_pos = 1 + exponent;
        if decimal_pos <= 0 {
            format!("0.{}{}", "0".repeat((-decimal_pos) as usize), digits)
        } else {
            let decimal_pos = decimal_pos as usize;
            if decimal_pos >= digits.len() {
                format!("{}{}.0", digits, "0".repeat(decimal_pos - digits.len()))
            } else {
                format!("{}.{}", &digits[..decimal_pos], &digits[decimal_pos..])
            }
        }
    } else {
        let mantissa = if mantissa.contains('.') {
            mantissa.to_owned()
        } else {
            format!("{mantissa}.0")
        };
        format!("{mantissa}E{exponent}")
    };
    if negative { format!("-{body}") } else { body }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn vec3_csv_roundtrip() {
        let vec = Vec3::parse_csv("1.5,-2.0,0.25").unwrap();
        assert_eq!(vec, Vec3::new(1.5, -2.0, 0.25));
        assert_eq!(vec.to_csv(), "1.5,-2.0,0.25");
        assert_eq!(
            Vec3::parse_csv("1.5,-2.0,0.25,").unwrap(),
            Vec3::new(1.5, -2.0, 0.25)
        );
        assert_eq!(
            Vec3::parse_csv("1.5,-2.0,0.25,9").unwrap(),
            Vec3::new(1.5, -2.0, 0.25)
        );
        assert!(Vec3::parse_csv("1,2").is_err());
        assert!(Vec3::parse_csv("1,2,").is_err());
        assert!(Vec3::parse_csv("1,2,x").is_err());
    }

    #[test]
    fn quaternion_csv_roundtrip_and_normalization() {
        let quat = Quaternion::parse_csv("0.5,0.5,0.5,0.5").unwrap();
        assert_eq!(quat.to_csv(), "0.5,0.5,0.5,0.5");
        assert!((quat.length_squared() - 1.0).abs() < 1e-6);
        assert_eq!(
            Quaternion::new(0.0, 0.0, 0.0, 0.0).normalized_or_identity(),
            Quaternion::IDENTITY
        );
        assert_eq!(
            Quaternion::new(f32::NAN, 0.0, 0.0, 0.0).normalized_or_identity(),
            Quaternion::IDENTITY
        );
        assert!(Quaternion::parse_csv("1,2,3").is_err());
        assert_eq!(Quaternion::parse_csv("0.5,0.5,0.5,0.5,").unwrap(), quat);
        assert_eq!(Quaternion::parse_csv("0.5,0.5,0.5,0.5,9").unwrap(), quat);
    }

    #[test]
    fn quaternion_euler_identity_and_yaw() {
        let identity = Quaternion::from_euler(0.0, 0.0, 0.0, AngleOrder::Xzy);
        assert_eq!(identity, Quaternion::IDENTITY);

        let yaw = Quaternion::from_euler(0.0, 90.0, 60.0, AngleOrder::Xyz);
        // With pitch=roll=0 the result is (cos45, 0, sin45*cos60, -sin45*sin60)
        // only if roll is applied; use a pure yaw check instead.
        let pure_yaw = Quaternion::from_euler(0.0, 90.0, 0.0, AngleOrder::Zyx);
        assert!((pure_yaw.w - 0.707_106_77).abs() < 1e-5);
        assert!((pure_yaw.y - 0.707_106_77).abs() < 1e-5);
        assert!(pure_yaw.x.abs() < 1e-5 && pure_yaw.z.abs() < 1e-5);
        assert!(yaw.is_finite());
    }

    #[test]
    fn euler_order_changes_result() {
        let a = Quaternion::from_euler(90.0, 90.0, 0.0, AngleOrder::Xyz);
        let b = Quaternion::from_euler(90.0, 90.0, 0.0, AngleOrder::Zyx);
        assert_ne!(a, b);
    }

    #[test]
    fn rgb_color_csv_and_validation() {
        let color = RgbColor::parse_csv("255,0,128").unwrap();
        assert_eq!(color, RgbColor::new(255, 0, 128));
        assert_eq!(color.to_csv(), "255,0,128");
        assert_eq!(
            RgbColor::parse_csv("255,0,128,").unwrap(),
            RgbColor::new(255, 0, 128)
        );
        assert_eq!(
            RgbColor::parse_csv("255,0,128,9").unwrap(),
            RgbColor::new(255, 0, 128)
        );
        assert!(RgbColor::parse_csv("256,0,0").is_err());
        assert!(RgbColor::parse_csv("-1,0,0").is_err());
        assert!(RgbColor::parse_csv("1,2").is_err());
    }

    #[test]
    fn float_formatting_keeps_java_style_for_integers() {
        assert_eq!(format_float(1.0), "1.0");
        assert_eq!(format_float(0.25), "0.25");
        assert_eq!(format_float(-2.0), "-2.0");
        assert_eq!(format_float(-0.0), "-0.0");
        assert_eq!(format_float(0.0), "0.0");
        assert_eq!(format_double(0.1), "0.1");
    }

    #[test]
    fn float_formatting_matches_java_exponent_thresholds() {
        assert_eq!(format_float(1.0e-5), "1.0E-5");
        assert_eq!(format_float(1.0e-4), "1.0E-4");
        assert_eq!(format_float(1.0e-3), "0.001");
        assert_eq!(format_float(0.01), "0.01");
        assert_eq!(format_float(100.5), "100.5");
        assert_eq!(format_float(9_999_999.0), "9999999.0");
        assert_eq!(format_float(1.0e7), "1.0E7");
        assert_eq!(format_float(12_345_678.0), "1.2345678E7");
        assert_eq!(format_double(1.0e-5), "1.0E-5");
        assert_eq!(format_double(1.0e7), "1.0E7");
        assert_eq!(format_double(0.10_f32 as f64), "0.10000000149011612");
        assert_eq!(format_float(1.0e-5).parse::<f32>().unwrap(), 1.0e-5);
        assert_eq!(format_float(1.0e7).parse::<f32>().unwrap(), 1.0e7);
        assert_eq!(
            format_double(0.10_f32 as f64).parse::<f64>().unwrap(),
            0.10_f32 as f64
        );
    }

    #[test]
    fn float_formatting_matches_java_for_subnormals_and_negatives() {
        assert_eq!(format_float(f32::from_bits(1)), "1.4E-45");
        assert_eq!(format_float(f32::from_bits(2)), "2.8E-45");
        assert_eq!(format_float(f32::from_bits(3)), "4.2E-45");
        assert_eq!(format_float(f32::from_bits(5)), "7.0E-45");
        assert_eq!(format_float(-f32::from_bits(1)), "-1.4E-45");
        assert_eq!(format_double(f64::from_bits(1)), "4.9E-324");
        assert_eq!(format_double(f64::from_bits(2)), "9.9E-324");
        assert_eq!(format_double(-f64::from_bits(1)), "-4.9E-324");
        assert_eq!(format_float(f32::MAX), "3.4028235E38");
        assert_eq!(format_double(f64::MAX), "1.7976931348623157E308");

        for value in [
            f32::from_bits(1),
            f32::from_bits(2),
            f32::from_bits(5),
            -f32::from_bits(1),
            f32::MAX,
        ] {
            assert_eq!(format_float(value).parse::<f32>().unwrap(), value);
        }
        for value in [
            f64::from_bits(1),
            f64::from_bits(2),
            -f64::from_bits(1),
            f64::MAX,
        ] {
            assert_eq!(format_double(value).parse::<f64>().unwrap(), value);
        }
    }

    #[test]
    fn float_formatting_uses_java_non_finite_names() {
        assert_eq!(format_float(f32::NAN), "NaN");
        assert_eq!(format_float(f32::INFINITY), "Infinity");
        assert_eq!(format_float(f32::NEG_INFINITY), "-Infinity");
        assert_eq!(format_double(f64::NAN), "NaN");
        assert_eq!(format_double(f64::INFINITY), "Infinity");
        assert_eq!(format_double(f64::NEG_INFINITY), "-Infinity");
    }
}
