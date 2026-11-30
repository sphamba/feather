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
