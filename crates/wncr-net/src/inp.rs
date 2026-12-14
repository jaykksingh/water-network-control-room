//! EPANET `.inp` reader.
//!
//! The file is a list of `[SECTION]` blocks. Each data line is fields
//! separated by white space; `;` starts a comment. Links may name nodes that
//! appear later in the file, so links are resolved after every line is read.

use std::fmt;

use crate::{Link, LinkKind, Network, Node, NodeKind, PipeStatus};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// 1-based line number.
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

struct RawLink {
    line: usize,
    id: String,
    from: String,
    to: String,
    kind: LinkKind,
}

pub fn parse_inp(text: &str) -> Result<Network, ParseError> {
    let mut net = Network::default();
    let mut raw_links: Vec<RawLink> = Vec::new();
    let mut section = String::new();

    for (index, raw) in text.lines().enumerate() {
        let line_no = index + 1;
        let err = |message: String| ParseError {
            line: line_no,
            message,
        };
        let trimmed = raw.trim();
        if trimmed.starts_with('[') {
            let end = trimmed
                .find(']')
                .ok_or_else(|| err("section name has no closing ]".to_string()))?;
            section = trimmed[1..end].trim().to_ascii_uppercase();
            continue;
        }
        if section == "TITLE" {
            if !trimmed.is_empty() {
                net.title.push(trimmed.to_string());
            }
            continue;
        }
        let data = raw.split(';').next().unwrap_or("");
        let fields: Vec<&str> = data.split_whitespace().collect();
        if fields.is_empty() {
            continue;
        }
        let num = |i: usize, name: &str| -> Result<f64, ParseError> {
            let field = fields
                .get(i)
                .ok_or_else(|| err(format!("missing {name}")))?;
            field
                .parse::<f64>()
                .map_err(|_| err(format!("{name} `{field}` is not a number")))
        };
        let num_or = |i: usize, name: &str, default: f64| -> Result<f64, ParseError> {
            if i < fields.len() {
                num(i, name)
            } else {
                Ok(default)
            }
        };
        let text_at = |i: usize| fields.get(i).map(|s| s.to_string());
        let id = fields[0].to_string();

        match section.as_str() {
            "JUNCTIONS" => net.nodes.push(Node {
                id,
                kind: NodeKind::Junction {
                    elevation: num(1, "elevation")?,
                    base_demand: num_or(2, "demand", 0.0)?,
                    pattern: text_at(3),
                },
            }),
            "RESERVOIRS" => net.nodes.push(Node {
                id,
                kind: NodeKind::Reservoir {
                    head: num(1, "head")?,
                    pattern: text_at(2),
                },
            }),
            "TANKS" => net.nodes.push(Node {
                id,
                kind: NodeKind::Tank {
                    elevation: num(1, "elevation")?,
                    init_level: num(2, "initial level")?,
                    min_level: num(3, "minimum level")?,
                    max_level: num(4, "maximum level")?,
                    diameter: num(5, "diameter")?,
                },
            }),
            "PIPES" | "PUMPS" | "VALVES" => {
                if fields.len() < 3 {
                    return Err(err("a link needs an ID and two node IDs".to_string()));
                }
                let kind = match section.as_str() {
                    "PIPES" => LinkKind::Pipe {
                        length: num(3, "length")?,
                        diameter: num(4, "diameter")?,
                        roughness: num(5, "roughness")?,
                        minor_loss: num_or(6, "minor loss", 0.0)?,
                        status: match fields.get(7).map(|s| s.to_ascii_uppercase()).as_deref() {
                            None | Some("OPEN") => PipeStatus::Open,
                            Some("CLOSED") => PipeStatus::Closed,
                            Some("CV") => PipeStatus::CheckValve,
                            Some(other) => {
                                return Err(err(format!("unknown pipe status `{other}`")))
                            }
                        },
                    },
                    "PUMPS" => LinkKind::Pump {
                        parameters: fields[3..].iter().map(|s| s.to_string()).collect(),
                    },
                    _ => LinkKind::Valve {
                        diameter: num(3, "diameter")?,
                        valve_type: text_at(4)
                            .ok_or_else(|| err("missing valve type".to_string()))?
                            .to_ascii_uppercase(),
                        setting: text_at(5)
                            .ok_or_else(|| err("missing valve setting".to_string()))?,
                        minor_loss: num_or(6, "minor loss", 0.0)?,
                    },
                };
                raw_links.push(RawLink {
                    line: line_no,
                    id,
                    from: fields[1].to_string(),
                    to: fields[2].to_string(),
                    kind,
                });
            }
            "PATTERNS" => {
                let values = (1..fields.len())
                    .map(|i| num(i, "multiplier"))
                    .collect::<Result<Vec<f64>, _>>()?;
                net.patterns.entry(id).or_default().extend(values);
            }
            "CURVES" => {
                let point = (num(1, "x value")?, num(2, "y value")?);
                net.curves.entry(id).or_default().push(point);
            }
            "OPTIONS" => {
                if fields.len() >= 2 {
                    let key = fields[..fields.len() - 1].join(" ").to_ascii_uppercase();
                    net.options
                        .insert(key, fields[fields.len() - 1].to_string());
                }
            }
            "TIMES" => {
                let key_words = if fields[0].eq_ignore_ascii_case("DURATION") {
                    1
                } else {
                    2
                };
                if fields.len() > key_words {
                    let key = fields[..key_words].join(" ").to_ascii_uppercase();
                    net.times.insert(key, fields[key_words..].join(" "));
                }
            }
            "STATUS" => {
                if fields.len() >= 2 {
                    net.statuses.insert(id, fields[1].to_ascii_uppercase());
                }
            }
            "END" => break,
            "" => return Err(err("data before the first [SECTION]".to_string())),
            other => {
                net.unsupported_sections.insert(other.to_string());
            }
        }
    }

    for raw in raw_links {
        let find = |id: &str| {
            net.node_index(id).ok_or_else(|| ParseError {
                line: raw.line,
                message: format!("link {} names unknown node {id}", raw.id),
            })
        };
        let from = find(&raw.from)?;
        let to = find(&raw.to)?;
        net.links.push(Link {
            id: raw.id,
            from,
            to,
            kind: raw.kind,
        });
    }
    Ok(net)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../../examples/two-zone.inp");

    #[test]
    fn reads_the_example_network() {
        let net = parse_inp(EXAMPLE).unwrap();
        let junctions = net.count_nodes(|k| matches!(k, NodeKind::Junction { .. }));
        let reservoirs = net.count_nodes(|k| matches!(k, NodeKind::Reservoir { .. }));
        let tanks = net.count_nodes(|k| matches!(k, NodeKind::Tank { .. }));
        assert_eq!((junctions, reservoirs, tanks), (7, 1, 1));

        let pipes = net.count_links(|k| matches!(k, LinkKind::Pipe { .. }));
        let pumps = net.count_links(|k| matches!(k, LinkKind::Pump { .. }));
        let valves = net.count_links(|k| matches!(k, LinkKind::Valve { .. }));
        assert_eq!((pipes, pumps, valves), (8, 1, 1));

        assert!((net.total_base_demand() - 5.5).abs() < 1e-12);
        assert_eq!(net.patterns["DAY"].len(), 24);
        assert_eq!(net.curves["CURVE-1"], vec![(50.0, 45.0)]);
        assert_eq!(net.options["UNITS"], "LPS");
        assert_eq!(net.title.len(), 3);
        assert!(net.unsupported_sections.is_empty());
    }

    #[test]
    fn links_point_at_the_right_nodes() {
        let net = parse_inp(EXAMPLE).unwrap();
        let p3 = net.links.iter().find(|l| l.id == "P-3").unwrap();
        assert_eq!(net.nodes[p3.from].id, "J-A1");
        assert_eq!(net.nodes[p3.to].id, "J-A2");
        let p6 = net.links.iter().find(|l| l.id == "P-6").unwrap();
        assert!(matches!(
            p6.kind,
            LinkKind::Pipe {
                status: PipeStatus::Closed,
                ..
            }
        ));
    }

    #[test]
    fn reads_times_and_status() {
        let net = parse_inp(EXAMPLE).unwrap();
        assert_eq!(net.times["DURATION"], "24:00");
        assert_eq!(net.times["HYDRAULIC TIMESTEP"], "1:00");
        let net = parse_inp("[JUNCTIONS]\nA 1\n[STATUS]\nP1 closed\nPU 0.8\n").unwrap();
        assert_eq!(net.statuses["P1"], "CLOSED");
        assert_eq!(net.statuses["PU"], "0.8");
    }

    #[test]
    fn links_may_come_before_their_nodes() {
        let text = "[PIPES]\nP1 A B 100 200 120\n[JUNCTIONS]\nA 10\nB 12 0.5\n";
        let net = parse_inp(text).unwrap();
        assert_eq!(net.links[0].from, 0);
        assert_eq!(net.links[0].to, 1);
    }

    #[test]
    fn errors_name_the_line() {
        let unknown = parse_inp("[JUNCTIONS]\nA 10\n[PIPES]\nP1 A NOPE 100 200 120\n").unwrap_err();
        assert_eq!(unknown.line, 4);
        assert!(unknown.message.contains("unknown node NOPE"));

        let bad = parse_inp("[JUNCTIONS]\nA ten\n").unwrap_err();
        assert_eq!(bad.to_string(), "line 2: elevation `ten` is not a number");

        let early = parse_inp("A 10\n").unwrap_err();
        assert_eq!(early.line, 1);
    }

    #[test]
    fn unknown_sections_are_recorded_not_dropped() {
        let net = parse_inp("[JUNCTIONS]\nA 10\n[EMITTERS]\nA 0.5\n").unwrap();
        assert!(net.unsupported_sections.contains("EMITTERS"));
    }
}
