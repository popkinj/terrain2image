//! Copernicus DEM tiles (GLO-90 and GLO-30), read without GDAL.
//!
//! The tiles are one-degree cloud-optimised GeoTIFFs of float32 elevations in
//! longitude/latitude, DEFLATE-compressed with the floating-point predictor, each with
//! a few overview levels. This module names a tile, parses its header from the first
//! bytes of the file, says which byte ranges hold the blocks a view needs, and decodes
//! a block. Fetching is the caller's job: the browser does range requests, the tests
//! read files.
//!
//! A [`Mosaic`] holds the decoded blocks of neighbouring tiles at one level and samples
//! them as one continuous grid.
//!
//! Grid facts this relies on (checked against real tiles, see dev/cop/README.md):
//! - Samples are points. Row 0 of the tile named N49 sits at exactly 50°N and column 0
//!   of W124 at exactly 124°W, so a tile holds its north and west edges, not its south
//!   and east ones.
//! - Every tile has the same number of rows per degree. Columns thin out towards the
//!   poles in bands ([`Product::cols_per_degree`]).
//! - An overview sample is the mean of a square of full-resolution samples and sits at
//!   the middle of that square.
//! - Sea reads exactly 0.0, and tiles of open ocean don't exist.

use anyhow::{Result, anyhow, bail, ensure};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    /// 3 arc-seconds, about 90 m.
    Glo90,
    /// 1 arc-second, about 30 m.
    Glo30,
}

impl std::str::FromStr for Product {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Product> {
        match s {
            "glo90" => Ok(Product::Glo90),
            "glo30" => Ok(Product::Glo30),
            _ => bail!("unknown elevation product {s:?}; use glo90 or glo30"),
        }
    }
}

impl Product {
    pub fn rows_per_degree(self) -> i64 {
        match self {
            Product::Glo90 => 1200,
            Product::Glo30 => 3600,
        }
    }

    /// Columns per degree in the tile whose south-west corner is at `tile_lat`.
    pub fn cols_per_degree(self, tile_lat: i32) -> i64 {
        // The band is set by the edge of the tile nearer the equator.
        let a = if tile_lat >= 0 {
            tile_lat
        } else {
            -tile_lat - 1
        };
        let r = self.rows_per_degree();
        match a {
            ..=49 => r,
            50..=59 => r * 2 / 3,
            60..=69 => r / 2,
            70..=79 => r / 3,
            80..=84 => r / 5,
            _ => r / 10,
        }
    }

    /// The levels a tile holds, as how many full-resolution samples one sample spans.
    pub fn factors(self) -> &'static [i64] {
        match self {
            Product::Glo90 => &[1, 2, 4],
            Product::Glo30 => &[1, 2, 4, 8],
        }
    }

    /// Metres between rows at a level.
    pub fn spacing(self, factor: i64) -> f64 {
        111_195.0 / self.rows_per_degree() as f64 * factor as f64
    }

    /// The coarsest level that still has a sample for about every `cell` metres.
    pub fn factor_for(self, cell: f64) -> i64 {
        self.factors()
            .iter()
            .copied()
            .rfind(|&f| self.spacing(f) <= cell * 1.05)
            .unwrap_or(1)
    }

    /// The path of a tile in its bucket, from its south-west corner in whole degrees.
    pub fn key(self, lat: i32, lon: i32) -> String {
        let arcsec = match self {
            Product::Glo90 => 30,
            Product::Glo30 => 10,
        };
        let (ns, ew) = (
            if lat < 0 { 'S' } else { 'N' },
            if lon < 0 { 'W' } else { 'E' },
        );
        let name = format!(
            "Copernicus_DSM_COG_{arcsec}_{ns}{:02}_00_{ew}{:03}_00_DEM",
            lat.abs(),
            lon.abs()
        );
        format!("{name}/{name}.tif")
    }
}

/// Whether a tile exists, from a tile mask: 360 x 180 bits, bit `(lat + 90) * 360 +
/// (lon + 180)` for the tile whose south-west corner is (lat, lon), least-significant
/// bit first in each byte (tools/make-tile-mask.py).
pub fn in_mask(mask: &[u8], lat: i32, lon: i32) -> bool {
    if !(-90..90).contains(&lat) || !(-180..180).contains(&lon) {
        return false;
    }
    let bit = (lat + 90) as usize * 360 + (lon + 180) as usize;
    mask.get(bit / 8).is_some_and(|b| b >> (bit % 8) & 1 == 1)
}

/// One resolution level of a tile: the full grid or an overview.
#[derive(Clone, Debug)]
pub struct Level {
    pub width: usize,
    pub height: usize,
    /// Blocks ("tiles" in TIFF terms) are this size in the file, padded at the edges.
    pub block_w: usize,
    pub block_h: usize,
    pub offsets: Vec<u64>,
    pub counts: Vec<u64>,
}

impl Level {
    pub fn across(&self) -> usize {
        self.width.div_ceil(self.block_w)
    }

    pub fn down(&self) -> usize {
        self.height.div_ceil(self.block_h)
    }

    /// The part of a block that holds samples, as (columns, rows).
    pub fn block_size(&self, block: usize) -> (usize, usize) {
        let (bx, by) = (block % self.across(), block / self.across());
        (
            self.block_w.min(self.width - bx * self.block_w),
            self.block_h.min(self.height - by * self.block_h),
        )
    }

    /// Where a block's compressed bytes are in the file: (offset, length).
    pub fn range(&self, block: usize) -> (u64, u64) {
        (self.offsets[block], self.counts[block])
    }

    /// Decode a block's compressed bytes into its samples, row-major, without the padding.
    pub fn decode(&self, block: usize, bytes: &[u8]) -> Result<Vec<f32>> {
        ensure!(block < self.offsets.len(), "no block {block} in this level");
        let (bw, bh) = (self.block_w, self.block_h);
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(bytes, bw * bh * 4)
            .map_err(|e| anyhow!("can't inflate block {block}: {e}"))?;
        ensure!(
            raw.len() == bw * bh * 4,
            "block {block} inflates to {} bytes, not {}",
            raw.len(),
            bw * bh * 4
        );
        // TIFF predictor 3: each row's floats are split into four planes of bytes, most
        // significant first, and the whole row of bytes is stored as differences.
        let (w, h) = self.block_size(block);
        let mut out = Vec::with_capacity(w * h);
        let mut row = vec![0u8; bw * 4];
        for y in 0..h {
            row.copy_from_slice(&raw[y * bw * 4..(y + 1) * bw * 4]);
            for i in 1..row.len() {
                row[i] = row[i].wrapping_add(row[i - 1]);
            }
            out.extend((0..w).map(|x| {
                f32::from_be_bytes([row[x], row[bw + x], row[2 * bw + x], row[3 * bw + x]])
            }));
        }
        Ok(out)
    }
}

/// A tile's header: its levels, finest first, and where its samples sit.
#[derive(Clone, Debug)]
pub struct Header {
    pub levels: Vec<Level>,
    /// Longitude of the centre of column 0 and latitude of the centre of row 0, at full
    /// resolution, in degrees.
    pub west: f64,
    pub north: f64,
    /// Degrees between columns and between rows at full resolution.
    pub dx: f64,
    pub dy: f64,
}

pub enum Parsed {
    Header(Header),
    /// The header runs past the bytes given; fetch at least this many from the start.
    Need(usize),
}

/// How much of a tile to fetch for its header. Real headers are under 2 KB.
pub const HEADER_BYTES: usize = 16 * 1024;

const NEW_SUBFILE_TYPE: u16 = 254;
const IMAGE_WIDTH: u16 = 256;
const IMAGE_LENGTH: u16 = 257;
const BITS_PER_SAMPLE: u16 = 258;
const COMPRESSION: u16 = 259;
const SAMPLES_PER_PIXEL: u16 = 277;
const PREDICTOR: u16 = 317;
const TILE_WIDTH: u16 = 322;
const TILE_LENGTH: u16 = 323;
const TILE_OFFSETS: u16 = 324;
const TILE_BYTE_COUNTS: u16 = 325;
const SAMPLE_FORMAT: u16 = 339;
const MODEL_PIXEL_SCALE: u16 = 33550;
const MODEL_TIEPOINT: u16 = 33922;
const GEO_KEY_DIRECTORY: u16 = 34735;
const WANTED: [u16; 15] = [
    NEW_SUBFILE_TYPE,
    IMAGE_WIDTH,
    IMAGE_LENGTH,
    BITS_PER_SAMPLE,
    COMPRESSION,
    SAMPLES_PER_PIXEL,
    PREDICTOR,
    TILE_WIDTH,
    TILE_LENGTH,
    TILE_OFFSETS,
    TILE_BYTE_COUNTS,
    SAMPLE_FORMAT,
    MODEL_PIXEL_SCALE,
    MODEL_TIEPOINT,
    GEO_KEY_DIRECTORY,
];

/// Running past the end of the bytes given: how many are needed.
struct Short(usize);

fn take(b: &[u8], off: usize, len: usize) -> Result<&[u8], Short> {
    b.get(off..off + len).ok_or(Short(off + len))
}

fn u16_at(b: &[u8], off: usize) -> Result<u16, Short> {
    Ok(u16::from_le_bytes(take(b, off, 2)?.try_into().unwrap()))
}

fn u32_at(b: &[u8], off: usize) -> Result<u32, Short> {
    Ok(u32::from_le_bytes(take(b, off, 4)?.try_into().unwrap()))
}

/// Parse the start of a tile. Only what these tiles are is accepted: a little-endian
/// classic TIFF of single-band float32 blocks, DEFLATE with predictor 3.
pub fn parse_header(b: &[u8]) -> Result<Parsed> {
    ensure!(
        b.len() >= 8 && &b[..4] == b"II*\0",
        "not a little-endian classic TIFF"
    );
    match parse(b) {
        Ok(h) => h.map(Parsed::Header),
        Err(Short(n)) => Ok(Parsed::Need(n)),
    }
}

type Tags = Vec<(u16, Vec<f64>)>;

/// `ensure!` for inside `parse`, whose errors are nested in an `Ok`.
macro_rules! ensure_ok {
    ($cond:expr, $($arg:tt)*) => {
        if !$cond {
            return Ok(Err(anyhow!($($arg)*)));
        }
    };
}

fn parse(b: &[u8]) -> Result<Result<Header>, Short> {
    let mut levels = Vec::new();
    let mut geo = None;
    let mut ifd = u32_at(b, 4)? as usize;
    while ifd != 0 {
        ensure_ok!(levels.len() < 16, "too many directories in the TIFF");
        let n = u16_at(b, ifd)? as usize;
        let mut tags: Tags = Vec::new();
        for i in 0..n {
            let e = ifd + 2 + i * 12;
            let tag = u16_at(b, e)?;
            if !WANTED.contains(&tag) {
                continue;
            }
            let (ty, count) = (u16_at(b, e + 2)?, u32_at(b, e + 4)? as usize);
            let size = match ty {
                1 | 2 | 6 | 7 => 1,
                3 | 8 => 2,
                4 | 9 => 4,
                12 | 16 => 8,
                _ => return Ok(Err(anyhow!("TIFF tag {tag} has unsupported type {ty}"))),
            };
            ensure_ok!(count <= 1 << 20, "TIFF tag {tag} has {count} values");
            let at = if size * count <= 4 {
                e + 8
            } else {
                u32_at(b, e + 8)? as usize
            };
            let raw = take(b, at, size * count)?;
            let vals = raw
                .chunks_exact(size)
                .map(|c| match ty {
                    3 => u16::from_le_bytes(c.try_into().unwrap()) as f64,
                    4 => u32::from_le_bytes(c.try_into().unwrap()) as f64,
                    12 => f64::from_le_bytes(c.try_into().unwrap()),
                    16 => u64::from_le_bytes(c.try_into().unwrap()) as f64,
                    _ => c[0] as f64,
                })
                .collect();
            tags.push((tag, vals));
        }
        let next = u32_at(b, ifd + 2 + n * 12)? as usize;
        if geo.is_none() {
            geo = Some(match georef(&tags) {
                Ok(g) => g,
                Err(e) => return Ok(Err(e)),
            });
        }
        match level(&tags) {
            Ok(Some(l)) => levels.push(l),
            Ok(None) => {}
            Err(e) => return Ok(Err(e)),
        }
        ifd = next;
    }
    let Some((west, north, dx, dy)) = geo else {
        return Ok(Err(anyhow!("the TIFF has no image")));
    };
    Ok(Ok(Header {
        levels,
        west,
        north,
        dx,
        dy,
    }))
}

fn tag(tags: &Tags, id: u16) -> Option<&[f64]> {
    tags.iter().find(|t| t.0 == id).map(|t| t.1.as_slice())
}

fn one(tags: &Tags, id: u16) -> Option<f64> {
    tag(tags, id).and_then(|v| v.first().copied())
}

fn level(tags: &Tags) -> Result<Option<Level>> {
    // Bit 2 marks a transparency mask, which isn't elevation.
    if one(tags, NEW_SUBFILE_TYPE).is_some_and(|v| v as u32 & 4 != 0) {
        return Ok(None);
    }
    let need = |id: u16, what: &str| one(tags, id).ok_or_else(|| anyhow!("the TIFF has no {what}"));
    let (compression, predictor) = (
        need(COMPRESSION, "compression tag")?,
        one(tags, PREDICTOR).unwrap_or(1.0),
    );
    ensure!(
        compression == 8.0 && predictor == 3.0,
        "expected DEFLATE with the floating-point predictor, got compression {compression} and predictor {predictor}"
    );
    ensure!(
        one(tags, BITS_PER_SAMPLE) == Some(32.0)
            && one(tags, SAMPLE_FORMAT) == Some(3.0)
            && one(tags, SAMPLES_PER_PIXEL).unwrap_or(1.0) == 1.0,
        "expected one band of 32-bit floats"
    );
    let l = Level {
        width: need(IMAGE_WIDTH, "width")? as usize,
        height: need(IMAGE_LENGTH, "height")? as usize,
        block_w: need(TILE_WIDTH, "blocks (it is stored in strips)")? as usize,
        block_h: need(TILE_LENGTH, "block height")? as usize,
        offsets: tag(tags, TILE_OFFSETS)
            .unwrap_or_default()
            .iter()
            .map(|&v| v as u64)
            .collect(),
        counts: tag(tags, TILE_BYTE_COUNTS)
            .unwrap_or_default()
            .iter()
            .map(|&v| v as u64)
            .collect(),
    };
    ensure!(
        l.width > 0 && l.height > 0 && l.block_w > 0 && l.block_h > 0,
        "the TIFF has an empty image"
    );
    ensure!(
        l.block_w <= 8192 && l.block_h <= 8192,
        "blocks of {} x {} are too big",
        l.block_w,
        l.block_h
    );
    let blocks = l.across() * l.down();
    ensure!(
        l.offsets.len() == blocks && l.counts.len() == blocks,
        "expected {blocks} blocks, found {} offsets and {} lengths",
        l.offsets.len(),
        l.counts.len()
    );
    Ok(Some(l))
}

fn georef(tags: &Tags) -> Result<(f64, f64, f64, f64)> {
    let scale = tag(tags, MODEL_PIXEL_SCALE).filter(|v| v.len() >= 2);
    let tie = tag(tags, MODEL_TIEPOINT).filter(|v| v.len() >= 6);
    let (Some(scale), Some(tie)) = (scale, tie) else {
        bail!("the TIFF has no georeferencing");
    };
    let (dx, dy) = (scale[0], scale[1]);
    ensure!(dx > 0.0 && dy > 0.0, "bad pixel size {dx} x {dy}");
    // GeoKey 1025 (raster type): 2 means samples are points, so the tiepoint is already
    // a sample centre. Otherwise it is a pixel corner, half a pixel out.
    let point = tag(tags, GEO_KEY_DIRECTORY)
        .and_then(|k| k.get(4..))
        .unwrap_or_default()
        .chunks_exact(4)
        .any(|k| k[0] == 1025.0 && k[1] == 0.0 && k[3] == 2.0);
    let half = if point { 0.0 } else { 0.5 };
    Ok((
        tie[3] - (tie[0] - half) * dx,
        tie[4] + (tie[1] - half) * dy,
        dx,
        dy,
    ))
}

/// A longitude/latitude box in degrees. Longitudes may run past ±180 so that a box
/// across the antimeridian stays in one piece.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub west: f64,
    pub east: f64,
    pub south: f64,
    pub north: f64,
}

enum Slot {
    /// Not loaded. Sampling here is an error, never a silent sea.
    Unknown,
    /// No such tile: open ocean.
    Absent,
    Tile {
        level: Level,
        blocks: Vec<Option<Vec<f32>>>,
    },
}

/// A block of a tile to fetch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockRange {
    pub block: usize,
    pub offset: u64,
    pub length: u64,
}

/// The tiles around a box at one level, sampled as a single grid.
pub struct Mosaic {
    product: Product,
    factor: i64,
    /// Rows per degree at this level.
    ny: i64,
    /// How far a tile's first sample sits inside its edge, in samples of this level:
    /// 0 at full resolution, where samples are on the edge.
    off: f64,
    bounds: Bounds,
    /// South-west corner of the south-west tile; `lon0` is not wrapped.
    lat0: i32,
    lon0: i32,
    nlat: usize,
    nlon: usize,
    slots: Vec<Slot>,
}

/// Samples either side of a box that are also planned for, so rounding at the edges
/// can't ask for a sample that wasn't fetched.
const MARGIN: i64 = 2;

impl Mosaic {
    /// An empty mosaic covering `bounds` at the level with `factor`.
    pub fn new(product: Product, factor: i64, bounds: Bounds) -> Result<Mosaic> {
        ensure!(
            product.factors().contains(&factor),
            "{product:?} has no level {factor}"
        );
        ensure!(
            bounds.west <= bounds.east && bounds.south <= bounds.north,
            "empty bounds {bounds:?}"
        );
        let ny = product.rows_per_degree() / factor;
        let off = (factor - 1) as f64 / (2 * factor) as f64;
        let row = |lat: f64| ((90.0 - lat) * ny as f64 - off).floor() as i64;
        let last = 180 * ny - 1;
        let j0 = (row(bounds.north) - MARGIN).clamp(0, last);
        let j1 = (row(bounds.south) + MARGIN).clamp(0, last);
        let (lat0, lat1) = (89 - j1.div_euclid(ny) as i32, 89 - j0.div_euclid(ny) as i32);
        let (mut lon0, mut lon1) = (i64::MAX, i64::MIN);
        for lat in lat0..=lat1 {
            let nx = product.cols_per_degree(lat) / factor;
            let col = |lon: f64| (lon * nx as f64 - off).floor() as i64;
            lon0 = lon0.min((col(bounds.west) - MARGIN).div_euclid(nx));
            lon1 = lon1.max((col(bounds.east) + MARGIN).div_euclid(nx));
        }
        let nlon = (lon1 - lon0 + 1).min(360) as usize;
        let nlat = (lat1 - lat0 + 1) as usize;
        ensure!(
            nlat * nlon <= 400,
            "the view needs {} elevation tiles, which is too many",
            nlat * nlon
        );
        Ok(Mosaic {
            product,
            factor,
            ny,
            off,
            bounds,
            lat0,
            lon0: lon0 as i32,
            nlat,
            nlon,
            slots: (0..nlat * nlon).map(|_| Slot::Unknown).collect(),
        })
    }

    pub fn factor(&self) -> i64 {
        self.factor
    }

    /// Every tile the box touches, as south-west corners (lat, lon) with lon in −180..180.
    pub fn tiles(&self) -> Vec<(i32, i32)> {
        let mut v = Vec::with_capacity(self.slots.len());
        for a in 0..self.nlat {
            for o in 0..self.nlon {
                v.push((self.lat0 + a as i32, wrap(self.lon0 + o as i32)));
            }
        }
        v
    }

    fn slot(&self, lat: i32, lon: i64) -> Option<usize> {
        let a = usize::try_from(lat - self.lat0).ok()?;
        let o = (lon - self.lon0 as i64).rem_euclid(360) as usize;
        (a < self.nlat && o < self.nlon).then_some(a * self.nlon + o)
    }

    /// Mark a tile as not existing, so it samples as sea.
    pub fn set_absent(&mut self, lat: i32, lon: i32) -> Result<()> {
        let i = self
            .slot(lat, lon as i64)
            .ok_or_else(|| anyhow!("tile {lat},{lon} is outside the mosaic"))?;
        self.slots[i] = Slot::Absent;
        Ok(())
    }

    /// Take a tile's header and say which of its blocks the box needs.
    pub fn set_header(&mut self, lat: i32, lon: i32, header: &Header) -> Result<Vec<BlockRange>> {
        let i = self
            .slot(lat, lon as i64)
            .ok_or_else(|| anyhow!("tile {lat},{lon} is outside the mosaic"))?;
        let (ny, nx) = (self.ny, self.product.cols_per_degree(lat) / self.factor);
        let index = self
            .product
            .factors()
            .iter()
            .position(|&f| f == self.factor)
            .unwrap();
        let level = header
            .levels
            .get(index)
            .ok_or_else(|| anyhow!("tile {lat},{lon} has no level {}", self.factor))?;
        ensure!(
            level.width as i64 == nx && level.height as i64 == ny,
            "tile {lat},{lon} is {} x {} at level {}, expected {nx} x {ny}",
            level.width,
            level.height,
            self.factor
        );
        let full = self.product.cols_per_degree(lat) as f64;
        ensure!(
            (header.west - lon as f64).abs() < 1e-7
                && (header.north - (lat + 1) as f64).abs() < 1e-7
                && (header.dx * full - 1.0).abs() < 1e-7
                && (header.dy * self.product.rows_per_degree() as f64 - 1.0).abs() < 1e-7,
            "tile {lat},{lon} isn't where its name says: first sample at {}, {}",
            header.west,
            header.north
        );

        // The tile's own columns and rows that fall in the box.
        let o = (lon as i64 - self.lon0 as i64).rem_euclid(360);
        let west = (self.lon0 as i64 + o) as f64;
        let col = |x: f64| ((x - west) * nx as f64 - self.off).floor() as i64;
        let row = |y: f64| (((lat + 1) as f64 - y) * ny as f64 - self.off).floor() as i64;
        let (c0, c1) = (
            col(self.bounds.west) - MARGIN,
            col(self.bounds.east) + MARGIN,
        );
        let (r0, r1) = (
            row(self.bounds.north) - MARGIN,
            row(self.bounds.south) + MARGIN,
        );
        let mut ranges = Vec::new();
        if c1 >= 0 && c0 < nx && r1 >= 0 && r0 < ny {
            let (c0, c1) = (c0.max(0) as usize, c1.min(nx - 1) as usize);
            let (r0, r1) = (r0.max(0) as usize, r1.min(ny - 1) as usize);
            for by in r0 / level.block_h..=r1 / level.block_h {
                for bx in c0 / level.block_w..=c1 / level.block_w {
                    let block = by * level.across() + bx;
                    let (offset, length) = level.range(block);
                    ranges.push(BlockRange {
                        block,
                        offset,
                        length,
                    });
                }
            }
        }
        self.slots[i] = Slot::Tile {
            blocks: vec![None; level.across() * level.down()],
            level: level.clone(),
        };
        Ok(ranges)
    }

    /// Decode a fetched block into its tile.
    pub fn add_block(&mut self, lat: i32, lon: i32, block: usize, bytes: &[u8]) -> Result<()> {
        let Some(Slot::Tile { level, blocks }) =
            self.slot(lat, lon as i64).map(|i| &mut self.slots[i])
        else {
            bail!("tile {lat},{lon} has no header yet");
        };
        let data = level.decode(block, bytes)?;
        blocks[block] = Some(data);
        Ok(())
    }

    /// One sample by its tile row and a column counted from the prime meridian.
    /// None if it was never loaded.
    #[inline]
    fn at(&self, lat: i32, nx: i64, col: i64, row: i64) -> Option<f32> {
        match &self.slots[self.slot(lat, col.div_euclid(nx))?] {
            Slot::Unknown => None,
            Slot::Absent => Some(0.0),
            Slot::Tile { level, blocks } => {
                let (c, r) = (col.rem_euclid(nx) as usize, row as usize);
                let (bx, by) = (c / level.block_w, r / level.block_h);
                let data = blocks[by * level.across() + bx].as_ref()?;
                let bw = level.block_w.min(level.width - bx * level.block_w);
                Some(data[(r % level.block_h) * bw + c % level.block_w])
            }
        }
    }

    /// Bilinear elevation at a place, and whether all four samples around it are sea
    /// (exactly 0.0, or in a tile that doesn't exist). `lon` follows the unwrapped
    /// longitudes of the bounds. None if a sample it needs was never loaded.
    pub fn sample(&self, lon: f64, lat: f64) -> Option<(f32, bool)> {
        let v = (90.0 - lat) * self.ny as f64 - self.off;
        let j = v.floor();
        let t = v - j;
        let mut z = [0.0f64; 2];
        let mut sea = true;
        for (k, z) in z.iter_mut().enumerate() {
            // Rows count south from the north pole; past a pole, repeat the last row.
            let jr = (j as i64 + k as i64).clamp(0, 180 * self.ny - 1);
            let tile = 89 - jr.div_euclid(self.ny) as i32;
            let row = jr.rem_euclid(self.ny);
            let nx = self.product.cols_per_degree(tile) / self.factor;
            let u = lon * nx as f64 - self.off;
            let i = u.floor();
            let s = u - i;
            let a = self.at(tile, nx, i as i64, row)?;
            let b = self.at(tile, nx, i as i64 + 1, row)?;
            sea &= a == 0.0 && b == 0.0;
            *z = a as f64 * (1.0 - s) + b as f64 * s;
        }
        Some(((z[0] * (1.0 - t) + z[1] * t) as f32, sea))
    }
}

#[cfg(test)]
impl Mosaic {
    /// Fill a tile with one elevation, for tests elsewhere in the crate.
    pub(crate) fn set_flat(&mut self, lat: i32, lon: i32, z: f32) {
        let nx = (self.product.cols_per_degree(lat) / self.factor) as usize;
        let ny = self.ny as usize;
        let i = self.slot(lat, lon as i64).unwrap();
        self.slots[i] = Slot::Tile {
            blocks: vec![Some(vec![z; nx * ny])],
            level: Level {
                width: nx,
                height: ny,
                block_w: 2048,
                block_h: 2048,
                offsets: vec![0],
                counts: vec![0],
            },
        };
    }
}

fn wrap(lon: i32) -> i32 {
    (lon + 180).rem_euclid(360) - 180
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(
            Product::Glo90.key(49, -124),
            "Copernicus_DSM_COG_30_N49_00_W124_00_DEM/Copernicus_DSM_COG_30_N49_00_W124_00_DEM.tif"
        );
        assert_eq!(
            Product::Glo30.key(-34, 7),
            "Copernicus_DSM_COG_10_S34_00_E007_00_DEM/Copernicus_DSM_COG_10_S34_00_E007_00_DEM.tif"
        );
        assert_eq!(
            Product::Glo90.key(0, 0),
            "Copernicus_DSM_COG_30_N00_00_E000_00_DEM/Copernicus_DSM_COG_30_N00_00_E000_00_DEM.tif"
        );
    }

    // Widths seen in real tiles: N49 1200, N50 800, N60 600, N70 400, N80 240, S50 1200,
    // S51 800 (gdalinfo, 2026-12-10).
    #[test]
    fn widths() {
        let w = |lat| Product::Glo90.cols_per_degree(lat);
        assert_eq!(
            [w(49), w(50), w(60), w(70), w(80), w(-50), w(-51)],
            [1200, 800, 600, 400, 240, 1200, 800]
        );
        assert_eq!(Product::Glo30.cols_per_degree(55), 2400);
    }

    #[test]
    fn levels_by_cell_size() {
        let f = |c| Product::Glo90.factor_for(c);
        assert_eq!(
            [f(30.0), f(90.0), f(180.0), f(360.0), f(2000.0)],
            [1, 1, 2, 4, 4]
        );
        assert_eq!(Product::Glo30.factor_for(250.0), 8);
    }

    #[test]
    fn mask_bits() {
        let mut mask = vec![0u8; 8100];
        let bit = (49 + 90) * 360 + 56usize;
        mask[bit / 8] |= 1 << (bit % 8);
        assert!(in_mask(&mask, 49, -124));
        assert!(!in_mask(&mask, 49, -123));
        assert!(!in_mask(&mask, 90, 0));
    }

    /// A level whose one block is `w` x `h` samples in a `bw` x `bw` block.
    fn level(w: usize, h: usize, bw: usize) -> Level {
        Level {
            width: w,
            height: h,
            block_w: bw,
            block_h: bw,
            offsets: vec![0],
            counts: vec![0],
        }
    }

    /// Encode a block the way the tiles are: predictor 3, then zlib.
    fn encode(l: &Level, f: impl Fn(usize, usize) -> f32) -> Vec<u8> {
        let bw = l.block_w;
        let mut raw = Vec::new();
        for y in 0..l.block_h {
            let mut row = vec![0u8; bw * 4];
            for x in 0..bw {
                let v = if x < l.width && y < l.height {
                    f(x, y)
                } else {
                    0.0
                };
                for (p, byte) in v.to_be_bytes().into_iter().enumerate() {
                    row[p * bw + x] = byte;
                }
            }
            for i in (1..row.len()).rev() {
                row[i] = row[i].wrapping_sub(row[i - 1]);
            }
            raw.extend(row);
        }
        miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6)
    }

    #[test]
    fn decode_round_trip() {
        let l = level(5, 3, 8);
        let f = |x: usize, y: usize| (x as f32 * 1.37 - y as f32 * 211.5).powi(3);
        let got = l.decode(0, &encode(&l, f)).unwrap();
        let want: Vec<f32> = (0..3).flat_map(|y| (0..5).map(move |x| f(x, y))).collect();
        assert_eq!(got, want);
        assert!(l.decode(0, b"junk").is_err());
    }

    /// A mosaic at 4 samples per degree is too coarse to be real, so build one by hand:
    /// each tile's samples hold a plane, which bilinear sampling must reproduce exactly.
    fn plane_mosaic(factor: i64, bounds: Bounds) -> (Mosaic, impl Fn(f64, f64) -> f64) {
        let plane = |lon: f64, lat: f64| 3.0 * lon - 7.0 * lat + 2000.0;
        let mut m = Mosaic::new(Product::Glo90, factor, bounds).unwrap();
        for (lat, lon) in m.tiles() {
            let nx = (Product::Glo90.cols_per_degree(lat) / factor) as usize;
            let ny = m.ny as usize;
            let (off, l) = (m.off, level(nx, ny, 2048));
            let data = encode(&l, |x, y| {
                plane(
                    lon as f64 + (x as f64 + off) / nx as f64,
                    (lat + 1) as f64 - (y as f64 + off) / ny as f64,
                ) as f32
            });
            let i = m.slot(lat, lon as i64).unwrap();
            m.slots[i] = Slot::Tile {
                blocks: vec![None],
                level: l,
            };
            m.add_block(lat, lon, 0, &data).unwrap();
        }
        (m, plane)
    }

    #[test]
    fn samples_are_continuous_across_tiles_bands_and_levels() {
        // Straddles 124°W, and 50°N where the columns thin out.
        let b = Bounds {
            west: -124.3,
            east: -123.7,
            south: 49.8,
            north: 50.2,
        };
        for factor in [1, 2, 4] {
            let (m, plane) = plane_mosaic(factor, b);
            assert_eq!(m.tiles().len(), 4);
            for i in 0..=40 {
                for j in 0..=40 {
                    let (lon, lat) = (b.west + 0.015 * i as f64, b.south + 0.01 * j as f64);
                    let (z, sea) = m.sample(lon, lat).unwrap();
                    assert!(!sea);
                    assert!(
                        (z as f64 - plane(lon, lat)).abs() < 2e-3,
                        "level {factor} at {lon}, {lat}: {z} != {}",
                        plane(lon, lat)
                    );
                }
            }
        }
    }

    #[test]
    fn missing_tiles_are_sea_and_unloaded_ones_are_errors() {
        let b = Bounds {
            west: -124.3,
            east: -123.7,
            south: 49.2,
            north: 49.4,
        };
        let mut m = Mosaic::new(Product::Glo90, 1, b).unwrap();
        assert_eq!(m.tiles(), [(49, -125), (49, -124)]);
        assert!(m.sample(-124.2, 49.3).is_none());
        m.set_absent(49, -125).unwrap();
        assert_eq!(m.sample(-124.2, 49.3), Some((0.0, true)));
        assert!(m.sample(-123.9, 49.3).is_none());
    }

    #[test]
    fn across_the_antimeridian() {
        let b = Bounds {
            west: 179.8,
            east: 180.2,
            south: 10.1,
            north: 10.3,
        };
        let m = Mosaic::new(Product::Glo90, 1, b).unwrap();
        assert_eq!(m.tiles(), [(10, 179), (10, -180)]);
    }
}
