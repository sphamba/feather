mod cases;
mod meshes;

use std::fmt::{self, Display, Write as _};

use cases::{Case, Level};
use meshes::Family;

/// Relative errors below this value are at the solver tolerance level. They are shown as exact
/// and get no rate.
const EXACT: f64 = 1e-8;

enum Json {
    Number(f64),
    Text(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn object<const N: usize>(items: [(&str, Json); N]) -> Self {
        Json::Object(
            items
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }

    fn write(&self, out: &mut String, indent: usize) -> fmt::Result {
        let pad = "  ".repeat(indent + 1);
        match self {
            Json::Number(value) if !value.is_finite() => write!(out, "null"),
            Json::Number(value) if *value == 0.0 || (1e-4..1e15).contains(&value.abs()) => {
                write!(out, "{value}")
            }
            Json::Number(value) => write!(out, "{value:e}"),
            Json::Text(text) => write!(
                out,
                "\"{}\"",
                text.replace('\\', "\\\\").replace('"', "\\\"")
            ),
            Json::Array(items) if items.iter().all(|item| matches!(item, Json::Number(_))) => {
                write!(out, "[")?;
                for (index, item) in items.iter().enumerate() {
                    write!(out, "{}", if index > 0 { ", " } else { "" })?;
                    item.write(out, indent)?;
                }
                write!(out, "]")
            }
            Json::Array(items) => {
                write!(out, "[")?;
                for (index, item) in items.iter().enumerate() {
                    write!(out, "{}\n{pad}", if index > 0 { "," } else { "" })?;
                    item.write(out, indent + 1)?;
                }
                write!(out, "\n{}]", "  ".repeat(indent))
            }
            Json::Object(items) => {
                write!(out, "{{")?;
                for (index, (key, item)) in items.iter().enumerate() {
                    write!(
                        out,
                        "{}\n{pad}\"{key}\": ",
                        if index > 0 { "," } else { "" }
                    )?;
                    item.write(out, indent + 1)?;
                }
                write!(out, "\n{}}}", "  ".repeat(indent))
            }
        }
    }
}

impl Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mut out = String::new();
        self.write(&mut out, 0)?;
        f.write_str(&out)
    }
}

fn rows(rows: &[Vec<f64>]) -> Json {
    Json::Array(
        rows.iter()
            .map(|row| Json::Array(row.iter().map(|&value| Json::Number(value)).collect()))
            .collect(),
    )
}

fn error(value: f64, reference: f64) -> f64 {
    (value - reference).abs() / reference.abs()
}

/// Observed rate between 2 levels, docs/design/0033-validation.md section 4.
fn rate(coarse: (f64, f64), fine: (f64, f64)) -> f64 {
    if coarse.1 < EXACT || fine.1 < EXACT {
        f64::NAN
    } else {
        (coarse.1 / fine.1).ln() / (coarse.0 / fine.0).ln()
    }
}

fn family_json(case: &Case, family: Family, levels: &[Level], skipped: usize) -> Json {
    let per_quantity = |value: &dyn Fn(usize) -> Json| {
        Json::Object(
            case.quantities
                .iter()
                .enumerate()
                .map(|(index, quantity)| (quantity.name.to_string(), value(index)))
                .collect(),
        )
    };
    let errors = |index: usize| -> Vec<(f64, f64)> {
        levels
            .iter()
            .map(|level| {
                (
                    level.h,
                    error(level.values[index], case.quantities[index].reference),
                )
            })
            .collect()
    };
    let note = if skipped == 0 {
        String::new()
    } else if let Some(note) = case.notes[family as usize] {
        note.to_string()
    } else if skipped == 1 {
        "The finest level is not run. It is out of the time budget.".to_string()
    } else {
        format!("The {skipped} finest levels are not run. They are out of the time budget.")
    };
    Json::object([
        ("family", Json::Text(family.name().into())),
        ("note", Json::Text(note)),
        (
            "levels",
            Json::Array(
                levels
                    .iter()
                    .map(|level| {
                        let quantity = |values: Vec<f64>| {
                            Json::Object(
                                case.quantities
                                    .iter()
                                    .zip(values)
                                    .map(|(quantity, value)| {
                                        (quantity.name.to_string(), Json::Number(value))
                                    })
                                    .collect(),
                            )
                        };
                        Json::object([
                            ("n", Json::Number(level.n as f64)),
                            ("h", Json::Number(level.h)),
                            ("dofs", Json::Number(level.dofs as f64)),
                            ("cells", Json::Number(level.cells as f64)),
                            ("solve_time", Json::Number(level.seconds)),
                            ("pcg_iterations", Json::Number(level.iterations as f64)),
                            ("newton_iterations", Json::Number(level.newton as f64)),
                            ("load_steps", Json::Number(level.steps as f64)),
                            ("values", quantity(level.values.clone())),
                            (
                                "errors",
                                quantity(
                                    case.quantities
                                        .iter()
                                        .zip(&level.values)
                                        .map(|(quantity, &value)| error(value, quantity.reference))
                                        .collect(),
                                ),
                            ),
                            ("curve", rows(&level.curve)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "rates",
            per_quantity(&|index| {
                Json::Array(
                    errors(index)
                        .windows(2)
                        .map(|pair| Json::Number(rate(pair[0], pair[1])))
                        .collect(),
                )
            }),
        ),
    ])
}

fn case_json(case: &Case, families: Vec<Json>) -> Json {
    Json::object([
        ("id", Json::Text(case.id.into())),
        ("physics", Json::Text(case.physics.into())),
        ("title", Json::Text(case.title.into())),
        (
            "parameters",
            Json::Object(
                case.parameters
                    .iter()
                    .map(|&(name, value)| (name.to_string(), Json::Number(value)))
                    .collect(),
            ),
        ),
        (
            "quantities",
            Json::Array(
                case.quantities
                    .iter()
                    .map(|quantity| {
                        Json::object([
                            ("name", Json::Text(quantity.name.into())),
                            ("reference", Json::Number(quantity.reference)),
                            (
                                "expected_rate",
                                Json::Number(quantity.expected_rate.unwrap_or(f64::NAN)),
                            ),
                            ("limit", Json::Number(quantity.limit)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "curve",
            Json::object([
                (
                    "columns",
                    Json::Array(
                        case.curve
                            .iter()
                            .map(|&name| Json::Text(name.into()))
                            .collect(),
                    ),
                ),
                ("reference", rows(&case.reference_curve)),
            ]),
        ),
        ("families", Json::Array(families)),
    ])
}

fn main() -> Result<(), String> {
    let mut selected_case = None;
    let mut level_count = 4;
    let mut selected_family = None;
    let mut out = None;
    let mut only_level = None;
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        if flag == "--quick" {
            level_count = 1;
            continue;
        }
        let value = args
            .next()
            .ok_or_else(|| format!("{flag} needs a value."))?;
        match flag.as_str() {
            "--case" => selected_case = Some(value),
            "--levels" => {
                level_count = value
                    .parse()
                    .ok()
                    .filter(|count| (1..=4).contains(count))
                    .ok_or("--levels must be 1 to 4.")?
            }
            "--family" => {
                selected_family = Some(
                    Family::ALL
                        .into_iter()
                        .find(|family| family.name() == value)
                        .ok_or_else(|| format!("Unknown family {value}."))?,
                )
            }
            "--level" => {
                only_level = Some(
                    value
                        .parse::<usize>()
                        .ok()
                        .filter(|n| n.is_power_of_two() && *n <= 8)
                        .ok_or("--level must be 1, 2, 4 or 8.")?,
                )
            }
            "--out" => out = Some(value),
            _ => return Err(format!("Unknown option {flag}.")),
        }
    }
    let cases: Vec<Case> = [
        cases::linear::cases(),
        cases::plasticity::cases(),
        cases::large_rotation::cases(),
        cases::large_strain::cases(),
        cases::buckling::cases(),
        cases::modal::cases(),
        cases::contact::cases(),
        cases::displacement::cases(),
        cases::arc_length::cases(),
    ]
    .into_iter()
    .flatten()
    .filter(|case| selected_case.as_ref().is_none_or(|id| case.id == id))
    .collect();
    if cases.is_empty() {
        return Err("No case has this id.".to_string());
    }
    let families: Vec<Family> = Family::ALL
        .into_iter()
        .filter(|family| selected_family.is_none_or(|selected| selected == *family))
        .collect();

    let mut results = Vec::new();
    let mut failures = Vec::new();
    for case in &cases {
        let started = std::time::Instant::now();
        let mut family_results = Vec::new();
        for &family in &families {
            if case.levels[family as usize] == 0 && case.notes[family as usize].is_none() {
                continue;
            }
            let mut levels: Vec<Level> = Vec::new();
            let count = if only_level.is_some() {
                4
            } else {
                level_count.min(case.levels[family as usize])
            };
            for k in 0..count {
                if only_level.is_some_and(|n| case.base << k != n) {
                    continue;
                }
                let level = (case.run)(family, case.base << k)
                    .map_err(|message| format!("{} {}: {message}", case.id, family.name()))?;
                let errors: Vec<String> = case
                    .quantities
                    .iter()
                    .zip(&level.values)
                    .map(|(quantity, &value)| format!("{:.3e}", error(value, quantity.reference)))
                    .collect();
                let rates: Vec<String> = levels
                    .last()
                    .map(|coarse| {
                        case.quantities
                            .iter()
                            .enumerate()
                            .map(|(index, quantity)| {
                                let pair = |level: &Level| {
                                    (level.h, error(level.values[index], quantity.reference))
                                };
                                format!("{:.2}", rate(pair(coarse), pair(&level)))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                println!(
                    "{} {:8} n={:3} cells={:8} dofs={:8} {:7.2}s pcg={:4} newton={:3} steps={:3} errors={errors:?} rates={rates:?}",
                    case.id,
                    family.name(),
                    level.n,
                    level.cells,
                    level.dofs,
                    level.seconds,
                    level.iterations,
                    level.newton,
                    level.steps,
                );
                if k == 0 {
                    for (quantity, &value) in case.quantities.iter().zip(&level.values) {
                        let error = error(value, quantity.reference);
                        if error.is_nan() || error > quantity.limit {
                            failures.push(format!(
                                "{} {} {}: error {error:.3e} is above the limit {:.0e}.",
                                case.id,
                                family.name(),
                                quantity.name,
                                quantity.limit
                            ));
                        }
                    }
                }
                levels.push(level);
            }
            family_results.push(family_json(case, family, &levels, level_count - count));
        }
        println!("{} total {:.1}s", case.id, started.elapsed().as_secs_f64());
        results.push(case_json(case, family_results));
    }

    if let Some(out) = out {
        let json = Json::object([
            (
                "solver",
                Json::object([
                    ("tolerance", Json::Number(cases::TOLERANCE)),
                    ("exact_error", Json::Number(EXACT)),
                    (
                        "threads",
                        Json::Number(feather_core::util::par::threads() as f64),
                    ),
                ]),
            ),
            ("cases", Json::Array(results)),
        ]);
        std::fs::write(&out, format!("{json}\n")).map_err(|error| format!("{out}: {error}"))?;
    }
    for failure in &failures {
        eprintln!("{failure}");
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("{} errors are above their limit.", failures.len()))
    }
}
