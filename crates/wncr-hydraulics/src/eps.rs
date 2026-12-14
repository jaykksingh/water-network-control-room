//! Extended-period simulation: steady solves at each time step, with tank
//! levels carried forward and demands following their patterns.

use crate::model::{Model, NodeData};
use crate::solver::{Inputs, Solution, SolveError};

/// The state of the network at one reported time.
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// Seconds from the start of the run.
    pub time: f64,
    pub solution: Solution,
    /// Fixed demand per node at this time, m³/s.
    pub demands: Vec<f64>,
    /// Tank level above the floor, per node (zero for non-tanks).
    pub tank_level: Vec<f64>,
}

impl Model {
    /// Runs from time zero to the model's duration, reporting at the report
    /// step. Steps are shortened so a tank is never overfilled or
    /// overdrawn, as in EPANET. A duration of zero gives one snapshot.
    pub fn run_extended(&mut self) -> Result<Vec<Snapshot>, SolveError> {
        let timing = self.timing;
        let mut t = 0.0;
        let mut out = Vec::new();
        let mut warm: Option<Solution> = None;
        loop {
            let demands = self.demands_at(t);
            let inputs = Inputs {
                demands: &demands,
                emitters: &[],
            };
            let sol = self.solve(&inputs, warm.as_ref())?;
            let since = t - timing.report_start;
            if since >= -1e-6
                && (since / timing.report_step)
                    .fract()
                    .min(1.0 - (since / timing.report_step).fract())
                    < 1e-9
            {
                out.push(Snapshot {
                    time: t,
                    solution: sol.clone(),
                    demands: demands.clone(),
                    tank_level: self.tank_level.clone(),
                });
            }
            if t >= timing.duration - 1e-9 {
                break;
            }
            let next_boundary =
                ((t / timing.hydraulic_step + 1e-9).floor() + 1.0) * timing.hydraulic_step;
            let mut dt = (next_boundary - t).min(timing.duration - t);
            if let Some(e) = self.time_to_tank_event(&sol) {
                dt = dt.min(e.max(1.0));
            }
            self.advance_tanks(&sol, dt);
            t += dt;
            warm = Some(sol);
        }
        Ok(out)
    }

    /// Pressure head at a junction, metres.
    pub fn pressure(&self, sol: &Solution, node: usize) -> f64 {
        match self.nodes[node].data {
            NodeData::Junction { .. } => sol.heads[node] - self.nodes[node].elevation,
            _ => 0.0,
        }
    }
}
