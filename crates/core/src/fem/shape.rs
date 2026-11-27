pub fn tet10_values(xi: f64, eta: f64, zeta: f64) -> [f64; 10] {
    let l = 1.0 - xi - eta - zeta;
    [
        l * (2.0 * l - 1.0),
        xi * (2.0 * xi - 1.0),
        eta * (2.0 * eta - 1.0),
        zeta * (2.0 * zeta - 1.0),
        4.0 * xi * l,
        4.0 * xi * eta,
        4.0 * eta * l,
        4.0 * zeta * l,
        4.0 * xi * zeta,
        4.0 * eta * zeta,
    ]
}

pub fn tet10_derivatives(xi: f64, eta: f64, zeta: f64) -> [[f64; 3]; 10] {
    let dl_corner = 4.0 * (xi + eta + zeta) - 3.0;
    [
        [dl_corner; 3],
        [4.0 * xi - 1.0, 0.0, 0.0],
        [0.0, 4.0 * eta - 1.0, 0.0],
        [0.0, 0.0, 4.0 * zeta - 1.0],
        [4.0 * (1.0 - 2.0 * xi - eta - zeta), -4.0 * xi, -4.0 * xi],
        [4.0 * eta, 4.0 * xi, 0.0],
        [-4.0 * eta, 4.0 * (1.0 - xi - 2.0 * eta - zeta), -4.0 * eta],
        [
            -4.0 * zeta,
            -4.0 * zeta,
            4.0 * (1.0 - xi - eta - 2.0 * zeta),
        ],
        [4.0 * zeta, 0.0, 4.0 * xi],
        [0.0, 4.0 * zeta, 4.0 * eta],
    ]
}

pub fn tri6_values(xi: f64, eta: f64) -> [f64; 6] {
    let l = 1.0 - xi - eta;
    [
        l * (2.0 * l - 1.0),
        xi * (2.0 * xi - 1.0),
        eta * (2.0 * eta - 1.0),
        4.0 * xi * l,
        4.0 * xi * eta,
        4.0 * eta * l,
    ]
}

pub fn tri6_derivatives(xi: f64, eta: f64) -> [[f64; 2]; 6] {
    [
        [4.0 * (xi + eta) - 3.0; 2],
        [4.0 * xi - 1.0, 0.0],
        [0.0, 4.0 * eta - 1.0],
        [4.0 * (1.0 - 2.0 * xi - eta), -4.0 * xi],
        [4.0 * eta, 4.0 * xi],
        [-4.0 * eta, 4.0 * (1.0 - xi - 2.0 * eta)],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn random(state: &mut u64) -> f64 {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (*state >> 11) as f64 / (1u64 << 53) as f64
    }

    fn close(a: f64, b: f64, tolerance: f64) {
        assert!((a - b).abs() <= tolerance, "{a} != {b}");
    }

    #[test]
    fn partition_of_unity_and_derivative_sums() {
        let mut state = 17;
        for _ in 0..100 {
            let xi = 0.3 * random(&mut state);
            let eta = 0.3 * random(&mut state);
            let zeta = 0.3 * random(&mut state);
            close(tet10_values(xi, eta, zeta).iter().sum(), 1.0, 2e-15);
            for component in 0..3 {
                let sum: f64 = tet10_derivatives(xi, eta, zeta)
                    .iter()
                    .map(|d| d[component])
                    .sum();
                close(sum, 0.0, 2e-15);
            }

            let xi = 0.9 * random(&mut state);
            let eta = (1.0 - xi) * random(&mut state);
            close(tri6_values(xi, eta).iter().sum(), 1.0, 2e-15);
            for component in 0..2 {
                let sum: f64 = tri6_derivatives(xi, eta).iter().map(|d| d[component]).sum();
                close(sum, 0.0, 2e-15);
            }
        }
    }

    #[test]
    fn derivatives_match_central_finite_differences() {
        let h = 1e-6;
        for &(xi, eta, zeta) in &[(0.17, 0.23, 0.11), (0.31, 0.07, 0.19)] {
            let p = [xi, eta, zeta];
            let derivatives = tet10_derivatives(xi, eta, zeta);
            for component in 0..3 {
                let mut plus = p;
                let mut minus = p;
                plus[component] += h;
                minus[component] -= h;
                let a = tet10_values(plus[0], plus[1], plus[2]);
                let b = tet10_values(minus[0], minus[1], minus[2]);
                for node in 0..10 {
                    close(
                        derivatives[node][component],
                        (a[node] - b[node]) / (2.0 * h),
                        2e-9,
                    );
                }
            }
        }

        for &(xi, eta) in &[(0.17, 0.23), (0.43, 0.19)] {
            let p = [xi, eta];
            let derivatives = tri6_derivatives(xi, eta);
            for component in 0..2 {
                let mut plus = p;
                let mut minus = p;
                plus[component] += h;
                minus[component] -= h;
                let a = tri6_values(plus[0], plus[1]);
                let b = tri6_values(minus[0], minus[1]);
                for node in 0..6 {
                    close(
                        derivatives[node][component],
                        (a[node] - b[node]) / (2.0 * h),
                        2e-9,
                    );
                }
            }
        }
    }
}
