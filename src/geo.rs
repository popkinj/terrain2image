//! Longitude/latitude to the DEM's projected CRS, so a scene can name its camera target
//! in degrees. Covers UTM (WGS 84 and NAD83) and BC Albers; anything else takes x/y.
//! The other way, UTM back to longitude/latitude, is for cutting a UTM window out of a
//! longitude/latitude elevation source (`resample.rs`).

use anyhow::{Result, bail};

const A: f64 = 6378137.0;
const F_WGS84: f64 = 1.0 / 298.257223563;
const F_GRS80: f64 = 1.0 / 298.257222101;

pub fn project(epsg: Option<u32>, lon: f64, lat: f64) -> Result<(f64, f64)> {
    Ok(match epsg {
        Some(e @ 32601..=32660) => utm(lon, lat, e - 32600, false, F_WGS84),
        Some(e @ 32701..=32760) => utm(lon, lat, e - 32700, true, F_WGS84),
        Some(e @ 26901..=26923) => utm(lon, lat, e - 26900, false, F_GRS80),
        Some(3005) => bc_albers(lon, lat),
        Some(e) => bail!(
            "can't convert lon/lat to EPSG:{e}; give the camera target as x/y in the DEM's CRS"
        ),
        None => bail!("the DEM has no EPSG code; give the camera target as x/y in the DEM's CRS"),
    })
}

/// UTM easting/northing back to longitude/latitude, in degrees.
pub fn unproject(epsg: Option<u32>, x: f64, y: f64) -> Result<(f64, f64)> {
    match epsg {
        Some(e) => Ok(Utm::from_epsg(e)?.inverse(x, y)),
        None => bail!("the grid has no EPSG code, so it can't be converted to lon/lat"),
    }
}

/// One UTM zone, with the constants of the inverse projection worked out once so a whole
/// grid can be converted quickly.
#[derive(Clone, Copy, Debug)]
pub struct Utm {
    /// Central meridian, radians.
    lam0: f64,
    south: bool,
    /// Scale factor times the rectifying radius.
    k0a: f64,
    beta: [f64; 3],
    delta: [f64; 3],
}

impl Utm {
    pub fn from_epsg(epsg: u32) -> Result<Utm> {
        Ok(match epsg {
            32601..=32660 => Utm::new(epsg - 32600, false, F_WGS84),
            32701..=32760 => Utm::new(epsg - 32700, true, F_WGS84),
            26901..=26923 => Utm::new(epsg - 26900, false, F_GRS80),
            e => bail!("EPSG:{e} is not a UTM zone this program can convert to lon/lat"),
        })
    }

    /// The WGS 84 zone a place falls in, as an EPSG code (326xx north, 327xx south).
    pub fn epsg_for(lon: f64, lat: f64) -> u32 {
        let zone = (((lon + 180.0).rem_euclid(360.0)) / 6.0).floor() as u32 % 60 + 1;
        if lat < 0.0 {
            32700 + zone
        } else {
            32600 + zone
        }
    }

    fn new(zone: u32, south: bool, f: f64) -> Utm {
        // Krüger's series in the third flattening n, to n³: good to well under a
        // millimetre anywhere a UTM zone is used (Karney 2011, eq. 35-36).
        let n = f / (2.0 - f);
        let (n2, n3) = (n * n, n * n * n);
        Utm {
            lam0: (zone as f64 * 6.0 - 183.0).to_radians(),
            south,
            k0a: 0.9996 * A / (1.0 + n) * (1.0 + n2 / 4.0 + n2 * n2 / 64.0),
            beta: [
                n / 2.0 - 2.0 / 3.0 * n2 + 37.0 / 96.0 * n3,
                n2 / 48.0 + n3 / 15.0,
                17.0 / 480.0 * n3,
            ],
            delta: [
                2.0 * n - 2.0 / 3.0 * n2 - 2.0 * n3,
                7.0 / 3.0 * n2 - 8.0 / 5.0 * n3,
                56.0 / 15.0 * n3,
            ],
        }
    }

    /// Easting/northing to (longitude, latitude) in degrees.
    pub fn inverse(&self, x: f64, y: f64) -> (f64, f64) {
        let y = if self.south { y - 10_000_000.0 } else { y };
        let (xi, eta) = (y / self.k0a, (x - 500_000.0) / self.k0a);
        let (mut xi1, mut eta1) = (xi, eta);
        for (j, b) in self.beta.iter().enumerate() {
            let k = 2.0 * (j + 1) as f64;
            xi1 -= b * (k * xi).sin() * (k * eta).cosh();
            eta1 -= b * (k * xi).cos() * (k * eta).sinh();
        }
        let chi = (xi1.sin() / eta1.cosh()).asin();
        let mut phi = chi;
        for (j, d) in self.delta.iter().enumerate() {
            phi += d * (2.0 * (j + 1) as f64 * chi).sin();
        }
        let lam = self.lam0 + eta1.sinh().atan2(xi1.cos());
        (lam.to_degrees(), phi.to_degrees())
    }
}

/// Transverse Mercator forward (Snyder, Map Projections — A Working Manual, eq. 8-9 to 8-10).
fn utm(lon: f64, lat: f64, zone: u32, south: bool, f: f64) -> (f64, f64) {
    let k0 = 0.9996;
    let e2 = f * (2.0 - f);
    let ep2 = e2 / (1.0 - e2);
    let (e4, e6) = (e2 * e2, e2 * e2 * e2);
    let phi = lat.to_radians();
    let lam0 = (zone as f64 * 6.0 - 183.0).to_radians();
    let (s, c) = phi.sin_cos();
    let n = A / (1.0 - e2 * s * s).sqrt();
    let t = (s / c).powi(2);
    let cc = ep2 * c * c;
    let a = (lon.to_radians() - lam0) * c;
    let m = A
        * ((1.0 - e2 / 4.0 - 3.0 * e4 / 64.0 - 5.0 * e6 / 256.0) * phi
            - (3.0 * e2 / 8.0 + 3.0 * e4 / 32.0 + 45.0 * e6 / 1024.0) * (2.0 * phi).sin()
            + (15.0 * e4 / 256.0 + 45.0 * e6 / 1024.0) * (4.0 * phi).sin()
            - (35.0 * e6 / 3072.0) * (6.0 * phi).sin());
    let x = k0
        * n
        * (a + (1.0 - t + cc) * a.powi(3) / 6.0
            + (5.0 - 18.0 * t + t * t + 72.0 * cc - 58.0 * ep2) * a.powi(5) / 120.0);
    let y = k0
        * (m + n
            * (s / c)
            * (a * a / 2.0
                + (5.0 - t + 9.0 * cc + 4.0 * cc * cc) * a.powi(4) / 24.0
                + (61.0 - 58.0 * t + t * t + 600.0 * cc - 330.0 * ep2) * a.powi(6) / 720.0));
    (x + 500_000.0, if south { y + 10_000_000.0 } else { y })
}

/// Albers equal-area conic on GRS80 (Snyder eq. 14-3 to 14-4), with the BC Albers parameters.
fn bc_albers(lon: f64, lat: f64) -> (f64, f64) {
    let (lat0, lat1, lat2, lon0) = (
        45f64.to_radians(),
        50f64.to_radians(),
        58.5f64.to_radians(),
        -126f64.to_radians(),
    );
    let e2 = F_GRS80 * (2.0 - F_GRS80);
    let e = e2.sqrt();
    let q = |p: f64| {
        let s = p.sin();
        (1.0 - e2)
            * (s / (1.0 - e2 * s * s) - (1.0 / (2.0 * e)) * ((1.0 - e * s) / (1.0 + e * s)).ln())
    };
    let m = |p: f64| p.cos() / (1.0 - e2 * p.sin().powi(2)).sqrt();
    let (m1, m2) = (m(lat1), m(lat2));
    let n = (m1 * m1 - m2 * m2) / (q(lat2) - q(lat1));
    let c = m1 * m1 + n * q(lat1);
    let rho = |p: f64| A * (c - n * q(p)).sqrt() / n;
    let theta = n * (lon.to_radians() - lon0);
    let r = rho(lat.to_radians());
    (r * theta.sin() + 1_000_000.0, rho(lat0) - r * theta.cos())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Reference values from gdaltransform (GDAL 3.13 / PROJ).
    fn close(got: (f64, f64), want: (f64, f64)) {
        assert!(
            (got.0 - want.0).abs() < 0.01 && (got.1 - want.1).abs() < 0.01,
            "{got:?} != {want:?}"
        );
    }

    #[test]
    fn utm_matches_proj() {
        close(
            project(Some(32610), -124.07, 49.25).unwrap(),
            (422130.609387731, 5455798.55979011),
        );
        close(
            project(Some(32610), -124.59, 49.22).unwrap(),
            (384218.621719591, 5453129.23684125),
        );
        close(
            project(Some(26910), -123.94, 49.165).unwrap(),
            (431473.866731839, 5446223.62932247),
        );
        close(
            project(Some(32719), -70.5, -33.4).unwrap(),
            (360505.619896876, 6303362.28812365),
        );
    }

    // gdaltransform -s_srs EPSG:… -t_srs EPSG:4326. A millimetre is about 9e-9 degrees
    // of latitude, and more of longitude everywhere off the equator.
    #[test]
    fn unproject_matches_proj() {
        let near = |epsg: u32, xy: (f64, f64), want: (f64, f64)| {
            let got = unproject(Some(epsg), xy.0, xy.1).unwrap();
            let mm_lat = (got.1 - want.1).abs() * 111_195_000.0;
            let mm_lon = (got.0 - want.0).abs() * 111_195_000.0 * want.1.to_radians().cos();
            assert!(mm_lat < 1.0 && mm_lon < 1.0, "{got:?} != {want:?}");
        };
        near(
            32610,
            (422130.609387731, 5455798.55979011),
            (-124.07, 49.25),
        );
        near(
            32610,
            (384218.621719591, 5453129.23684125),
            (-124.59, 49.22),
        );
        near(32610, (500000.0, 0.0), (-123.0, 0.0));
        // Outside the zone on both sides, where a wide window reaches.
        near(
            32610,
            (900000.0, 5500000.0),
            (-117.472076042689, 49.5203350813081),
        );
        near(
            32610,
            (100000.0, 6000000.0),
            (-129.104796824722, 53.9929194495159),
        );
        near(
            32610,
            (1200000.0, 5500000.0),
            (-113.374547122837, 49.2501148528297),
        );
        near(
            32610,
            (-200000.0, 5500000.0),
            (-132.625452877163, 49.2501148528297),
        );
        near(
            32610,
            (250000.0, 8900000.0),
            (-135.8914841374, 79.9157750454523),
        );
        near(32719, (360505.619896876, 6303362.28812365), (-70.5, -33.4));
        near(
            32719,
            (800000.0, 2000000.0),
            (-60.3191782146581, -71.9051085565585),
        );
        near(
            26910,
            (431473.866731839, 5446223.62932247),
            (-123.94, 49.165),
        );
    }

    #[test]
    fn zones() {
        assert_eq!(Utm::epsg_for(-124.07, 49.25), 32610);
        assert_eq!(Utm::epsg_for(-70.5, -33.4), 32719);
        assert_eq!(Utm::epsg_for(7.6, 46.0), 32632);
        assert_eq!(Utm::epsg_for(179.9, 10.0), 32660);
        assert_eq!(Utm::epsg_for(-180.0, 10.0), 32601);
    }

    #[test]
    fn bc_albers_matches_proj() {
        close(
            project(Some(3005), -124.07, 49.25).unwrap(),
            (1140628.51768973, 472323.153637949),
        );
        close(
            project(Some(3005), -124.59, 49.22).unwrap(),
            (1102811.28870651, 468096.745763109),
        );
    }
}
