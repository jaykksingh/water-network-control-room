//! Hydraulic formulas, in SI units: metres, seconds, cubic metres per second.
//!
//! Head losses keep the sign of the flow, so a solver can use them directly
//! in either flow direction.
//!
//! On top of the formulas: a sparse Cholesky solver ([`sparse`]), the
//! network model in SI units ([`model`]), the global gradient method
//! ([`solver`]) and an extended-period loop ([`eps`]).

pub mod eps;
pub mod model;
pub mod solver;
pub mod sparse;

pub use eps::Snapshot;
pub use model::{Model, ModelError, NodeData};
pub use solver::{Emitter, Inputs, LinkState, Solution, SolveError};

/// Standard gravity, m/s².
pub const G: f64 = 9.806_65;

/// Kinematic viscosity of water at 20 °C, m²/s.
pub const WATER_VISCOSITY_20C: f64 = 1.004e-6;

/// Hazen-Williams flow exponent.
pub const HW_EXPONENT: f64 = 1.852;

/// Flow area of a full circular pipe of diameter `d` (m), in m².
pub fn pipe_area(d: f64) -> f64 {
    std::f64::consts::PI * d * d / 4.0
}

/// Hazen-Williams head loss (m) for flow `q` (m³/s) through a pipe of
/// length `l` (m), diameter `d` (m) and roughness coefficient `c`.
///
/// `h = 10.667 · L · |q|^1.852 / (C^1.852 · d^4.871)`, signed like `q`.
pub fn hazen_williams(q: f64, l: f64, d: f64, c: f64) -> f64 {
    let h = 10.667 * l * q.abs().powf(HW_EXPONENT) / (c.powf(HW_EXPONENT) * d.powf(4.871));
    h.copysign(q)
}

/// Reynolds number for flow `q` (m³/s) in a pipe of diameter `d` (m).
pub fn reynolds(q: f64, d: f64, viscosity: f64) -> f64 {
    (q.abs() / pipe_area(d)) * d / viscosity
}

/// Darcy friction factor: `64 / Re` for laminar flow (Re < 2000), the
/// Swamee-Jain approximation of Colebrook-White for turbulent flow
/// (Re > 4000), and a straight-line blend in between so the factor stays
/// continuous for the solver.
pub fn friction_factor(re: f64, roughness: f64, d: f64) -> f64 {
    let laminar = |re: f64| 64.0 / re;
    let turbulent = |re: f64| {
        let x = (roughness / (3.7 * d) + 5.74 / re.powf(0.9)).log10();
        0.25 / (x * x)
    };
    if re <= 0.0 {
        0.0
    } else if re < 2000.0 {
        laminar(re)
    } else if re > 4000.0 {
        turbulent(re)
    } else {
        let t = (re - 2000.0) / 2000.0;
        laminar(2000.0) * (1.0 - t) + turbulent(4000.0) * t
    }
}

/// Darcy-Weisbach head loss (m) for flow `q` (m³/s) through a pipe of length
/// `l` (m), diameter `d` (m) and absolute roughness `roughness` (m), signed
/// like `q`.
pub fn darcy_weisbach(q: f64, l: f64, d: f64, roughness: f64, viscosity: f64) -> f64 {
    let v = q.abs() / pipe_area(d);
    let f = friction_factor(reynolds(q, d, viscosity), roughness, d);
    (f * l / d * v * v / (2.0 * G)).copysign(q)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, rel: f64) -> bool {
        (a - b).abs() <= rel * b.abs()
    }

    #[test]
    fn hazen_williams_matches_the_formula() {
        // 100 L/s through 1 km of 300 mm pipe with C = 100.
        let h = hazen_williams(0.1, 1000.0, 0.3, 100.0);
        assert!(close(h, 10.446_833, 1e-6), "got {h}");
    }

    #[test]
    fn hazen_williams_scales_and_keeps_the_sign() {
        let h = hazen_williams(0.05, 500.0, 0.2, 120.0);
        assert!(close(
            hazen_williams(0.05, 1000.0, 0.2, 120.0),
            2.0 * h,
            1e-12
        ));
        assert!(close(
            hazen_williams(0.10, 500.0, 0.2, 120.0),
            2f64.powf(1.852) * h,
            1e-12
        ));
        assert_eq!(hazen_williams(-0.05, 500.0, 0.2, 120.0), -h);
        assert_eq!(hazen_williams(0.0, 500.0, 0.2, 120.0), 0.0);
    }

    #[test]
    fn darcy_weisbach_turbulent_matches_swamee_jain() {
        // 100 L/s, 1 km of 300 mm cast iron (0.26 mm roughness), water at 20 °C.
        let re = reynolds(0.1, 0.3, WATER_VISCOSITY_20C);
        assert!(close(re, 422_722.29, 1e-6), "Re {re}");
        assert!(close(friction_factor(re, 0.00026, 0.3), 0.019_871_59, 1e-6));
        let h = darcy_weisbach(0.1, 1000.0, 0.3, 0.00026, WATER_VISCOSITY_20C);
        assert!(close(h, 6.759_210, 1e-6), "got {h}");
    }

    #[test]
    fn darcy_weisbach_laminar_uses_64_over_re() {
        let h = darcy_weisbach(1e-5, 1000.0, 0.3, 0.00026, WATER_VISCOSITY_20C);
        assert!(close(h, 5.149_773e-6, 1e-6), "got {h}");
    }

    #[test]
    fn friction_factor_is_continuous_across_the_transition() {
        let f = |re: f64| friction_factor(re, 0.00026, 0.3);
        assert!(close(f(1999.999), f(2000.0), 1e-5));
        assert!(close(f(4000.0), f(4000.001), 1e-5));
    }
}
