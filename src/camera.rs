//! Turning image pixels into rays.

use crate::geo;
use crate::scene::{Point, Scene};
use crate::terrain::{Ray, Terrain};
use crate::vec3::{V3, v3};
use anyhow::{Result, bail};

#[derive(Clone)]
pub struct View {
    pub width: u32,
    pub height: u32,
    pub eye: V3,
    fwd: V3,
    right: V3,
    up: V3,
    /// tan(fov / 2), or None for the straight-down ortho view.
    tan_half: Option<f64>,
    /// Ortho view: world x of the left edge, y of the top edge, and metres per pixel.
    ortho: (f64, f64, f64),
}

impl View {
    /// Place the camera. This also bends the terrain around the camera's position
    /// when the scene asks for Earth curvature.
    pub fn new(scene: &Scene, terrain: &mut Terrain, width: u32, height: u32) -> Result<View> {
        let cam = &scene.camera;
        let (cols, rows, c) = (
            terrain.dem.width as f64,
            terrain.dem.height as f64,
            terrain.dem.cell,
        );
        if cam.ortho {
            terrain.set_curvature(None);
            let per_px = (cols * c / width as f64).max(rows * c / height as f64);
            let top = terrain.surface_z(0.0, 0.0).max(0.0) + 1e6;
            return Ok(View {
                width,
                height,
                eye: v3(0.0, 0.0, top),
                fwd: v3(0.0, 0.0, -1.0),
                right: v3(1.0, 0.0, 0.0),
                up: v3(0.0, 1.0, 0.0),
                tan_half: None,
                ortho: (-0.5 * c, 0.5 * c, per_px),
            });
        }

        let origin = terrain.dem.origin;
        let (e, n) = match cam.target {
            Some(Point::LonLat { lon, lat }) => geo::project(terrain.dem.epsg, lon, lat)?,
            Some(Point::Xy { x, y }) => (x, y),
            None => (
                origin.0 + (cols - 1.0) / 2.0 * c,
                origin.1 - (rows - 1.0) / 2.0 * c,
            ),
        };
        let (tx, ty) = terrain.world(e, n);
        let (u, v) = (tx / c, -ty / c);
        if !terrain.contains(u, v) {
            bail!("the camera target ({e:.0}, {n:.0}) is outside the DEM");
        }
        let ground = terrain.exag * terrain.elevation(u, v).max(scene.water.level);
        let mut target = v3(tx, ty, ground);

        let (h, p) = (cam.heading.to_radians(), cam.pitch.to_radians());
        let fwd = v3(h.sin() * p.cos(), h.cos() * p.cos(), -p.sin());
        let eye = target - fwd * cam.distance;
        terrain.set_curvature(scene.earth_curvature.then_some((eye.x, eye.y)));
        // Re-aim at where the target really is, now the ground curves away from the camera.
        target.z -= terrain.drop(target.x, target.y);
        let fwd = (target - eye).norm();
        let right = v3(fwd.y, -fwd.x, 0.0).norm();
        let up = right.cross(fwd);
        Ok(View {
            width,
            height,
            eye,
            fwd,
            right,
            up,
            tan_half: Some((cam.fov.to_radians() / 2.0).tan()),
            ortho: (0.0, 0.0, 0.0),
        })
    }

    /// The ray through image position (x, y), measured in pixels from the top-left corner.
    pub fn ray(&self, x: f64, y: f64) -> Ray {
        let (w, h) = (self.width as f64, self.height as f64);
        match self.tan_half {
            Some(t) => {
                let sx = (2.0 * x / w - 1.0) * t;
                let sy = (1.0 - 2.0 * y / h) * t * h / w;
                Ray {
                    o: self.eye,
                    d: (self.fwd + self.right * sx + self.up * sy).norm(),
                }
            }
            None => {
                let (x0, y0, m) = self.ortho;
                Ray {
                    o: v3(x0 + x * m, y0 - y * m, self.eye.z),
                    d: self.fwd,
                }
            }
        }
    }
}
