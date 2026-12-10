//! The browser build. Each Web Worker makes its own `Render` from the scene's TOML and
//! the elevations, then draws a band of rows; the bands fit together into exactly the
//! picture the command line draws for the same scene and DEM.
//!
//!     wasm-pack build --target web --no-default-features --features wasm

use crate::{
    Job, LAND, SEA,
    dem::Dem,
    ramp::Ramp,
    render::{Stage, dither8_from},
    scene::Scene,
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
pub struct Render {
    job: Job,
}

#[wasm_bindgen]
impl Render {
    /// `scene` is a scene file's TOML; its `dem` and `output.path` are ignored.
    /// The DEM is `cols` x `rows` elevations in metres, row-major with row 0 the northern
    /// edge, in square cells of `cell` metres; `east` and `north` are the centre of cell
    /// (0, 0) in the CRS with EPSG code `epsg` (0 when it has none). `nodata` marks missing
    /// cells (NaN when there is no such value). `land` and `sea` are colour ramps in
    /// `gdaldem color-relief` text; leave them out for the built-in ramps. `width`,
    /// `height` and `spp` override the scene's output, as `--width`, `--height` and `--spp`
    /// do on the command line; 0 keeps the scene's own.
    #[wasm_bindgen(constructor)]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        scene: &str,
        cols: usize,
        rows: usize,
        elevations: Vec<f32>,
        cell: f64,
        east: f64,
        north: f64,
        epsg: u32,
        nodata: f64,
        land: Option<String>,
        sea: Option<String>,
        width: u32,
        height: u32,
        spp: u32,
    ) -> Result<Render, JsError> {
        let mut scene = Scene::parse(scene).map_err(js)?;
        let o = &mut scene.output;
        if width > 0 {
            o.width = width
        }
        if height > 0 {
            o.height = height
        }
        if spp > 0 {
            o.spp = spp
        }
        let dem = Dem::from_grid(
            cols,
            rows,
            elevations,
            cell,
            (east, north),
            (epsg != 0).then_some(epsg),
            nodata.is_finite().then_some(nodata),
            scene.nodata_fill,
        )
        .map_err(js)?;
        let ramp = |text: Option<&str>, builtin: &str| -> anyhow::Result<Ramp> {
            let r = Ramp::parse(text.unwrap_or(builtin))?;
            Ok(if scene.ramps.linear { r.linear() } else { r })
        };
        let land = ramp(land.as_deref(), LAND).map_err(js)?;
        let sea = ramp(sea.as_deref(), SEA).map_err(js)?;
        let job = Job::new(scene, dem, land, sea).map_err(js)?;
        Ok(Render { job })
    }

    #[wasm_bindgen(getter)]
    pub fn width(&self) -> u32 {
        self.job.view.width
    }

    #[wasm_bindgen(getter)]
    pub fn height(&self) -> u32 {
        self.job.view.height
    }

    /// The sun's compass direction (degrees from the DEM's grid north) and height above
    /// the horizon, as worked out from the scene.
    #[wasm_bindgen(getter, js_name = sunAzimuth)]
    pub fn sun_azimuth(&self) -> f64 {
        self.job.sun.azimuth
    }

    #[wasm_bindgen(getter, js_name = sunAltitude)]
    pub fn sun_altitude(&self) -> f64 {
        self.job.sun.altitude
    }

    /// Rows `y0..y1` as 8-bit RGBA, ready for a canvas `ImageData`, drawn up to `stage`
    /// ("colour", "sun", "shadows", "sky", "water" or "haze").
    pub fn band(&self, y0: u32, y1: u32, stage: &str) -> Result<Vec<u8>, JsError> {
        let stage: Stage = stage.parse().map_err(js)?;
        let (w, h) = (self.job.view.width, self.job.view.height);
        let y1 = y1.min(h);
        if y0 >= y1 {
            return Err(JsError::new(&format!("no rows in {y0}..{y1} (height {h})")));
        }
        let r = self.job.renderer(stage);
        let rgb = r.finish(&r.render_rows(y0, y1));
        let offset = y0 as usize * w as usize * 3;
        let px = dither8_from(&rgb, self.job.scene.output.seed, offset);
        Ok(px
            .chunks_exact(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect())
    }
}

fn js(e: anyhow::Error) -> JsError {
    JsError::new(&format!("{e:#}"))
}
