//! terrain2image: render an oblique, sun-lit, elevation-coloured view of a DEM,
//! sea floor and all. See README.md for the scene file.

mod camera;
mod dem;
mod geo;
mod ramp;
mod render;
mod scene;
mod sun;
mod terrain;
mod vec3;

use anyhow::{Context, Result};
use clap::Parser;
use std::path::PathBuf;
use std::time::Instant;

use crate::{
    camera::View, dem::Dem, ramp::Ramp, render::Renderer, render::Stage, scene::Scene,
    terrain::Terrain,
};

const LAND: &str = include_str!("../ramps/land.txt");
const SEA: &str = include_str!("../ramps/sea.txt");

#[derive(Parser)]
#[command(
    version,
    about = "Render an oblique, sun-lit, elevation-coloured view of a DEM, sea floor and all."
)]
struct Args {
    /// Scene file (TOML)
    scene: PathBuf,
    /// Output PNG, instead of the scene's output.path
    #[arg(short, long)]
    out: Option<PathBuf>,
    #[arg(long)]
    width: Option<u32>,
    #[arg(long)]
    height: Option<u32>,
    /// Samples per pixel
    #[arg(long)]
    spp: Option<u32>,
    /// Stop after this layer, to see how the picture is built up
    #[arg(long, value_enum, default_value_t = Stage::Haze)]
    stage: Stage,
    /// Look straight down at the whole DEM, with no perspective
    #[arg(long)]
    ortho: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let mut scene = Scene::load(&args.scene)?;
    let o = &mut scene.output;
    if let Some(p) = args.out {
        o.path = p
    }
    if let Some(w) = args.width {
        o.width = w
    }
    if let Some(h) = args.height {
        o.height = h
    }
    if let Some(s) = args.spp {
        o.spp = s
    }
    scene.camera.ortho |= args.ortho;

    // Make the output's folder if it is missing (the scenes write to out/, which is not in the
    // repository). Before rendering, so a path that can't be written fails at once.
    if let Some(dir) = scene.output.path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }

    let start = Instant::now();
    let dem = Dem::open(&scene.dem, scene.nodata_fill)?;
    let (lo, hi) = dem.range();
    eprintln!(
        "{}: {} x {} cells of {} m, {lo:.0} to {hi:.0} m",
        scene.dem.display(),
        dem.width,
        dem.height,
        dem.cell
    );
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
    let ramp = |p: &Option<PathBuf>, builtin: &str| -> Result<Ramp> {
        let r = match p {
            Some(p) => Ramp::load(p)?,
            None => Ramp::parse(builtin)?,
        };
        Ok(if scene.ramps.linear { r.linear() } else { r })
    };
    let (land, sea) = (ramp(&scene.ramps.land, LAND)?, ramp(&scene.ramps.sea, SEA)?);
    let eye = view.eye;
    let r = Renderer::new(&terrain, &scene, view, land, sea, &sun, args.stage);
    if !scene.camera.ortho {
        let (e, n) = (eye.x + terrain.dem.origin.0, eye.y + terrain.dem.origin.1);
        eprintln!(
            "camera at {e:.0} E, {n:.0} N, {:.0} m up; {width} x {height}, {} spp",
            eye.z / scene.exaggeration,
            scene.output.spp
        );
    }
    if let Some(t) = sun.true_azimuth {
        eprintln!(
            "sun {t:.1}° from true north ({:.1}° on the grid), {:.1}° up",
            sun.azimuth, sun.altitude
        );
    }

    let img = r.render();
    let out = r.finish(&img);
    let path = &scene.output.path;
    let saved = if scene.output.bits == 16 {
        let px: Vec<u16> = out.iter().map(|c| (c * 65535.0).round() as u16).collect();
        image::ImageBuffer::<image::Rgb<u16>, _>::from_raw(width, height, px)
            .context("image buffer")?
            .save(path)
    } else {
        let px = render::dither8(&out, scene.output.seed);
        image::ImageBuffer::<image::Rgb<u8>, _>::from_raw(width, height, px)
            .context("image buffer")?
            .save(path)
    };
    saved.with_context(|| format!("writing {}", path.display()))?;
    eprintln!(
        "wrote {} in {:.1} s",
        scene.output.path.display(),
        start.elapsed().as_secs_f64()
    );
    Ok(())
}
