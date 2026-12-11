//! Water network model and a reader for EPANET's `.inp` input format.
//!
//! The reader is written from the EPANET 2.2 user manual's description of the
//! format. It reads the sections a hydraulic model needs and records any
//! other section it meets, so nothing is dropped silently.
//!
//! Values are kept in the file's own units; the `UNITS` option (for example
//! `LPS` or `GPM`) says which. Conversion happens in the solver.

mod inp;

use std::collections::{BTreeMap, BTreeSet};

pub use inp::{parse_inp, ParseError};

#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    Junction {
        elevation: f64,
        base_demand: f64,
        pattern: Option<String>,
    },
    Reservoir {
        head: f64,
        pattern: Option<String>,
    },
    Tank {
        elevation: f64,
        init_level: f64,
        min_level: f64,
        max_level: f64,
        diameter: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    pub kind: NodeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipeStatus {
    Open,
    Closed,
    /// Check valve: flow only from the first node to the second.
    CheckValve,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LinkKind {
    Pipe {
        length: f64,
        diameter: f64,
        roughness: f64,
        minor_loss: f64,
        status: PipeStatus,
    },
    Pump {
        /// Keyword and value pairs, e.g. `HEAD CURVE-1` or `POWER 50`.
        parameters: Vec<String>,
    },
    Valve {
        diameter: f64,
        /// PRV, PSV, PBV, FCV, TCV or GPV.
        valve_type: String,
        setting: String,
        minor_loss: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub id: String,
    /// Index into [`Network::nodes`].
    pub from: usize,
    pub to: usize,
    pub kind: LinkKind,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Network {
    pub title: Vec<String>,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    /// Pattern ID to multipliers, in time-step order.
    pub patterns: BTreeMap<String, Vec<f64>>,
    /// Curve ID to (x, y) points.
    pub curves: BTreeMap<String, Vec<(f64, f64)>>,
    /// Option name (upper case) to value, e.g. `UNITS` to `LPS`.
    pub options: BTreeMap<String, String>,
    /// Sections present in the file that this reader does not handle yet.
    pub unsupported_sections: BTreeSet<String>,
}

impl Network {
    pub fn node_index(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    pub fn count_nodes(&self, f: impl Fn(&NodeKind) -> bool) -> usize {
        self.nodes.iter().filter(|n| f(&n.kind)).count()
    }

    pub fn count_links(&self, f: impl Fn(&LinkKind) -> bool) -> usize {
        self.links.iter().filter(|l| f(&l.kind)).count()
    }

    /// Total base demand over all junctions, in the file's flow units.
    pub fn total_base_demand(&self) -> f64 {
        self.nodes
            .iter()
            .map(|n| match n.kind {
                NodeKind::Junction { base_demand, .. } => base_demand,
                _ => 0.0,
            })
            .sum()
    }
}
