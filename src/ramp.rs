//! Elevation colour ramps in GDAL's `gdaldem color-relief` text format:
//! one `elevation red green blue` stop per line, so the same file can drive a flat
//! `gdaldem color-relief` preview. Colours interpolate in sRGB, as gdaldem's do, but
//! along a smooth (monotone cubic) curve by default rather than straight lines: on a
//! shaded surface the kinks of linear blending show up as false contour lines.

use crate::vec3::{V3, v3};
use anyhow::{Context, Result, bail};
use std::path::Path;

#[derive(Clone)]
pub struct Ramp {
    /// (elevation, sRGB 0–255), sorted by elevation.
    stops: Vec<(f64, V3)>,
    /// Slope of each colour channel at each stop, per metre (zero for linear blending).
    slopes: Vec<V3>,
    smooth: bool,
}

impl Ramp {
    pub fn load(path: &Path) -> Result<Ramp> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading ramp {}", path.display()))?;
        Ramp::parse(&text).with_context(|| format!("in ramp {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Ramp> {
        let mut stops = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = line
                .split(|c: char| c.is_whitespace() || c == ',' || c == ':')
                .filter(|s| !s.is_empty())
                .collect();
            if f.len() < 4 {
                bail!("line {}: expected `elevation red green blue`", n + 1);
            }
            if f[0] == "nv" {
                continue; // nodata colour: the renderer fills nodata, so it is never used
            }
            if f[0].ends_with('%') {
                bail!(
                    "line {}: percentage stops aren't supported; use elevations in metres",
                    n + 1
                );
            }
            let num = |s: &str| {
                s.parse::<f64>()
                    .with_context(|| format!("line {}: bad number {s:?}", n + 1))
            };
            stops.push((num(f[0])?, v3(num(f[1])?, num(f[2])?, num(f[3])?)));
        }
        if stops.is_empty() {
            bail!("no colour stops");
        }
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        stops.dedup_by(|a, b| a.0 == b.0);
        let slopes = fritsch_carlson(&stops);
        Ok(Ramp {
            stops,
            slopes,
            smooth: true,
        })
    }

    /// Blend in straight lines between stops, exactly as `gdaldem color-relief` does.
    pub fn linear(mut self) -> Ramp {
        self.smooth = false;
        self
    }

    /// Linear-light colour (0–1) for an elevation, clamped to the end stops.
    pub fn at(&self, z: f64) -> V3 {
        let i = self.stops.partition_point(|s| s.0 <= z);
        let srgb = if i == 0 {
            self.stops[0].1
        } else if i == self.stops.len() {
            self.stops[i - 1].1
        } else {
            let ((z0, c0), (z1, c1)) = (self.stops[i - 1], self.stops[i]);
            let (h, t) = (z1 - z0, (z - z0) / (z1 - z0));
            if self.smooth {
                // Cubic Hermite segment.
                let (t2, t3) = (t * t, t * t * t);
                c0 * (2.0 * t3 - 3.0 * t2 + 1.0)
                    + self.slopes[i - 1] * (h * (t3 - 2.0 * t2 + t))
                    + c1 * (3.0 * t2 - 2.0 * t3)
                    + self.slopes[i] * (h * (t3 - t2))
            } else {
                c0.lerp(c1, t)
            }
        };
        (srgb / 255.0).map(srgb_to_linear)
    }
}

/// Per-channel tangents that keep a cubic through the stops from overshooting
/// (Fritsch & Carlson 1980), so a colour never wanders outside its neighbours.
fn fritsch_carlson(stops: &[(f64, V3)]) -> Vec<V3> {
    let n = stops.len();
    if n < 2 {
        return vec![V3::ZERO; n];
    }
    let h: Vec<f64> = stops.windows(2).map(|w| w[1].0 - w[0].0).collect();
    let d: Vec<V3> = stops
        .windows(2)
        .zip(&h)
        .map(|(w, h)| (w[1].1 - w[0].1) / *h)
        .collect();
    let pick = |a: f64, b: f64, ha: f64, hb: f64| {
        if a * b <= 0.0 {
            0.0
        } else {
            let (w1, w2) = (2.0 * hb + ha, hb + 2.0 * ha);
            (w1 + w2) / (w1 / a + w2 / b)
        }
    };
    let mut m = vec![d[0]; n];
    m[n - 1] = d[n - 2];
    for k in 1..n - 1 {
        let (a, b) = (d[k - 1], d[k]);
        m[k] = v3(
            pick(a.x, b.x, h[k - 1], h[k]),
            pick(a.y, b.y, h[k - 1], h[k]),
            pick(a.z, b.z, h[k - 1], h[k]),
        );
    }
    m
}

pub fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gdal_format_and_interpolates() {
        let r = Ramp::parse("# comment\nnv 0 0 0\n100,255,255,255\n0 0 0 0\n")
            .unwrap()
            .linear();
        assert_eq!(r.at(-50.0), V3::ZERO);
        assert_eq!(r.at(500.0), V3::ONE);
        let mid = r.at(50.0);
        assert!(
            (linear_to_srgb(mid.x) - 0.5).abs() < 1e-9,
            "interpolation happens in sRGB"
        );
    }

    #[test]
    fn smooth_ramp_passes_through_stops_without_overshoot() {
        let r = Ramp::parse("0 0 0 0\n10 200 200 200\n100 255 255 255\n").unwrap();
        assert!((linear_to_srgb(r.at(10.0).x) * 255.0 - 200.0).abs() < 1e-6);
        for z in 0..=100 {
            let c = linear_to_srgb(r.at(z as f64).x) * 255.0;
            assert!((-1e-9..=255.0 + 1e-9).contains(&c), "{c} at {z}");
        }
    }

    #[test]
    fn rejects_percentages() {
        assert!(Ramp::parse("0% 0 0 0\n100% 255 255 255").is_err());
    }
}
