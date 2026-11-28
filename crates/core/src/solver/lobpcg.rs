use crate::fem::assembly::BsrMatrix;
use crate::solver::pcg::{Preconditioner, dot, project_in_place};

use super::log_progress;

/// Result of a block generalized symmetric eigenvalue solve.
///
/// Eigenvectors are indexed by mode and are B-normalized. If there are fewer
/// unconstrained degrees of freedom than requested modes, only the available
/// modes are returned.
pub struct LobpcgResult {
    pub eigenvalues: Vec<f64>,
    pub eigenvectors: Vec<Vec<f64>>,
    pub relative_residuals: Vec<f64>,
    pub iterations: usize,
    pub converged: bool,
}

/// Compute the largest `n_modes` eigenpairs of `A x = theta B x`.
///
/// `A` may be indefinite. `B` must be positive definite on the range of the
/// nodal projectors. The callback receives the iteration and the largest
/// relative residual. Non-convergence is reported in the result, rather than
/// as an error.
#[allow(clippy::too_many_arguments)]
pub fn solve(
    a: &BsrMatrix,
    b: &BsrMatrix,
    n_modes: usize,
    projectors: &[[[f64; 3]; 3]],
    preconditioner: &mut dyn Preconditioner,
    tolerance: f64,
    max_iterations: usize,
    progress: &mut dyn FnMut(usize, f64, f64),
) -> Result<LobpcgResult, String> {
    let n = 3 * a.n_nodes();
    if b.n_nodes() != a.n_nodes()
        || projectors.len() != a.n_nodes()
        || !tolerance.is_finite()
        || tolerance <= 0.0
    {
        return Err("Invalid eigensolver input.".to_string());
    }
    let target = n_modes.min(n);
    if target == 0 {
        return Ok(LobpcgResult {
            eigenvalues: Vec::new(),
            eigenvectors: Vec::new(),
            relative_residuals: Vec::new(),
            iterations: 0,
            converged: true,
        });
    }

    let mut state = 0x4d595df4d0f33173_u64;
    let mut initial = Vec::with_capacity(target);
    for _ in 0..target {
        let candidate = deterministic_vector(n, &mut state);
        add_orthonormal(&mut initial, candidate, b, projectors);
    }
    // Coordinate vectors guarantee that random initial dependence cannot make
    // the returned subspace smaller than the unconstrained space.
    for dof in 0..n {
        if initial.len() == target {
            break;
        }
        let mut candidate = vec![0.0; n];
        candidate[dof] = 1.0;
        add_orthonormal(&mut initial, candidate, b, projectors);
    }
    if initial.is_empty() {
        return Ok(LobpcgResult {
            eigenvalues: Vec::new(),
            eigenvectors: Vec::new(),
            relative_residuals: Vec::new(),
            iterations: 0,
            converged: true,
        });
    }

    let ritz = rayleigh_ritz(a, b, &initial, target)?;
    let (mut x, mut eigenvalues) = combine_eigenvectors(&ritz, &initial, 0, b, projectors);
    let mut directions: Vec<Vec<f64>> = Vec::new();
    let mut relative_residuals = vec![f64::INFINITY; x.len()];
    let mut iterations = 0;
    let mut initial_residual = None;

    loop {
        let residuals = residuals(a, b, &x, &eigenvalues, projectors, &mut relative_residuals)?;
        let worst = relative_residuals.iter().copied().fold(0.0, f64::max);
        let initial_residual = *initial_residual.get_or_insert(worst);
        progress(
            iterations,
            worst,
            log_progress(initial_residual, worst, tolerance),
        );
        let converged = relative_residuals.iter().all(|&r| r <= tolerance);
        if converged || iterations == max_iterations {
            return Ok(LobpcgResult {
                eigenvalues,
                eigenvectors: x,
                relative_residuals,
                iterations,
                converged,
            });
        }

        let mut basis = x.clone();
        for residual in &residuals {
            let mut w = vec![0.0; n];
            preconditioner.apply(residual, &mut w);
            project_in_place(&mut w, projectors);
            if !add_orthonormal(&mut basis, w, b, projectors) {
                // A non-singular or unusual user preconditioner can map a
                // residual back into X. The raw residual retains LOBPCG's
                // residual expansion in that case.
                add_orthonormal(&mut basis, residual.clone(), b, projectors);
            }
        }
        for direction in &directions {
            add_orthonormal(&mut basis, direction.clone(), b, projectors);
        }
        if basis.len() == x.len() {
            // Numerically dependent residual blocks must not poison the next
            // Rayleigh-Ritz factorization. Restart those directions instead.
            for _ in 0..target {
                add_orthonormal(
                    &mut basis,
                    deterministic_vector(n, &mut state),
                    b,
                    projectors,
                );
            }
        }

        let next = rayleigh_ritz(a, b, &basis, target)?;
        let (next_x, next_values) = combine_eigenvectors(&next, &basis, 0, b, projectors);
        let (next_directions, _) = combine_eigenvectors(&next, &basis, x.len(), b, projectors);
        x = next_x;
        eigenvalues = next_values;
        directions = next_directions;
        relative_residuals.resize(x.len(), f64::INFINITY);
        iterations += 1;
    }
}

struct Ritz {
    values: Vec<f64>,
    coefficients: Vec<Vec<f64>>,
}

fn rayleigh_ritz(
    a: &BsrMatrix,
    b: &BsrMatrix,
    basis: &[Vec<f64>],
    n_modes: usize,
) -> Result<Ritz, String> {
    let k = basis.len();
    let ab: Vec<_> = basis.iter().map(|v| a.mat_vec(v)).collect();
    let bb: Vec<_> = basis.iter().map(|v| b.mat_vec(v)).collect();
    let mut small_a = vec![vec![0.0; k]; k];
    let mut small_b = vec![vec![0.0; k]; k];
    for i in 0..k {
        for j in 0..k {
            small_a[i][j] = 0.5 * (dot(&basis[i], &ab[j]) + dot(&basis[j], &ab[i]));
            small_b[i][j] = 0.5 * (dot(&basis[i], &bb[j]) + dot(&basis[j], &bb[i]));
        }
    }
    let (values, z, l) = generalized_eigen(small_a, small_b)?;
    let count = n_modes.min(k);
    let mut coefficients = vec![vec![0.0; count]; k];
    for column in 0..count {
        for i in (0..k).rev() {
            let mut value = z[i][column];
            for j in i + 1..k {
                value -= l[j][i] * coefficients[j][column];
            }
            coefficients[i][column] = value / l[i][i];
        }
    }
    Ok(Ritz {
        values: values[..count].to_vec(),
        coefficients,
    })
}

/// Form Ritz vectors, optionally omitting the X rows to form the next P block.
fn combine_eigenvectors(
    ritz: &Ritz,
    basis: &[Vec<f64>],
    first_row: usize,
    b: &BsrMatrix,
    projectors: &[[[f64; 3]; 3]],
) -> (Vec<Vec<f64>>, Vec<f64>) {
    let n = basis[0].len();
    let count = ritz.values.len();
    let mut vectors = Vec::with_capacity(count);
    let mut values = Vec::with_capacity(count);
    for mode in 0..count {
        let mut candidate = vec![0.0; n];
        for row in first_row..basis.len() {
            for i in 0..n {
                candidate[i] += ritz.coefficients[row][mode] * basis[row][i];
            }
        }
        project_in_place(&mut candidate, projectors);
        if add_orthonormal(&mut vectors, candidate, b, projectors) {
            values.push(ritz.values[mode]);
        }
    }
    (vectors, values)
}

fn add_orthonormal(
    basis: &mut Vec<Vec<f64>>,
    mut candidate: Vec<f64>,
    b: &BsrMatrix,
    projectors: &[[[f64; 3]; 3]],
) -> bool {
    project_in_place(&mut candidate, projectors);
    let initial_norm = dot(&candidate, &b.mat_vec(&candidate));
    if !initial_norm.is_finite() || initial_norm <= 0.0 {
        return false;
    }
    // Two modified Gram-Schmidt passes are inexpensive for these small blocks
    // and avoid dependence when P is nearly in span(X, W).
    for _ in 0..2 {
        for v in basis.iter() {
            let coefficient = dot(&candidate, &b.mat_vec(v));
            for i in 0..candidate.len() {
                candidate[i] -= coefficient * v[i];
            }
        }
        project_in_place(&mut candidate, projectors);
    }
    let norm = dot(&candidate, &b.mat_vec(&candidate));
    if !norm.is_finite() || norm <= initial_norm * 1e-24 || norm <= 0.0 {
        return false;
    }
    let scale = 1.0 / norm.sqrt();
    for value in &mut candidate {
        *value *= scale;
    }
    project_in_place(&mut candidate, projectors);
    basis.push(candidate);
    true
}

fn residuals(
    a: &BsrMatrix,
    b: &BsrMatrix,
    x: &[Vec<f64>],
    eigenvalues: &[f64],
    projectors: &[[[f64; 3]; 3]],
    relative: &mut [f64],
) -> Result<Vec<Vec<f64>>, String> {
    let mut result = Vec::with_capacity(x.len());
    for mode in 0..x.len() {
        let ax = a.mat_vec(&x[mode]);
        let bx = b.mat_vec(&x[mode]);
        let mut residual: Vec<_> = ax
            .iter()
            .zip(&bx)
            .map(|(&ax, &bx)| ax - eigenvalues[mode] * bx)
            .collect();
        project_in_place(&mut residual, projectors);
        let scale = dot(&ax, &ax).sqrt() + eigenvalues[mode].abs() * dot(&bx, &bx).sqrt();
        relative[mode] = dot(&residual, &residual).sqrt() / scale.max(f64::MIN_POSITIVE);
        if !relative[mode].is_finite() {
            return Err("Non-finite eigensolver residual.".to_string());
        }
        result.push(residual);
    }
    Ok(result)
}

fn deterministic_vector(n: usize, state: &mut u64) -> Vec<f64> {
    (0..n)
        .map(|_| {
            *state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (*state >> 11) as f64 / (1_u64 << 53) as f64 - 0.5
        })
        .collect()
}

type DenseEigen = (Vec<f64>, Vec<Vec<f64>>, Vec<Vec<f64>>);

/// Cholesky reduction to a standard symmetric problem, then Jacobi rotations.
fn generalized_eigen(a: Vec<Vec<f64>>, b: Vec<Vec<f64>>) -> Result<DenseEigen, String> {
    let n = a.len();
    let mut l = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let mut value = b[i][j];
            for k in 0..j {
                value -= l[i][k] * l[j][k];
            }
            if i == j {
                if !value.is_finite() || value <= 0.0 {
                    return Err("B is not positive definite on the trial subspace.".to_string());
                }
                l[i][j] = value.sqrt();
            } else {
                l[i][j] = value / l[j][j];
            }
        }
    }

    // y = L^-1 A, c = y L^-T.
    let mut y = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..n {
            let mut value = a[i][j];
            for k in 0..i {
                value -= l[i][k] * y[k][j];
            }
            y[i][j] = value / l[i][i];
        }
    }
    let mut c = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..n {
            let mut value = y[i][j];
            for k in 0..j {
                value -= c[i][k] * l[j][k];
            }
            c[i][j] = value / l[j][j];
        }
    }
    for i in 0..n {
        for j in 0..i {
            c[i][j] = 0.5 * (c[i][j] + c[j][i]);
            c[j][i] = c[i][j];
        }
    }

    let mut vectors = vec![vec![0.0; n]; n];
    for (i, row) in vectors.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    let scale = (0..n).map(|i| c[i][i].abs()).fold(0.0, f64::max);
    for _ in 0..(50 * n * n).max(1) {
        let mut p = 0;
        let mut q = 0;
        let mut largest = 0.0;
        for (i, row) in c.iter().enumerate() {
            for (j, &value) in row.iter().enumerate().skip(i + 1) {
                if value.abs() > largest {
                    largest = value.abs();
                    p = i;
                    q = j;
                }
            }
        }
        if largest <= 1e-15 * scale || largest == 0.0 {
            break;
        }
        let apq = c[p][q];
        let tau = (c[q][q] - c[p][p]) / (2.0 * apq);
        let t = if tau >= 0.0 { 1.0 } else { -1.0 } / (tau.abs() + (1.0 + tau * tau).sqrt());
        let cosine = 1.0 / (1.0 + t * t).sqrt();
        let sine = t * cosine;
        for k in 0..n {
            if k != p && k != q {
                let akp = c[k][p];
                let akq = c[k][q];
                c[k][p] = cosine * akp - sine * akq;
                c[p][k] = c[k][p];
                c[k][q] = sine * akp + cosine * akq;
                c[q][k] = c[k][q];
            }
        }
        c[p][p] -= t * apq;
        c[q][q] += t * apq;
        c[p][q] = 0.0;
        c[q][p] = 0.0;
        for row in &mut vectors {
            let vp = row[p];
            let vq = row[q];
            row[p] = cosine * vp - sine * vq;
            row[q] = sine * vp + cosine * vq;
        }
    }

    let mut order: Vec<_> = (0..n).collect();
    order.sort_by(|&i, &j| c[j][j].total_cmp(&c[i][i]));
    let values = order.iter().map(|&i| c[i][i]).collect();
    let sorted = (0..n)
        .map(|i| order.iter().map(|&j| vectors[i][j]).collect())
        .collect();
    Ok((values, sorted, l))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::pcg::BlockJacobi;

    const IDENTITY: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn bsr(dense: [[f64; 6]; 6]) -> BsrMatrix {
        let mut values = vec![[[0.0; 3]; 3]; 4];
        for (block, value) in values.iter_mut().enumerate() {
            let row = block / 2;
            let column = block % 2;
            for i in 0..3 {
                for j in 0..3 {
                    value[i][j] = dense[3 * row + i][3 * column + j];
                }
            }
        }
        BsrMatrix {
            n: 2,
            row_offsets: vec![0, 2, 4],
            columns: vec![0, 1, 0, 1],
            values,
        }
    }

    // Independent dense generalized solve: a locally implemented Cholesky
    // transform followed by cyclic Jacobi sweeps, without production helpers.
    fn reference_eigenvalues(mut a: [[f64; 6]; 6], b: [[f64; 6]; 6]) -> Vec<f64> {
        let mut l = [[0.0; 6]; 6];
        for i in 0..6 {
            for j in 0..=i {
                let mut value = b[i][j];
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
        let mut y = [[0.0; 6]; 6];
        for i in 0..6 {
            for j in 0..6 {
                let mut value = a[i][j];
                for k in 0..i {
                    value -= l[i][k] * y[k][j];
                }
                y[i][j] = value / l[i][i];
            }
        }
        for j in 0..6 {
            for i in 0..6 {
                let mut value = y[i][j];
                for k in 0..j {
                    value -= l[j][k] * a[i][k];
                }
                a[i][j] = value / l[j][j];
            }
        }
        for i in 0..6 {
            for j in 0..i {
                a[i][j] = 0.5 * (a[i][j] + a[j][i]);
                a[j][i] = a[i][j];
            }
        }
        for _ in 0..100 {
            for p in 0..5 {
                for q in p + 1..6 {
                    if a[p][q].abs() < 1e-15 {
                        continue;
                    }
                    let tau = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                    let t = tau.signum() / (tau.abs() + tau.hypot(1.0));
                    let c = 1.0 / (1.0 + t * t).sqrt();
                    let s = t * c;
                    let app = a[p][p];
                    let aqq = a[q][q];
                    let apq = a[p][q];
                    a[p][p] = c * c * app - 2.0 * s * c * apq + s * s * aqq;
                    a[q][q] = s * s * app + 2.0 * s * c * apq + c * c * aqq;
                    a[p][q] = 0.0;
                    a[q][p] = 0.0;
                    for k in 0..6 {
                        if k != p && k != q {
                            let akp = c * a[k][p] - s * a[k][q];
                            let akq = s * a[k][p] + c * a[k][q];
                            a[k][p] = akp;
                            a[p][k] = akp;
                            a[k][q] = akq;
                            a[q][k] = akq;
                        }
                    }
                }
            }
        }
        let mut values: Vec<_> = (0..6).map(|i| a[i][i]).collect();
        values.sort_by(|a, b| b.total_cmp(a));
        values
    }

    #[test]
    fn three_largest_match_dense_generalized_jacobi() {
        let a = bsr([
            [4.0, 0.2, 0.0, -3.5, 0.4, 0.1],
            [0.2, 3.0, 0.1, 0.3, 1.2, -0.2],
            [0.0, 0.1, 2.0, -0.1, 0.2, 0.8],
            [-3.5, 0.3, -0.1, 3.0, 0.1, 0.0],
            [0.4, 1.2, 0.2, 0.1, 2.5, 0.2],
            [0.1, -0.2, 0.8, 0.0, 0.2, 2.0],
        ]);
        let b = bsr([
            [2.0, 0.2, 0.0, 0.1, 0.0, 0.0],
            [0.2, 1.8, 0.1, 0.0, 0.1, 0.0],
            [0.0, 0.1, 1.6, 0.0, 0.0, 0.1],
            [0.1, 0.0, 0.0, 2.2, 0.2, 0.0],
            [0.0, 0.1, 0.0, 0.2, 2.1, 0.1],
            [0.0, 0.0, 0.1, 0.0, 0.1, 1.9],
        ]);
        let dense_a = [
            [4.0, 0.2, 0.0, -3.5, 0.4, 0.1],
            [0.2, 3.0, 0.1, 0.3, 1.2, -0.2],
            [0.0, 0.1, 2.0, -0.1, 0.2, 0.8],
            [-3.5, 0.3, -0.1, 3.0, 0.1, 0.0],
            [0.4, 1.2, 0.2, 0.1, 2.5, 0.2],
            [0.1, -0.2, 0.8, 0.0, 0.2, 2.0],
        ];
        let dense_b = [
            [2.0, 0.2, 0.0, 0.1, 0.0, 0.0],
            [0.2, 1.8, 0.1, 0.0, 0.1, 0.0],
            [0.0, 0.1, 1.6, 0.0, 0.0, 0.1],
            [0.1, 0.0, 0.0, 2.2, 0.2, 0.0],
            [0.0, 0.1, 0.0, 0.2, 2.1, 0.1],
            [0.0, 0.0, 0.1, 0.0, 0.1, 1.9],
        ];
        let expected = reference_eigenvalues(dense_a, dense_b);
        let projectors = [IDENTITY; 2];
        let mut preconditioner = BlockJacobi::new(&a, &projectors).unwrap();
        let result = solve(
            &a,
            &b,
            3,
            &projectors,
            &mut preconditioner,
            1e-10,
            200,
            &mut |_, _, _| {},
        )
        .unwrap();
        assert!(result.converged, "{:?}", result.relative_residuals);
        assert_eq!(result.eigenvalues.len(), 3);
        for (actual, expected) in result.eigenvalues.iter().zip(expected) {
            assert!((actual - expected).abs() < 1e-8, "{actual} != {expected}");
        }
    }
}
