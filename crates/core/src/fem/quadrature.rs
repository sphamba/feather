const A: f64 = 0.138196601125010515179541316563436;
const B: f64 = 0.585410196624968454461376050309691;

pub const TET10_POINTS: [[f64; 3]; 4] = [[A, A, A], [B, A, A], [A, B, A], [A, A, B]];
pub const TET10_WEIGHTS: [f64; 4] = [1.0 / 24.0; 4];

pub const TRI6_POINTS: [[f64; 2]; 3] = [
    [1.0 / 6.0, 1.0 / 6.0],
    [2.0 / 3.0, 1.0 / 6.0],
    [1.0 / 6.0, 2.0 / 3.0],
];
pub const TRI6_WEIGHTS: [f64; 3] = [1.0 / 6.0; 3];

const GAUSS: f64 = 0.774596669241483377035853079956;
const GAUSS_3: [f64; 3] = [-GAUSS, 0.0, GAUSS];
const GAUSS_3_WEIGHTS: [f64; 3] = [5.0 / 9.0, 8.0 / 9.0, 5.0 / 9.0];
const GAUSS_4_A: f64 = 0.339981043584856264802665759103;
const GAUSS_4_B: f64 = 0.861136311594052575223946488893;
const GAUSS_4: [f64; 4] = [-GAUSS_4_B, -GAUSS_4_A, GAUSS_4_A, GAUSS_4_B];
const GAUSS_4_WEIGHTS: [f64; 4] = [
    0.347_854_845_137_453_85,
    0.652_145_154_862_546_1,
    0.652_145_154_862_546_1,
    0.347_854_845_137_453_85,
];
const fn quad8_quadrature() -> ([[f64; 2]; 9], [f64; 9]) {
    let mut points = [[0.0; 2]; 9];
    let mut weights = [0.0; 9];
    let mut k = 0;
    while k < 9 {
        points[k] = [GAUSS_3[k % 3], GAUSS_3[k / 3]];
        weights[k] = GAUSS_3_WEIGHTS[k % 3] * GAUSS_3_WEIGHTS[k / 3];
        k += 1;
    }
    (points, weights)
}
const QUAD8_QUADRATURE: ([[f64; 2]; 9], [f64; 9]) = quad8_quadrature();
/// The 3 x 3 Gauss rule on the square `[-1, 1]²`.
pub const QUAD8_POINTS: [[f64; 2]; 9] = QUAD8_QUADRATURE.0;
pub const QUAD8_WEIGHTS: [f64; 9] = QUAD8_QUADRATURE.1;

/// The quadrature points and weights of a TRI6 face (6 nodes) or a QUAD8 face (8 nodes).
pub fn face_quadrature(nodes: usize) -> (&'static [[f64; 2]], &'static [f64]) {
    if nodes == 8 {
        (&QUAD8_POINTS, &QUAD8_WEIGHTS)
    } else {
        (&TRI6_POINTS, &TRI6_WEIGHTS)
    }
}

/// The quadrature of a TRI6 or QUAD8 face that integrates the products of 2 shape functions
/// exactly on a flat face.
pub fn face_mass_quadrature(nodes: usize) -> (&'static [[f64; 2]], &'static [f64]) {
    if nodes == 8 {
        (&QUAD8_POINTS, &QUAD8_WEIGHTS)
    } else {
        (&TRI6_MASS_POINTS, &TRI6_MASS_WEIGHTS)
    }
}

pub const PENTA15_POINTS: [[f64; 3]; 9] = [
    [1.0 / 6.0, 1.0 / 6.0, -GAUSS],
    [2.0 / 3.0, 1.0 / 6.0, -GAUSS],
    [1.0 / 6.0, 2.0 / 3.0, -GAUSS],
    [1.0 / 6.0, 1.0 / 6.0, 0.0],
    [2.0 / 3.0, 1.0 / 6.0, 0.0],
    [1.0 / 6.0, 2.0 / 3.0, 0.0],
    [1.0 / 6.0, 1.0 / 6.0, GAUSS],
    [2.0 / 3.0, 1.0 / 6.0, GAUSS],
    [1.0 / 6.0, 2.0 / 3.0, GAUSS],
];
pub const PENTA15_WEIGHTS: [f64; 9] = [
    5.0 / 54.0,
    5.0 / 54.0,
    5.0 / 54.0,
    4.0 / 27.0,
    4.0 / 27.0,
    4.0 / 27.0,
    5.0 / 54.0,
    5.0 / 54.0,
    5.0 / 54.0,
];

const fn tet10_mass_quadrature() -> ([[f64; 3]; 36], [f64; 36]) {
    let mut points = [[0.0; 3]; 36];
    let mut weights = [0.0; 36];
    let mut k = 0;
    while k < 4 {
        let w = (1.0 + GAUSS_4[k]) / 2.0;
        let mut j = 0;
        while j < 3 {
            let v = (1.0 + GAUSS_3[j]) / 2.0;
            let mut i = 0;
            while i < 3 {
                let u = (1.0 + GAUSS_3[i]) / 2.0;
                let point = 9 * k + 3 * j + i;
                points[point] = [u * (1.0 - v) * (1.0 - w), v * (1.0 - w), w];
                weights[point] = GAUSS_3_WEIGHTS[i] * GAUSS_3_WEIGHTS[j] * GAUSS_4_WEIGHTS[k] / 8.0
                    * (1.0 - v)
                    * (1.0 - w)
                    * (1.0 - w);
                i += 1;
            }
            j += 1;
        }
        k += 1;
    }
    (points, weights)
}

const fn penta15_mass_quadrature() -> ([[f64; 3]; 27], [f64; 27]) {
    let mut points = [[0.0; 3]; 27];
    let mut weights = [0.0; 27];
    let mut k = 0;
    while k < 3 {
        let mut j = 0;
        while j < 3 {
            let v = (1.0 + GAUSS_3[j]) / 2.0;
            let mut i = 0;
            while i < 3 {
                let u = (1.0 + GAUSS_3[i]) / 2.0;
                let point = 9 * k + 3 * j + i;
                points[point] = [u * (1.0 - v), v, GAUSS_3[k]];
                weights[point] =
                    GAUSS_3_WEIGHTS[i] * GAUSS_3_WEIGHTS[j] * GAUSS_3_WEIGHTS[k] / 4.0 * (1.0 - v);
                i += 1;
            }
            j += 1;
        }
        k += 1;
    }
    (points, weights)
}

const fn tri6_mass_quadrature() -> ([[f64; 2]; 9], [f64; 9]) {
    let mut points = [[0.0; 2]; 9];
    let mut weights = [0.0; 9];
    let mut k = 0;
    while k < 9 {
        let u = (1.0 + GAUSS_3[k % 3]) / 2.0;
        let v = (1.0 + GAUSS_3[k / 3]) / 2.0;
        points[k] = [u * (1.0 - v), v];
        weights[k] = GAUSS_3_WEIGHTS[k % 3] * GAUSS_3_WEIGHTS[k / 3] / 4.0 * (1.0 - v);
        k += 1;
    }
    (points, weights)
}

const TET10_MASS_QUADRATURE: ([[f64; 3]; 36], [f64; 36]) = tet10_mass_quadrature();
const PENTA15_MASS_QUADRATURE: ([[f64; 3]; 27], [f64; 27]) = penta15_mass_quadrature();
const TRI6_MASS_QUADRATURE: ([[f64; 2]; 9], [f64; 9]) = tri6_mass_quadrature();
/// Collapsed Gauss rules. They integrate products of two quadratic shape functions exactly.
pub const TRI6_MASS_POINTS: [[f64; 2]; 9] = TRI6_MASS_QUADRATURE.0;
pub const TRI6_MASS_WEIGHTS: [f64; 9] = TRI6_MASS_QUADRATURE.1;
pub const TET10_MASS_POINTS: [[f64; 3]; 36] = TET10_MASS_QUADRATURE.0;
pub const TET10_MASS_WEIGHTS: [f64; 36] = TET10_MASS_QUADRATURE.1;
pub const PENTA15_MASS_POINTS: [[f64; 3]; 27] = PENTA15_MASS_QUADRATURE.0;
pub const PENTA15_MASS_WEIGHTS: [f64; 27] = PENTA15_MASS_QUADRATURE.1;

const fn pyra13_quadrature() -> ([[f64; 3]; 36], [f64; 36]) {
    let mut points = [[0.0; 3]; 36];
    let mut weights = [0.0; 36];
    let mut k = 0;
    while k < 4 {
        let z = (1.0 + GAUSS_4[k]) / 2.0;
        let h = 1.0 - z;
        let mut j = 0;
        while j < 3 {
            let mut i = 0;
            while i < 3 {
                let point = 9 * k + 3 * j + i;
                points[point] = [h * GAUSS_3[i], h * GAUSS_3[j], z];
                weights[point] =
                    0.5 * GAUSS_3_WEIGHTS[i] * GAUSS_3_WEIGHTS[j] * GAUSS_4_WEIGHTS[k] * h * h;
                i += 1;
            }
            j += 1;
        }
        k += 1;
    }
    (points, weights)
}

const fn pyra5_quadrature() -> ([[f64; 3]; 27], [f64; 27]) {
    let mut points = [[0.0; 3]; 27];
    let mut weights = [0.0; 27];
    let mut k = 0;
    while k < 3 {
        let z = (1.0 + GAUSS_3[k]) / 2.0;
        let h = 1.0 - z;
        let mut j = 0;
        while j < 3 {
            let mut i = 0;
            while i < 3 {
                let point = 9 * k + 3 * j + i;
                points[point] = [h * GAUSS_3[i], h * GAUSS_3[j], z];
                weights[point] =
                    0.5 * GAUSS_3_WEIGHTS[i] * GAUSS_3_WEIGHTS[j] * GAUSS_3_WEIGHTS[k] * h * h;
                i += 1;
            }
            j += 1;
        }
        k += 1;
    }
    (points, weights)
}

const PYRA13_QUADRATURE: ([[f64; 3]; 36], [f64; 36]) = pyra13_quadrature();
pub const PYRA13_POINTS: [[f64; 3]; 36] = PYRA13_QUADRATURE.0;
pub const PYRA13_WEIGHTS: [f64; 36] = PYRA13_QUADRATURE.1;
const PYRA5_QUADRATURE: ([[f64; 3]; 27], [f64; 27]) = pyra5_quadrature();
pub const PYRA5_POINTS: [[f64; 3]; 27] = PYRA5_QUADRATURE.0;
pub const PYRA5_WEIGHTS: [f64; 27] = PYRA5_QUADRATURE.1;

#[cfg(test)]
mod tests {
    use super::*;

    fn factorial(n: u32) -> f64 {
        (1..=n).product::<u32>() as f64
    }

    #[test]
    fn integrates_every_monomial_through_degree_two() {
        for a in 0..=2 {
            for b in 0..=2 {
                for c in 0..=2 {
                    if a + b + c > 2 {
                        continue;
                    }
                    let integral: f64 = TET10_POINTS
                        .iter()
                        .zip(TET10_WEIGHTS)
                        .map(|(p, w)| {
                            w * p[0].powi(a as i32) * p[1].powi(b as i32) * p[2].powi(c as i32)
                        })
                        .sum();
                    let exact =
                        factorial(a) * factorial(b) * factorial(c) / factorial(a + b + c + 3);
                    assert!(
                        (integral - exact).abs() < 2e-15,
                        "tet monomial ({a}, {b}, {c}): {integral} != {exact}"
                    );
                }
                if a + b <= 2 {
                    let integral: f64 = TRI6_POINTS
                        .iter()
                        .zip(TRI6_WEIGHTS)
                        .map(|(p, w)| w * p[0].powi(a as i32) * p[1].powi(b as i32))
                        .sum();
                    let exact = factorial(a) * factorial(b) / factorial(a + b + 2);
                    assert!(
                        (integral - exact).abs() < 2e-16,
                        "triangle monomial ({a}, {b}): {integral} != {exact}"
                    );
                }
            }
        }
    }
}
