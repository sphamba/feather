use crate::fem::assembly::BsrMatrix;
use crate::fem::element::inv3;

pub(crate) const MOVEMENT_ERROR: &str = "The part can move. Add a support.";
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

pub(crate) fn project_in_place(x: &mut [f64], projectors: &[[[f64; 3]; 3]]) {
    for (node, projector) in projectors.iter().enumerate() {
        let local = [x[3 * node], x[3 * node + 1], x[3 * node + 2]];
        for row in 0..3 {
            let mut value = 0.0;
            for column in 0..3 {
                value += projector[row][column] * local[column];
            }
            x[3 * node + row] = value;
        }
    }
}

pub(crate) fn dot(x: &[f64], y: &[f64]) -> f64 {
    crate::par::map_reduce(
        x.len().min(y.len()),
        4096,
        |range| range.map(|i| x[i] * y[i]).sum(),
        |a, b| a + b,
    )
    .unwrap_or(0.0)
}

pub trait Preconditioner {
    fn apply(&mut self, r: &[f64], z: &mut [f64]);
}

pub struct BlockJacobi {
    projectors: Vec<[[f64; 3]; 3]>,
    inverses: Vec<[[f64; 3]; 3]>,
}

impl BlockJacobi {
    pub fn new(matrix: &BsrMatrix, projectors: &[[[f64; 3]; 3]]) -> Result<Self, String> {
        if projectors.len() != matrix.n_nodes() {
            return Err("Invalid solver input dimensions.".to_string());
        }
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
        Ok(Self {
            projectors: projectors.to_vec(),
            inverses,
        })
    }
}

impl Preconditioner for BlockJacobi {
    fn apply(&mut self, r: &[f64], z: &mut [f64]) {
        z.fill(0.0);
        for node in 0..self.projectors.len() {
            let mut local = [0.0; 3];
            for row in 0..3 {
                for column in 0..3 {
                    local[row] += self.inverses[node][row][column] * r[3 * node + column];
                }
            }
            for row in 0..3 {
                for column in 0..3 {
                    z[3 * node + row] += self.projectors[node][row][column] * local[column];
                }
            }
        }
    }
}

/// Projected flexible CG, from docs/fem_linear.md sections 9 and 17.2.
pub fn solve(
    matrix: &BsrMatrix,
    f: &[f64],
    projectors: &[[[f64; 3]; 3]],
    preconditioner: &mut dyn Preconditioner,
    progress: &mut dyn FnMut(usize, f64),
) -> Result<Vec<f64>, String> {
    solve_from(matrix, f, projectors, &[], preconditioner, progress)
}

pub fn solve_from(
    matrix: &BsrMatrix,
    f: &[f64],
    projectors: &[[[f64; 3]; 3]],
    initial: &[f64],
    preconditioner: &mut dyn Preconditioner,
    progress: &mut dyn FnMut(usize, f64),
) -> Result<Vec<f64>, String> {
    solve_from_with_tolerance(
        matrix,
        f,
        projectors,
        initial,
        1e-4,
        preconditioner,
        progress,
    )
}

pub fn solve_from_with_tolerance(
    matrix: &BsrMatrix,
    f: &[f64],
    projectors: &[[[f64; 3]; 3]],
    initial: &[f64],
    tolerance: f64,
    preconditioner: &mut dyn Preconditioner,
    progress: &mut dyn FnMut(usize, f64),
) -> Result<Vec<f64>, String> {
    let n_dof = 3 * matrix.n_nodes();
    if f.len() != n_dof
        || projectors.len() != matrix.n_nodes()
        || (!initial.is_empty() && initial.len() != n_dof)
    {
        return Err("Invalid solver input dimensions.".to_string());
    }

    let b = project(f, projectors);
    let b_norm = dot(&b, &b).sqrt();
    let mut u = if initial.is_empty() {
        vec![0.0; n_dof]
    } else {
        project(initial, projectors)
    };
    if b_norm == 0.0 {
        return Ok(u);
    }

    let mut residual = b;
    if !initial.is_empty() {
        let matrix_u = matrix.mat_vec(&u);
        for (value, matrix_u) in residual.iter_mut().zip(matrix_u) {
            *value -= matrix_u;
        }
        project_in_place(&mut residual, projectors);
        let relative_residual = dot(&residual, &residual).sqrt() / b_norm;
        if relative_residual < tolerance {
            progress(0, relative_residual);
            return Ok(u);
        }
    }
    let mut old_residual = vec![0.0; n_dof];
    let mut z = vec![0.0; n_dof];
    preconditioner.apply(&residual, &mut z);
    let mut direction = z.clone();
    let mut matrix_direction = vec![0.0; n_dof];
    let mut rz = dot(&residual, &z);
    let max_iterations = (2 * n_dof).max(1000);

    for iteration in 1..=max_iterations {
        matrix.mat_vec_into(&direction, &mut matrix_direction);
        let curvature = dot(&direction, &matrix_direction);
        if curvature <= 0.0 {
            return Err(MOVEMENT_ERROR.to_string());
        }
        if !curvature.is_finite() || rz <= 0.0 || !rz.is_finite() {
            return Err(CONVERGENCE_ERROR.to_string());
        }

        let alpha = rz / curvature;
        old_residual.copy_from_slice(&residual);
        for i in 0..n_dof {
            u[i] += alpha * direction[i];
            residual[i] -= alpha * matrix_direction[i];
        }
        project_in_place(&mut residual, projectors);
        let relative_residual = dot(&residual, &residual).sqrt() / b_norm;
        if relative_residual < tolerance {
            progress(iteration, relative_residual);
            return Ok(project(&u, projectors));
        }
        if iteration % 10 == 0 {
            progress(iteration, relative_residual);
        }
        if !relative_residual.is_finite() {
            return Err(CONVERGENCE_ERROR.to_string());
        }

        preconditioner.apply(&residual, &mut z);
        let next_rz = dot(&residual, &z);
        let beta = z
            .iter()
            .zip(&residual)
            .zip(&old_residual)
            .map(|((&z, &r), &old_r)| z * (r - old_r))
            .sum::<f64>()
            / rz;
        for i in 0..n_dof {
            direction[i] = z[i] + beta * direction[i];
        }
        rz = next_rz;
    }

    Err(CONVERGENCE_ERROR.to_string())
}

fn dense_solve(
    matrix: &BsrMatrix,
    f: &[f64],
    projectors: &[[[f64; 3]; 3]],
) -> Result<Vec<f64>, String> {
    let n = 3 * matrix.n_nodes();
    let mut a = vec![0.0; n * n];
    for row in 0..matrix.n_nodes() {
        for block in matrix.row_offsets[row]..matrix.row_offsets[row + 1] {
            let column = matrix.columns[block];
            let stiffness = matrix.values[block];
            for i in 0..3 {
                for j in 0..3 {
                    let mut value = 0.0;
                    for k in 0..3 {
                        for l in 0..3 {
                            value +=
                                projectors[row][i][k] * stiffness[k][l] * projectors[column][l][j];
                        }
                    }
                    a[n * (3 * row + i) + 3 * column + j] = value;
                }
            }
        }
        for i in 0..3 {
            for j in 0..3 {
                a[n * (3 * row + i) + 3 * row + j] +=
                    usize::from(i == j) as f64 - projectors[row][i][j];
            }
        }
    }
    let mut b = project(f, projectors);
    for column in 0..n {
        let pivot = (column..n)
            .max_by(|&row, &other| {
                a[n * row + column]
                    .abs()
                    .total_cmp(&a[n * other + column].abs())
            })
            .unwrap();
        if a[n * pivot + column].abs() <= f64::EPSILON {
            return Err(MOVEMENT_ERROR.to_string());
        }
        if pivot != column {
            for j in 0..n {
                a.swap(n * column + j, n * pivot + j);
            }
            b.swap(column, pivot);
        }
        for row in column + 1..n {
            let factor = a[n * row + column] / a[n * column + column];
            a[n * row + column] = 0.0;
            for j in column + 1..n {
                a[n * row + j] -= factor * a[n * column + j];
            }
            b[row] -= factor * b[column];
        }
    }
    let mut u = vec![0.0; n];
    for row in (0..n).rev() {
        let mut value = b[row];
        for column in row + 1..n {
            value -= a[n * row + column] * u[column];
        }
        u[row] = value / a[n * row + row];
    }
    Ok(project(&u, projectors))
}

/// GMRES, or dense LU for small nonsymmetric follower-pressure systems.
pub fn solve_nonsymmetric_with_tolerance(
    matrix: &BsrMatrix,
    f: &[f64],
    projectors: &[[[f64; 3]; 3]],
    tolerance: f64,
    preconditioner: &mut dyn Preconditioner,
    progress: &mut dyn FnMut(usize, f64),
) -> Result<Vec<f64>, String> {
    const RESTART: usize = 30;
    let n_dof = 3 * matrix.n_nodes();
    if f.len() != n_dof || projectors.len() != matrix.n_nodes() {
        return Err("Invalid solver input dimensions.".to_string());
    }
    if n_dof <= 2500 {
        return dense_solve(matrix, f, projectors);
    }
    let rhs = project(f, projectors);
    let b_norm = dot(&rhs, &rhs).sqrt();
    let mut u = vec![0.0; n_dof];
    if b_norm == 0.0 {
        return Ok(u);
    }
    let mut basis = vec![0.0; (RESTART + 1) * n_dof];
    let mut directions = vec![0.0; RESTART * n_dof];
    let mut hessenberg = vec![0.0; RESTART * (RESTART + 1)];
    let mut cosines = [0.0; RESTART];
    let mut sines = [0.0; RESTART];
    let mut transformed = [0.0; RESTART + 1];
    let mut coefficients = [0.0; RESTART];
    let mut work = vec![0.0; n_dof];
    let mut preconditioned = vec![0.0; n_dof];
    let max_iterations = (2 * n_dof).max(10_000);
    let mut total_iterations = 0;
    while total_iterations < max_iterations {
        let matrix_u = matrix.mat_vec(&u);
        for i in 0..n_dof {
            work[i] = rhs[i] - matrix_u[i];
        }
        project_in_place(&mut work, projectors);
        let beta = dot(&work, &work).sqrt();
        if beta / b_norm < tolerance {
            progress(total_iterations, beta / b_norm);
            return Ok(u);
        }
        basis[..n_dof].copy_from_slice(&work);
        for value in &mut basis[..n_dof] {
            *value /= beta;
        }
        transformed.fill(0.0);
        transformed[0] = beta;
        for column in 0..RESTART {
            if total_iterations == max_iterations {
                break;
            }
            total_iterations += 1;
            let vector = &basis[column * n_dof..(column + 1) * n_dof];
            preconditioner.apply(vector, &mut preconditioned);
            directions[column * n_dof..(column + 1) * n_dof].copy_from_slice(&preconditioned);
            matrix.mat_vec_into(&preconditioned, &mut work);
            project_in_place(&mut work, projectors);
            for row in 0..=column {
                let h = dot(&work, &basis[row * n_dof..(row + 1) * n_dof]);
                hessenberg[row * RESTART + column] = h;
                for i in 0..n_dof {
                    work[i] -= h * basis[row * n_dof + i];
                }
            }
            let next = dot(&work, &work).sqrt();
            hessenberg[(column + 1) * RESTART + column] = next;
            if next > 0.0 {
                let next_basis = &mut basis[(column + 1) * n_dof..(column + 2) * n_dof];
                for i in 0..n_dof {
                    next_basis[i] = work[i] / next;
                }
            }
            for row in 0..column {
                let a = hessenberg[row * RESTART + column];
                let b = hessenberg[(row + 1) * RESTART + column];
                hessenberg[row * RESTART + column] = cosines[row] * a + sines[row] * b;
                hessenberg[(row + 1) * RESTART + column] = -sines[row] * a + cosines[row] * b;
            }
            let diagonal = hessenberg[column * RESTART + column];
            let norm = (diagonal * diagonal + next * next).sqrt();
            if norm == 0.0 || !norm.is_finite() {
                return Err(CONVERGENCE_ERROR.to_string());
            }
            cosines[column] = diagonal / norm;
            sines[column] = next / norm;
            hessenberg[column * RESTART + column] = norm;
            hessenberg[(column + 1) * RESTART + column] = 0.0;
            transformed[column + 1] = -sines[column] * transformed[column];
            transformed[column] *= cosines[column];
            let relative_residual = transformed[column + 1].abs() / b_norm;
            if total_iterations % 10 == 0 {
                progress(total_iterations, relative_residual);
            }
            if !relative_residual.is_finite() {
                return Err(CONVERGENCE_ERROR.to_string());
            }
            if relative_residual < tolerance || column + 1 == RESTART {
                for row in (0..=column).rev() {
                    let mut value = transformed[row];
                    for upper in row + 1..=column {
                        value -= hessenberg[row * RESTART + upper] * coefficients[upper];
                    }
                    coefficients[row] = value / hessenberg[row * RESTART + row];
                }
                for row in 0..=column {
                    for i in 0..n_dof {
                        u[i] += coefficients[row] * directions[row * n_dof + i];
                    }
                }
                if relative_residual < tolerance {
                    progress(total_iterations, relative_residual);
                    return Ok(project(&u, projectors));
                }
                break;
            }
        }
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
    fn deterministic_dot_across_thread_counts() {
        let mut state = 7_u64;
        let x: Vec<_> = (0..1_000_000)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as f64 / u64::MAX as f64 - 0.5
            })
            .collect();
        let y: Vec<_> = x.iter().rev().copied().collect();
        #[cfg(feature = "threads")]
        {
            let one = rayon::ThreadPoolBuilder::new()
                .num_threads(1)
                .build()
                .unwrap();
            let eight = rayon::ThreadPoolBuilder::new()
                .num_threads(8)
                .build()
                .unwrap();
            assert_eq!(one.install(|| dot(&x, &y)), eight.install(|| dot(&x, &y)));
        }
        #[cfg(not(feature = "threads"))]
        {
            let expected = x
                .chunks(4096)
                .zip(y.chunks(4096))
                .map(|(x, y)| x.iter().zip(y).map(|(&a, &b)| a * b).sum())
                .reduce(|a: f64, b| a + b)
                .unwrap();
            assert_eq!(dot(&x, &y), expected);
        }
    }

    #[test]
    #[ignore]
    fn release_dot_benchmark() {
        use std::hint::black_box;
        use std::time::Instant;

        let x = vec![1.000_000_1; 8_000_000];
        let y = vec![0.999_999_9; 8_000_000];
        #[cfg(feature = "threads")]
        for threads in [1, 4] {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap();
            pool.install(|| black_box(dot(&x, &y)));
            let start = Instant::now();
            let mut sum = 0.0;
            for _ in 0..24 {
                sum += black_box(dot(black_box(&x), black_box(&y)));
            }
            println!("dot, {threads} threads: {:?}, sum={sum}", start.elapsed());
        }
        #[cfg(not(feature = "threads"))]
        {
            black_box(dot(&x, &y));
            let start = Instant::now();
            let mut sum = 0.0;
            for _ in 0..24 {
                sum += black_box(dot(black_box(&x), black_box(&y)));
            }
            println!("dot, serial: {:?}, sum={sum}", start.elapsed());
        }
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
        let matrix = test_matrix();
        let projectors = [IDENTITY; 2];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let mut progress = |_, _| {};
        let actual = solve(&matrix, &f, &projectors, &mut preconditioner, &mut progress).unwrap();
        for (actual, expected) in actual.iter().zip(expected) {
            assert!((actual - expected).abs() < 3e-4);
        }
    }

    #[test]
    fn nonsymmetric_solver_matches_dense_cholesky_on_spd_matrix() {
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
        let matrix = test_matrix();
        let projectors = [IDENTITY; 2];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let actual = solve_nonsymmetric_with_tolerance(
            &matrix,
            &f,
            &projectors,
            1e-10,
            &mut preconditioner,
            &mut |_, _| {},
        )
        .unwrap();
        for (actual, expected) in actual.iter().zip(expected) {
            assert!(actual - expected < 1e-9, "{actual} != {expected}");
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
        let matrix = test_matrix();
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let u = solve(&matrix, &f, &projectors, &mut preconditioner, &mut progress).unwrap();
        let blocked_u = solve(
            &matrix,
            &blocked_f,
            &projectors,
            &mut preconditioner,
            &mut progress,
        )
        .unwrap();
        assert_eq!(u[0], 0.0);
        for (a, b) in u.iter().zip(blocked_u) {
            assert!((a - b).abs() < 2e-9);
        }
    }

    #[test]
    fn warm_start_uses_the_supplied_solution() {
        let matrix = test_matrix();
        let projectors = [IDENTITY; 2];
        let f = [1.0, -2.0, 0.5, 3.0, 0.25, -1.5];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let initial = solve(
            &matrix,
            &f,
            &projectors,
            &mut preconditioner,
            &mut |_, _| {},
        )
        .unwrap();
        let mut iterations = Vec::new();
        let u = solve_from(
            &matrix,
            &f,
            &projectors,
            &initial,
            &mut preconditioner,
            &mut |iteration, _| iterations.push(iteration),
        )
        .unwrap();
        assert_eq!(iterations, [0]);
        for (actual, expected) in u.iter().zip(initial) {
            assert!((actual - expected).abs() < 1e-12);
        }
    }

    #[test]
    fn custom_tolerance_accepts_warm_start() {
        let matrix = test_matrix();
        let projectors = [IDENTITY; 2];
        let f = [1.0, -2.0, 0.5, 3.0, 0.25, -1.5];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let mut initial = solve(
            &matrix,
            &f,
            &projectors,
            &mut preconditioner,
            &mut |_, _| {},
        )
        .unwrap();
        for value in &mut initial {
            *value += 0.001;
        }
        let matrix_initial = matrix.mat_vec(&initial);
        let residual: Vec<_> = f
            .iter()
            .zip(matrix_initial)
            .map(|(&f, matrix_initial)| f - matrix_initial)
            .collect();
        let relative_residual = dot(&residual, &residual).sqrt() / dot(&f, &f).sqrt();
        assert!(relative_residual > 1e-4 && relative_residual < 0.1);

        let mut iterations = Vec::new();
        let u = solve_from_with_tolerance(
            &matrix,
            &f,
            &projectors,
            &initial,
            0.1,
            &mut preconditioner,
            &mut |iteration, _| iterations.push(iteration),
        )
        .unwrap();
        assert_eq!(iterations, [0]);
        assert_eq!(u, initial);
    }

    #[test]
    fn zero_projected_rhs_returns_zero_without_progress() {
        let mut progress = |_, _| panic!("zero right-hand side needs no iteration");
        let matrix = test_matrix();
        let projectors = [[[0.0; 3]; 3]; 2];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let u = solve(
            &matrix,
            &[100.0; 6],
            &projectors,
            &mut preconditioner,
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
        let projectors = [IDENTITY; 2];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let mut progress = |_, _| {};
        assert_eq!(
            solve(&matrix, &f, &projectors, &mut preconditioner, &mut progress),
            Err(MOVEMENT_ERROR.to_string())
        );
    }
}
