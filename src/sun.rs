//! Where the sun is in the sky: set by hand, or worked out for a place and a moment.
//!
//! The position comes from the NOAA solar calculator's equations (after Meeus,
//! Astronomical Algorithms), good to about 0.01° between 1800 and 2100, then lifted by
//! the atmosphere's refraction. A worked-out sun is measured from true north, so it is
//! turned to the DEM's grid north, which can be a degree or two off.

use crate::geo;
use crate::scene::{Point, Sun};
use anyhow::{Result, bail};
use toml::value::{Datetime, Offset};

pub struct Position {
    /// Degrees clockwise from the DEM's grid north.
    pub azimuth: f64,
    /// Degrees above the horizon, as seen through the atmosphere.
    pub altitude: f64,
    /// Degrees clockwise from true north, when the sun was worked out from a time.
    pub true_azimuth: Option<f64>,
}

/// The sun for a scene. `target` is the camera target, the place used when `at` isn't given.
pub fn resolve(sun: &Sun, target: Option<Point>, epsg: Option<u32>) -> Result<Position> {
    let Some(time) = sun.time else {
        if sun.at.is_some() {
            bail!("[sun] at only means something with a time");
        }
        return Ok(Position {
            azimuth: sun.azimuth.unwrap_or(135.0),
            altitude: sun.altitude.unwrap_or(30.0),
            true_azimuth: None,
        });
    };
    if sun.azimuth.is_some() || sun.altitude.is_some() {
        bail!("[sun] takes either a time or an azimuth and altitude, not both");
    }
    let (lon, lat) = match sun.at.or(target) {
        Some(Point::LonLat { lon, lat }) => (lon, lat),
        Some(Point::Xy { .. }) if sun.at.is_some() => {
            bail!("[sun] at must be a longitude and latitude: at = {{ lon = ..., lat = ... }}")
        }
        _ => bail!(
            "[sun] time needs a place: give [sun] at = {{ lon, lat }}, or the camera target as {{ lon, lat }}"
        ),
    };
    let (az, alt) = position(seconds(&time)?, lon, lat);
    let alt = refract(alt);
    if alt < -sun.size / 2.0 {
        bail!(
            "at {time} the sun is {:.1}° below the horizon at {lat}, {lon}",
            -alt
        );
    }
    let Ok(north) = true_north(epsg, lon, lat) else {
        bail!(
            "can't find true north on the DEM's grid (only UTM and BC Albers are known); \
             set [sun] azimuth and altitude instead of a time"
        );
    };
    Ok(Position {
        azimuth: (az + north).rem_euclid(360.0),
        altitude: alt,
        true_azimuth: Some(az),
    })
}

/// Seconds since 1970-01-01 UTC.
fn seconds(t: &Datetime) -> Result<f64> {
    let (Some(d), Some(tm), Some(off)) = (t.date, t.time, t.offset) else {
        bail!("[sun] time needs a date, a time and a UTC offset, like 2026-10-22T11:11:00-07:00");
    };
    let off = match off {
        Offset::Z => 0,
        Offset::Custom { minutes } => minutes as i64,
    };
    let s = days(d.year as i64, d.month as i64, d.day as i64) * 86_400
        + tm.hour as i64 * 3600
        + tm.minute as i64 * 60
        + tm.second.unwrap_or(0) as i64
        - off * 60;
    Ok(s as f64 + tm.nanosecond.unwrap_or(0) as f64 * 1e-9)
}

/// Days from 1970-01-01 to a date in the proleptic Gregorian calendar (Hinnant's days_from_civil).
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// True azimuth (degrees clockwise from north) and altitude (degrees, unrefracted) of the
/// sun's centre, seen from (lon, lat) at `t` seconds since 1970-01-01 UTC.
pub fn position(t: f64, lon: f64, lat: f64) -> (f64, f64) {
    // Julian centuries since J2000.0.
    let c = (t / 86_400.0 + 2_440_587.5 - 2_451_545.0) / 36_525.0;
    let l0 = (280.46646 + c * (36000.76983 + c * 0.0003032))
        .rem_euclid(360.0)
        .to_radians();
    let m = (357.52911 + c * (35999.05029 - 0.0001537 * c)).to_radians();
    let e = 0.016708634 - c * (0.000042037 + 0.0000001267 * c);
    let centre = m.sin() * (1.914602 - c * (0.004817 + 0.000014 * c))
        + (2.0 * m).sin() * (0.019993 - 0.000101 * c)
        + (3.0 * m).sin() * 0.000289;
    let omega = (125.04 - 1934.136 * c).to_radians();
    let lambda = (l0.to_degrees() + centre - 0.00569 - 0.00478 * omega.sin()).to_radians();
    let eps = (23.0
        + (26.0 + (21.448 - c * (46.815 + c * (0.00059 - c * 0.001813))) / 60.0) / 60.0
        + 0.00256 * omega.cos())
    .to_radians();
    let dec = (eps.sin() * lambda.sin()).asin();

    // The equation of time, in minutes: how far the sun runs ahead of the clock.
    let y = (eps / 2.0).tan().powi(2);
    let eot = 4.0
        * (y * (2.0 * l0).sin() - 2.0 * e * m.sin() + 4.0 * e * y * m.sin() * (2.0 * l0).cos()
            - 0.5 * y * y * (4.0 * l0).sin()
            - 1.25 * e * e * (2.0 * m).sin())
        .to_degrees();
    let solar_minutes = (t / 60.0).rem_euclid(1440.0) + eot + 4.0 * lon;
    let h = (solar_minutes / 4.0 - 180.0).to_radians();

    let phi = lat.to_radians();
    let alt = (phi.sin() * dec.sin() + phi.cos() * dec.cos() * h.cos()).asin();
    let az = h
        .sin()
        .atan2(h.cos() * phi.sin() - dec.tan() * phi.cos())
        .to_degrees()
        + 180.0;
    (az.rem_euclid(360.0), alt.to_degrees())
}

/// The altitude the sun appears at, lifted by the atmosphere (NOAA's approximation).
pub fn refract(alt: f64) -> f64 {
    let t = alt.to_radians().tan();
    let arcsec = if alt > 85.0 {
        0.0
    } else if alt > 5.0 {
        58.1 / t - 0.07 / t.powi(3) + 0.000086 / t.powi(5)
    } else if alt > -0.575 {
        1735.0 + alt * (-518.2 + alt * (103.4 + alt * (-12.79 + alt * 0.711)))
    } else {
        -20.774 / t
    };
    alt + arcsec / 3600.0
}

/// Which way true north points on the DEM's grid at (lon, lat), degrees clockwise from grid north.
fn true_north(epsg: Option<u32>, lon: f64, lat: f64) -> Result<f64> {
    let (x0, y0) = geo::project(epsg, lon, lat)?;
    let (x1, y1) = geo::project(epsg, lon, lat + 1e-4)?;
    Ok((x1 - x0).atan2(y1 - y0).to_degrees())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: &str) -> f64 {
        seconds(&time.parse().unwrap()).unwrap()
    }

    // Reference values from NREL's SPA (pvlib 0.16 spa_python), which is good to 0.0003°.
    #[test]
    fn position_matches_spa() {
        let cases = [
            (
                "2026-10-22T11:11:00-07:00",
                -124.12,
                49.20,
                150.0708,
                24.8920,
            ),
            (
                "2026-06-21T13:00:00-07:00",
                -124.12,
                49.20,
                170.3582,
                63.9835,
            ),
            (
                "2026-12-21T09:00:00-08:00",
                -124.12,
                49.20,
                136.2113,
                5.4423,
            ),
            (
                "2026-10-22T07:50:00-07:00",
                -124.12,
                49.20,
                106.5378,
                -0.6223,
            ),
            ("2026-01-15T14:00:00-03:00", -70.5, -33.4, 350.7714, 77.4854),
            ("2000-01-01T12:00:00Z", 0.0, 51.48, 179.2157, 15.4816),
            ("2026-12-21T21:00:00Z", -156.79, 71.29, 160.3765, -5.8924),
        ];
        for (time, lon, lat, az, alt) in cases {
            let (a, h) = position(at(time), lon, lat);
            assert!(
                (a - az).abs() < 0.05 && (h - alt).abs() < 0.02,
                "{time}: ({a:.4}, {h:.4}) != ({az}, {alt})"
            );
        }
    }

    // SPA's apparent elevations, for 10 °C and 1013 hPa.
    #[test]
    fn refraction_matches_spa() {
        for (alt, seen, tol) in [
            (63.9835, 63.9918, 0.002),
            (24.8920, 24.9282, 0.002),
            (5.4423, 5.5939, 0.01),
            (-0.6223, -0.0383, 0.06),
        ] {
            let r = refract(alt);
            assert!((r - seen).abs() < tol, "{alt}: {r:.4} != {seen}");
        }
    }

    #[test]
    fn clock_times() {
        assert_eq!(at("1970-01-01T00:00:00Z"), 0.0);
        assert_eq!(at("2000-03-01T00:00:00Z"), 951_868_800.0);
        assert_eq!(at("2026-10-22T11:11:00-07:00"), at("2026-10-22T18:11:00Z"));
        assert!(seconds(&"2026-10-22T11:11:00".parse().unwrap()).is_err());
    }

    // Reference values from GDAL 3.13 / PROJ: the grid bearing of a step due north.
    #[test]
    fn true_north_matches_proj() {
        let n = true_north(Some(32610), -124.12, 49.20).unwrap();
        assert!((n - 0.848).abs() < 0.002, "{n}");
        let n = true_north(Some(3005), -124.12, 49.20).unwrap();
        assert!((n - -1.522).abs() < 0.002, "{n}");
    }

    fn sun(toml: &str) -> Sun {
        toml::from_str(toml).unwrap()
    }

    #[test]
    fn resolving() {
        let lantzville = Some(Point::LonLat {
            lon: -124.12,
            lat: 49.20,
        });
        let p = resolve(
            &sun("time = 2026-10-22T11:11:00-07:00"),
            lantzville,
            Some(32610),
        )
        .unwrap();
        assert!((p.true_azimuth.unwrap() - 150.07).abs() < 0.05);
        assert!((p.azimuth - 150.92).abs() < 0.05);
        assert!((p.altitude - 24.93).abs() < 0.02);

        // Set by hand, the sun is left on the grid as given.
        let p = resolve(&sun("azimuth = 150"), None, None).unwrap();
        assert_eq!((p.azimuth, p.altitude, p.true_azimuth), (150.0, 30.0, None));

        let bad = [
            "time = 2026-10-22T11:11:00-07:00\naltitude = 25",
            "time = 2026-10-22T11:11:00-07:00\nat = { x = 0, y = 0 }",
            "at = { lon = -124, lat = 49 }",
            "time = 2026-10-22T23:00:00-07:00",
        ];
        for s in bad {
            assert!(resolve(&sun(s), lantzville, Some(32610)).is_err(), "{s}");
        }
        // No place to work it out for.
        assert!(resolve(&sun("time = 2026-10-22T11:11:00Z"), None, Some(32610)).is_err());
    }
}
