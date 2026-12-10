//! The browser's elevation source: a UTM window cut from Copernicus DEM tiles.
//!
//! The page does the fetching, this does the rest. For a place:
//!
//! 1. `new Source(product, lon, lat, heading, ahead, cells, cell, mask)` lays out the
//!    window and lists the tiles it touches (`tileCount`, `tileKey(i)`).
//! 2. For each tile, fetch its first `Source.headerBytes()` bytes and pass them to
//!    `setHeader(i, bytes)`, which returns the blocks to fetch as
//!    `[block, offset, length, …]`. A 404 means open ocean: call `setAbsent(i)`.
//! 3. Fetch each block's byte range and pass it to `addBlock(i, block, bytes)`.
//! 4. `elevations(sea)` is the grid for `Render`, with `cols`, `rows`, `cell`, `east`,
//!    `north` and `epsg` to go with it.

use crate::{
    cop::{self, Mosaic, Parsed, Product},
    resample::Window,
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Source {
    product: Product,
    window: Window,
    mosaic: Mosaic,
    /// South-west corners of the tiles to fetch.
    tiles: Vec<(i32, i32)>,
}

#[wasm_bindgen]
impl Source {
    /// `product` is "glo90" or "glo30". The window is `cells` x `cells` cells of `cell`
    /// metres in the UTM zone of the place (`lon`, `lat`), its middle `ahead` metres
    /// beyond the place along `heading` (degrees clockwise from north). The level of
    /// detail read follows from `cell`. `mask` is the product's tile mask
    /// (web/data/cop90-tiles.bin); tiles it doesn't list are sea and never asked for.
    #[wasm_bindgen(constructor)]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        product: &str,
        lon: f64,
        lat: f64,
        heading: f64,
        ahead: f64,
        cells: usize,
        cell: f64,
        mask: Option<Vec<u8>>,
    ) -> Result<Source, JsError> {
        let product: Product = product.parse().map_err(js)?;
        let window = Window::around(lon, lat, heading, ahead, cells, cell).map_err(js)?;
        let mut mosaic =
            Mosaic::new(product, product.factor_for(cell), window.bounds()).map_err(js)?;
        let mut tiles = Vec::new();
        for (lat, lon) in mosaic.tiles() {
            match &mask {
                Some(m) if !cop::in_mask(m, lat, lon) => mosaic.set_absent(lat, lon).map_err(js)?,
                _ => tiles.push((lat, lon)),
            }
        }
        Ok(Source {
            product,
            window,
            mosaic,
            tiles,
        })
    }

    /// How many bytes from the start of a tile to fetch for its header.
    #[wasm_bindgen(js_name = headerBytes)]
    pub fn header_bytes() -> usize {
        cop::HEADER_BYTES
    }

    #[wasm_bindgen(getter)]
    pub fn cols(&self) -> usize {
        self.window.cells
    }

    #[wasm_bindgen(getter)]
    pub fn rows(&self) -> usize {
        self.window.cells
    }

    #[wasm_bindgen(getter)]
    pub fn cell(&self) -> f64 {
        self.window.cell
    }

    /// Easting and northing of the centre of the north-west cell.
    #[wasm_bindgen(getter)]
    pub fn east(&self) -> f64 {
        self.window.east
    }

    #[wasm_bindgen(getter)]
    pub fn north(&self) -> f64 {
        self.window.north
    }

    #[wasm_bindgen(getter)]
    pub fn epsg(&self) -> u32 {
        self.window.epsg
    }

    /// The level being read: 1 is full resolution, 2 and up are overviews.
    #[wasm_bindgen(getter)]
    pub fn level(&self) -> u32 {
        self.mosaic.factor() as u32
    }

    #[wasm_bindgen(getter, js_name = tileCount)]
    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    /// The path of tile `i` in its bucket.
    #[wasm_bindgen(js_name = tileKey)]
    pub fn tile_key(&self, i: usize) -> Result<String, JsError> {
        let (lat, lon) = self.tile(i)?;
        Ok(self.product.key(lat, lon))
    }

    /// Take the start of tile `i`. Returns the blocks to fetch as a flat list of
    /// `block, offset, length`. A list of one number means the header is longer than
    /// the bytes given: fetch that many from the start and call this again.
    #[wasm_bindgen(js_name = setHeader)]
    pub fn set_header(&mut self, i: usize, bytes: &[u8]) -> Result<Vec<f64>, JsError> {
        let (lat, lon) = self.tile(i)?;
        let header = match cop::parse_header(bytes).map_err(js)? {
            Parsed::Header(h) => h,
            Parsed::Need(n) => return Ok(vec![n as f64]),
        };
        let ranges = self.mosaic.set_header(lat, lon, &header).map_err(js)?;
        Ok(ranges
            .iter()
            .flat_map(|r| [r.block as f64, r.offset as f64, r.length as f64])
            .collect())
    }

    /// Tile `i` turned out not to exist (a 404): it is sea.
    #[wasm_bindgen(js_name = setAbsent)]
    pub fn set_absent(&mut self, i: usize) -> Result<(), JsError> {
        let (lat, lon) = self.tile(i)?;
        self.mosaic.set_absent(lat, lon).map_err(js)
    }

    /// Take the bytes of one block of tile `i`, as listed by `setHeader`.
    #[wasm_bindgen(js_name = addBlock)]
    pub fn add_block(&mut self, i: usize, block: usize, bytes: &[u8]) -> Result<(), JsError> {
        let (lat, lon) = self.tile(i)?;
        self.mosaic.add_block(lat, lon, block, bytes).map_err(js)
    }

    /// The window's elevations in metres, row-major from the north-west cell. The
    /// source has no sea floor, so sea cells are given the elevation `sea` (a depth,
    /// so negative), easing up to the shore over the last cell so the waterline runs
    /// smoothly; leave it out to keep them at 0.
    pub fn elevations(&self, sea: Option<f32>) -> Result<Vec<f32>, JsError> {
        self.window.fill(&self.mosaic, sea).map_err(js)
    }

    fn tile(&self, i: usize) -> Result<(i32, i32), JsError> {
        self.tiles
            .get(i)
            .copied()
            .ok_or_else(|| JsError::new(&format!("no tile {i} of {}", self.tiles.len())))
    }
}

fn js(e: anyhow::Error) -> JsError {
    JsError::new(&format!("{e:#}"))
}
