//! Lighting: what colour each ray brings back.
//!
//! Ground is lit by the sun (Lambert, with cast shadows) and by the sky (the share of
//! the sky a point can see). That is hillshading done in 3D, so there is no baked
//! hillshade layer to double-count. Sea water is a surface that reflects the sky (more
//! so at grazing angles), lets the rest through to the sea floor, and absorbs red light
//! fastest on the way down and back, so depth reads as colour.

use crate::camera::View;
use crate::ramp::Ramp;
use crate::scene::{Encoding, Scene, Tonemap};
use crate::sun::Position;
use crate::terrain::{Ray, Terrain};
use crate::vec3::{V3, v3};
#[cfg(feature = "cli")]
use rayon::prelude::*;
#[cfg(feature = "cli")]
use std::io::IsTerminal;
#[cfg(feature = "cli")]
use std::sync::atomic::{AtomicUsize, Ordering};

/// The layers of the image, in the order they are added. Rendering "up to" a stage
/// leaves out everything after it.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
pub enum Stage {
    /// Elevation colours only, unlit; the sea is drained to show its floor.
    Colour,
    /// Plus direct sunlight.
    Sun,
    /// Plus cast shadows.
    Shadows,
    /// Plus light from the sky.
    Sky,
    /// Plus the sea.
    Water,
    /// Plus haze.
    Haze,
}

impl std::str::FromStr for Stage {
    type Err = anyhow::Error;

    /// The same names the command line takes for `--stage`.
    fn from_str(s: &str) -> anyhow::Result<Stage> {
        Ok(match s {
            "colour" => Stage::Colour,
            "sun" => Stage::Sun,
            "shadows" => Stage::Shadows,
            "sky" => Stage::Sky,
            "water" => Stage::Water,
            "haze" => Stage::Haze,
            _ => anyhow::bail!("no stage {s:?}; expected colour, sun, shadows, sky, water or haze"),
        })
    }
}

pub struct Renderer<'a> {
    terrain: &'a Terrain,
    scene: &'a Scene,
    view: View,
    land: Ramp,
    sea: Ramp,
    sun: V3,
    sun_rgb: V3,
    sky_rgb: V3,
    sigma: V3,
    water_z: f64,
    haze_rgb: V3,
    bias: f64,
    sun_on: bool,
    shadows_on: bool,
    sky_on: bool,
    water_on: bool,
    haze_on: bool,
}

impl<'a> Renderer<'a> {
    pub fn new(
        terrain: &'a Terrain,
        scene: &'a Scene,
        view: View,
        land: Ramp,
        sea: Ramp,
        sun: &Position,
        stage: Stage,
    ) -> Self {
        let (az, alt) = (sun.azimuth.to_radians(), sun.altitude.to_radians());
        let s = &scene.sky;
        let w = &scene.water;
        Renderer {
            terrain,
            scene,
            view,
            land,
            sea,
            sun: v3(az.sin() * alt.cos(), az.cos() * alt.cos(), alt.sin()),
            sun_rgb: scene.sun.color.0 * scene.sun.intensity,
            sky_rgb: s.horizon.0.lerp(s.zenith.0, 0.6) * s.intensity,
            sigma: v3(1.0 / w.clarity[0], 1.0 / w.clarity[1], 1.0 / w.clarity[2]),
            water_z: w.level * terrain.exag,
            haze_rgb: scene.haze.color.unwrap_or(s.horizon).0,
            bias: 0.3 * terrain.dem.cell,
            sun_on: stage >= Stage::Sun,
            shadows_on: stage >= Stage::Shadows && scene.sun.shadows,
            sky_on: stage >= Stage::Sky,
            water_on: stage >= Stage::Water && w.enabled,
            haze_on: stage >= Stage::Haze && scene.haze.enabled,
        }
    }

    /// Render every pixel (in parallel, a row at a time) to linear RGB.
    #[cfg(feature = "cli")]
    pub fn render(&self) -> Vec<V3> {
        let (w, h) = (self.view.width as usize, self.view.height as usize);
        let done = AtomicUsize::new(0);
        let progress = std::io::stderr().is_terminal();
        let mut img = vec![V3::ZERO; w * h];
        img.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            self.render_row(y, row);
            let n = done.fetch_add(1, Ordering::Relaxed) + 1;
            if progress && n % (h / 100).max(1) == 0 {
                eprint!("\r  {:3.0}%", 100.0 * n as f64 / h as f64);
            }
        });
        if progress {
            eprint!("\r      \r");
        }
        img
    }

    /// Render rows `y0..y1`, one after another, to linear RGB: the same pixels `render`
    /// gives for those rows. The browser build shares a picture out this way, a band of
    /// rows to each worker.
    pub fn render_rows(&self, y0: u32, y1: u32) -> Vec<V3> {
        let w = self.view.width as usize;
        let y1 = y1.min(self.view.height);
        let mut img = vec![V3::ZERO; w * y1.saturating_sub(y0) as usize];
        for (i, row) in img.chunks_mut(w).enumerate() {
            self.render_row(y0 as usize + i, row);
        }
        img
    }

    /// One row of pixels. Each pixel seeds its own random numbers from where it sits in
    /// the whole picture, so it comes out the same whichever thread or worker draws it.
    fn render_row(&self, y: usize, row: &mut [V3]) {
        let w = self.view.width as usize;
        let spp = self.scene.output.spp.max(1);
        let grid = (spp as f64).sqrt().ceil() as u32;
        for (x, px) in row.iter_mut().enumerate() {
            let mut rng = Rng::new(self.scene.output.seed, (y * w + x) as u64);
            let mut sum = V3::ZERO;
            for s in 0..spp {
                // Jittered (stratified) positions inside the pixel.
                let (sx, sy) = if spp == 1 {
                    (0.5, 0.5)
                } else {
                    (
                        ((s % grid) as f64 + rng.f()) / grid as f64,
                        ((s / grid) as f64 + rng.f()) / grid as f64,
                    )
                };
                sum += self.trace(self.view.ray(x as f64 + sx, y as f64 + sy), &mut rng);
            }
            *px = sum / spp as f64;
        }
    }

    /// Light arriving back along a camera ray.
    fn trace(&self, ray: Ray, rng: &mut Rng) -> V3 {
        let ground = self.terrain.intersect(&ray, f64::INFINITY);
        let water = if self.water_on {
            self.water_hit(&ray)
        } else {
            None
        };
        let (rgb, dist) = match (ground, water) {
            (g, Some(w)) if g.is_none_or(|g| w < g) => (self.water(&ray, w, rng), w),
            (Some(g), _) => (self.ground(ray.at(g), None, rng, true), g),
            (None, _) => (self.sky(ray.d), f64::INFINITY),
        };
        self.haze(rgb, &ray, dist)
    }

    /// Lit colour of the ground at p. `depth` is the true depth of water above it, if any.
    fn ground(&self, p: V3, depth: Option<f64>, rng: &mut Rng, sky_rays: bool) -> V3 {
        let t = self.terrain;
        let (u, v) = t.grid(p);
        let elev = t.elevation(u, v);
        let level = self.scene.water.level;
        let mut albedo = if elev >= level {
            self.land.at(elev)
        } else {
            self.sea.at(elev)
        };
        let iso = self.scene.water.isobaths;
        if iso > 0.0 && elev < level - 0.5 * iso {
            // Distance to the nearest isobath, in metres across the ground.
            let off = ((level - elev) / iso - ((level - elev) / iso).round()).abs() * iso;
            let across = off / t.slope(u, v).max(1e-4);
            let line = 1.0 - smoothstep(0.4, 1.0, across / t.dem.cell);
            albedo = albedo * (1.0 - 0.35 * line);
        }
        if !self.sun_on {
            return albedo;
        }

        let n = t.normal(u, v);
        let ior = self.scene.water.ior;
        // Under water, sunlight arrives bent towards the vertical and dimmed by the water above.
        let (sun, through) = match depth {
            Some(d) => {
                let s = v3(self.sun.x / ior, self.sun.y / ior, 0.0);
                let s = v3(s.x, s.y, (1.0 - s.x * s.x - s.y * s.y).max(0.0).sqrt());
                (s, (-self.sigma * (d / s.z.max(0.05))).map(f64::exp))
            }
            None => (self.sun, V3::ONE),
        };

        let mut light = V3::ZERO;
        let l = self.jitter_sun(sun, rng);
        let ndl = n.dot(l);
        if ndl > 0.0 {
            let lit = !self.shadows_on || {
                // An underwater shadow ray stops at the surface; past that it would bend.
                let reach = if depth.is_some() {
                    (self.water_z - p.z).max(0.0) / l.z.max(0.05)
                } else {
                    f64::INFINITY
                };
                t.intersect(
                    &Ray {
                        o: p + n * self.bias,
                        d: l,
                    },
                    reach,
                )
                .is_none()
            };
            if lit {
                light += self.sun_rgb * through * ndl;
            }
        }
        if self.sky_on {
            let open = match depth {
                Some(d) => (-self.sigma * d).map(f64::exp),
                None if sky_rays => V3::splat(self.sky_view(p, n, rng)),
                None => V3::ONE,
            };
            light += self.sky_rgb * open;
        }
        albedo * light
    }

    /// Fraction of the sky visible from p, by casting a few rays at it.
    fn sky_view(&self, p: V3, n: V3, rng: &mut Rng) -> f64 {
        let k = self.scene.sky.rays;
        if k == 0 {
            return 1.0;
        }
        let (b1, b2) = n.basis();
        let mut open = 0;
        for _ in 0..k {
            // Cosine-weighted direction about the normal.
            let (r1, r2) = (rng.f(), rng.f());
            let (r, phi) = (r1.sqrt(), std::f64::consts::TAU * r2);
            let d = (b1 * (r * phi.cos()) + b2 * (r * phi.sin()) + n * (1.0 - r1).sqrt()).norm();
            if d.z > 0.0
                && self
                    .terrain
                    .intersect(
                        &Ray {
                            o: p + n * self.bias,
                            d,
                        },
                        self.scene.sky.reach,
                    )
                    .is_none()
            {
                open += 1;
            }
        }
        open as f64 / k as f64
    }

    /// A direction somewhere on the sun's disc, so shadow edges soften with distance.
    fn jitter_sun(&self, sun: V3, rng: &mut Rng) -> V3 {
        let r = (self.scene.sun.size.to_radians() / 2.0).tan();
        if r == 0.0 || !self.shadows_on {
            return sun;
        }
        let (b1, b2) = sun.basis();
        let (a, rr) = (std::f64::consts::TAU * rng.f(), r * rng.f().sqrt());
        (sun + b1 * (rr * a.cos()) + b2 * (rr * a.sin())).norm()
    }

    /// Where a ray meets the sea surface, which curves down with the Earth like the ground.
    fn water_hit(&self, ray: &Ray) -> Option<f64> {
        let (o, d) = (ray.o, ray.d);
        let (cx, cy, k) = self.terrain.curve();
        let (qx, qy) = (o.x - cx, o.y - cy);
        // Height of the ray above the curved surface: g0 + g1·τ + g2·τ².
        let g0 = o.z - self.water_z + k * (qx * qx + qy * qy);
        let g1 = d.z + 2.0 * k * (qx * d.x + qy * d.y);
        let g2 = k * (d.x * d.x + d.y * d.y);
        if g0 <= 0.0 {
            return None;
        }
        if g2 == 0.0 {
            return (g1 < 0.0).then(|| -g0 / g1);
        }
        let disc = g1 * g1 - 4.0 * g2 * g0;
        if disc < 0.0 {
            return None; // passes over the horizon
        }
        let q = -0.5 * (g1 + g1.signum() * disc.sqrt());
        [q / g2, g0 / q]
            .into_iter()
            .filter(|r| *r > 0.0)
            .reduce(f64::min)
    }

    fn water(&self, ray: &Ray, tw: f64, rng: &mut Rng) -> V3 {
        let t = self.terrain;
        let w = &self.scene.water;
        let p = ray.at(tw);
        // The surface normal tilts very slightly with the Earth's curve.
        let (cx, cy, k) = t.curve();
        let n = v3(2.0 * k * (p.x - cx), 2.0 * k * (p.y - cy), 1.0).norm();
        let cos_i = -ray.d.dot(n);
        let r0 = ((1.0 - w.ior) / (1.0 + w.ior)).powi(2);
        let fresnel = r0 + (1.0 - r0) * (1.0 - cos_i).powi(5);

        // Reflection: the sky, the land, and a glint of sun.
        let rd = ray.d - n * (2.0 * ray.d.dot(n));
        let rray = Ray {
            o: p + n * 0.01,
            d: rd,
        };
        let reflected = match w
            .reflect_land
            .then(|| t.intersect(&rray, f64::INFINITY))
            .flatten()
        {
            Some(g) => self.ground(rray.at(g), None, rng, false),
            None => self.sky(rd),
        };
        let mut glint = V3::ZERO;
        if w.glint > 0.0 {
            // Sunlight off the ripples: a broad lobe rather than a mirror image of the sun.
            let g = rd.dot(self.sun).max(0.0).powf(w.glint);
            if g > 1e-4
                && t.intersect(
                    &Ray {
                        o: p + n * 0.01,
                        d: self.sun,
                    },
                    f64::INFINITY,
                )
                .is_none()
            {
                glint = self.sun_rgb * (0.5 * g);
            }
        }

        // Refraction: down through the water to the floor, losing light on the way.
        let eta = 1.0 / w.ior;
        let k = 1.0 - eta * eta * (1.0 - cos_i * cos_i);
        let td = (ray.d * eta + n * (eta * cos_i - k.sqrt())).norm();
        let lit_water = w.color.0 * (self.sun_rgb * self.sun.z.max(0.0) + self.sky_rgb);
        let below = Ray {
            o: p - n * 0.01,
            d: td,
        };
        let transmitted = match t.intersect(&below, f64::INFINITY) {
            Some(tf) => {
                let q = below.at(tf);
                let (u, v) = t.grid(q);
                let depth = (w.level - t.elevation(u, v)).max(0.0);
                // Path length in real (unexaggerated) metres.
                let path = (q.x - p.x).hypot(q.y - p.y).hypot((p.z - q.z) / t.exag);
                let keep = (-self.sigma * path).map(f64::exp);
                self.ground(q, Some(depth), rng, false) * keep + lit_water * (V3::ONE - keep)
            }
            None => lit_water,
        };
        reflected * fresnel + transmitted * (1.0 - fresnel) + glint
    }

    fn sky(&self, d: V3) -> V3 {
        let s = &self.scene.sky;
        let base = s.horizon.0.lerp(s.zenith.0, d.z.max(0.0).sqrt());
        let glow = d.dot(self.sun).max(0.0).powi(12) * 0.3;
        base + self.scene.sun.color.0 * glow
    }

    /// Fade towards the haze colour with the amount of air between the eye and the hit.
    /// The air thins exponentially with height, so valleys haze over before ridges do.
    fn haze(&self, rgb: V3, ray: &Ray, dist: f64) -> V3 {
        if !self.haze_on {
            return rgb;
        }
        let hz = &self.scene.haze;
        let (z0, dz) = (ray.o.z / self.terrain.exag, ray.d.z / self.terrain.exag);
        let h = hz.height;
        let depth = if dz.abs() < 1e-9 {
            dist * (-z0 / h).exp()
        } else {
            h / dz * ((-z0 / h).exp() - (-(z0 + dz * dist) / h).exp())
        } / hz.distance;
        let keep = if depth.is_finite() {
            (-depth).exp()
        } else {
            0.0
        };
        rgb * keep + self.haze_rgb * (1.0 - keep)
    }

    /// Exposure, tone curve and encoding, to values from 0 to 1.
    pub fn finish(&self, img: &[V3]) -> Vec<f64> {
        let o = &self.scene.output;
        let tone = |c: f64| {
            let c = c * o.exposure;
            match o.tonemap {
                // Narkowicz's fit to the ACES filmic curve.
                Tonemap::Filmic => {
                    (c * (2.51 * c + 0.03) / (c * (2.43 * c + 0.59) + 0.14)).clamp(0.0, 1.0)
                }
                Tonemap::Clamp => c.clamp(0.0, 1.0),
            }
        };
        let encode = |c: f64| match o.encoding {
            Encoding::Srgb => crate::ramp::linear_to_srgb(c),
            Encoding::Linear => c,
        };
        img.iter()
            .flat_map(|p| [p.x, p.y, p.z])
            .map(|c| encode(tone(c)))
            .collect()
    }
}

/// 8-bit values with a little noise added first, so gentle gradients like open water
/// and sky don't break into visible bands at each step of 1/255.
pub fn dither8(v: &[f64], seed: u64) -> Vec<u8> {
    dither8_from(v, seed, 0)
}

/// `dither8` for a run of values that starts `offset` values into the whole picture, so a
/// band of rows dithers exactly as the same rows do in a full render.
pub fn dither8_from(v: &[f64], seed: u64, offset: usize) -> Vec<u8> {
    v.iter()
        .enumerate()
        .map(|(i, c)| {
            let mut r = Rng::new(seed, (offset + i) as u64);
            let noise = r.f() - r.f(); // triangular, -1 to 1
            (c * 255.0 + noise).round().clamp(0.0, 255.0) as u8
        })
        .collect()
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A tiny deterministic random number generator (SplitMix64), seeded per pixel so a
/// render is identical however the rows are shared between threads.
struct Rng(u64);

impl Rng {
    fn new(seed: u64, stream: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) ^ stream.wrapping_mul(0xD1B54A32D192ED03))
    }
    fn f(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}
