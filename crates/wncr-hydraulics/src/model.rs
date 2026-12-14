//! The network in SI units, ready for the solver.
//!
//! [`Model::from_network`] converts an input file's units (metric flow
//! units only for now), resolves pump curves and patterns, and keeps the
//! state that changes over time: tank levels and user link statuses.

use std::collections::BTreeMap;
use std::fmt;

use wncr_net::{parse_time, LinkKind, Network, NodeKind, PipeStatus};

use crate::{pipe_area, G};

#[derive(Debug, Clone, PartialEq)]
pub struct ModelError(pub String);

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ModelError {}

fn err<T>(msg: impl Into<String>) -> Result<T, ModelError> {
    Err(ModelError(msg.into()))
}

#[derive(Debug, Clone)]
pub enum NodeData {
    Junction {
        /// Base demand, m³/s.
        base_demand: f64,
        /// Index into [`Model::patterns`].
        pattern: Option<usize>,
    },
    Reservoir {
        head: f64,
    },
    Tank {
        min_level: f64,
        max_level: f64,
        /// Plan area, m².
        area: f64,
    },
}

#[derive(Debug, Clone)]
pub struct Node {
    pub id: String,
    pub elevation: f64,
    pub data: NodeData,
}

#[derive(Debug, Clone)]
pub enum LinkData {
    /// Hazen-Williams pipe: `h = r |q|^1.852 + minor q |q|`.
    Pipe {
        diameter: f64,
        r: f64,
        minor: f64,
        check: bool,
    },
    /// Head gain `h0 - r q^n` for forward flow, none for reverse flow.
    Pump {
        h0: f64,
        r: f64,
        n: f64,
        design_flow: f64,
    },
    /// Throttle control valve: `h = k q |q|`.
    Tcv { diameter: f64, k: f64 },
    /// Pressure-reducing valve holding `setting` metres of pressure at its
    /// downstream node; `k` is its loss coefficient while fully open.
    Prv { diameter: f64, setting: f64, k: f64 },
}

#[derive(Debug, Clone)]
pub struct Link {
    pub id: String,
    pub from: usize,
    pub to: usize,
    pub data: LinkData,
}

/// Simulation clock settings, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timing {
    pub duration: f64,
    pub hydraulic_step: f64,
    pub pattern_step: f64,
    pub pattern_start: f64,
    pub report_step: f64,
    pub report_start: f64,
    /// Clock time at simulation time zero, for display.
    pub clock_start: f64,
}

#[derive(Debug, Clone)]
pub struct Model {
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    pub patterns: Vec<Vec<f64>>,
    pub timing: Timing,
    pub demand_multiplier: f64,
    /// Water level above the tank floor, per node (zero for non-tanks).
    pub tank_level: Vec<f64>,
    /// Links the user or schedule holds closed.
    pub user_closed: Vec<bool>,
}

fn flow_factor(units: &str) -> Result<f64, ModelError> {
    Ok(match units {
        "LPS" => 1e-3,
        "LPM" => 1e-3 / 60.0,
        "MLD" => 1e3 / 86_400.0,
        "CMH" => 1.0 / 3600.0,
        "CMD" => 1.0 / 86_400.0,
        "CMS" => 1.0,
        other => {
            return err(format!(
                "flow units {other} are not supported yet; use LPS, LPM, MLD, CMH, CMD or CMS"
            ))
        }
    })
}

impl Model {
    pub fn from_network(net: &Network) -> Result<Model, ModelError> {
        let units = net.options.get("UNITS").map_or("GPM", String::as_str);
        let units = units.to_ascii_uppercase();
        let qf = flow_factor(&units)?;
        if let Some(h) = net.options.get("HEADLOSS") {
            if !h.eq_ignore_ascii_case("H-W") {
                return err(format!(
                    "head loss formula {h} is not supported yet; use H-W"
                ));
            }
        }
        if net.nodes.is_empty() {
            return err("the network has no nodes");
        }

        let mut pattern_names: BTreeMap<&str, usize> = BTreeMap::new();
        let mut patterns = Vec::new();
        for (name, values) in &net.patterns {
            if values.is_empty() {
                return err(format!("pattern {name} has no values"));
            }
            pattern_names.insert(name, patterns.len());
            patterns.push(values.clone());
        }
        let default_pattern = net
            .options
            .get("PATTERN")
            .and_then(|p| pattern_names.get(p.as_str()))
            .or_else(|| pattern_names.get("1"))
            .copied();
        let multiplier = match net.options.get("DEMAND MULTIPLIER") {
            Some(v) => v
                .parse::<f64>()
                .map_err(|_| ModelError(format!("bad demand multiplier `{v}`")))?,
            None => 1.0,
        };

        let mut nodes = Vec::new();
        let mut tank_level = Vec::new();
        for n in &net.nodes {
            let (elevation, data, level) = match &n.kind {
                NodeKind::Junction {
                    elevation,
                    base_demand,
                    pattern,
                } => {
                    let p = match pattern {
                        Some(name) => Some(*pattern_names.get(name.as_str()).ok_or_else(|| {
                            ModelError(format!("junction {} uses unknown pattern {name}", n.id))
                        })?),
                        None => default_pattern,
                    };
                    (
                        *elevation,
                        NodeData::Junction {
                            base_demand: base_demand * qf,
                            pattern: p,
                        },
                        0.0,
                    )
                }
                NodeKind::Reservoir { head, .. } => (0.0, NodeData::Reservoir { head: *head }, 0.0),
                NodeKind::Tank {
                    elevation,
                    init_level,
                    min_level,
                    max_level,
                    diameter,
                } => {
                    if *diameter <= 0.0 || max_level < min_level {
                        return err(format!("tank {} has a bad diameter or levels", n.id));
                    }
                    (
                        *elevation,
                        NodeData::Tank {
                            min_level: *min_level,
                            max_level: *max_level,
                            area: pipe_area(*diameter),
                        },
                        *init_level,
                    )
                }
            };
            nodes.push(Node {
                id: n.id.clone(),
                elevation,
                data,
            });
            tank_level.push(level);
        }

        let mut links = Vec::new();
        let mut user_closed = Vec::new();
        for l in &net.links {
            let status = net.statuses.get(&l.id).map(String::as_str);
            let mut closed = matches!(status, Some("CLOSED"));
            let numeric = status.and_then(|s| s.parse::<f64>().ok());
            let data = match &l.kind {
                LinkKind::Pipe {
                    length,
                    diameter,
                    roughness,
                    minor_loss,
                    status: ps,
                } => {
                    let d = diameter / 1000.0;
                    if d <= 0.0 || *length <= 0.0 || *roughness <= 0.0 {
                        return err(format!(
                            "pipe {} needs positive length, diameter and roughness",
                            l.id
                        ));
                    }
                    closed |= *ps == PipeStatus::Closed;
                    if status == Some("OPEN") && *ps == PipeStatus::Closed {
                        closed = false;
                    }
                    LinkData::Pipe {
                        diameter: d,
                        r: 10.667 * length / (roughness.powf(1.852) * d.powf(4.871)),
                        minor: minor_k(*minor_loss, d),
                        check: *ps == PipeStatus::CheckValve,
                    }
                }
                LinkKind::Pump { parameters } => pump_data(net, &l.id, parameters, qf)?,
                LinkKind::Valve {
                    diameter,
                    valve_type,
                    setting,
                    minor_loss,
                } => {
                    let d = diameter / 1000.0;
                    if d <= 0.0 {
                        return err(format!("valve {} needs a positive diameter", l.id));
                    }
                    let setting_text = numeric.map_or(setting.clone(), |v| v.to_string());
                    let value = setting_text.parse::<f64>().map_err(|_| {
                        ModelError(format!("valve {} has a bad setting `{setting}`", l.id))
                    })?;
                    match valve_type.as_str() {
                        "TCV" => LinkData::Tcv {
                            diameter: d,
                            k: minor_k(value, d),
                        },
                        "PRV" => LinkData::Prv {
                            diameter: d,
                            setting: value,
                            k: minor_k(*minor_loss, d),
                        },
                        other => {
                            return err(format!(
                                "valve {}: type {other} is not supported yet (TCV and PRV are)",
                                l.id
                            ))
                        }
                    }
                }
            };
            links.push(Link {
                id: l.id.clone(),
                from: l.from,
                to: l.to,
                data,
            });
            user_closed.push(closed);
        }

        let secs = |key: &str, default: f64| -> Result<f64, ModelError> {
            match net.times.get(key) {
                Some(v) => {
                    parse_time(v).ok_or_else(|| ModelError(format!("bad time `{v}` for {key}")))
                }
                None => Ok(default),
            }
        };
        let pattern_step = secs("PATTERN TIMESTEP", 3600.0)?;
        let report_step = secs("REPORT TIMESTEP", 3600.0)?;
        let hydraulic_step = secs("HYDRAULIC TIMESTEP", 3600.0)?
            .min(pattern_step)
            .min(report_step);
        if hydraulic_step <= 0.0 || pattern_step <= 0.0 || report_step <= 0.0 {
            return err("time steps must be positive");
        }
        let timing = Timing {
            duration: secs("DURATION", 0.0)?,
            hydraulic_step,
            pattern_step,
            pattern_start: secs("PATTERN START", 0.0)?,
            report_step,
            report_start: secs("REPORT START", 0.0)?,
            clock_start: secs("START CLOCKTIME", 0.0)?,
        };

        Ok(Model {
            nodes,
            links,
            patterns,
            timing,
            demand_multiplier: multiplier,
            tank_level,
            user_closed,
        })
    }

    pub fn node_index(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    pub fn link_index(&self, id: &str) -> Option<usize> {
        self.links.iter().position(|l| l.id == id)
    }

    /// Head of a reservoir, or surface head of a tank, else `None`.
    pub fn fixed_head(&self, i: usize) -> Option<f64> {
        match self.nodes[i].data {
            NodeData::Reservoir { head } => Some(head),
            NodeData::Tank { .. } => Some(self.nodes[i].elevation + self.tank_level[i]),
            NodeData::Junction { .. } => None,
        }
    }

    /// Pattern multiplier for pattern `p` at simulation time `t` seconds.
    pub fn pattern_value(&self, p: usize, t: f64) -> f64 {
        let values = &self.patterns[p];
        let step = ((t + self.timing.pattern_start) / self.timing.pattern_step + 1e-9).floor();
        values[(step as usize) % values.len()]
    }

    /// Junction demands at time `t`, m³/s, with patterns applied.
    pub fn demands_at(&self, t: f64) -> Vec<f64> {
        self.nodes
            .iter()
            .map(|n| match n.data {
                NodeData::Junction {
                    base_demand,
                    pattern,
                } => {
                    let m = pattern.map_or(1.0, |p| self.pattern_value(p, t));
                    base_demand * m * self.demand_multiplier
                }
                _ => 0.0,
            })
            .collect()
    }
}

/// Loss coefficient `h = m q²` from a dimensionless K and diameter (m).
fn minor_k(k: f64, d: f64) -> f64 {
    8.0 * k / (std::f64::consts::PI.powi(2) * G * d.powi(4))
}

fn pump_data(
    net: &Network,
    id: &str,
    parameters: &[String],
    qf: f64,
) -> Result<LinkData, ModelError> {
    let keyword = parameters.first().map(|s| s.to_ascii_uppercase());
    if keyword.as_deref() != Some("HEAD") || parameters.len() != 2 {
        return err(format!(
            "pump {id}: only `HEAD curve` pumps are supported yet"
        ));
    }
    let curve = net
        .curves
        .get(&parameters[1])
        .ok_or_else(|| ModelError(format!("pump {id} uses unknown curve {}", parameters[1])))?;
    let pts: Vec<(f64, f64)> = curve.iter().map(|&(q, h)| (q * qf, h)).collect();
    match pts.len() {
        1 => {
            let (q, h) = pts[0];
            if q <= 0.0 || h <= 0.0 {
                return err(format!("pump {id}: curve point must be positive"));
            }
            // Same three-point shape EPANET builds from a single point:
            // shut-off head 4/3 of design head, zero head at twice the flow.
            let h0 = 1.33334 * h;
            let r = (h0 - h) / (q * q);
            Ok(LinkData::Pump {
                h0,
                r,
                n: 2.0,
                design_flow: q,
            })
        }
        3 => {
            let [(q0, h0), (q1, h1), (q2, h2)] = [pts[0], pts[1], pts[2]];
            if q0 != 0.0 || !(q1 > 0.0 && q2 > q1) || !(h0 > h1 && h1 > h2 && h2 >= 0.0) {
                return err(format!(
                    "pump {id}: a three-point curve must start at zero flow and fall with flow"
                ));
            }
            let n = ((h0 - h2) / (h0 - h1)).ln() / (q2 / q1).ln();
            let r = (h0 - h1) / q1.powf(n);
            Ok(LinkData::Pump {
                h0,
                r,
                n,
                design_flow: q1,
            })
        }
        k => err(format!(
            "pump {id}: curves with {k} points are not supported yet (use 1 or 3)"
        )),
    }
}
