//! Longitude/latitude to the DEM's projected CRS, so a scene can name its camera target
//! in degrees. Covers UTM (WGS 84 and NAD83) and BC Albers; anything else takes x/y.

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
