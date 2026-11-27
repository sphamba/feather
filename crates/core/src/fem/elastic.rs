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
