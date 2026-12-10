//! terrain2image: render an oblique, sun-lit, elevation-coloured view of a DEM,
//! sea floor and all. See README.md for the scene file.
//!
//! The command-line program (`main.rs`, feature `cli`) and the browser build
//! (`wasm.rs`, feature `wasm`) both set a render up through [`Job`], so the two
//! draw the same picture from the same scene and DEM.

pub mod camera;
pub mod cop;
pub mod dem;
pub mod geo;
pub mod ramp;
pub mod render;
pub mod resample;
pub mod scene;
pub mod sun;
pub mod terrain;
pub mod vec3;

#[cfg(feature = "wasm")]
pub mod wasm;
#[cfg(feature = "wasm")]
pub mod wasm_source;

use anyhow::Result;

use crate::{
    camera::View,
    dem::Dem,
    ramp::Ramp,
    render::{Renderer, Stage},
    scene::Scene,
    sun::Position,
    terrain::Terrain,
};

/// The built-in colour ramps, used when a scene doesn't name its own.
pub const LAND: &str = include_str!("../ramps/land.txt");
pub const SEA: &str = include_str!("../ramps/sea.txt");

/// Everything a render needs, worked out once from a scene and its DEM.
pub struct Job {
    pub scene: Scene,
    pub terrain: Terrain,
    pub view: View,
    pub land: Ramp,
    pub sea: Ramp,
    pub sun: Position,
}

impl Job {
    /// Place the sun and the camera. The output size comes from `scene.output`, with a
    /// height of 0 meaning the DEM's aspect ratio (ortho) or 2:3 of the width.
    pub fn new(scene: Scene, dem: Dem, land: Ramp, sea: Ramp) -> Result<Job> {
        let sun = sun::resolve(&scene.sun, scene.camera.target, dem.epsg)?;
        let (dw, dh) = (dem.width, dem.height);
        let mut terrain = Terrain::new(dem, scene.exaggeration);

        let width = scene.output.width;
        let height = match scene.output.height {
            0 if scene.camera.ortho => (width as f64 * dh as f64 / dw as f64).round() as u32,
            0 => width * 2 / 3,
            h => h,
        };
        let view = View::new(&scene, &mut terrain, width, height)?;
        Ok(Job {
            scene,
            terrain,
            view,
            land,
            sea,
            sun,
        })
    }

    /// A renderer that stops after `stage`.
    pub fn renderer(&self, stage: Stage) -> Renderer<'_> {
        Renderer::new(
            &self.terrain,
            &self.scene,
            self.view.clone(),
            self.land.clone(),
            self.sea.clone(),
            &self.sun,
            stage,
        )
    }
}
