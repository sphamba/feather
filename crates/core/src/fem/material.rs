use std::fmt;

use crate::fem::element::{det3, inv3};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MaterialHistory;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReturnMapping {
    Elastic,
}

#[derive(Clone, Copy, Debug)]
pub struct NeoHookean {
    pub young: f64,
    pub poisson: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct MaterialPoint {
    pub kirchhoff: [[f64; 3]; 3],
    pub second_piola: [[f64; 3]; 3],
    pub tangent: [[f64; 6]; 6],
    pub history: MaterialHistory,
    pub return_mapping: ReturnMapping,
}

/// Total-Lagrangian point response for docs/nonlinear-material.md section 2.
pub fn neo_hookean_point(
    deformation: [[f64; 3]; 3],
    law: NeoHookean,
    history: MaterialHistory,
) -> MaterialPoint {
    let j = det3(deformation);
    let c: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| (0..3).map(|k| deformation[k][i] * deformation[k][j]).sum())
    });
    let c_inverse = inv3(c);
    let trace_c = c[0][0] + c[1][1] + c[2][2];
    let mu = law.young / (2.0 * (1.0 + law.poisson));
    let kappa = law.young / (3.0 * (1.0 - 2.0 * law.poisson));
    let q = mu * j.powf(-2.0 / 3.0);
    let pressure = 0.5 * kappa * (j * j - 1.0);
    let a = pressure - q * trace_c / 3.0;
    let second_piola = std::array::from_fn(|i| {
        std::array::from_fn(|j| a * c_inverse[i][j] + q * if i == j { 1.0 } else { 0.0 })
    });
    let b: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            (0..3)
                .map(|k| deformation[i][k] * deformation[j][k])
                .sum::<f64>()
        })
    });
    let trace_b = b[0][0] + b[1][1] + b[2][2];
    let isochoric_scale = j.powf(-2.0 / 3.0);
    let kirchhoff = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            pressure * if i == j { 1.0 } else { 0.0 }
                + mu * (isochoric_scale * b[i][j]
                    - isochoric_scale * trace_b / 3.0 * if i == j { 1.0 } else { 0.0 })
        })
    });

    const PAIRS: [[usize; 2]; 6] = [[0, 0], [1, 1], [2, 2], [1, 2], [0, 2], [0, 1]];
    let hydrostatic = kappa * j * j + 2.0 * q * trace_c / 9.0;
    let tangent = std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            let [i, j] = PAIRS[row];
            let [k, l] = PAIRS[column];
            hydrostatic * c_inverse[i][j] * c_inverse[k][l]
                - 2.0 * q / 3.0
                    * (c_inverse[i][j] * if k == l { 1.0 } else { 0.0 }
                        + if i == j { 1.0 } else { 0.0 } * c_inverse[k][l])
                - a * (c_inverse[i][k] * c_inverse[j][l] + c_inverse[i][l] * c_inverse[j][k])
        })
    });
    MaterialPoint {
        kirchhoff,
        second_piola,
        tangent,
        history,
        return_mapping: ReturnMapping::Elastic,
    }
}

pub struct PlaneStressPoint {
    pub point: MaterialPoint,
    pub in_plane_tangent: [[f64; 3]; 3],
    pub thickness_stretch: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlaneStressError;

impl fmt::Display for PlaneStressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("The membrane plane-stress solve did not converge.")
    }
}

impl std::error::Error for PlaneStressError {}

/// Condenses the thickness response after driving the normal stress to zero.
pub fn neo_hookean_plane_stress(
    mut deformation: [[f64; 3]; 3],
    law: NeoHookean,
    history: MaterialHistory,
) -> Result<PlaneStressPoint, PlaneStressError> {
    let mut stretch = 1.0;
    let stress_tolerance = 1e-13 * law.young.abs().max(1.0);
    for _ in 0..30 {
        let point = neo_hookean_point(deformation, law, history);
        let residual = point.second_piola[2][2];
        let derivative = stretch * point.tangent[2][2];
        if residual.abs() <= stress_tolerance {
            const IN_PLANE: [usize; 3] = [0, 1, 5];
            let in_plane_tangent = std::array::from_fn(|row| {
                std::array::from_fn(|column| {
                    let i = IN_PLANE[row];
                    let j = IN_PLANE[column];
                    point.tangent[i][j]
                        - point.tangent[i][2] * point.tangent[2][j] / point.tangent[2][2]
                })
            });
            return Ok(PlaneStressPoint {
                point,
                in_plane_tangent,
                thickness_stretch: stretch,
            });
        }
        if !derivative.is_finite() || derivative <= 0.0 {
            return Err(PlaneStressError);
        }
        let next = stretch - residual / derivative;
        if !next.is_finite() || next <= 0.0 {
            return Err(PlaneStressError);
        }
        for row in &mut deformation {
            row[2] *= next / stretch;
        }
        stretch = next;
    }
    Err(PlaneStressError)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plane_stress_condensation_matches_finite_difference() {
        let law = NeoHookean {
            young: 2000.0,
            poisson: 0.3,
        };
        let in_plane = [[1.1, 0.04], [0.02, 0.9]];
        let response = neo_hookean_plane_stress(
            [
                [in_plane[0][0], in_plane[0][1], 0.0],
                [in_plane[1][0], in_plane[1][1], 0.0],
                [0.0, 0.0, 1.0],
            ],
            law,
            MaterialHistory,
        )
        .unwrap();
        let deformation = [
            [in_plane[0][0], in_plane[0][1], 0.0],
            [in_plane[1][0], in_plane[1][1], 0.0],
            [0.0, 0.0, response.thickness_stretch],
        ];
        let stress = |in_plane: [[f64; 2]; 2]| {
            neo_hookean_plane_stress(
                [
                    [in_plane[0][0], in_plane[0][1], 0.0],
                    [in_plane[1][0], in_plane[1][1], 0.0],
                    [0.0, 0.0, 1.0],
                ],
                law,
                MaterialHistory,
            )
            .unwrap()
            .point
            .second_piola
        };
        let step = 1e-6;
        for i in 0..2 {
            for j in 0..2 {
                let mut plus = in_plane;
                let mut minus = in_plane;
                plus[i][j] += step;
                minus[i][j] -= step;
                let s_plus = stress(plus);
                let s_minus = stress(minus);
                let mut df = [[0.0; 3]; 3];
                df[i][j] = 1.0;
                let strain_rate = [
                    (0..3).map(|k| deformation[k][0] * df[k][0]).sum::<f64>(),
                    (0..3).map(|k| deformation[k][1] * df[k][1]).sum::<f64>(),
                    (0..3)
                        .map(|k| deformation[k][0] * df[k][1] + df[k][0] * deformation[k][1])
                        .sum::<f64>(),
                ];
                for [a, b, voigt] in [[0, 0, 0], [1, 1, 1], [0, 1, 2]] {
                    let numerical = (s_plus[a][b] - s_minus[a][b]) / (2.0 * step);
                    let analytical = (0..3)
                        .map(|column| {
                            response.in_plane_tangent[voigt][column] * strain_rate[column]
                        })
                        .sum::<f64>();
                    assert!(
                        (numerical - analytical).abs() < 1e-4,
                        "S[{a}][{b}] dF[{i}][{j}]: {analytical} vs {numerical}"
                    );
                }
            }
        }
    }
}
