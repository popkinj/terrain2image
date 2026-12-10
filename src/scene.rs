//! The scene file: everything about a render that isn't the DEM itself.
//! Every field has a default, so a scene only needs to say what it changes.

use crate::ramp::srgb_to_linear;
use crate::vec3::{V3, v3};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Deserializer};
use std::path::{Path, PathBuf};
use toml::value::Datetime;

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scene {
    pub dem: PathBuf,
    /// Multiplies every elevation (and depth). The Earth's curvature is not exaggerated.
    pub exaggeration: f64,
    /// Elevation given to nodata cells; defaults to the lowest valid elevation.
    pub nodata_fill: Option<f32>,
    pub earth_curvature: bool,
    pub camera: Camera,
    pub output: Output,
    pub ramps: Ramps,
    pub sun: Sun,
    pub sky: Sky,
    pub water: Water,
    pub haze: Haze,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Camera {
    /// The point the camera looks at, as `{ lon, lat }` or `{ x, y }` in the DEM's CRS.
    pub target: Option<Point>,
    /// Compass direction the camera faces, degrees clockwise from north.
    pub heading: f64,
    /// Degrees below the horizon the camera looks down at the target.
    pub pitch: f64,
    /// Straight-line metres from the camera to the target.
    pub distance: f64,
    /// Horizontal field of view, degrees.
    pub fov: f64,
    /// Look straight down with no perspective, covering the whole DEM.
    pub ortho: bool,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(untagged, deny_unknown_fields)]
pub enum Point {
    LonLat { lon: f64, lat: f64 },
    Xy { x: f64, y: f64 },
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Output {
    pub path: PathBuf,
    pub width: u32,
    /// 0 keeps the DEM's aspect ratio in ortho mode, or 2:3 of the width otherwise.
    pub height: u32,
    /// Samples per pixel; more gives smoother edges, shadows and sky light.
    pub spp: u32,
    pub exposure: f64,
    /// "filmic" rolls highlights off gently; "clamp" leaves values alone (for checks).
    pub tonemap: Tonemap,
    /// "srgb" for viewing; "linear" writes the raw values (for checks).
    pub encoding: Encoding,
    /// 8 (dithered) or 16 bits per channel.
    pub bits: u8,
    pub seed: u64,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Tonemap {
    Filmic,
    Clamp,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Encoding {
    Srgb,
    Linear,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Ramps {
    /// Colours for ground at or above water level; defaults to the built-in ramps/land.txt.
    pub land: Option<PathBuf>,
    /// Colours for the sea floor; defaults to the built-in ramps/sea.txt.
    pub sea: Option<PathBuf>,
    /// Blend in straight lines between stops, exactly as `gdaldem color-relief` does,
    /// instead of along a smooth curve.
    pub linear: bool,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sun {
    /// Compass direction of the sun, degrees clockwise from the DEM's grid north.
    /// Defaults to 135, and 30 up, unless the sun is worked out from `time`.
    pub azimuth: Option<f64>,
    /// Degrees above the horizon.
    pub altitude: Option<f64>,
    /// Put the sun where it really is at this moment, e.g. 2026-10-22T11:11:00-07:00.
    pub time: Option<Datetime>,
    /// The place, as `{ lon, lat }`, that `time` is worked out for; defaults to the camera target.
    pub at: Option<Point>,
    pub color: Color,
    pub intensity: f64,
    /// Apparent diameter in degrees; larger gives softer shadow edges (the real sun is 0.53).
    pub size: f64,
    pub shadows: bool,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sky {
    pub zenith: Color,
    pub horizon: Color,
    /// Brightness of the sky as a light source and as a background.
    pub intensity: f64,
    /// Rays per sample used to find how much sky each point can see.
    pub rays: u32,
    /// Ridges further away than this (metres) don't block the sky.
    pub reach: f64,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Water {
    pub enabled: bool,
    /// Elevation of the water surface, metres.
    pub level: f64,
    /// Metres of water that dim red, green and blue light to 37 % (1/e).
    /// Red fades first, which is what turns shallow water turquoise and deep water navy.
    pub clarity: [f64; 3],
    /// The colour deep water takes on from light scattered inside it.
    pub color: Color,
    pub ior: f64,
    /// Reflect the land in the water, not just the sky.
    pub reflect_land: bool,
    /// Sharpness of the sun's glint on the water; 0 turns it off.
    pub glint: f64,
    /// Draw a faint line on the sea floor every this many metres of depth; 0 for none.
    pub isobaths: f64,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Haze {
    pub enabled: bool,
    /// Metres of sea-level air that fade a view to 37 %.
    pub distance: f64,
    /// Haze thins by 1/e for every this many metres of height.
    pub height: f64,
    /// Defaults to the sky's horizon colour.
    pub color: Option<Color>,
}

/// A colour written as "#rrggbb" (sRGB); held in linear light.
#[derive(Clone, Copy)]
pub struct Color(pub V3);

impl Color {
    pub fn hex(s: &str) -> Result<Color> {
        let h = s.strip_prefix('#').unwrap_or(s);
        if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
            bail!("colours look like \"#3a6ea5\", not {s:?}");
        }
        let ch =
            |i: usize| srgb_to_linear(u8::from_str_radix(&h[i..i + 2], 16).unwrap() as f64 / 255.0);
        Ok(Color(v3(ch(0), ch(2), ch(4))))
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Color::hex(&String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

fn hex(s: &str) -> Color {
    Color::hex(s).unwrap()
}

impl Default for Scene {
    fn default() -> Self {
        Scene {
            dem: PathBuf::new(),
            exaggeration: 1.5,
            nodata_fill: None,
            earth_curvature: true,
            camera: Camera::default(),
            output: Output::default(),
            ramps: Ramps::default(),
            sun: Sun::default(),
            sky: Sky::default(),
            water: Water::default(),
            haze: Haze::default(),
        }
    }
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            target: None,
            heading: 0.0,
            pitch: 25.0,
            distance: 30_000.0,
            fov: 40.0,
            ortho: false,
        }
    }
}

impl Default for Output {
    fn default() -> Self {
        Output {
            path: "render.png".into(),
            width: 1600,
            height: 0,
            spp: 16,
            exposure: 1.0,
            tonemap: Tonemap::Filmic,
            encoding: Encoding::Srgb,
            bits: 8,
            seed: 1,
        }
    }
}

impl Default for Sun {
    fn default() -> Self {
        Sun {
            azimuth: None,
            altitude: None,
            time: None,
            at: None,
            color: hex("#fff4e0"),
            intensity: 2.0,
            size: 1.0,
            shadows: true,
        }
    }
}

impl Default for Sky {
    fn default() -> Self {
        Sky {
            zenith: hex("#5f8fc4"),
            horizon: hex("#c9d8e6"),
            intensity: 0.5,
            rays: 2,
            reach: 4000.0,
        }
    }
}

impl Default for Water {
    fn default() -> Self {
        Water {
            enabled: true,
            level: 0.0,
            clarity: [60.0, 180.0, 320.0],
            color: hex("#0d3557"),
            ior: 1.333,
            reflect_land: true,
            glint: 400.0,
            isobaths: 0.0,
        }
    }
}

impl Default for Haze {
    fn default() -> Self {
        Haze {
            enabled: true,
            distance: 100_000.0,
            height: 1500.0,
            color: None,
        }
    }
}

impl Scene {
    /// Parse a scene from its TOML text. Paths in it are left as written, and `dem` may be
    /// empty (the browser build hands the elevations over itself).
    pub fn parse(text: &str) -> Result<Scene> {
        Ok(toml::from_str(text)?)
    }

    /// Read a scene file; relative paths inside it are relative to the file.
    pub fn load(path: &Path) -> Result<Scene> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let mut s = Scene::parse(&text).with_context(|| format!("in {}", path.display()))?;
        if s.dem.as_os_str().is_empty() {
            bail!(
                "{} needs a line like: dem = \"elevation.tif\"",
                path.display()
            );
        }
        let base = path.parent().unwrap_or(Path::new("."));
        let ramps = [s.ramps.land.as_mut(), s.ramps.sea.as_mut()]
            .into_iter()
            .flatten();
        for p in [&mut s.dem, &mut s.output.path].into_iter().chain(ramps) {
            if p.is_relative() && !p.as_os_str().is_empty() {
                *p = base.join(&*p);
            }
        }
        Ok(s)
    }
}
