pub const INFILL_MODULUS_N: f64 = 1.37;
pub const INFILL_STRENGTH_C: f64 = 1.32;
pub const INFILL_STRENGTH_N: f64 = 1.89;

pub fn core_modulus(young: f64, infill: f64, exponent: f64) -> f64 {
    if infill >= 1.0 {
        young
    } else {
        young * infill.powf(exponent)
    }
}

/// Transversely isotropic elasticity. The layer plane is normal to `axis`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layered {
    /// Young's modulus along the axis.
    pub young_z: f64,
    /// Poisson ratio nu_zx: the strain in the layer plane over the strain along the axis, for a
    /// load along the axis.
    pub poisson_z: f64,
    /// Shear modulus G_xz of the planes that contain the axis.
    pub shear_z: f64,
    /// Unit print direction.
    pub axis: [f64; 3],
}

impl Layered {
    pub fn check(&self, young: f64, poisson: f64) -> Result<(), &'static str> {
        let length = self
            .axis
            .iter()
            .map(|value| value * value)
            .sum::<f64>()
            .sqrt();
        if !self.axis.iter().all(|value| value.is_finite()) || (length - 1.0).abs() > 1e-6 {
            return Err("The print direction must be a unit vector.");
        }
        let poisson_xz = self.poisson_z * young / self.young_z;
        if !(self.young_z > 0.0 && self.shear_z > 0.0 && young > 0.0)
            || !(-1.0 < poisson && 1.0 - poisson - 2.0 * self.poisson_z * poisson_xz > 0.0)
        {
            return Err(
                "The layered material values are not possible. Decrease nu_z or increase E_z.",
            );
        }
        Ok(())
    }

    fn scaled(self, factor: f64) -> Self {
        Self {
            young_z: self.young_z * factor,
            shear_z: self.shear_z * factor,
            ..self
        }
    }
}

pub fn part_d(young: f64, poisson: f64, layered: Option<Layered>) -> [[f64; 6]; 6] {
    let Some(layered) = layered else {
        return isotropic_d(young, poisson);
    };
    let n = layered.axis;
    let poisson_xz = layered.poisson_z * young / layered.young_z;
    let q = 1.0 - poisson - 2.0 * layered.poisson_z * poisson_xz;
    let lambda = young * (poisson + layered.poisson_z * poisson_xz) / ((1.0 + poisson) * q);
    let mu_t = young / (2.0 * (1.0 + poisson));
    let mu_l = layered.shear_z;
    let alpha = young * layered.poisson_z / q - lambda;
    let beta =
        layered.young_z * (1.0 - poisson) / q - lambda - 2.0 * alpha - 4.0 * mu_l + 2.0 * mu_t;
    let delta = |i: usize, j: usize| f64::from(u8::from(i == j));
    let c = |i: usize, j: usize, k: usize, l: usize| {
        lambda * delta(i, j) * delta(k, l)
            + mu_t * (delta(i, k) * delta(j, l) + delta(i, l) * delta(j, k))
            + alpha * (delta(i, j) * n[k] * n[l] + n[i] * n[j] * delta(k, l))
            + (mu_l - mu_t)
                * (delta(i, k) * n[j] * n[l]
                    + delta(i, l) * n[j] * n[k]
                    + delta(j, k) * n[i] * n[l]
                    + delta(j, l) * n[i] * n[k])
            + beta * n[i] * n[j] * n[k] * n[l]
    };
    const PAIRS: [(usize, usize); 6] = [(0, 0), (1, 1), (2, 2), (1, 2), (2, 0), (0, 1)];
    PAIRS.map(|(i, j)| PAIRS.map(|(k, l)| c(i, j, k, l)))
}

pub fn core_material(
    young: f64,
    poisson: f64,
    infill: f64,
    exponent: f64,
    layered: Option<Layered>,
) -> [[f64; 6]; 6] {
    part_d(
        core_modulus(young, infill, exponent),
        poisson,
        layered.map(|layered| layered.scaled(core_modulus(1.0, infill, exponent))),
    )
}

pub fn core_strength_scale(infill: f64, exponent: f64) -> f64 {
    (INFILL_STRENGTH_C * infill.powf(exponent)).min(1.0)
}

pub fn isotropic_d(young: f64, poisson: f64) -> [[f64; 6]; 6] {
    let lambda = young * poisson / ((1.0 + poisson) * (1.0 - 2.0 * poisson));
    let mu = young / (2.0 * (1.0 + poisson));
    let mut d = [[0.0; 6]; 6];
    for i in 0..3 {
        d[i][i] = lambda + 2.0 * mu;
        d[i][(i + 1) % 3] = lambda;
        d[i][(i + 2) % 3] = lambda;
        d[i + 3][i + 3] = mu;
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_material_uses_the_infill_fit_and_strength_scale() {
        assert_eq!(
            core_material(2000.0, 0.25, 1.0, INFILL_MODULUS_N, None),
            isotropic_d(2000.0, 0.25)
        );
        let layered = Layered {
            young_z: 1600.0,
            poisson_z: 0.3,
            shear_z: 600.0,
            axis: [0.0, 0.6, 0.8],
        };
        let core = core_material(2000.0, 0.3, 0.4, INFILL_MODULUS_N, Some(layered));
        let raw = part_d(2000.0, 0.3, Some(layered));
        for i in 0..6 {
            for j in 0..6 {
                let scaled = raw[i][j] * 0.4_f64.powf(INFILL_MODULUS_N);
                assert!((core[i][j] - scaled).abs() < 1e-9 * raw[0][0]);
            }
        }
        assert_eq!(
            core_modulus(2000.0, 0.5, INFILL_MODULUS_N),
            2000.0 * 0.5_f64.powf(1.37)
        );
        assert_eq!(core_modulus(2000.0, 0.5, 1.0), 1000.0);
        assert!(
            (core_strength_scale(0.2, INFILL_STRENGTH_N) - 1.32 * 0.2_f64.powf(1.89)).abs() < 1e-15
        );
        assert_eq!(core_strength_scale(0.2, 1.0), 1.32 * 0.2);
        assert_eq!(core_strength_scale(0.95, INFILL_STRENGTH_N), 1.0);
    }

    const PRESETS: [[f64; 5]; 6] = [
        [2900.0, 0.36, 2500.0, 0.36, 920.0],
        [1900.0, 0.35, 1600.0, 0.32, 600.0],
        [1600.0, 0.38, 1400.0, 0.38, 500.0],
        [1200.0, 0.40, 950.0, 0.40, 340.0],
        [2000.0, 0.37, 1600.0, 0.33, 600.0],
        [30.0, 0.49, 24.0, 0.39, 10.0],
    ];

    fn layered(values: [f64; 5], axis: [f64; 3]) -> Layered {
        Layered {
            young_z: values[2],
            poisson_z: values[3],
            shear_z: values[4],
            axis,
        }
    }

    fn voigt(tensor: impl Fn(usize, usize) -> f64) -> [f64; 6] {
        [
            tensor(0, 0),
            tensor(1, 1),
            tensor(2, 2),
            2.0 * tensor(1, 2),
            2.0 * tensor(2, 0),
            2.0 * tensor(0, 1),
        ]
    }

    fn uniaxial_residual(d: &[[f64; 6]; 6], load: [f64; 3], strain: [f64; 6]) -> f64 {
        let stress = voigt(|i, j| load[i] * load[j]);
        (0..6)
            .map(|i| {
                let value: f64 = (0..6).map(|j| d[i][j] * strain[j]).sum();
                let expected = if i < 3 { stress[i] } else { stress[i] / 2.0 };
                (value - expected).abs()
            })
            .fold(0.0, f64::max)
    }

    #[test]
    fn layered_d_is_symmetric_and_positive_definite() {
        let axes = [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.48, 0.6, 0.64]];
        for values in PRESETS {
            for axis in axes {
                let material = layered(values, axis);
                material.check(values[0], values[1]).unwrap();
                let d = part_d(values[0], values[1], Some(material));
                let mut lower = [[0.0; 6]; 6];
                for i in 0..6 {
                    for j in 0..6 {
                        assert!((d[i][j] - d[j][i]).abs() < 1e-9 * d[0][0]);
                    }
                    for j in 0..=i {
                        let sum = d[i][j] - (0..j).map(|k| lower[i][k] * lower[j][k]).sum::<f64>();
                        if i == j {
                            assert!(sum > 0.0);
                            lower[i][i] = sum.sqrt();
                        } else {
                            lower[i][j] = sum / lower[j][j];
                        }
                    }
                }
            }
        }
        assert!(
            layered([30.0, 0.49, 24.0, 0.49, 10.0], [0.0, 0.0, 1.0])
                .check(30.0, 0.49)
                .is_err()
        );
    }

    #[test]
    fn layered_d_with_isotropic_values_is_isotropic() {
        let shear = 2000.0 / (2.0 * 1.3);
        let d = part_d(
            2000.0,
            0.3,
            Some(layered(
                [2000.0, 0.3, 2000.0, 0.3, shear],
                [0.48, 0.6, 0.64],
            )),
        );
        let isotropic = isotropic_d(2000.0, 0.3);
        for i in 0..6 {
            for j in 0..6 {
                assert!((d[i][j] - isotropic[i][j]).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn layered_bar_strain_follows_the_print_direction() {
        let [young, poisson, young_z, poisson_z, _] = PRESETS[1];
        let poisson_xz = poisson_z * young / young_z;
        let z = [0.0, 0.0, 1.0];
        let x = [1.0, 0.0, 0.0];
        let y = [0.0, 1.0, 0.0];
        let along = |n: [f64; 3]| {
            voigt(|i, j| {
                (n[i] * n[j] * (1.0 + poisson_z) - poisson_z * f64::from(u8::from(i == j)))
                    / young_z
            })
        };
        let across = |m: [f64; 3], p: [f64; 3], n: [f64; 3]| {
            voigt(|i, j| (m[i] * m[j] - poisson * p[i] * p[j] - poisson_xz * n[i] * n[j]) / young)
        };
        let up = part_d(young, poisson, Some(layered(PRESETS[1], z)));
        let side = part_d(young, poisson, Some(layered(PRESETS[1], x)));
        assert!(uniaxial_residual(&up, z, along(z)) < 1e-9);
        assert!(uniaxial_residual(&up, x, across(x, y, z)) < 1e-9);
        assert!(uniaxial_residual(&side, x, along(x)) < 1e-9);
        assert!(uniaxial_residual(&side, z, across(z, y, x)) < 1e-9);
        let c = std::f64::consts::FRAC_1_SQRT_2;
        let tilted = [c, 0.0, c];
        let normal = [c, 0.0, -c];
        let d = part_d(young, poisson, Some(layered(PRESETS[1], tilted)));
        assert!(uniaxial_residual(&d, tilted, along(tilted)) < 1e-9);
        assert!(uniaxial_residual(&d, normal, across(normal, y, tilted)) < 1e-9);
    }

    #[test]
    fn uses_voigt_order_and_engineering_shears() {
        let d = isotropic_d(2000.0, 0.25);
        let mu = 800.0;
        assert_eq!(d[3][3], mu);
        assert_eq!(d[4][4], mu);
        assert_eq!(d[5][5], mu);
        assert_eq!(d[0][1], 800.0);
        assert_eq!(d[0][0], 2400.0);
        assert_eq!(d[0][3], 0.0);
        for i in 0..6 {
            for j in 0..6 {
                assert_eq!(d[i][j], d[j][i]);
            }
        }
    }
}
