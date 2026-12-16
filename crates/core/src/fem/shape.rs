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

/// The natural coordinates of the QUAD8 nodes: the 4 corners, then the mid-edge nodes of the
/// edges 01, 12, 23, 30.
pub const QUAD8_NATURAL: [[f64; 2]; 8] = [
    [-1.0, -1.0],
    [1.0, -1.0],
    [1.0, 1.0],
    [-1.0, 1.0],
    [0.0, -1.0],
    [1.0, 0.0],
    [0.0, 1.0],
    [-1.0, 0.0],
];

const TRI6_NATURAL: [[f64; 2]; 6] = [
    [0.0, 0.0],
    [1.0, 0.0],
    [0.0, 1.0],
    [0.5, 0.0],
    [0.5, 0.5],
    [0.0, 0.5],
];

/// The natural coordinates of the node `local` of a TRI6 or QUAD8 face.
pub fn face_natural(nodes: usize, local: usize) -> [f64; 2] {
    if nodes == 8 {
        QUAD8_NATURAL[local]
    } else {
        TRI6_NATURAL[local]
    }
}

pub fn quad8_values(xi: f64, eta: f64) -> [f64; 8] {
    std::array::from_fn(|i| {
        let [a, b] = QUAD8_NATURAL[i];
        if i < 4 {
            0.25 * (1.0 + xi * a) * (1.0 + eta * b) * (xi * a + eta * b - 1.0)
        } else if a == 0.0 {
            0.5 * (1.0 - xi * xi) * (1.0 + eta * b)
        } else {
            0.5 * (1.0 + xi * a) * (1.0 - eta * eta)
        }
    })
}

pub fn quad8_derivatives(xi: f64, eta: f64) -> [[f64; 2]; 8] {
    std::array::from_fn(|i| {
        let [a, b] = QUAD8_NATURAL[i];
        if i < 4 {
            [
                0.25 * a * (1.0 + eta * b) * (2.0 * xi * a + eta * b),
                0.25 * b * (1.0 + xi * a) * (xi * a + 2.0 * eta * b),
            ]
        } else if a == 0.0 {
            [-xi * (1.0 + eta * b), 0.5 * b * (1.0 - xi * xi)]
        } else {
            [0.5 * a * (1.0 - eta * eta), -eta * (1.0 + xi * a)]
        }
    })
}

/// The natural coordinates of the center of a TRI6 face (6 nodes) or a QUAD8 face (8 nodes).
pub fn face_center(nodes: usize) -> [f64; 2] {
    if nodes == 8 { [0.0; 2] } else { [1.0 / 3.0; 2] }
}

/// The shape values and derivatives of a TRI6 face (6 nodes) or a QUAD8 face (8 nodes), with
/// zeros past the last node.
pub fn face_shape(nodes: usize, [xi, eta]: [f64; 2]) -> ([f64; 8], [[f64; 2]; 8]) {
    if nodes == 8 {
        return (quad8_values(xi, eta), quad8_derivatives(xi, eta));
    }
    let (mut values, mut derivatives) = ([0.0; 8], [[0.0; 2]; 8]);
    values[..6].copy_from_slice(&tri6_values(xi, eta));
    derivatives[..6].copy_from_slice(&tri6_derivatives(xi, eta));
    (values, derivatives)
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
    fn quad8_is_one_at_its_node_and_its_derivatives_match_finite_differences() {
        for (node, &[xi, eta]) in QUAD8_NATURAL.iter().enumerate() {
            for (other, value) in quad8_values(xi, eta).into_iter().enumerate() {
                close(value, f64::from(u8::from(node == other)), 1e-15);
            }
        }
        let (h, [xi, eta]) = (1e-6, [0.37, -0.61]);
        let derivatives = quad8_derivatives(xi, eta);
        for (node, derivative) in derivatives.iter().enumerate() {
            let d_xi =
                (quad8_values(xi + h, eta)[node] - quad8_values(xi - h, eta)[node]) / (2.0 * h);
            let d_eta =
                (quad8_values(xi, eta + h)[node] - quad8_values(xi, eta - h)[node]) / (2.0 * h);
            close(derivative[0], d_xi, 1e-9);
            close(derivative[1], d_eta, 1e-9);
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
