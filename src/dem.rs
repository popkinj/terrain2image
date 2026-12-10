//! Reading a single-band GeoTIFF elevation model without GDAL.
//!
//! Only what the renderer needs: the elevations, the (north-up, square) cell size,
//! where the grid sits in its projected CRS, and the CRS's EPSG code if it has one.

#[cfg(feature = "cli")]
use anyhow::Context;
use anyhow::{Result, bail};
#[cfg(feature = "cli")]
use std::fs::File;
#[cfg(feature = "cli")]
use std::io::BufReader;
#[cfg(feature = "cli")]
use std::path::Path;
#[cfg(feature = "cli")]
use tiff::decoder::{Decoder, DecodingResult, Limits};
#[cfg(feature = "cli")]
use tiff::tags::Tag;

pub struct Dem {
    pub width: usize,
    pub height: usize,
    /// Row-major elevations in metres; row 0 is the northern edge.
    pub data: Vec<f32>,
    /// Cell size in metres (square).
    pub cell: f64,
    /// Easting and northing of the centre of cell (0, 0).
    pub origin: (f64, f64),
    pub epsg: Option<u32>,
}

#[cfg(feature = "cli")]
const GT_RASTER_TYPE: u16 = 1025;
#[cfg(feature = "cli")]
const PROJECTED_CS_TYPE: u16 = 3072;
#[cfg(feature = "cli")]
const PIXEL_IS_POINT: u16 = 2;

impl Dem {
    /// Read `path`. Nodata cells (the GDAL_NODATA value, non-finite or absurd values)
    /// are replaced with `fill`, or with the lowest valid elevation when `fill` is None.
    #[cfg(feature = "cli")]
    pub fn open(path: &Path, fill: Option<f32>) -> Result<Dem> {
        let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let mut tif = Decoder::new(BufReader::new(file))
            .with_context(|| format!("{} is not a TIFF", path.display()))?
            .with_limits(Limits::unlimited());
        let (w, h) = tif.dimensions()?;
        let (width, height) = (w as usize, h as usize);

        let keys = tif
            .find_tag_unsigned_vec::<u16>(Tag::GeoKeyDirectoryTag)?
            .unwrap_or_default();
        let geokey = |id: u16| {
            keys.get(4..)
                .unwrap_or_default()
                .chunks_exact(4)
                .find(|k| k[0] == id && k[1] == 0)
                .map(|k| k[3])
        };
        let epsg = geokey(PROJECTED_CS_TYPE)
            .filter(|&c| c > 1024 && c < 32767)
            .map(u32::from);
        let pixel_is_point = geokey(GT_RASTER_TYPE) == Some(PIXEL_IS_POINT);

        // Georeferencing: either a full affine transform, or a pixel scale plus one tiepoint.
        // Both give (easting, northing) for a raster (col, row) at the pixel's top-left corner,
        // or at its centre for PixelIsPoint rasters.
        let (sx, sy, e0, n0);
        if let Some(m) = tif.find_tag(Tag::ModelTransformationTag)? {
            let m = m.into_f64_vec()?;
            if m.len() < 8 || m[1] != 0.0 || m[4] != 0.0 {
                bail!(
                    "{} is rotated or sheared; warp it north-up with gdalwarp first",
                    path.display()
                );
            }
            (sx, sy, e0, n0) = (m[0], -m[5], m[3], m[7]);
        } else {
            let scale = tif
                .get_tag_f64_vec(Tag::ModelPixelScaleTag)
                .context("no georeferencing (ModelPixelScale)")?;
            let tie = tif
                .get_tag_f64_vec(Tag::ModelTiepointTag)
                .context("no georeferencing (ModelTiepoint)")?;
            (sx, sy) = (scale[0], scale[1]);
            (e0, n0) = (tie[3] - tie[0] * sx, tie[4] + tie[1] * sy);
        }
        if sx <= 0.0 || sy <= 0.0 || ((sx - sy) / sx).abs() > 1e-6 {
            bail!(
                "cells must be square and north-up (got {sx} x {sy}); warp with gdalwarp -tr <m> <m>"
            );
        }
        let half = if pixel_is_point { 0.0 } else { 0.5 };
        let origin = (e0 + half * sx, n0 - half * sy);

        let nodata: Option<f64> = match tif.find_tag(Tag::GdalNodata)? {
            Some(v) => v
                .into_string()?
                .trim_matches(char::from(0))
                .trim()
                .parse()
                .ok(),
            None => None,
        };

        let mut data: Vec<f32> = match tif.read_image()? {
            DecodingResult::F32(v) => v,
            DecodingResult::F64(v) => v.into_iter().map(|x| x as f32).collect(),
            DecodingResult::I16(v) => v.into_iter().map(f32::from).collect(),
            DecodingResult::U16(v) => v.into_iter().map(f32::from).collect(),
            DecodingResult::I32(v) => v.into_iter().map(|x| x as f32).collect(),
            DecodingResult::U8(v) => v.into_iter().map(f32::from).collect(),
            _ => bail!("unsupported sample type in {}", path.display()),
        };
        if data.len() != width * height {
            bail!(
                "{} has more than one band; extract the elevation band with gdal_translate -b 1",
                path.display()
            );
        }

        if !fill_nodata(&mut data, nodata, fill) {
            bail!("{} has no valid elevations", path.display());
        }

        Ok(Dem {
            width,
            height,
            data,
            cell: sx,
            origin,
            epsg,
        })
    }

    /// A DEM from elevations already in memory: row-major, row 0 the northern edge,
    /// square cells of `cell` metres, `origin` the easting and northing of the centre of
    /// cell (0, 0). Nodata cells are filled as `open` fills them.
    #[allow(clippy::too_many_arguments)]
    pub fn from_grid(
        width: usize,
        height: usize,
        mut data: Vec<f32>,
        cell: f64,
        origin: (f64, f64),
        epsg: Option<u32>,
        nodata: Option<f64>,
        fill: Option<f32>,
    ) -> Result<Dem> {
        if width < 2 || height < 2 {
            bail!("a DEM needs at least 2 x 2 cells, not {width} x {height}");
        }
        if data.len() != width * height {
            bail!(
                "{} elevations for a {width} x {height} grid, which needs {}",
                data.len(),
                width * height
            );
        }
        if !(cell > 0.0 && cell.is_finite()) {
            bail!("the cell size must be a positive number of metres, not {cell}");
        }
        if !fill_nodata(&mut data, nodata, fill) {
            bail!("the DEM has no valid elevations");
        }
        Ok(Dem {
            width,
            height,
            data,
            cell,
            origin,
            epsg,
        })
    }

    /// Elevation at an integer cell, clamped to the grid.
    #[inline]
    pub fn at(&self, col: isize, row: isize) -> f32 {
        let c = col.clamp(0, self.width as isize - 1) as usize;
        let r = row.clamp(0, self.height as isize - 1) as usize;
        self.data[r * self.width + c]
    }

    /// Bilinear elevation at fractional grid coordinates (u = column, v = row).
    pub fn sample(&self, u: f64, v: f64) -> f64 {
        let (i, j) = (u.floor(), v.floor());
        let (s, r) = (u - i, v - j);
        let (i, j) = (i as isize, j as isize);
        let top = self.at(i, j) as f64 * (1.0 - s) + self.at(i + 1, j) as f64 * s;
        let bot = self.at(i, j + 1) as f64 * (1.0 - s) + self.at(i + 1, j + 1) as f64 * s;
        top * (1.0 - r) + bot * r
    }

    pub fn range(&self) -> (f32, f32) {
        self.data
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &z| {
                (lo.min(z), hi.max(z))
            })
    }

    /// Build a DEM in memory, for tests.
    #[cfg(test)]
    pub fn from_fn(width: usize, height: usize, cell: f64, f: impl Fn(usize, usize) -> f32) -> Dem {
        let data = (0..height)
            .flat_map(|r| (0..width).map(move |c| (r, c)))
            .map(|(r, c)| f(c, r))
            .collect();
        Dem {
            width,
            height,
            data,
            cell,
            origin: (0.0, 0.0),
            epsg: None,
        }
    }
}

/// Replace nodata cells (the nodata value, non-finite or absurd values) with `fill`, or with
/// the lowest valid elevation when `fill` is None. False if there are no valid elevations.
fn fill_nodata(data: &mut [f32], nodata: Option<f64>, fill: Option<f32>) -> bool {
    let invalid = |z: f32| {
        !z.is_finite() || z.abs() > 1e5 || nodata.is_some_and(|nd| (z as f64 - nd).abs() < 1e-3)
    };
    let lowest = data
        .iter()
        .copied()
        .filter(|&z| !invalid(z))
        .fold(f32::INFINITY, f32::min);
    if !lowest.is_finite() {
        return false;
    }
    let fill = fill.unwrap_or(lowest);
    for z in data.iter_mut().filter(|z| invalid(**z)) {
        *z = fill;
    }
    true
}
