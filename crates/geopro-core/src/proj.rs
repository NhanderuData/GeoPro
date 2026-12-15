//! Projecao Transversa de Mercator exata (SIRGAS 2000 / WGS84 <-> UTM) sem biblioteca C externa.

use std::f64::consts::PI;

const A: f64 = 6_378_137.0; // Semi-eixo maior GRS80 / WGS84 (m)
const F: f64 = 1.0 / 298.257_222_101; // Achatamento GRS80 (SIRGAS 2000)
const K0: f64 = 0.9996; // Fator de escala central UTM

#[derive(Debug, Clone, Copy)]
pub struct ZonaUtm {
    pub zona: u8,
    pub sul: bool,
}

impl ZonaUtm {
    /// Detecta automaticamente a zona UTM SIRGAS 2000 a partir de (lon, lat).
    pub fn detectar(lon: f64, lat: f64) -> Self {
        let z = (((lon + 180.0) / 6.0).floor() as i32 + 1).clamp(1, 60) as u8;
        Self {
            zona: z,
            sul: lat < 0.0,
        }
    }

    /// Zona 22S (EPSG:31982) padrao para Goias / Neropolis.
    pub const fn sirgas_22s() -> Self {
        Self { zona: 22, sul: true }
    }

    pub fn meridiano_central_rad(self) -> f64 {
        ((self.zona as f64 - 1.0) * 6.0 - 180.0 + 3.0) * PI / 180.0
    }
}

/// Converte (lon, lat) em graus para (easting_x, northing_y) em metros na zona UTM.
pub fn lon_lat_para_utm(lon_deg: f64, lat_deg: f64, zona: ZonaUtm) -> (f64, f64) {
    let e2 = F * (2.0 - F);
    let ep2 = e2 / (1.0 - e2);

    let lat = lat_deg * PI / 180.0;
    let lon = lon_deg * PI / 180.0;
    let lon0 = zona.meridiano_central_rad();

    let sin_lat = lat.sin();
    let cos_lat = lat.cos();
    let tan_lat = lat.tan();

    let n = A / (1.0 - e2 * sin_lat * sin_lat).sqrt();
    let t = tan_lat * tan_lat;
    let c = ep2 * cos_lat * cos_lat;
    let a_term = cos_lat * (lon - lon0);

    let e4 = e2 * e2;
    let e6 = e4 * e2;
    let m = A
        * ((1.0 - e2 / 4.0 - 3.0 * e4 / 64.0 - 5.0 * e6 / 256.0) * lat
            - (3.0 * e2 / 8.0 + 3.0 * e4 / 32.0 + 45.0 * e6 / 1024.0) * (2.0 * lat).sin()
            + (15.0 * e4 / 256.0 + 45.0 * e6 / 1024.0) * (4.0 * lat).sin()
            - (35.0 * e6 / 3072.0) * (6.0 * lat).sin());

    let a2 = a_term * a_term;
    let a3 = a2 * a_term;
    let a4 = a2 * a2;
    let a5 = a4 * a_term;
    let a6 = a4 * a2;

    let x = K0
        * n
        * (a_term
            + (1.0 - t + c) * a3 / 6.0
            + (5.0 - 18.0 * t + t * t + 72.0 * c - 58.0 * ep2) * a5 / 120.0)
        + 500_000.0;

    let mut y = K0
        * (m + n
            * tan_lat
            * (a2 / 2.0
                + (5.0 - t + 9.0 * c + 4.0 * c * c) * a4 / 24.0
                + (61.0 - 58.0 * t + t * t + 600.0 * c - 330.0 * ep2) * a6 / 720.0));

    if zona.sul {
        y += 10_000_000.0;
    }
    (x, y)
}

/// Converte (easting_x, northing_y) em metros de volta para (lon, lat) em graus.
pub fn utm_para_lon_lat(x: f64, y: f64, zona: ZonaUtm) -> (f64, f64) {
    let e2 = F * (2.0 - F);
    let ep2 = e2 / (1.0 - e2);
    let e1 = (1.0 - (1.0 - e2).sqrt()) / (1.0 + (1.0 - e2).sqrt());

    let x_rel = x - 500_000.0;
    let y_rel = if zona.sul { y - 10_000_000.0 } else { y };

    let m = y_rel / K0;
    let e4 = e2 * e2;
    let e6 = e4 * e2;
    let mu = m / (A * (1.0 - e2 / 4.0 - 3.0 * e4 / 64.0 - 5.0 * e6 / 256.0));

    let e1_2 = e1 * e1;
    let e1_3 = e1_2 * e1;
    let e1_4 = e1_2 * e1_2;

    let phi1 = mu
        + (3.0 * e1 / 2.0 - 27.0 * e1_3 / 32.0) * (2.0 * mu).sin()
        + (21.0 * e1_2 / 16.0 - 55.0 * e1_4 / 32.0) * (4.0 * mu).sin()
        + (151.0 * e1_3 / 96.0) * (6.0 * mu).sin()
        + (1097.0 * e1_4 / 512.0) * (8.0 * mu).sin();

    let sin_p = phi1.sin();
    let cos_p = phi1.cos();
    let tan_p = phi1.tan();

    let n1 = A / (1.0 - e2 * sin_p * sin_p).sqrt();
    let t1 = tan_p * tan_p;
    let c1 = ep2 * cos_p * cos_p;
    let r1 = A * (1.0 - e2) / (1.0 - e2 * sin_p * sin_p).powf(1.5);
    let d = x_rel / (n1 * K0);

    let d2 = d * d;
    let d3 = d2 * d;
    let d4 = d2 * d2;
    let d5 = d4 * d;
    let d6 = d4 * d2;

    let lat = phi1
        - (n1 * tan_p / r1)
            * (d2 / 2.0
                - (5.0 + 3.0 * t1 + 10.0 * c1 - 4.0 * c1 * c1 - 9.0 * ep2) * d4 / 24.0
                + (61.0 + 90.0 * t1 + 298.0 * c1 + 45.0 * t1 * t1 - 252.0 * ep2 - 3.0 * c1 * c1)
                    * d6
                    / 720.0);

    let lon = zona.meridiano_central_rad()
        + (d - (1.0 + 2.0 * t1 + c1) * d3 / 6.0
            + (5.0 - 2.0 * c1 + 28.0 * t1 - 3.0 * c1 * c1 + 8.0 * ep2 + 24.0 * t1 * t1) * d5
                / 120.0)
            / cos_p;

    (lon * 180.0 / PI, lat * 180.0 / PI)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utm_ida_e_volta_neropolis() {
        let zona = ZonaUtm::sirgas_22s();
        let (lon, lat) = (-49.21944, -16.40698);
        let (x, y) = lon_lat_para_utm(lon, lat, zona);
        let (lon2, lat2) = utm_para_lon_lat(x, y, zona);
        assert!((lon - lon2).abs() < 1e-8);
        assert!((lat - lat2).abs() < 1e-8);
    }
}
