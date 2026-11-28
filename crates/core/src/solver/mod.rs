pub mod chebyshev;
pub mod lobpcg;
pub mod pcg;
pub mod pmg;

pub(crate) fn log_progress(initial: f64, current: f64, tolerance: f64) -> f64 {
    if !initial.is_finite()
        || !current.is_finite()
        || !tolerance.is_finite()
        || initial < 0.0
        || current < 0.0
        || tolerance < 0.0
    {
        return 0.0;
    }
    if current <= tolerance || initial <= tolerance {
        return 1.0;
    }
    let p = (initial.ln() - current.ln()) / (initial.ln() - tolerance.ln());
    if p.is_finite() {
        p.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
