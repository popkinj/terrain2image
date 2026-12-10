//! The browser build. Each Web Worker keeps one `Render`: the DEM, built once into a
//! terrain, and the scene it is set up for. A new scene over the same DEM (the sun, the
//! camera, the output size, the samples) is set up without building the terrain again;
//! a new DEM means a new `Render`. Workers draw bands of rows, and the bands fit together
//! into exactly the picture the command line draws for the same scene and DEM.
//!
//!     wasm-pack build --target web --no-default-features --features wasm

use crate::{
    Holes, Job, LAND, SEA,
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
    /// The DEM's nodata cells, to fill again if a scene changes `nodata_fill`.
    holes: Holes,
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
        let scene = parse(scene, width, height, spp)?;
        let (land, sea) = ramps(&scene, land, sea)?;
        // Leave the nodata cells NaN, so they can be found and filled again later.
        let mut dem = Dem::from_grid(
            cols,
            rows,
            elevations,
            cell,
            (east, north),
            (epsg != 0).then_some(epsg),
            nodata.is_finite().then_some(nodata),
            Some(f32::NAN),
        )
        .map_err(js)?;
        let holes = Holes::fill(&mut dem, scene.nodata_fill);
        let job = Job::new(scene, dem, land, sea).map_err(js)?;
        Ok(Render { job, holes })
    }

    /// Set up a new scene over the same DEM; the arguments are the constructor's. Only a
    /// change of `exaggeration` or `nodata_fill` builds the terrain again, and then this
    /// returns true. If the scene can't be drawn, this throws and nothing changes.
    #[wasm_bindgen(js_name = setScene)]
    pub fn set_scene(
        &mut self,
        scene: &str,
        land: Option<String>,
        sea: Option<String>,
        width: u32,
        height: u32,
        spp: u32,
    ) -> Result<bool, JsError> {
        let mut scene = parse(scene, width, height, spp)?;
        let (land, sea) = ramps(&scene, land, sea)?;
        let fill = scene.nodata_fill;
        if fill.map(f32::to_bits) == self.job.scene.nodata_fill.map(f32::to_bits) {
            return self.job.update(scene, land, sea).map_err(js);
        }
        // Set the scene up on the DEM as it is filled now, which checks it can be drawn
        // (nothing about that depends on the elevations), then fill the holes again.
        scene.nodata_fill = self.job.scene.nodata_fill;
        self.job.update(scene, land, sea).map_err(js)?;
        self.job.refill(&self.holes, fill);
        Ok(true)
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

/// A scene from its TOML, with the output size and samples overridden where not 0.
fn parse(scene: &str, width: u32, height: u32, spp: u32) -> Result<Scene, JsError> {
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
    Ok(scene)
}

fn ramps(
    scene: &Scene,
    land: Option<String>,
    sea: Option<String>,
) -> Result<(Ramp, Ramp), JsError> {
    let ramp = |text: Option<&str>, builtin: &str| -> anyhow::Result<Ramp> {
        let r = Ramp::parse(text.unwrap_or(builtin))?;
        Ok(if scene.ramps.linear { r.linear() } else { r })
    };
    Ok((
        ramp(land.as_deref(), LAND).map_err(js)?,
        ramp(sea.as_deref(), SEA).map_err(js)?,
    ))
}

fn js(e: anyhow::Error) -> JsError {
    JsError::new(&format!("{e:#}"))
}
