use crate::fem::assembly::BsrMatrix;
#[cfg(test)]
use crate::solver::pcg::{BlockJacobi, ColumnJacobi};
use crate::solver::pcg::{
    Preconditioner, TimingKernel, VECTOR_CHUNK, dot, for_chunks_mut, for_chunks_mut2,
    project_in_place, timed,
};
use crate::util::par::phase;

/// Ten-step preconditioned CG/Lanczos estimate from docs/design/0003-fem-linear.md section 17.4.
pub fn lambda_max(
    matrix: &BsrMatrix,
    preconditioner: &mut dyn Preconditioner,
    projectors: &[[[f64; 3]; 3]],
) -> f64 {
    let n_dof = 3 * matrix.n_nodes();
    assert_eq!(projectors.len(), matrix.n_nodes());

    let mut residual = lanczos_start(projectors);

    let mut z = vec![0.0; n_dof];
    let mut matrix_direction = vec![0.0; n_dof];
    let mut direction = vec![0.0; n_dof];
    preconditioner.apply(&residual, &mut z);
    direction.copy_from_slice(&z);
    let mut rz = dot(&residual, &z);
    let mut diagonal = Vec::with_capacity(10);
    let mut off_diagonal = Vec::with_capacity(9);
    let mut previous_alpha = 0.0;
    let mut previous_beta = 0.0;

    for step in 0..10 {
        if rz <= 0.0 || !rz.is_finite() {
            break;
        }
        matrix.mat_vec_into(&direction, &mut matrix_direction);
        let curvature = dot(&direction, &matrix_direction);
        if curvature <= 0.0 || !curvature.is_finite() {
            break;
        }
        let alpha = rz / curvature;
        diagonal.push(
            1.0 / alpha
                + if step == 0 {
                    0.0
                } else {
                    previous_beta / previous_alpha
                },
        );
        if step > 0 {
            off_diagonal.push(previous_beta.sqrt() / previous_alpha);
        }
        for_chunks_mut(&mut residual, VECTOR_CHUNK, |range, residual| {
            for (i, residual) in residual.iter_mut().enumerate() {
                *residual -= alpha * matrix_direction[range.start + i];
            }
        });
        project_in_place(&mut residual, projectors);
        preconditioner.apply(&residual, &mut z);
        let next_rz = dot(&residual, &z);
        if next_rz <= 0.0 || !next_rz.is_finite() {
            break;
        }
        let beta = next_rz / rz;
        for_chunks_mut(&mut direction, VECTOR_CHUNK, |range, direction| {
            for (i, direction) in direction.iter_mut().enumerate() {
                *direction = z[range.start + i] + beta * *direction;
            }
        });
        previous_alpha = alpha;
        previous_beta = beta;
        rz = next_rz;
    }

    largest_tridiagonal_eigenvalue(&diagonal, &off_diagonal)
}

/// The projected pseudo-random start vector of [`lambda_max`].
pub(crate) fn lanczos_start(projectors: &[[[f64; 3]; 3]]) -> Vec<f64> {
    let mut state = 0x4d595df4d0f33173_u64;
    let mut start: Vec<f64> = (0..3 * projectors.len())
        .map(|_| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 11) as f64 / (1_u64 << 53) as f64 - 0.5
        })
        .collect();
    project_in_place(&mut start, projectors);
    start
}

fn sturm_count(diagonal: &[f64], off_diagonal: &[f64], value: f64) -> usize {
    let mut count = 0;
    let mut q = 0.0;
    for i in 0..diagonal.len() {
        if i == 0 {
            q = diagonal[i] - value;
        } else {
            if q == 0.0 {
                q = -f64::MIN_POSITIVE;
            }
            q = diagonal[i] - value - off_diagonal[i - 1].powi(2) / q;
        }
        if q <= 0.0 {
            count += 1;
        }
    }
    count
}

pub(crate) fn largest_tridiagonal_eigenvalue(diagonal: &[f64], off_diagonal: &[f64]) -> f64 {
    if diagonal.is_empty() {
        return 0.0;
    }
    let mut low = 0.0;
    let mut high = 0.0_f64;
    for (i, &value) in diagonal.iter().enumerate() {
        high = high.max(
            value.abs()
                + off_diagonal
                    .get(i.wrapping_sub(1))
                    .copied()
                    .unwrap_or(0.0)
                    .abs()
                + off_diagonal.get(i).copied().unwrap_or(0.0).abs(),
        );
    }
    for _ in 0..60 {
        let middle = 0.5 * (low + high);
        if sturm_count(diagonal, off_diagonal, middle) < diagonal.len() {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

pub struct Chebyshev {
    pub degree: usize,
    pub low: f64,
    pub high: f64,
    preconditioner: Box<dyn Preconditioner>,
    projectors: Vec<[[f64; 3]; 3]>,
    residual: Vec<f64>,
    scaled_residual: Vec<f64>,
    matrix_x: Vec<f64>,
    direction: Vec<f64>,
}

/// The (a, b) of each Chebyshev step for the spectrum from `low` to `high`.
#[cfg(feature = "gpu")]
pub(crate) fn coefficients(degree: usize, low: f64, high: f64) -> Vec<(f64, f64)> {
    let theta = 0.5 * (high + low);
    let delta = 0.5 * (high - low);
    let sigma = theta / delta;
    let mut rho = 1.0 / sigma;
    (0..degree)
        .map(|step| {
            if step == 0 {
                return (0.0, 1.0 / theta);
            }
            let next_rho = 1.0 / (2.0 * sigma - rho);
            let coefficients = (next_rho * rho, 2.0 * next_rho / delta);
            rho = next_rho;
            coefficients
        })
        .collect()
}

impl Chebyshev {
    pub fn new(
        matrix: &BsrMatrix,
        projectors: &[[[f64; 3]; 3]],
        preconditioner: impl Preconditioner + 'static,
        degree: usize,
        low: f64,
        high: f64,
    ) -> Self {
        assert_eq!(projectors.len(), matrix.n_nodes());
        assert!(degree > 0 && 0.0 < low && low < high);
        let n_dof = 3 * matrix.n_nodes();
        Self {
            degree,
            low,
            high,
            preconditioner: Box::new(preconditioner),
            projectors: projectors.to_vec(),
            residual: vec![0.0; n_dof],
            scaled_residual: vec![0.0; n_dof],
            matrix_x: vec![0.0; n_dof],
            direction: vec![0.0; n_dof],
        }
    }

    /// The (a, b) of each step, with `d = a d + b M⁻¹ (b - A x)`, as in [`Self::smooth`].
    #[cfg(feature = "gpu")]
    pub(crate) fn coefficients(&self) -> Vec<(f64, f64)> {
        coefficients(self.degree, self.low, self.high)
    }

    pub fn smooth(&mut self, matrix: &BsrMatrix, b: &[f64], x: &mut [f64]) {
        self.smooth_impl(matrix, b, x, false);
    }

    pub(super) fn smooth_from_zero(&mut self, matrix: &BsrMatrix, b: &[f64], x: &mut [f64]) {
        self.smooth_impl(matrix, b, x, true);
    }

    fn smooth_impl(&mut self, matrix: &BsrMatrix, b: &[f64], x: &mut [f64], x_is_zero: bool) {
        timed(TimingKernel::Chebyshev, || {
            assert_eq!(b.len(), x.len());
            assert_eq!(x.len(), self.residual.len());
            let theta = 0.5 * (self.high + self.low);
            let delta = 0.5 * (self.high - self.low);
            let sigma = theta / delta;
            let mut rho = 1.0 / sigma;

            for step in 0..self.degree {
                if step == 0 && x_is_zero {
                    self.residual.copy_from_slice(b);
                } else {
                    phase("smooth mat-vec", || {
                        matrix.mat_vec_into(x, &mut self.matrix_x)
                    });
                    for_chunks_mut(&mut self.residual, VECTOR_CHUNK, |range, residual| {
                        for (i, residual) in residual.iter_mut().enumerate() {
                            let index = range.start + i;
                            *residual = b[index] - self.matrix_x[index];
                        }
                    });
                }
                phase("smooth jacobi", || {
                    self.preconditioner
                        .apply(&self.residual, &mut self.scaled_residual)
                });
                if step == 0 {
                    for_chunks_mut2(
                        &mut self.direction,
                        x,
                        VECTOR_CHUNK,
                        |range, direction, x| {
                            for i in 0..direction.len() {
                                let index = range.start + i;
                                direction[i] = self.scaled_residual[index] / theta;
                                x[i] += direction[i];
                            }
                        },
                    );
                } else {
                    let next_rho = 1.0 / (2.0 * sigma - rho);
                    for_chunks_mut2(
                        &mut self.direction,
                        x,
                        VECTOR_CHUNK,
                        |range, direction, x| {
                            for i in 0..direction.len() {
                                let index = range.start + i;
                                direction[i] = next_rho * rho * direction[i]
                                    + 2.0 * next_rho * self.scaled_residual[index] / delta;
                                x[i] += direction[i];
                            }
                        },
                    );
                    rho = next_rho;
                }
                project_in_place(x, &self.projectors);
            }
        });
    }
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

    fn column_matrix() -> (BsrMatrix, [u32; 15]) {
        let prism = [0, 1, 2, 3, 4, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut matrix = BsrMatrix::pattern(6, &[[0, 1, 2, 3, 4, 5]]);
        for row in 0..6 {
            for block in matrix.row_offsets[row]..matrix.row_offsets[row + 1] {
                let column = matrix.columns[block];
                matrix.values[block] = std::array::from_fn(|i| {
                    std::array::from_fn(|j| if row == column && i == j { 6.0 } else { 0.01 })
                });
            }
        }
        (matrix, prism)
    }

    fn column_dense_largest_eigenvalue(
        matrix: &BsrMatrix,
        preconditioner: &mut ColumnJacobi,
    ) -> f64 {
        let n = 3 * matrix.n_nodes();
        let mut inverse = vec![0.0; n * n];
        for column in 0..n {
            let mut rhs = vec![0.0; n];
            rhs[column] = 1.0;
            let mut scaled = vec![0.0; n];
            preconditioner.apply(&rhs, &mut scaled);
            for row in 0..n {
                inverse[n * row + column] = scaled[row];
            }
        }
        let mut l = vec![0.0; n * n];
        for row in 0..n {
            for column in 0..=row {
                let mut value = 0.5 * (inverse[n * row + column] + inverse[n * column + row]);
                for k in 0..column {
                    value -= l[n * row + k] * l[n * column + k];
                }
                l[n * row + column] = if row == column {
                    value.sqrt()
                } else {
                    value / l[n * column + column]
                };
            }
        }
        let mut dense = vec![0.0; n * n];
        for row in 0..matrix.n_nodes() {
            for block in matrix.row_offsets[row]..matrix.row_offsets[row + 1] {
                let column = matrix.columns[block];
                for i in 0..3 {
                    for j in 0..3 {
                        dense[n * (3 * row + i) + 3 * column + j] = matrix.values[block][i][j];
                    }
                }
            }
        }
        let mut scaled = vec![0.0; n * n];
        for row in 0..n {
            for column in 0..n {
                for k in row..n {
                    for m in column..n {
                        scaled[n * row + column] +=
                            l[n * k + row] * dense[n * k + m] * l[n * m + column];
                    }
                }
            }
        }
        for _ in 0..500 {
            let mut p = 0;
            let mut q = 1;
            let mut largest = 0.0;
            for (i, row) in scaled.chunks(n).enumerate() {
                for (j, &value) in row.iter().enumerate().skip(i + 1) {
                    if value.abs() > largest {
                        largest = value.abs();
                        p = i;
                        q = j;
                    }
                }
            }
            if largest < 1e-13 {
                break;
            }
            let apq = scaled[n * p + q];
            let tau = (scaled[n * q + q] - scaled[n * p + p]) / (2.0 * apq);
            let t = if tau >= 0.0 { 1.0 } else { -1.0 } / (tau.abs() + (1.0 + tau * tau).sqrt());
            let c = 1.0 / (1.0 + t * t).sqrt();
            let s = t * c;
            for k in 0..n {
                if k != p && k != q {
                    let akp = scaled[n * k + p];
                    let akq = scaled[n * k + q];
                    scaled[n * k + p] = c * akp - s * akq;
                    scaled[n * p + k] = scaled[n * k + p];
                    scaled[n * k + q] = s * akp + c * akq;
                    scaled[n * q + k] = scaled[n * k + q];
                }
            }
            scaled[n * p + p] -= t * apq;
            scaled[n * q + q] += t * apq;
            scaled[n * p + q] = 0.0;
            scaled[n * q + p] = 0.0;
        }
        (0..n).map(|i| scaled[n * i + i]).fold(0.0, f64::max)
    }

    fn inverse_lower(l: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
        let mut inverse = [[0.0; 3]; 3];
        for column in 0..3 {
            for row in 0..3 {
                let mut value = if row == column { 1.0 } else { 0.0 };
                for k in 0..row {
                    value -= l[row][k] * inverse[k][column];
                }
                inverse[row][column] = value / l[row][row];
            }
        }
        inverse
    }

    fn dense_largest_eigenvalue(matrix: &BsrMatrix) -> f64 {
        let mut scaled = [[0.0; 6]; 6];
        for row in 0..matrix.n_nodes() {
            let k = matrix.block(row, row).unwrap();
            let mut l = [[0.0; 3]; 3];
            for i in 0..3 {
                for j in 0..=i {
                    let mut value = k[i][j];
                    for p in 0..j {
                        value -= l[i][p] * l[j][p];
                    }
                    l[i][j] = if i == j {
                        value.sqrt()
                    } else {
                        value / l[j][j]
                    };
                }
            }
            let left = inverse_lower(l);
            for block in matrix.row_offsets[row]..matrix.row_offsets[row + 1] {
                let column = matrix.columns[block];
                let diagonal = matrix.block(column, column).unwrap();
                let mut l = [[0.0; 3]; 3];
                for i in 0..3 {
                    for j in 0..=i {
                        let mut value = diagonal[i][j];
                        for p in 0..j {
                            value -= l[i][p] * l[j][p];
                        }
                        l[i][j] = if i == j {
                            value.sqrt()
                        } else {
                            value / l[j][j]
                        };
                    }
                }
                let right = inverse_lower(l);
                let mut scaled_block = [[0.0; 3]; 3];
                for i in 0..3 {
                    for j in 0..3 {
                        for a in 0..3 {
                            for b in 0..3 {
                                scaled_block[i][j] +=
                                    left[i][a] * matrix.values[block][a][b] * right[j][b];
                            }
                        }
                    }
                }
                for i in 0..3 {
                    for j in 0..3 {
                        scaled[3 * row + i][3 * column + j] = scaled_block[i][j];
                    }
                }
            }
        }

        for _ in 0..100 {
            let mut p = 0;
            let mut q = 1;
            let mut largest = 0.0;
            for (i, row) in scaled.iter().enumerate() {
                for (j, &value) in row.iter().enumerate().skip(i + 1) {
                    if value.abs() > largest {
                        largest = value.abs();
                        p = i;
                        q = j;
                    }
                }
            }
            if largest < 1e-13 {
                break;
            }
            let apq = scaled[p][q];
            let tau = (scaled[q][q] - scaled[p][p]) / (2.0 * apq);
            let t = if tau >= 0.0 { 1.0 } else { -1.0 } / (tau.abs() + (1.0 + tau * tau).sqrt());
            let c = 1.0 / (1.0 + t * t).sqrt();
            let s = t * c;
            for k in 0..6 {
                if k != p && k != q {
                    let akp = scaled[k][p];
                    let akq = scaled[k][q];
                    scaled[k][p] = c * akp - s * akq;
                    scaled[p][k] = scaled[k][p];
                    scaled[k][q] = s * akp + c * akq;
                    scaled[q][k] = scaled[k][q];
                }
            }
            scaled[p][p] -= t * apq;
            scaled[q][q] += t * apq;
            scaled[p][q] = 0.0;
            scaled[q][p] = 0.0;
        }
        (0..6).map(|i| scaled[i][i]).fold(0.0, f64::max)
    }

    fn new_smoother(matrix: &BsrMatrix, degree: usize, low: f64, high: f64) -> Chebyshev {
        let projectors = [IDENTITY; 2];
        let preconditioner = BlockJacobi::new(matrix, &projectors).unwrap();
        Chebyshev::new(matrix, &projectors, preconditioner, degree, low, high)
    }

    #[test]
    fn lambda_max_matches_dense_scaled_spectrum() {
        let matrix = test_matrix();
        let projectors = [IDENTITY; 2];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let actual = lambda_max(&matrix, &mut preconditioner, &projectors);
        let expected = dense_largest_eigenvalue(&matrix);
        assert!(actual <= expected + 1e-10, "{actual} > {expected}");
        assert!(actual >= 0.9 * expected, "{actual} < {}", 0.9 * expected);
    }

    #[test]
    fn column_lambda_max_matches_dense_scaled_spectrum() {
        let (matrix, prism) = column_matrix();
        let projectors = [IDENTITY; 6];
        let mut preconditioner =
            ColumnJacobi::new(&matrix, &projectors, &[prism], &[], false).unwrap();
        let actual = lambda_max(&matrix, &mut preconditioner, &projectors);
        let expected = column_dense_largest_eigenvalue(&matrix, &mut preconditioner);
        assert!(actual <= expected + 1e-10, "{actual} > {expected}");
        assert!(actual >= 0.9 * expected, "{actual} < {}", 0.9 * expected);
    }

    #[test]
    fn column_smoother_is_symmetric_and_decreases_energy() {
        let (matrix, prism) = column_matrix();
        let projectors = [IDENTITY; 6];
        let n = 18;
        let x: Vec<f64> = (0..n).map(|i| (i as f64 - 8.0) / 3.0).collect();
        let y: Vec<f64> = (0..n)
            .map(|i| ((7 * i + 3) % 11) as f64 / 5.0 - 1.0)
            .collect();
        let mut preconditioner =
            ColumnJacobi::new(&matrix, &projectors, &[prism], &[], false).unwrap();
        let lambda = lambda_max(&matrix, &mut preconditioner, &projectors);
        let mut smoother = Chebyshev::new(
            &matrix,
            &projectors,
            preconditioner,
            2,
            0.1 * lambda,
            1.1 * lambda,
        );
        let mut sx = vec![0.0; n];
        let mut sy = vec![0.0; n];
        smoother.smooth(&matrix, &x, &mut sx);
        smoother.smooth(&matrix, &y, &mut sy);
        let left = dot(&y, &sx);
        let right = dot(&x, &sy);
        assert!((left - right).abs() < 1e-11, "{left} != {right}");

        let solution: Vec<f64> = (0..n).map(|i| 0.2 + 0.1 * i as f64).collect();
        let b = matrix.mat_vec(&solution);
        let mut approximation: Vec<f64> = (0..n)
            .map(|i| solution[i] - ((13 * i + 7) % 17) as f64 / 8.0 + 1.0)
            .collect();
        let error: Vec<f64> = solution
            .iter()
            .zip(&approximation)
            .map(|(s, x)| s - x)
            .collect();
        let before = dot(&error, &matrix.mat_vec(&error));
        smoother.smooth(&matrix, &b, &mut approximation);
        let error: Vec<f64> = solution
            .iter()
            .zip(&approximation)
            .map(|(s, x)| s - x)
            .collect();
        let after = dot(&error, &matrix.mat_vec(&error));
        assert!(after < before, "{after} !< {before}");
    }

    #[test]
    fn smoother_operator_is_symmetric() {
        let matrix = test_matrix();
        let projectors = [IDENTITY; 2];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let lambda = lambda_max(&matrix, &mut preconditioner, &projectors);
        let x: Vec<f64> = (0..6).map(|i| (i as f64 - 2.5) / 3.0).collect();
        let y: Vec<f64> = (0..6)
            .map(|i| ((7 * i + 3) % 11) as f64 / 5.0 - 1.0)
            .collect();
        let mut sx = vec![0.0; 6];
        let mut sy = vec![0.0; 6];
        let mut smoother = new_smoother(&matrix, 3, 0.1 * lambda, 1.1 * lambda);
        smoother.smooth(&matrix, &x, &mut sx);
        smoother.smooth(&matrix, &y, &mut sy);
        let left = dot(&y, &sx);
        let right = dot(&x, &sy);
        assert!((left - right).abs() < 1e-11, "{left} != {right}");
    }

    #[test]
    fn smoother_decreases_energy_norm_of_random_error() {
        let matrix = test_matrix();
        let projectors = [IDENTITY; 2];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let lambda = lambda_max(&matrix, &mut preconditioner, &projectors);
        let solution: Vec<f64> = (0..6).map(|i| 0.2 + 0.1 * i as f64).collect();
        let b = matrix.mat_vec(&solution);
        let mut x: Vec<f64> = (0..6)
            .map(|i| solution[i] - ((13 * i + 7) % 17) as f64 / 8.0 + 1.0)
            .collect();
        let error: Vec<f64> = solution.iter().zip(&x).map(|(s, x)| s - x).collect();
        let before = dot(&error, &matrix.mat_vec(&error));
        let mut smoother = new_smoother(&matrix, 2, 0.1 * lambda, 1.1 * lambda);
        smoother.smooth(&matrix, &b, &mut x);
        let error: Vec<f64> = solution.iter().zip(&x).map(|(s, x)| s - x).collect();
        let after = dot(&error, &matrix.mat_vec(&error));
        assert!(after < before, "{after} !< {before}");
    }
}
