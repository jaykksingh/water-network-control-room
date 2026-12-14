//! Steady-state solver: the global gradient method of Todini and Pilati.
//!
//! Each iteration linearises every link's head-loss law around its current
//! flow, builds the junction matrix `A H = f` (symmetric positive definite)
//! and solves it with the sparse Cholesky factorisation, then updates the
//! flows from the new heads. Link statuses (check valves, pumps, pressure-
//! reducing valves) are checked between iterations.

use std::fmt;

use crate::model::{LinkData, Model, NodeData};
use crate::pipe_area;
use crate::sparse::SymMatrix;

const RQTOL: f64 = 1e-5;
const CLOSED_P: f64 = 1e-11;
const HTOL: f64 = 0.000_15;
const QTOL: f64 = 2.8e-6;
const MAX_ITER: usize = 200;
const CONVERGED: f64 = 1e-8;
const EMITTER_RAMP: f64 = 1.0;
const EMITTER_LEAK: f64 = 1e-3;

/// Demand that depends on pressure: `coeff * sqrt(head - threshold)`, with a
/// short linear ramp near zero so the slope stays finite. Used for house
/// connections filling their tanks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Emitter {
    /// m³/s per √m of head above the threshold.
    pub coeff: f64,
    /// Absolute head (m) below which nothing flows.
    pub threshold: f64,
}

impl Emitter {
    /// Flow (m³/s) and its slope with head, at absolute head `head`. Within
    /// 1 m above the threshold the curve is a smooth cubic that starts flat,
    /// which keeps Newton's method steady; below the threshold the flow is
    /// a tiny negative leak (under 0.1% of the coefficient per metre), so
    /// callers that report flows should clamp at zero.
    pub fn flow_and_slope(&self, head: f64) -> (f64, f64) {
        let h = head - self.threshold;
        if h <= 0.0 {
            (EMITTER_LEAK * self.coeff * h, EMITTER_LEAK * self.coeff)
        } else if h < EMITTER_RAMP {
            let u = h / EMITTER_RAMP;
            let c = self.coeff * EMITTER_RAMP.sqrt();
            (
                c * (2.5 * u * u - 1.5 * u * u * u),
                c * (5.0 * u - 4.5 * u * u) / EMITTER_RAMP,
            )
        } else {
            let r = h.sqrt();
            (self.coeff * r, 0.5 * self.coeff / r)
        }
    }
}

/// What a solve needs besides the model: demands and pressure-driven draws.
#[derive(Debug, Clone, Copy)]
pub struct Inputs<'a> {
    /// Fixed demand per node, m³/s.
    pub demands: &'a [f64],
    /// Pressure-driven draws per node; may be empty for none.
    pub emitters: &'a [Vec<Emitter>],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    Open,
    Closed,
    /// A pressure-reducing valve holding its setting.
    Active,
}

#[derive(Debug, Clone)]
pub struct Solution {
    /// Hydraulic head per node, m. Nodes cut off from any source get their
    /// elevation.
    pub heads: Vec<f64>,
    /// Flow per link, m³/s, positive from first node to second.
    pub flows: Vec<f64>,
    pub states: Vec<LinkState>,
    /// Water leaving each node: fixed demand plus pressure-driven draws.
    pub outflow: Vec<f64>,
    /// The pressure-driven part of `outflow`.
    pub emitter_flow: Vec<f64>,
    /// Nodes with no open path to a reservoir or tank.
    pub isolated: Vec<bool>,
    pub iterations: usize,
    pub converged: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SolveError(pub String);

impl fmt::Display for SolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SolveError {}

impl Model {
    /// Solves the network at the current tank levels and link statuses.
    /// A full tank stops taking water and an empty one stops giving it, as
    /// in EPANET: the links that would push past the limit are closed.
    pub fn solve(&self, inputs: &Inputs, warm: Option<&Solution>) -> Result<Solution, SolveError> {
        let mut forced = vec![false; self.links.len()];
        for _ in 0..8 {
            let sol = self.solve_pass(inputs, &forced, warm)?;
            let net = self.tank_net_inflow(&sol);
            let mut changed = false;
            for (i, node) in self.nodes.iter().enumerate() {
                let NodeData::Tank {
                    min_level,
                    max_level,
                    ..
                } = node.data
                else {
                    continue;
                };
                let full = self.tank_level[i] >= max_level - 1e-9 && net[i] > 1e-9;
                let empty = self.tank_level[i] <= min_level + 1e-9 && net[i] < -1e-9;
                if !(full || empty) {
                    continue;
                }
                for (k, l) in self.links.iter().enumerate() {
                    let into =
                        (l.to == i && sol.flows[k] > 0.0) || (l.from == i && sol.flows[k] < 0.0);
                    let out_of =
                        (l.from == i && sol.flows[k] > 0.0) || (l.to == i && sol.flows[k] < 0.0);
                    if ((full && into) || (empty && out_of)) && !forced[k] {
                        forced[k] = true;
                        changed = true;
                    }
                }
            }
            if !changed {
                return Ok(sol);
            }
        }
        self.solve_pass(inputs, &forced, warm)
    }

    /// Net flow into each tank, m³/s (zero for other nodes).
    pub fn tank_net_inflow(&self, sol: &Solution) -> Vec<f64> {
        let mut net = vec![0.0; self.nodes.len()];
        for (k, l) in self.links.iter().enumerate() {
            net[l.to] += sol.flows[k];
            net[l.from] -= sol.flows[k];
        }
        for (i, n) in self.nodes.iter().enumerate() {
            if !matches!(n.data, NodeData::Tank { .. }) {
                net[i] = 0.0;
            }
        }
        net
    }

    /// Seconds until the first tank reaches its limit at the current flows.
    pub fn time_to_tank_event(&self, sol: &Solution) -> Option<f64> {
        let net = self.tank_net_inflow(sol);
        let mut best: Option<f64> = None;
        for (i, node) in self.nodes.iter().enumerate() {
            if let NodeData::Tank {
                min_level,
                max_level,
                area,
            } = node.data
            {
                let rate = net[i] / area;
                let dt = if rate > 1e-12 && self.tank_level[i] < max_level - 1e-9 {
                    (max_level - self.tank_level[i]) / rate
                } else if rate < -1e-12 && self.tank_level[i] > min_level + 1e-9 {
                    (self.tank_level[i] - min_level) / -rate
                } else {
                    continue;
                };
                best = Some(best.map_or(dt, |b: f64| b.min(dt)));
            }
        }
        best
    }

    /// Moves every tank level by `dt` seconds at the solved flows, held
    /// between its minimum and maximum.
    pub fn advance_tanks(&mut self, sol: &Solution, dt: f64) {
        let net = self.tank_net_inflow(sol);
        for i in 0..self.nodes.len() {
            if let NodeData::Tank {
                min_level,
                max_level,
                area,
            } = self.nodes[i].data
            {
                self.tank_level[i] =
                    (self.tank_level[i] + net[i] * dt / area).clamp(min_level, max_level);
            }
        }
    }

    fn solve_pass(
        &self,
        inputs: &Inputs,
        forced: &[bool],
        warm: Option<&Solution>,
    ) -> Result<Solution, SolveError> {
        let nn = self.nodes.len();
        let nl = self.links.len();
        let mut state: Vec<LinkState> = (0..nl)
            .map(|k| {
                if self.user_closed[k] || forced[k] {
                    LinkState::Closed
                } else if matches!(self.links[k].data, LinkData::Prv { .. }) {
                    LinkState::Active
                } else {
                    LinkState::Open
                }
            })
            .collect();
        let static_closed: Vec<bool> = state.iter().map(|s| *s == LinkState::Closed).collect();

        // Nodes with no open path to a fixed-head node cannot be solved.
        let mut reach: Vec<bool> = (0..nn).map(|i| self.fixed_head(i).is_some()).collect();
        let mut stack: Vec<usize> = (0..nn).filter(|&i| reach[i]).collect();
        while let Some(u) = stack.pop() {
            for (k, l) in self.links.iter().enumerate() {
                if static_closed[k] {
                    continue;
                }
                let v = if l.from == u {
                    l.to
                } else if l.to == u {
                    l.from
                } else {
                    continue;
                };
                if !reach[v] {
                    reach[v] = true;
                    stack.push(v);
                }
            }
        }
        let isolated: Vec<bool> = reach.iter().map(|r| !r).collect();

        let mut q: Vec<f64> = match warm {
            Some(w) if w.flows.len() == nl => w.flows.clone(),
            _ => self
                .links
                .iter()
                .enumerate()
                .map(|(k, l)| {
                    if static_closed[k] || isolated[l.from] || isolated[l.to] {
                        return 1e-6;
                    }
                    match l.data {
                        LinkData::Pipe { diameter, .. }
                        | LinkData::Tcv { diameter, .. }
                        | LinkData::Prv { diameter, .. } => 0.3048 * pipe_area(diameter),
                        LinkData::Pump { design_flow, .. } => design_flow,
                    }
                })
                .collect(),
        };
        let top = (0..nn)
            .filter_map(|i| self.fixed_head(i))
            .fold(f64::NEG_INFINITY, f64::max);
        let mut heads: Vec<f64> = match warm {
            Some(w) if w.heads.len() == nn => w.heads.clone(),
            _ => vec![top; nn],
        };

        let mut converged = false;
        let mut relax = 1.0_f64;
        let mut last_rel = f64::INFINITY;
        let mut iterations = 0;
        let mut outflow = vec![0.0; nn];
        let mut emitter_flow = vec![0.0; nn];

        for iter in 1..=MAX_ITER {
            iterations = iter;
            // Fixed heads: reservoirs, tanks, and the downstream node of
            // every pressure-reducing valve that is holding its setting.
            let mut fixed: Vec<Option<f64>> = (0..nn).map(|i| self.fixed_head(i)).collect();
            for (k, l) in self.links.iter().enumerate() {
                if let (LinkData::Prv { setting, .. }, LinkState::Active) = (&l.data, state[k]) {
                    if fixed[l.to].is_none() && !isolated[l.to] {
                        fixed[l.to] = Some(self.nodes[l.to].elevation + setting);
                    }
                }
            }
            let mut index = vec![usize::MAX; nn];
            let mut count = 0;
            for i in 0..nn {
                if fixed[i].is_none() && !isolated[i] {
                    index[i] = count;
                    count += 1;
                }
            }

            let mut a = SymMatrix::new(count);
            let mut f = vec![0.0; count];

            // Link coefficients: q_new = q - y + p (Ha - Hb).
            let mut py = vec![(0.0, 0.0); nl];
            for (k, l) in self.links.iter().enumerate() {
                if isolated[l.from] || isolated[l.to] {
                    continue;
                }
                py[k] = link_coefficients(&l.data, state[k], q[k]);
                if state[k] == LinkState::Active {
                    continue;
                }
                let (p, y) = py[k];
                let (ia, ib) = (index[l.from], index[l.to]);
                let c = q[k] - y;
                match (ia != usize::MAX, ib != usize::MAX) {
                    (true, true) => {
                        a.add(ia, ia, p);
                        a.add(ib, ib, p);
                        a.add(ia, ib, -p);
                        f[ia] -= c;
                        f[ib] += c;
                    }
                    (true, false) => {
                        a.add(ia, ia, p);
                        f[ia] += -c + p * fixed[l.to].unwrap_or(0.0);
                    }
                    (false, true) => {
                        a.add(ib, ib, p);
                        f[ib] += c + p * fixed[l.from].unwrap_or(0.0);
                    }
                    (false, false) => {}
                }
            }
            // An active valve passes whatever its downstream side needs;
            // the upstream node sees that flow (from the last iteration)
            // as a demand.
            for (k, l) in self.links.iter().enumerate() {
                if state[k] == LinkState::Active && !isolated[l.from] && index[l.from] != usize::MAX
                {
                    f[index[l.from]] -= q[k];
                }
            }
            // Demands and pressure-driven draws.
            for i in 0..nn {
                let ix = index[i];
                if ix == usize::MAX {
                    continue;
                }
                f[ix] -= inputs.demands[i];
                if let Some(list) = inputs.emitters.get(i) {
                    for e in list {
                        let (flow, slope) = e.flow_and_slope(heads[i]);
                        a.add(ix, ix, slope);
                        f[ix] += -flow + slope * heads[i];
                    }
                }
            }

            let chol = a
                .factorize()
                .map_err(|e| SolveError(format!("hydraulic matrix: {e}")))?;
            let x = chol.solve(&f);
            for i in 0..nn {
                heads[i] = if isolated[i] {
                    self.nodes[i].elevation
                } else if index[i] != usize::MAX {
                    x[index[i]]
                } else {
                    fixed[i].unwrap_or(0.0)
                };
            }

            // New flows.
            let mut qn = q.clone();
            for (k, l) in self.links.iter().enumerate() {
                if isolated[l.from] || isolated[l.to] {
                    qn[k] = 0.0;
                } else if state[k] != LinkState::Active {
                    let (p, y) = py[k];
                    qn[k] = q[k] - y + p * (heads[l.from] - heads[l.to]);
                }
            }
            for i in 0..nn {
                let mut total = 0.0;
                let mut em = 0.0;
                if !isolated[i] {
                    total = inputs.demands[i];
                    if let Some(list) = inputs.emitters.get(i) {
                        for e in list {
                            em += e.flow_and_slope(heads[i]).0;
                        }
                    }
                    total += em;
                }
                outflow[i] = total;
                emitter_flow[i] = em;
            }
            for (k, l) in self.links.iter().enumerate() {
                if state[k] == LinkState::Active && !isolated[l.to] {
                    let d = l.to;
                    let mut need = outflow[d];
                    for (m, o) in self.links.iter().enumerate() {
                        if m == k || state[m] == LinkState::Active && o.to == d {
                            continue;
                        }
                        if o.from == d {
                            need += qn[m];
                        }
                        if o.to == d {
                            need -= qn[m];
                        }
                    }
                    qn[k] = need;
                }
            }

            let change: f64 = qn.iter().zip(&q).map(|(a, b)| (a - b).abs()).sum();
            let scale: f64 = qn.iter().map(|v| v.abs()).sum();
            let flow_ok = change <= CONVERGED * scale.max(1e-12) || change < 1e-7;
            // If the flows stop settling, take shorter steps (as EPANET
            // does when the error grows).
            let rel = change / scale.max(1e-12);
            if iter > 8 && rel > 0.9 * last_rel {
                relax = (relax * 0.7).max(0.05);
            }
            last_rel = rel;
            if relax < 1.0 {
                for (k, v) in qn.iter_mut().enumerate() {
                    *v = q[k] + relax * (*v - q[k]);
                }
            }
            q = qn;

            let mut changed = false;
            if iter <= 10 || flow_ok {
                for (k, l) in self.links.iter().enumerate() {
                    if static_closed[k] || isolated[l.from] || isolated[l.to] {
                        continue;
                    }
                    let new = next_state(
                        &l.data,
                        state[k],
                        q[k],
                        heads[l.from],
                        heads[l.to],
                        self.nodes[l.to].elevation,
                    );
                    if new != state[k] {
                        state[k] = new;
                        changed = true;
                    }
                }
            }
            if flow_ok && !changed {
                converged = true;
                break;
            }
        }

        for (k, s) in state.iter().enumerate() {
            if *s == LinkState::Closed {
                q[k] = 0.0;
            }
        }
        Ok(Solution {
            heads,
            flows: q,
            states: state,
            outflow,
            emitter_flow,
            isolated,
            iterations,
            converged,
        })
    }
}

/// `(p, y)` for a link: `p` is the inverse gradient of head loss with flow,
/// `y` is head loss times `p`.
fn link_coefficients(data: &LinkData, state: LinkState, q: f64) -> (f64, f64) {
    if state == LinkState::Closed {
        return (CLOSED_P, q);
    }
    let aq = q.abs();
    let (h, g) = match *data {
        LinkData::Pipe { r, minor, .. } => {
            let h = (r * aq.powf(1.852) + minor * aq * aq).copysign(q);
            let g = 1.852 * r * aq.powf(0.852) + 2.0 * minor * aq;
            (h, g)
        }
        LinkData::Tcv { k, .. } | LinkData::Prv { k, .. } => {
            ((k * aq * aq).copysign(q), 2.0 * k * aq)
        }
        LinkData::Pump { h0, r, n, .. } => {
            let qf = q.max(0.0);
            let g = n * r * qf.powf(n - 1.0);
            if g < RQTOL {
                return (1.0 / RQTOL, (-h0 + RQTOL * qf) / RQTOL);
            }
            (-(h0 - r * qf.powf(n)), g)
        }
    };
    if g < RQTOL {
        // Nearly no flow: a straight line through the origin keeps the
        // matrix well conditioned.
        (1.0 / RQTOL, q)
    } else {
        (1.0 / g, h / g)
    }
}

fn next_state(
    data: &LinkData,
    state: LinkState,
    q: f64,
    h1: f64,
    h2: f64,
    downstream_elevation: f64,
) -> LinkState {
    match *data {
        LinkData::Pipe { check: true, .. } => {
            let dh = h1 - h2;
            if dh.abs() > HTOL {
                if dh < -HTOL || q < -QTOL {
                    LinkState::Closed
                } else {
                    LinkState::Open
                }
            } else if q < -QTOL {
                LinkState::Closed
            } else {
                state
            }
        }
        LinkData::Pump { h0, .. } => match state {
            LinkState::Open if h2 - h1 > h0 + HTOL || q < -QTOL => LinkState::Closed,
            LinkState::Closed if h2 - h1 < h0 - HTOL => LinkState::Open,
            s => s,
        },
        LinkData::Prv { setting, k, .. } => {
            let hset = downstream_elevation + setting;
            let hml = k * q * q;
            match state {
                LinkState::Active => {
                    if q < -QTOL {
                        LinkState::Closed
                    } else if h1 < hset + hml - HTOL {
                        LinkState::Open
                    } else {
                        LinkState::Active
                    }
                }
                LinkState::Open => {
                    if q < -QTOL {
                        LinkState::Closed
                    } else if h2 > hset + HTOL {
                        LinkState::Active
                    } else {
                        LinkState::Open
                    }
                }
                LinkState::Closed => {
                    if h1 >= hset + HTOL && h2 < hset - HTOL {
                        LinkState::Active
                    } else if h1 < hset - HTOL && h1 > h2 + HTOL {
                        LinkState::Open
                    } else {
                        LinkState::Closed
                    }
                }
            }
        }
        _ => state,
    }
}
