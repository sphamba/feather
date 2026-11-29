use std::fmt;

use crate::fem::elastic::isotropic_d;
use crate::fem::element::{det3, inv3};

const IDENTITY: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const PAIRS: [[usize; 2]; 6] = [[0, 0], [1, 1], [2, 2], [1, 2], [0, 2], [0, 1]];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialHistory {
    /// Additive plastic strain for the small-strain rows.
    pub plastic_strain: [[f64; 3]; 3],
    /// Inverse plastic right Cauchy-Green tensor for the multiplicative row.
    pub plastic_inverse_c: [[f64; 3]; 3],
    pub equivalent_plastic_strain: f64,
}

impl Default for MaterialHistory {
    fn default() -> Self {
        Self {
            plastic_strain: [[0.0; 3]; 3],
            plastic_inverse_c: IDENTITY,
            equivalent_plastic_strain: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReturnMapping {
    Elastic,
    Plastic { increment: f64 },
}

#[derive(Clone, Copy, Debug)]
pub struct ElastoPlastic {
    pub young: f64,
    pub poisson: f64,
    pub yield_stress: f64,
    pub hardening: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlasticKinematics {
    SmallStrain,
    GreenLagrange,
    Multiplicative,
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

#[derive(Clone, Copy, Debug)]
pub struct RadialReturn {
    pub deviatoric: [[f64; 3]; 3],
    pub direction: [[f64; 3]; 3],
    pub trial_equivalent_stress: f64,
    pub increment: f64,
    pub scale: f64,
    pub beta: f64,
}

/// J2 radial return shared by additive and multiplicative plasticity.
pub fn radial_return(
    trial_deviatoric: [[f64; 3]; 3],
    shear: f64,
    yield_stress: f64,
    hardening: f64,
    committed_equivalent: f64,
) -> RadialReturn {
    let norm = (0..3)
        .flat_map(|i| (0..3).map(move |j| (i, j)))
        .map(|(i, j)| trial_deviatoric[i][j] * trial_deviatoric[i][j])
        .sum::<f64>();
    let trial = (1.5 * norm).sqrt();
    let excess = trial - (yield_stress + hardening * committed_equivalent);
    if excess <= 0.0 {
        return RadialReturn {
            deviatoric: trial_deviatoric,
            direction: [[0.0; 3]; 3],
            trial_equivalent_stress: trial,
            increment: 0.0,
            scale: 1.0,
            beta: 0.0,
        };
    }
    let increment = excess / (3.0 * shear + hardening);
    let scale = (trial - 3.0 * shear * increment) / trial;
    let direction = trial_deviatoric.map(|row| row.map(|value| 1.5 * value / trial));
    RadialReturn {
        deviatoric: trial_deviatoric.map(|row| row.map(|value| scale * value)),
        direction,
        trial_equivalent_stress: trial,
        increment,
        scale,
        beta: hardening / (3.0 * shear + hardening) - scale,
    }
}

fn green_lagrange(deformation: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            0.5 * ((0..3)
                .map(|k| deformation[k][i] * deformation[k][j])
                .sum::<f64>()
                - if i == j { 1.0 } else { 0.0 })
        })
    })
}

fn tensor_voigt(tensor: [[f64; 3]; 3]) -> [f64; 6] {
    [
        tensor[0][0],
        tensor[1][1],
        tensor[2][2],
        2.0 * tensor[1][2],
        2.0 * tensor[0][2],
        2.0 * tensor[0][1],
    ]
}

fn additive_plastic_point(
    deformation: [[f64; 3]; 3],
    small: bool,
    law: ElastoPlastic,
    history: MaterialHistory,
) -> MaterialPoint {
    let strain = if small {
        std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                0.5 * (deformation[i][j] + deformation[j][i]) - if i == j { 1.0 } else { 0.0 }
            })
        })
    } else {
        green_lagrange(deformation)
    };
    let elastic_strain = std::array::from_fn(|i| {
        std::array::from_fn(|j| strain[i][j] - history.plastic_strain[i][j])
    });
    let trace = elastic_strain[0][0] + elastic_strain[1][1] + elastic_strain[2][2];
    let shear = law.young / (2.0 * (1.0 + law.poisson));
    let bulk = law.young / (3.0 * (1.0 - 2.0 * law.poisson));
    let lambda = bulk - 2.0 * shear / 3.0;
    let trial: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            lambda * trace * if i == j { 1.0 } else { 0.0 } + 2.0 * shear * elastic_strain[i][j]
        })
    });
    let mean = trace * bulk;
    let trial_deviatoric = std::array::from_fn(|i| {
        std::array::from_fn(|j| trial[i][j] - mean * if i == j { 1.0 } else { 0.0 })
    });
    let returned = radial_return(
        trial_deviatoric,
        shear,
        law.yield_stress,
        law.hardening,
        history.equivalent_plastic_strain,
    );
    let d = isotropic_d(law.young, law.poisson);
    if returned.increment == 0.0 {
        let strain = tensor_voigt(elastic_strain);
        let stress: [f64; 6] = std::array::from_fn(|i| (0..6).map(|j| d[i][j] * strain[j]).sum());
        let second_piola = [
            [stress[0], stress[5], stress[4]],
            [stress[5], stress[1], stress[3]],
            [stress[4], stress[3], stress[2]],
        ];
        let kirchhoff = if small {
            second_piola
        } else {
            std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    (0..3)
                        .flat_map(|a| (0..3).map(move |b| (a, b)))
                        .map(|(a, b)| deformation[i][a] * second_piola[a][b] * deformation[j][b])
                        .sum()
                })
            })
        };
        return MaterialPoint {
            kirchhoff,
            second_piola,
            tangent: d,
            history,
            return_mapping: ReturnMapping::Elastic,
        };
    }
    let second_piola = std::array::from_fn(|i| {
        std::array::from_fn(|j| mean * if i == j { 1.0 } else { 0.0 } + returned.deviatoric[i][j])
    });
    let tangent = std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            let [i, j] = PAIRS[row];
            let [k, l] = PAIRS[column];
            let delta = |a, b| if a == b { 1.0 } else { 0.0 };
            bulk * delta(i, j) * delta(k, l)
                + 2.0
                    * shear
                    * returned.scale
                    * (0.5 * (delta(i, k) * delta(j, l) + delta(i, l) * delta(j, k))
                        - delta(i, j) * delta(k, l) / 3.0)
                + 4.0 * shear * returned.beta / 3.0
                    * returned.direction[i][j]
                    * returned.direction[k][l]
        })
    });
    let mut next = history;
    next.equivalent_plastic_strain += returned.increment;
    for i in 0..3 {
        for j in 0..3 {
            next.plastic_strain[i][j] += returned.increment * returned.direction[i][j];
        }
    }
    let kirchhoff = if small {
        second_piola
    } else {
        std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                (0..3)
                    .flat_map(|a| (0..3).map(move |b| (a, b)))
                    .map(|(a, b)| deformation[i][a] * second_piola[a][b] * deformation[j][b])
                    .sum()
            })
        })
    };
    MaterialPoint {
        kirchhoff,
        second_piola,
        tangent,
        history: next,
        return_mapping: ReturnMapping::Plastic {
            increment: returned.increment,
        },
    }
}

fn multiplicative_plastic_point(
    deformation: [[f64; 3]; 3],
    law: ElastoPlastic,
    history: MaterialHistory,
) -> MaterialPoint {
    let j = det3(deformation);
    let c = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            (0..3)
                .map(|k| deformation[k][i] * deformation[k][j])
                .sum::<f64>()
        })
    });
    let c_inverse = inv3(c);
    let a = history.plastic_inverse_c;
    let b: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            (0..3)
                .flat_map(|k| (0..3).map(move |l| (k, l)))
                .map(|(k, l)| deformation[i][k] * a[k][l] * deformation[j][l])
                .sum::<f64>()
        })
    });
    let trace = b[0][0] + b[1][1] + b[2][2];
    let aca: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            (0..3)
                .flat_map(|k| (0..3).map(move |l| (k, l)))
                .map(|(k, l)| a[i][k] * c[k][l] * a[l][j])
                .sum::<f64>()
        })
    });
    let b_squared = (0..3)
        .flat_map(|i| (0..3).map(move |j| (i, j)))
        .map(|(i, j)| aca[i][j] * c[j][i])
        .sum::<f64>();
    let h = 1.5 * (b_squared - trace * trace / 3.0);
    let shear = law.young / (2.0 * (1.0 + law.poisson));
    let bulk = law.young / (3.0 * (1.0 - 2.0 * law.poisson));
    let isochoric = j.powf(-2.0 / 3.0);
    let pressure = 0.5 * bulk * (j * j - 1.0);
    let trial_deviatoric = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            shear * isochoric * (b[i][j] - trace / 3.0 * if i == j { 1.0 } else { 0.0 })
        })
    });
    let returned = radial_return(
        trial_deviatoric,
        shear,
        law.yield_stress,
        law.hardening,
        history.equivalent_plastic_strain,
    );
    if returned.increment == 0.0 && history.plastic_inverse_c == IDENTITY {
        return neo_hookean_point(deformation, NeoHookean { ..law.into() }, history);
    }
    let kirchhoff = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            pressure * if i == j { 1.0 } else { 0.0 } + returned.deviatoric[i][j]
        })
    });
    let scaled = shear * returned.scale * isochoric;
    let second_piola = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            (pressure - scaled * trace / 3.0) * c_inverse[i][j] + scaled * a[i][j]
        })
    });
    let q_gradient = if returned.increment == 0.0 {
        [[0.0; 3]; 3]
    } else {
        std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                -c_inverse[i][j] / 3.0 + 1.5 * aca[i][j] / h - 0.5 * trace * a[i][j] / h
            })
        })
    };
    let scaled_gradient: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            shear * isochoric * returned.beta * q_gradient[i][j] - scaled * c_inverse[i][j] / 3.0
        })
    });
    let mean_gradient: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            0.5 * bulk * det3(deformation).powi(2) * c_inverse[i][j]
                - (trace * scaled_gradient[i][j] + scaled * a[i][j]) / 3.0
        })
    });
    let u = pressure - scaled * trace / 3.0;
    let tangent = std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            let [i, k] = PAIRS[row];
            let [l, m] = PAIRS[column];
            2.0 * (c_inverse[i][k] * mean_gradient[l][m] + a[i][k] * scaled_gradient[l][m])
                - u * (c_inverse[i][l] * c_inverse[k][m] + c_inverse[i][m] * c_inverse[k][l])
        })
    });
    let mut next = history;
    next.equivalent_plastic_strain += returned.increment;
    next.plastic_inverse_c = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            returned.scale * a[i][j]
                + isochoric * (1.0 - returned.scale) * trace / 3.0 * c_inverse[i][j]
        })
    });
    MaterialPoint {
        kirchhoff,
        second_piola,
        tangent,
        history: next,
        return_mapping: if returned.increment == 0.0 {
            ReturnMapping::Elastic
        } else {
            ReturnMapping::Plastic {
                increment: returned.increment,
            }
        },
    }
}

impl From<ElastoPlastic> for NeoHookean {
    fn from(law: ElastoPlastic) -> Self {
        Self {
            young: law.young,
            poisson: law.poisson,
        }
    }
}

/// Total-Lagrangian response for the three plastic rows of docs/nonlinear-material.md.
pub fn plastic_point(
    deformation: [[f64; 3]; 3],
    kinematics: PlasticKinematics,
    law: ElastoPlastic,
    history: MaterialHistory,
) -> MaterialPoint {
    match kinematics {
        PlasticKinematics::SmallStrain => additive_plastic_point(deformation, true, law, history),
        PlasticKinematics::GreenLagrange => {
            additive_plastic_point(deformation, false, law, history)
        }
        PlasticKinematics::Multiplicative => {
            multiplicative_plastic_point(deformation, law, history)
        }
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

/// Plane-stress condensation around the full three-dimensional radial return.
pub fn plastic_plane_stress(
    mut deformation: [[f64; 3]; 3],
    kinematics: PlasticKinematics,
    law: ElastoPlastic,
    history: MaterialHistory,
) -> Result<PlaneStressPoint, PlaneStressError> {
    let mut stretch = 1.0;
    let stress_tolerance = 1e-13 * law.young.abs().max(1.0);
    for _ in 0..30 {
        let point = plastic_point(deformation, kinematics, law, history);
        let residual = point.second_piola[2][2];
        let strain_derivative = if kinematics == PlasticKinematics::SmallStrain {
            1.0
        } else {
            stretch
        };
        let derivative = strain_derivative * point.tangent[2][2];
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
            MaterialHistory::default(),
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
                MaterialHistory::default(),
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
