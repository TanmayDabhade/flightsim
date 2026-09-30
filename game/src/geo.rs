//! WGS84 ellipsoid maths. The ellipsoid surface is treated as mean sea level.
//! Angles in degrees, lengths in metres, ECEF = Earth-centred, Earth-fixed.

use bevy::math::{DMat3, DQuat, DVec3};

pub const A: f64 = 6_378_137.0;
pub const F: f64 = 1.0 / 298.257_223_563;
pub const E2: f64 = F * (2.0 - F);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geo {
    pub lat: f64,
    pub lon: f64,
    pub h: f64,
}

impl Geo {
    pub const fn new(lat: f64, lon: f64, h: f64) -> Self {
        Self { lat, lon, h }
    }
    pub fn ecef(self) -> DVec3 {
        to_ecef(self.lat, self.lon, self.h)
    }
}

pub fn to_ecef(lat: f64, lon: f64, h: f64) -> DVec3 {
    let (sl, cl) = lat.to_radians().sin_cos();
    let (so, co) = lon.to_radians().sin_cos();
    let n = A / (1.0 - E2 * sl * sl).sqrt();
    DVec3::new((n + h) * cl * co, (n + h) * cl * so, (n * (1.0 - E2) + h) * sl)
}

pub fn from_ecef(p: DVec3) -> Geo {
    let lon = p.y.atan2(p.x);
    let r = (p.x * p.x + p.y * p.y).sqrt();
    let mut lat = p.z.atan2(r * (1.0 - E2));
    let mut n = A;
    for _ in 0..6 {
        let s = lat.sin();
        n = A / (1.0 - E2 * s * s).sqrt();
        lat = (p.z + E2 * n * s).atan2(r);
    }
    let (s, c) = lat.sin_cos();
    let h = r * c + (p.z + E2 * n * s) * s - n;
    Geo { lat: lat.to_degrees(), lon: lon.to_degrees(), h }
}

/// East, north and up unit vectors (in ECEF) at a geodetic position.
pub fn enu(lat: f64, lon: f64) -> (DVec3, DVec3, DVec3) {
    let (sl, cl) = lat.to_radians().sin_cos();
    let (so, co) = lon.to_radians().sin_cos();
    (
        DVec3::new(-so, co, 0.0),
        DVec3::new(-sl * co, -sl * so, cl),
        DVec3::new(cl * co, cl * so, sl),
    )
}

/// Rotation taking ECEF vectors into the local "Bevy" frame at (lat, lon): +X east, +Y up, -Z north.
pub fn ecef_to_local(lat: f64, lon: f64) -> DMat3 {
    let (e, n, u) = enu(lat, lon);
    DMat3::from_cols(e, u, -n).transpose()
}

pub fn ecef_to_local_quat(lat: f64, lon: f64) -> DQuat {
    DQuat::from_mat3(&ecef_to_local(lat, lon))
}

/// Great-circle-ish metres per degree at a latitude (for detail-texture coordinates and sizes).
pub fn metres_per_deg(lat: f64) -> (f64, f64) {
    let (s, c) = lat.to_radians().sin_cos();
    let w = (1.0 - E2 * s * s).sqrt();
    let m_lat = A * (1.0 - E2) / (w * w * w) * std::f64::consts::PI / 180.0;
    let m_lon = A / w * c * std::f64::consts::PI / 180.0;
    (m_lon, m_lat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equator_and_pole() {
        let p = to_ecef(0.0, 0.0, 0.0);
        assert!((p - DVec3::new(A, 0.0, 0.0)).length() < 1e-6);
        let q = to_ecef(90.0, 0.0, 0.0);
        assert!((q.z - A * (1.0 - F)).abs() < 1e-6);
    }

    #[test]
    fn round_trip() {
        for &(lat, lon, h) in &[(37.62, -122.38, 12.0), (-33.9, 151.2, 3000.0), (89.9, 10.0, -50.0), (0.0, 179.9, 11000.0)] {
            let g = from_ecef(to_ecef(lat, lon, h));
            assert!((g.lat - lat).abs() < 1e-9, "{lat} {}", g.lat);
            assert!((g.lon - lon).abs() < 1e-9);
            assert!((g.h - h).abs() < 1e-5);
        }
    }

    #[test]
    fn local_frame_axes() {
        let m = ecef_to_local(37.6, -122.4);
        let (e, n, u) = enu(37.6, -122.4);
        assert!((m * e - DVec3::X).length() < 1e-12);
        assert!((m * u - DVec3::Y).length() < 1e-12);
        assert!((m * n + DVec3::Z).length() < 1e-12);
        assert!((m.determinant() - 1.0).abs() < 1e-12);
    }
}
