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

pub fn core_material(young: f64, poisson: f64, infill: f64, exponent: f64) -> [[f64; 6]; 6] {
    isotropic_d(core_modulus(young, infill, exponent), poisson)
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
            core_material(2000.0, 0.25, 1.0, INFILL_MODULUS_N),
            isotropic_d(2000.0, 0.25)
        );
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
