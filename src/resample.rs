//! A square, north-up UTM window of elevations cut from a longitude/latitude mosaic,
//! ready for `Dem::from_grid`.

use anyhow::{Result, bail, ensure};

use crate::{
    cop::{Bounds, Mosaic},
    geo::{self, Utm},
};

/// The grid of a window: `cells` x `cells` square cells of `cell` metres in a UTM zone.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub epsg: u32,
    pub cells: usize,
    pub cell: f64,
    /// Easting and northing of the centre of cell (0, 0), the north-west one.
    pub east: f64,
    pub north: f64,
    /// Longitude of the place the window was made around. Longitudes the window hands
    /// out stay within 180° of it, so they run on smoothly across the antimeridian.
    lon0: f64,
    utm: Utm,
}

/// The biggest window, in cells along a side.
pub const MAX_CELLS: usize = 2048;

impl Window {
    /// A window around a camera target, in the target's UTM zone. Its middle is `ahead`
    /// metres beyond the target along `heading` (degrees clockwise from north), so more
    /// of the ground behind the target fits in; tools/make-window.py does the same.
    pub fn around(
        lon: f64,
        lat: f64,
        heading: f64,
        ahead: f64,
        cells: usize,
        cell: f64,
    ) -> Result<Window> {
        ensure!(
            (-180.0..=180.0).contains(&lon) && (-80.0..=84.0).contains(&lat),
            "the place must be between 80°S and 84°N, not {lon}, {lat}"
        );
        ensure!(
            (2..=MAX_CELLS).contains(&cells),
            "a window is 2 to {MAX_CELLS} cells across, not {cells}"
        );
        ensure!(
            cell.is_finite() && cell >= 1.0 && cell * cells as f64 <= 2_000_000.0,
            "a window of {cells} cells of {cell} m doesn't fit a UTM zone"
        );
        ensure!(
            heading.is_finite() && ahead.is_finite(),
            "bad heading or distance"
        );
        let epsg = Utm::epsg_for(lon, lat);
        let (x, y) = geo::project(Some(epsg), lon, lat)?;
        let h = heading.to_radians();
        let (x, y) = (x + ahead * h.sin(), y + ahead * h.cos());
        // Snap to the cell grid, so the window's edges fall on whole cells.
        let half = cells as f64 * cell / 2.0;
        let west = ((x - half) / cell).floor() * cell;
        let top = ((y + half) / cell).ceil() * cell;
        Ok(Window {
            epsg,
            cells,
            cell,
            east: west + cell / 2.0,
            north: top - cell / 2.0,
            lon0: lon,
            utm: Utm::from_epsg(epsg)?,
        })
    }

    /// Longitude and latitude of the centre of a cell.
    #[inline]
    pub fn lonlat(&self, col: usize, row: usize) -> (f64, f64) {
        let (lon, lat) = self.utm.inverse(
            self.east + col as f64 * self.cell,
            self.north - row as f64 * self.cell,
        );
        (
            self.lon0 + (lon - self.lon0 + 180.0).rem_euclid(360.0) - 180.0,
            lat,
        )
    }

    /// The longitude/latitude box around the window's cell centres. Longitude and
    /// latitude have no peaks inside a conformal projection's window, so the cells
    /// along the edges are enough.
    pub fn bounds(&self) -> Bounds {
        let n = self.cells - 1;
        let mut b = Bounds {
            west: f64::INFINITY,
            east: f64::NEG_INFINITY,
            south: f64::INFINITY,
            north: f64::NEG_INFINITY,
        };
        for i in 0..self.cells {
            for (col, row) in [(i, 0), (i, n), (0, i), (n, i)] {
                let (lon, lat) = self.lonlat(col, row);
                b.west = b.west.min(lon);
                b.east = b.east.max(lon);
                b.south = b.south.min(lat);
                b.north = b.north.max(lat);
            }
        }
        b
    }

    /// The window's elevations from a mosaic, row-major from the north-west cell.
    ///
    /// The source has no sea floor: sea reads exactly 0. With `sea` given, every cell
    /// whose surrounding samples are all sea is set to that elevation instead (a depth,
    /// so negative), which is what makes the renderer draw it as open water.
    pub fn fill(&self, mosaic: &Mosaic, sea: Option<f32>) -> Result<Vec<f32>> {
        let mut out = Vec::with_capacity(self.cells * self.cells);
        for row in 0..self.cells {
            for col in 0..self.cells {
                let (lon, lat) = self.lonlat(col, row);
                let Some((z, is_sea)) = mosaic.sample(lon, lat) else {
                    bail!("the elevation tile for {lon:.4}, {lat:.4} was never loaded");
                };
                out.push(match sea {
                    Some(depth) if is_sea => depth,
                    _ => z,
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_is_snapped_and_ahead_of_the_target() {
        let w = Window::around(-125.3, 49.6, 0.0, 0.0, 2048, 90.0).unwrap();
        assert_eq!(w.epsg, 32610);
        // Cell centres sit half a cell off multiples of the cell size.
        assert_eq!((w.east - 45.0) % 90.0, 0.0);
        assert_eq!((w.north + 45.0) % 90.0, 0.0);
        let (x, y) = geo::project(Some(32610), -125.3, 49.6).unwrap();
        let mid = (w.east + 1023.5 * 90.0, w.north - 1023.5 * 90.0);
        assert!((mid.0 - x).abs() <= 90.0 && (mid.1 - y).abs() <= 90.0);

        let north = Window::around(-125.3, 49.6, 0.0, 20_000.0, 2048, 90.0).unwrap();
        assert!((north.north - w.north - 20_000.0).abs() <= 90.0);
        assert_eq!(north.east, w.east);
        let east = Window::around(-125.3, 49.6, 90.0, 20_000.0, 2048, 90.0).unwrap();
        assert!((east.east - w.east - 20_000.0).abs() <= 90.0);
    }

    #[test]
    fn bounds_hold_every_cell() {
        let w = Window::around(-125.3, 49.6, 0.0, 0.0, 512, 360.0).unwrap();
        let b = w.bounds();
        for row in (0..512).step_by(37) {
            for col in (0..512).step_by(41) {
                let (lon, lat) = w.lonlat(col, row);
                assert!(b.west <= lon && lon <= b.east && b.south <= lat && lat <= b.north);
            }
        }
        // 184 km across at 49.6°N.
        assert!((b.north - b.south - 1.66).abs() < 0.05, "{b:?}");
        assert!((b.east - b.west - 2.6).abs() < 0.1, "{b:?}");
    }

    #[test]
    fn longitudes_run_on_across_the_antimeridian() {
        let w = Window::around(179.9, -17.0, 0.0, 0.0, 512, 360.0).unwrap();
        let b = w.bounds();
        assert!(
            b.west < 180.0 && b.east > 180.0 && b.east - b.west < 3.0,
            "{b:?}"
        );
    }

    #[test]
    fn rejects_bad_windows() {
        assert!(Window::around(0.0, 86.0, 0.0, 0.0, 512, 90.0).is_err());
        assert!(Window::around(0.0, 40.0, 0.0, 0.0, 4096, 90.0).is_err());
        assert!(Window::around(0.0, 40.0, 0.0, 0.0, 512, 0.0).is_err());
    }
}
