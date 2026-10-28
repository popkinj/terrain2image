//! The DEM as a surface a ray can hit.
//!
//! Elevations sit at cell centres and the surface between four neighbours is bilinear.
//! A pyramid of maximum heights (each level halves the grid) lets a ray step over any
//! block it passes clear above, so a ray crossing thousands of cells only looks closely
//! at the handful it actually grazes. Where it does look closely, the ray-versus-cell
//! test is exact: along a straight line a bilinear patch is a quadratic, and so is the
//! Earth-curvature drop, so the hit is the first root of a quadratic.
//!
//! World coordinates are metres: x east and y north of cell (0, 0)'s centre, z up.
//! Grid coordinates are u = x / cell (column) and v = -y / cell (row).

use crate::dem::Dem;
use crate::vec3::{V3, v3};

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub o: V3,
    pub d: V3,
}

impl Ray {
    pub fn at(&self, t: f64) -> V3 {
        self.o + self.d * t
    }
}

pub const EARTH_RADIUS: f64 = 6_371_000.0;

struct Level {
    w: usize,
    max: Vec<f32>,
}

pub struct Terrain {
    pub dem: Dem,
    /// Vertical exaggeration applied to elevations (not to the Earth's curvature).
    pub exag: f64,
    levels: Vec<Level>,
    zmax: f64,
    zmin: f64,
    /// Where the Earth's surface is tangent to the flat world (normally under the camera)
    /// and 1 / (2R); the ground drops by k·d² at horizontal distance d from that point.
    curve: (f64, f64, f64),
    zbottom: f64,
}

impl Terrain {
    pub fn new(dem: Dem, exag: f64) -> Terrain {
        let (cw, ch) = (dem.width - 1, dem.height - 1);
        let mut max = Vec::with_capacity(cw * ch);
        for j in 0..ch {
            for i in 0..cw {
                let (i, j) = (i as isize, j as isize);
                let m = dem
                    .at(i, j)
                    .max(dem.at(i + 1, j))
                    .max(dem.at(i, j + 1))
                    .max(dem.at(i + 1, j + 1));
                max.push(m * exag as f32);
            }
        }
        let mut levels = vec![Level { w: cw, max }];
        let (mut w, mut h) = (cw, ch);
        while w > 1 || h > 1 {
            let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
            let prev = levels.last().unwrap();
            let at = |i: usize, j: usize| prev.max[j.min(h - 1) * w + i.min(w - 1)];
            let mut max = Vec::with_capacity(nw * nh);
            for j in 0..nh {
                for i in 0..nw {
                    max.push(
                        at(2 * i, 2 * j)
                            .max(at(2 * i + 1, 2 * j))
                            .max(at(2 * i, 2 * j + 1))
                            .max(at(2 * i + 1, 2 * j + 1)),
                    );
                }
            }
            levels.push(Level { w: nw, max });
            (w, h) = (nw, nh);
        }
        let (lo, hi) = dem.range();
        let (zmin, zmax) = (lo as f64 * exag, hi as f64 * exag);
        Terrain {
            dem,
            exag,
            levels,
            zmax,
            zmin,
            curve: (0.0, 0.0, 0.0),
            zbottom: zmin,
        }
    }

    /// Bend the world around a viewer standing above (x, y); `None` keeps it flat.
    pub fn set_curvature(&mut self, at: Option<(f64, f64)>) {
        let Some((cx, cy)) = at else {
            self.curve = (0.0, 0.0, 0.0);
            self.zbottom = self.zmin;
            return;
        };
        let k = 1.0 / (2.0 * EARTH_RADIUS);
        self.curve = (cx, cy, k);
        let (xr, yr) = (
            (self.dem.width - 1) as f64 * self.dem.cell,
            -((self.dem.height - 1) as f64) * self.dem.cell,
        );
        let far = [(0.0, 0.0), (xr, 0.0), (0.0, yr), (xr, yr)]
            .iter()
            .map(|&(x, y)| self.drop(x, y))
            .fold(0.0, f64::max);
        self.zbottom = self.zmin - far;
    }

    /// The tangent point (x, y) and 1 / (2R), or k = 0 for a flat Earth.
    pub fn curve(&self) -> (f64, f64, f64) {
        self.curve
    }

    /// How far the Earth's surface has curved away below the flat world at (x, y).
    pub fn drop(&self, x: f64, y: f64) -> f64 {
        let (cx, cy, k) = self.curve;
        k * ((x - cx).powi(2) + (y - cy).powi(2))
    }

    pub fn grid(&self, p: V3) -> (f64, f64) {
        (p.x / self.dem.cell, -p.y / self.dem.cell)
    }

    pub fn world(&self, e: f64, n: f64) -> (f64, f64) {
        (e - self.dem.origin.0, n - self.dem.origin.1)
    }

    pub fn contains(&self, u: f64, v: f64) -> bool {
        u >= 0.0
            && v >= 0.0
            && u <= (self.dem.width - 1) as f64
            && v <= (self.dem.height - 1) as f64
    }

    /// True (unexaggerated) elevation at grid coordinates.
    pub fn elevation(&self, u: f64, v: f64) -> f64 {
        self.dem.sample(u, v)
    }

    /// World z of the ground at (x, y), exaggerated and curved.
    pub fn surface_z(&self, x: f64, y: f64) -> f64 {
        let (u, v) = (x / self.dem.cell, -y / self.dem.cell);
        self.exag * self.dem.sample(u, v) - self.drop(x, y)
    }

    /// Surface normal from central differences two cells wide (the 4-neighbour
    /// Zevenbergen–Thorne gradient at cell centres), bilinear in between, tilted
    /// with the Earth's curve as `surface_z` is.
    pub fn normal(&self, u: f64, v: f64) -> V3 {
        let c = self.dem.cell;
        let (cx, cy, k) = self.curve;
        let dzdx = self.exag * (self.dem.sample(u + 1.0, v) - self.dem.sample(u - 1.0, v))
            / (2.0 * c)
            - 2.0 * k * (u * c - cx);
        let dzdy = self.exag * (self.dem.sample(u, v - 1.0) - self.dem.sample(u, v + 1.0))
            / (2.0 * c)
            - 2.0 * k * (-v * c - cy);
        v3(-dzdx, -dzdy, 1.0).norm()
    }

    /// Gradient magnitude of the true elevation, metres per metre.
    pub fn slope(&self, u: f64, v: f64) -> f64 {
        let c = self.dem.cell;
        let gx = (self.dem.sample(u + 1.0, v) - self.dem.sample(u - 1.0, v)) / (2.0 * c);
        let gy = (self.dem.sample(u, v - 1.0) - self.dem.sample(u, v + 1.0)) / (2.0 * c);
        gx.hypot(gy)
    }

    /// Distance along `ray` (whose direction must be unit length) to the first point where
    /// it meets the ground, if that happens before `t_max`.
    pub fn intersect(&self, ray: &Ray, t_max: f64) -> Option<f64> {
        let c = self.dem.cell;
        let (cw, ch) = (self.levels[0].w, (self.dem.height - 1));
        let (ou, ov, du, dv) = (ray.o.x / c, -ray.o.y / c, ray.d.x / c, -ray.d.y / c);

        // Clip the ray to the box the terrain can occupy.
        let (mut t0, mut t1) = (0.0f64, t_max);
        for (o, d, lo, hi) in [
            (ou, du, 0.0, cw as f64),
            (ov, dv, 0.0, ch as f64),
            (ray.o.z, ray.d.z, self.zbottom, self.zmax),
        ] {
            if d.abs() < 1e-12 {
                if o < lo || o > hi {
                    return None;
                }
            } else {
                let (a, b) = ((lo - o) / d, (hi - o) / d);
                t0 = t0.max(a.min(b));
                t1 = t1.min(a.max(b));
            }
        }
        if t0 > t1 {
            return None;
        }

        const STEP: f64 = 1e-4; // metres; nudges t past a node boundary
        let top = self.levels.len() - 1;
        let mut level = top;
        let mut t = t0;
        while t <= t1 {
            let (pu, pv) = (ou + du * t, ov + dv * t);
            let ci = (pu.floor().max(0.0) as usize).min(cw - 1);
            let cj = (pv.floor().max(0.0) as usize).min(ch - 1);
            let (ni, nj) = (ci >> level, cj >> level);

            // Where the ray leaves this node's footprint.
            let span = |n: usize, o: f64, d: f64, cells: usize| {
                let lo = (n << level) as f64;
                let hi = (((n + 1) << level).min(cells)) as f64;
                if d > 0.0 {
                    (hi - o) / d
                } else if d < 0.0 {
                    (lo - o) / d
                } else {
                    f64::INFINITY
                }
            };
            let t_exit = span(ni, ou, du, cw).min(span(nj, ov, dv, ch)).min(t1);

            let lvl = &self.levels[level];
            let zmax = lvl.max[nj * lvl.w + ni] as f64;
            if (ray.o.z + ray.d.z * t).min(ray.o.z + ray.d.z * t_exit) > zmax {
                // Clear over the whole node (the curvature drop only lowers the ground).
                t = t_exit.max(t) + STEP;
                level = (level + 1).min(top);
            } else if level > 0 {
                level -= 1;
            } else if let Some(hit) = self.cell_hit(ci, cj, ray, t, t_exit) {
                return Some(hit);
            } else {
                t = t_exit.max(t) + STEP;
            }
        }
        None
    }

    /// Exact first hit inside cell (i, j) between ta and tb.
    fn cell_hit(&self, i: usize, j: usize, ray: &Ray, ta: f64, tb: f64) -> Option<f64> {
        let c = self.dem.cell;
        let h = |di: usize, dj: usize| {
            self.exag * self.dem.at((i + di) as isize, (j + dj) as isize) as f64
        };
        let (h00, h10, h01, h11) = (h(0, 0), h(1, 0), h(0, 1), h(1, 1));
        let p = ray.at(ta);
        let (s0, r0) = (p.x / c - i as f64, -p.y / c - j as f64);
        let (ds, dr) = (ray.d.x / c, -ray.d.y / c);

        // Ground height along the ray: fa + fb·τ + fc·τ²
        let (bx, by, k) = (h10 - h00, h01 - h00, h00 - h10 - h01 + h11);
        let fa = h00 + bx * s0 + by * r0 + k * s0 * r0;
        let fb = bx * ds + by * dr + k * (s0 * dr + r0 * ds);
        let fc = k * ds * dr;
        // Curvature drop along the ray: ca + cb·τ + cc·τ²
        let (cx, cy, kc) = self.curve;
        let (qx, qy) = (p.x - cx, p.y - cy);
        let ca = kc * (qx * qx + qy * qy);
        let cb = kc * 2.0 * (qx * ray.d.x + qy * ray.d.y);
        let cc = kc * (ray.d.x * ray.d.x + ray.d.y * ray.d.y);

        // Height of the ray above the ground, g(τ); find where it first reaches zero.
        first_root(p.z - fa + ca, ray.d.z - fb + cb, cc - fc, tb - ta).map(|tau| ta + tau)
    }
}

/// Smallest τ in [0, len] where g0 + g1·τ + g2·τ² ≤ 0, given a quadratic g.
fn first_root(g0: f64, g1: f64, g2: f64, len: f64) -> Option<f64> {
    if g0 <= 0.0 {
        return Some(0.0);
    }
    let mut best = f64::INFINITY;
    let disc = g1 * g1 - 4.0 * g2 * g0;
    if disc >= 0.0 {
        // The numerically stable pair of roots (Numerical Recipes §5.6).
        let q = -0.5 * (g1 + g1.signum() * disc.sqrt());
        if g2 != 0.0 {
            best = best.min(Some(q / g2).filter(|r| *r >= 0.0).unwrap_or(f64::INFINITY));
        }
        if q != 0.0 {
            best = best.min(Some(g0 / q).filter(|r| *r >= 0.0).unwrap_or(f64::INFINITY));
        }
    }
    if best <= len {
        Some(best)
    } else if g0 + len * (g1 + len * g2) <= 0.0 {
        Some(len)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bumpy(w: usize, h: usize, cell: f64) -> Dem {
        Dem::from_fn(w, h, cell, |c, r| {
            let (x, y) = (c as f64, r as f64);
            let cone = (300.0 - ((x - 40.0).hypot(y - 30.0)) * 12.0).max(0.0);
            (cone + 40.0 * (x * 0.31).sin() * (y * 0.17).cos() + 25.0 * (x * 0.07 + y * 0.11).sin())
                as f32
        })
    }

    /// March in small steps and refine by bisection; slow but obviously right.
    fn brute(t: &Terrain, ray: &Ray, t_max: f64) -> Option<f64> {
        let above = |s: f64| {
            let p = ray.at(s);
            let (u, v) = t.grid(p);
            !t.contains(u, v) || p.z > t.surface_z(p.x, p.y)
        };
        let step = 0.05;
        let mut s = 0.0;
        while s < t_max {
            let n = (s + step).min(t_max);
            let p = ray.at(n);
            let (u, v) = t.grid(p);
            if t.contains(u, v) && !above(n) {
                let (mut a, mut b) = (s, n);
                for _ in 0..60 {
                    let m = 0.5 * (a + b);
                    if above(m) { a = m } else { b = m }
                }
                return Some(b);
            }
            s = n;
        }
        None
    }

    fn rays() -> Vec<Ray> {
        let mut out = Vec::new();
        let mut seed = 12345u64;
        let mut rnd = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for i in 0..400 {
            // Aim at a point over the grid: low ones are mostly hit, high ones mostly skimmed.
            let z = if i % 4 == 0 {
                500.0 + rnd() * 300.0
            } else {
                rnd() * 250.0
            };
            let aim = v3(rnd() * 790.0, -rnd() * 590.0, z);
            let (a, up) = (
                rnd() * std::f64::consts::TAU,
                (2.0 + rnd() * 80.0f64).to_radians(),
            );
            let from = aim
                + v3(a.cos() * up.cos(), a.sin() * up.cos(), up.sin()) * (300.0 + rnd() * 1200.0);
            out.push(Ray {
                o: from,
                d: (aim - from).norm(),
            });
        }
        out.push(Ray {
            o: v3(400.0, -300.0, 900.0),
            d: v3(0.0, 0.0, -1.0),
        }); // straight down
        out
    }

    fn check(curved: bool) {
        let mut t = Terrain::new(bumpy(80, 60, 10.0), 1.5);
        t.set_curvature(curved.then_some((-30_000.0, 20_000.0)));
        let (mut hits, mut misses) = (0, 0);
        for ray in rays() {
            let fast = t.intersect(&ray, 5000.0);
            let slow = brute(&t, &ray, 5000.0);
            match (fast, slow) {
                (Some(a), Some(b)) => {
                    assert!(
                        (a - b).abs() < 0.06,
                        "hit at {a} but brute force says {b} for {ray:?}"
                    );
                    hits += 1;
                }
                (None, None) => misses += 1,
                _ => panic!("disagree: {fast:?} vs {slow:?} for {ray:?}"),
            }
        }
        assert!(hits > 100 && misses > 10, "{hits} hits, {misses} misses");
    }

    #[test]
    fn matches_brute_force_flat_earth() {
        check(false);
    }

    #[test]
    fn matches_brute_force_curved_earth() {
        check(true);
    }

    #[test]
    fn normal_of_a_plane() {
        // z rises 1 m per 10 m cell eastwards: normal leans west.
        let t = Terrain::new(Dem::from_fn(5, 5, 10.0, |c, _| c as f32), 1.0);
        let n = t.normal(2.0, 2.0);
        let want = v3(-0.1, 0.0, 1.0).norm();
        assert!((n - want).len() < 1e-9, "{n:?}");
    }

    #[test]
    fn normal_leans_with_the_earth() {
        // Flat ground 40 km east and 20 km south of the tangent point tilts away from it.
        let mut t = Terrain::new(Dem::from_fn(5, 5, 10_000.0, |_, _| 0.0), 1.0);
        t.set_curvature(Some((0.0, 0.0)));
        let n = t.normal(4.0, 2.0);
        let want = v3(40_000.0 / EARTH_RADIUS, -20_000.0 / EARTH_RADIUS, 1.0).norm();
        assert!((n - want).len() < 1e-12, "{n:?}");
    }
}
