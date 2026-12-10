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

use anyhow::{Result, bail};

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
    /// Build the terrain and place the sun and the camera. The output size comes from
    /// `scene.output`, with a height of 0 meaning the DEM's aspect ratio (ortho) or 2:3
    /// of the width.
    pub fn new(scene: Scene, dem: Dem, land: Ramp, sea: Ramp) -> Result<Job> {
        let mut terrain = Terrain::new(dem, scene.exaggeration);
        let (sun, view) = place(&scene, &mut terrain)?;
        Ok(Job {
            scene,
            terrain,
            view,
            land,
            sea,
            sun,
        })
    }

    /// Set up a new scene over the same DEM: the same pixels as `Job::new` with this scene
    /// and DEM, without building the terrain and its max-height pyramid again, unless the
    /// vertical exaggeration changed. True when the terrain was rebuilt. If the scene can't
    /// be drawn, the job is left as it was.
    ///
    /// The DEM's nodata cells were filled when it was made, so a scene with a different
    /// `nodata_fill` is an error here; see [`Job::refill`].
    pub fn update(&mut self, scene: Scene, land: Ramp, sea: Ramp) -> Result<bool> {
        if scene.nodata_fill.map(f32::to_bits) != self.scene.nodata_fill.map(f32::to_bits) {
            bail!(
                "the scene fills nodata cells differently (nodata_fill); the DEM must be filled again"
            );
        }
        let rebuild = scene.exaggeration.to_bits() != self.terrain.exag.to_bits();
        if rebuild {
            self.rebuild(scene.exaggeration);
        }
        match place(&scene, &mut self.terrain) {
            Ok((sun, view)) => {
                (self.scene, self.view, self.sun, self.land, self.sea) =
                    (scene, view, sun, land, sea);
                Ok(rebuild)
            }
            Err(e) => {
                // Placing the camera bends the terrain (Earth curvature); bend it back.
                if rebuild {
                    self.rebuild(self.scene.exaggeration);
                }
                place(&self.scene, &mut self.terrain)
                    .expect("the job's own scene was placed before");
                Err(e)
            }
        }
    }

    /// Fill the DEM's nodata cells again as `nodata_fill` says, and rebuild the terrain for
    /// the job's scene, which now has that `nodata_fill`. The browser build does this when a
    /// scene changes `nodata_fill`, instead of taking all the elevations again.
    pub fn refill(&mut self, holes: &Holes, nodata_fill: Option<f32>) {
        let z = nodata_fill.unwrap_or(holes.lowest);
        for &i in &holes.cells {
            self.terrain.dem.data[i as usize] = z;
        }
        self.scene.nodata_fill = nodata_fill;
        self.rebuild(self.scene.exaggeration);
        (self.sun, self.view) =
            place(&self.scene, &mut self.terrain).expect("the job's own scene was placed before");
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

    /// Build the terrain again from the same DEM, freeing the old pyramid first: a
    /// WebAssembly instance's memory never shrinks, so building the new one beside the old
    /// would keep the larger size for good.
    fn rebuild(&mut self, exag: f64) {
        let tiny = Dem {
            width: 2,
            height: 2,
            data: vec![0.0; 4],
            cell: 1.0,
            origin: (0.0, 0.0),
            epsg: None,
        };
        let old = std::mem::replace(&mut self.terrain, Terrain::new(tiny, 1.0));
        self.terrain = Terrain::new(dem_of(old), exag);
    }
}

/// The cells of a DEM that held no data, so they can be filled again (see [`Job::refill`]).
pub struct Holes {
    /// Indices into the DEM's elevations.
    pub cells: Vec<u32>,
    /// The lowest valid elevation, which they get when the scene has no `nodata_fill`.
    pub lowest: f32,
}

impl Holes {
    /// Find the NaN cells of a DEM from `Dem::from_grid` with a fill of NaN, which are
    /// exactly its nodata cells, and fill them as `from_grid` would have with `nodata_fill`.
    pub fn fill(dem: &mut Dem, nodata_fill: Option<f32>) -> Holes {
        let cells: Vec<u32> = (dem.data.iter().enumerate())
            .filter(|(_, z)| z.is_nan())
            .map(|(i, _)| i as u32)
            .collect();
        // The same minimum `from_grid` takes: f32::min passes over NaN.
        let lowest = dem.range().0;
        let z = nodata_fill.unwrap_or(lowest);
        for &i in &cells {
            dem.data[i as usize] = z;
        }
        Holes { cells, lowest }
    }
}

/// The terrain's DEM; the rest of the terrain is dropped on return.
fn dem_of(terrain: Terrain) -> Dem {
    terrain.dem
}

/// Where the sun is and what the camera sees for `scene`. Placing the camera also bends
/// the terrain around it when the scene asks for Earth curvature, and that bend depends on
/// nothing but the scene and the DEM, so a terrain placed for one scene and then another
/// is in exactly the state a fresh one would be.
fn place(scene: &Scene, terrain: &mut Terrain) -> Result<(Position, View)> {
    let sun = sun::resolve(&scene.sun, scene.camera.target, terrain.dem.epsg)?;
    let (dw, dh) = (terrain.dem.width, terrain.dem.height);
    let width = scene.output.width;
    let height = match scene.output.height {
        0 if scene.camera.ortho => (width as f64 * dh as f64 / dw as f64).round() as u32,
        0 => width * 2 / 3,
        h => h,
    };
    let view = View::new(scene, terrain, width, height)?;
    Ok((sun, view))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::dither8;

    const ND: f32 = -9999.0;

    /// A hilly island in a shallow sea, 120 x 90 cells of 30 m, with a strip of nodata.
    fn elevations() -> Vec<f32> {
        let mut z = Vec::new();
        for r in 0..90 {
            for c in 0..120 {
                let (x, y) = (c as f64, r as f64);
                let hill = 600.0 - 9.0 * (x - 60.0).hypot(1.3 * (y - 45.0));
                let e = hill + 40.0 * (x * 0.3).sin() * (y * 0.2).cos();
                z.push(if c > 112 && r < 20 { ND } else { e as f32 });
            }
        }
        z
    }

    fn dem(fill: Option<f32>) -> Dem {
        Dem::from_grid(
            120,
            90,
            elevations(),
            30.0,
            (0.0, 0.0),
            None,
            Some(ND as f64),
            fill,
        )
        .unwrap()
    }

    fn ramps() -> (Ramp, Ramp) {
        (Ramp::parse(LAND).unwrap(), Ramp::parse(SEA).unwrap())
    }

    /// A scene over the island; `extra` replaces or adds lines.
    fn scene(heading: f64, sun: f64, exag: f64, extra: &str) -> Scene {
        Scene::parse(&format!(
            "exaggeration = {exag}\n{extra}\n\
             [camera]\ntarget = {{ x = 1800, y = -1350 }}\nheading = {heading}\n\
             pitch = 35\ndistance = 4000\nfov = 50\n\
             [output]\nwidth = 48\nheight = 32\nspp = 2\n\
             [sun]\nazimuth = {sun}\naltitude = 25\n\
             [sky]\nreach = 1500\n"
        ))
        .unwrap()
    }

    fn pixels(job: &Job) -> Vec<u8> {
        let r = job.renderer(Stage::Haze);
        let img = r.render_rows(0, job.view.height);
        dither8(&r.finish(&img), job.scene.output.seed)
    }

    fn fresh(s: Scene, fill: Option<f32>) -> Vec<u8> {
        let (land, sea) = ramps();
        pixels(&Job::new(s, dem(fill), land, sea).unwrap())
    }

    #[test]
    fn update_draws_what_a_new_job_draws() {
        let (land, sea) = ramps();
        let mut job = Job::new(scene(30.0, 200.0, 1.5, ""), dem(None), land, sea).unwrap();
        // The sun, the camera, the exaggeration, then back again.
        for (heading, sun, exag, rebuilt) in [
            (300.0, 100.0, 1.5, false),
            (300.0, 100.0, 3.0, true),
            (30.0, 200.0, 1.5, true),
            (120.0, 160.0, 1.5, false),
        ] {
            let (land, sea) = ramps();
            let r = job
                .update(scene(heading, sun, exag, ""), land, sea)
                .unwrap();
            assert_eq!(r, rebuilt);
            assert!(
                pixels(&job) == fresh(scene(heading, sun, exag, ""), None),
                "heading {heading}, sun {sun}, exaggeration {exag}"
            );
        }
    }

    #[test]
    fn a_failed_update_changes_nothing() {
        let (land, sea) = ramps();
        let mut job = Job::new(scene(30.0, 200.0, 1.5, ""), dem(None), land, sea).unwrap();
        let before = pixels(&job);
        for exag in [1.5, 3.0] {
            let (land, sea) = ramps();
            let mut bad = scene(300.0, 100.0, exag, "");
            bad.camera.target = Some(scene::Point::Xy { x: 1e6, y: 0.0 });
            assert!(job.update(bad, land, sea).is_err());
            assert!(pixels(&job) == before, "exaggeration {exag}");
        }
    }

    #[test]
    fn holes_fill_as_from_grid_does() {
        for fill in [None, Some(5.0), Some(-20.0)] {
            let mut d = dem(Some(f32::NAN));
            let holes = Holes::fill(&mut d, fill);
            assert_eq!(holes.cells.len(), 7 * 20);
            let want = dem(fill);
            assert!(
                d.data
                    .iter()
                    .zip(&want.data)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
        }
    }

    #[test]
    fn refill_draws_what_a_new_job_draws() {
        let (land, sea) = ramps();
        let mut d = dem(Some(f32::NAN));
        let holes = Holes::fill(&mut d, None);
        let mut job = Job::new(scene(80.0, 200.0, 1.5, ""), d, land, sea).unwrap();
        let other = || scene(80.0, 200.0, 1.5, "nodata_fill = 700");
        let (land, sea) = ramps();
        assert!(job.update(other(), land, sea).is_err());
        job.refill(&holes, Some(700.0));
        let filled = fresh(other(), Some(700.0));
        assert!(pixels(&job) == filled);
        assert!(
            filled != fresh(scene(80.0, 200.0, 1.5, ""), None),
            "the fill shows"
        );
        job.refill(&holes, None);
        assert!(pixels(&job) == fresh(scene(80.0, 200.0, 1.5, ""), None));
    }
}
