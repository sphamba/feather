use crate::fem::assembly::BsrMatrix;
use crate::fem::element::inv3;

const MOVEMENT_ERROR: &str = "The part can move. Add a support.";
const CONVERGENCE_ERROR: &str = "The linear solve did not converge.";

fn project(x: &[f64], projectors: &[[[f64; 3]; 3]]) -> Vec<f64> {
    let mut result = vec![0.0; x.len()];
    for (node, projector) in projectors.iter().enumerate() {
        for row in 0..3 {
            for column in 0..3 {
                result[3 * node + row] += projector[row][column] * x[3 * node + column];
            }
        }
    }
    result
}

fn dot(x: &[f64], y: &[f64]) -> f64 {
    x.iter().zip(y).map(|(&a, &b)| a * b).sum()
}

fn preconditioner(
    matrix: &BsrMatrix,
    projectors: &[[[f64; 3]; 3]],
) -> Result<Vec<[[f64; 3]; 3]>, String> {
    let identity = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut inverses = Vec::with_capacity(matrix.n_nodes());
    for (node, p) in projectors.iter().enumerate() {
        let k = matrix
            .block(node, node)
            .ok_or_else(|| "The stiffness matrix has no diagonal block.".to_string())?;
        let mut m = [[0.0; 3]; 3];
        for row in 0..3 {
            for column in 0..3 {
                for i in 0..3 {
                    for j in 0..3 {
                        m[row][column] += p[row][i] * k[i][j] * p[column][j];
                    }
                }
                m[row][column] += identity[row][column] - p[row][column];
            }
        }
        let inverse = inv3(m);
        if !inverse.iter().flatten().all(|value| value.is_finite()) {
            return Err(MOVEMENT_ERROR.to_string());
        }
        inverses.push(inverse);
    }
    Ok(inverses)
}

fn apply_preconditioner(
    residual: &[f64],
    projectors: &[[[f64; 3]; 3]],
    inverses: &[[[f64; 3]; 3]],
) -> Vec<f64> {
    let mut result = vec![0.0; residual.len()];
    for node in 0..projectors.len() {
        let mut local = [0.0; 3];
        for row in 0..3 {
            for column in 0..3 {
                local[row] += inverses[node][row][column] * residual[3 * node + column];
            }
        }
        for row in 0..3 {
            for column in 0..3 {
                result[3 * node + row] += projectors[node][row][column] * local[column];
            }
        }
    }
    result
}

/// Projected PCG with block Jacobi preconditioning, from docs/fem_linear.md section 9.
pub fn solve(
    matrix: &BsrMatrix,
    f: &[f64],
    projectors: &[[[f64; 3]; 3]],
    progress: &mut dyn FnMut(usize, f64),
) -> Result<Vec<f64>, String> {
    let n_dof = 3 * matrix.n_nodes();
    if f.len() != n_dof || projectors.len() != matrix.n_nodes() {
        return Err("Invalid solver input dimensions.".to_string());
    }

    let b = project(f, projectors);
    let b_norm = dot(&b, &b).sqrt();
    if b_norm == 0.0 {
        return Ok(vec![0.0; n_dof]);
    }

    let inverses = preconditioner(matrix, projectors)?;
    let mut u = vec![0.0; n_dof];
    let mut residual = b;
    let mut z = apply_preconditioner(&residual, projectors, &inverses);
    let mut direction = z.clone();
    let mut rz = dot(&residual, &z);
    let max_iterations = (2 * n_dof).max(1000);

    for iteration in 1..=max_iterations {
        let matrix_direction = matrix.mat_vec(&direction);
        let curvature = dot(&direction, &matrix_direction);
        if curvature <= 0.0 {
            return Err(MOVEMENT_ERROR.to_string());
        }
        if !curvature.is_finite() || rz <= 0.0 || !rz.is_finite() {
            return Err(CONVERGENCE_ERROR.to_string());
        }

        let alpha = rz / curvature;
        for i in 0..n_dof {
            u[i] += alpha * direction[i];
            residual[i] -= alpha * matrix_direction[i];
        }
        residual = project(&residual, projectors);
        let relative_residual = dot(&residual, &residual).sqrt() / b_norm;
        if iteration % 50 == 0 {
            progress(iteration, relative_residual);
        }
        if relative_residual < 1e-3 {
            return Ok(project(&u, projectors));
        }
        if !relative_residual.is_finite() {
            return Err(CONVERGENCE_ERROR.to_string());
        }

        z = apply_preconditioner(&residual, projectors, &inverses);
        let next_rz = dot(&residual, &z);
        let beta = next_rz / rz;
        for i in 0..n_dof {
            direction[i] = z[i] + beta * direction[i];
        }
        rz = next_rz;
    }

    Err(CONVERGENCE_ERROR.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn test_matrix() -> BsrMatrix {
        BsrMatrix {
            n: 2,
            row_offsets: vec![0, 2, 4],
            columns: vec![0, 1, 0, 1],
            values: vec![
                [[4.0, 1.0, 0.2], [1.0, 3.0, -0.3], [0.2, -0.3, 2.5]],
                [[-0.5, 0.1, 0.0], [0.2, -0.4, 0.0], [0.0, 0.1, -0.2]],
                [[-0.5, 0.2, 0.0], [0.1, -0.4, 0.1], [0.0, 0.0, -0.2]],
                [[3.5, 0.3, 0.1], [0.3, 3.2, -0.6], [0.1, -0.6, 2.8]],
            ],
        }
    }

    fn dense_cholesky(a: [[f64; 6]; 6], b: [f64; 6]) -> [f64; 6] {
        let mut l = [[0.0; 6]; 6];
        for i in 0..6 {
            for j in 0..=i {
                let mut value = a[i][j];
                for k in 0..j {
                    value -= l[i][k] * l[j][k];
                }
                l[i][j] = if i == j {
                    value.sqrt()
                } else {
                    value / l[j][j]
                };
            }
        }

        let mut y = [0.0; 6];
        for i in 0..6 {
            let mut value = b[i];
            for j in 0..i {
                value -= l[i][j] * y[j];
            }
            y[i] = value / l[i][i];
        }
        let mut x = [0.0; 6];
        for i in (0..6).rev() {
            let mut value = y[i];
            for j in i + 1..6 {
                value -= l[j][i] * x[j];
            }
            x[i] = value / l[i][i];
        }
        x
    }

    #[test]
    fn matches_dense_cholesky_on_small_spd_matrix() {
        let dense = [
            [4.0, 1.0, 0.2, -0.5, 0.1, 0.0],
            [1.0, 3.0, -0.3, 0.2, -0.4, 0.0],
            [0.2, -0.3, 2.5, 0.0, 0.1, -0.2],
            [-0.5, 0.2, 0.0, 3.5, 0.3, 0.1],
            [0.1, -0.4, 0.1, 0.3, 3.2, -0.6],
            [0.0, 0.0, -0.2, 0.1, -0.6, 2.8],
        ];
        let f = [1.0, -2.0, 0.5, 3.0, 0.25, -1.5];
        let expected = dense_cholesky(dense, f);
        let mut progress = |_, _| panic!("converged before the first progress iteration");
        let actual = solve(&test_matrix(), &f, &[IDENTITY; 2], &mut progress).unwrap();
        for (actual, expected) in actual.iter().zip(expected) {
            assert!((actual - expected).abs() < 3e-3);
        }
    }

    #[test]
    fn projected_rhs_ignores_constrained_load() {
        let mut projectors = [IDENTITY; 2];
        projectors[0][0][0] = 0.0;
        let f = [1.0, -2.0, 0.5, 3.0, 0.25, -1.5];
        let mut blocked_f = f;
        blocked_f[0] = 1000.0;
        let mut progress = |_, _| {};
        let u = solve(&test_matrix(), &f, &projectors, &mut progress).unwrap();
        let blocked_u = solve(&test_matrix(), &blocked_f, &projectors, &mut progress).unwrap();
        assert_eq!(u[0], 0.0);
        for (a, b) in u.iter().zip(blocked_u) {
            assert!((a - b).abs() < 2e-9);
        }
    }

    #[test]
    fn zero_projected_rhs_returns_zero_without_progress() {
        let mut progress = |_, _| panic!("zero right-hand side needs no iteration");
        let u = solve(
            &test_matrix(),
            &[100.0; 6],
            &[[[0.0; 3]; 3]; 2],
            &mut progress,
        )
        .unwrap();
        assert_eq!(u, vec![0.0; 6]);
    }

    #[test]
    fn negative_curvature_reports_free_movement() {
        let mut matrix = test_matrix();
        matrix.values = vec![
            [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            [[0.0; 3]; 3],
            [[0.0; 3]; 3],
            IDENTITY,
        ];
        let f = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut progress = |_, _| {};
        assert_eq!(
            solve(&matrix, &f, &[IDENTITY; 2], &mut progress),
            Err(MOVEMENT_ERROR.to_string())
        );
    }
}
