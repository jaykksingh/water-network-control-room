//! Intermittent supply: a zone valve opens for a few hours and every house
//! fills its own tank through its connection.
//!
//! **Household tank.** A house connects to the main at its junction. The
//! connection passes `k * sqrt(head)` of water, where `head` is the pressure
//! head in the main above the height of the tank's inlet, so houses on low
//! ground or near the source get more. A float valve closes the inlet once
//! the tank is full, and it stays closed for the rest of the window. The
//! house draws its daily use from the tank all the time.
//!
//! Houses with the same junction, class and tank behave identically, so a
//! group is simulated as one representative house times a count. The
//! pressure the groups draw is fed back into the network solve, so houses
//! compete for the same water.

use std::fmt;

use wncr_hydraulics::{Emitter, Inputs, Model, NodeData, Solution};

/// Water use per person per day that the equity measures compare against, L.
pub const DEFAULT_NORM_LPCD: f64 = 135.0;

#[derive(Debug, Clone, PartialEq)]
pub struct SupplyError(pub String);

impl fmt::Display for SupplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SupplyError {}

fn err<T>(msg: impl Into<String>) -> Result<T, SupplyError> {
    Err(SupplyError(msg.into()))
}

/// A group of identical houses at one junction.
#[derive(Debug, Clone, PartialEq)]
pub struct HouseGroup {
    pub junction: String,
    pub class: String,
    pub houses: u32,
    pub persons: f64,
    /// Tank capacity per house, litres.
    pub tank_litres: f64,
    /// Height of the tank inlet above the junction's ground level, m.
    pub inlet_height: f64,
    /// Connection flow at 10 m of head above the inlet, litres per minute.
    pub connection_lpm: f64,
    /// Fraction of the tank full when the window opens.
    pub initial_fill: f64,
}

/// A supply scenario: which valves are the zone valves, and who lives where.
#[derive(Debug, Clone, PartialEq)]
pub struct Scenario {
    pub valves: Vec<String>,
    pub groups: Vec<HouseGroup>,
    /// Litres per person per day the equity measures compare against.
    pub norm_lpcd: f64,
}

/// Reads a scenario file. Each line is one of
///
/// ```text
/// valve  LINK-ID
/// norm   LITRES_PER_PERSON_PER_DAY
/// house  JUNCTION CLASS HOUSES PERSONS TANK_L INLET_M CONN_LPM [INITIAL_FILL]
/// ```
///
/// Text after `;` is a comment.
pub fn parse_scenario(text: &str) -> Result<Scenario, SupplyError> {
    let mut sc = Scenario {
        valves: Vec::new(),
        groups: Vec::new(),
        norm_lpcd: DEFAULT_NORM_LPCD,
    };
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let fields: Vec<&str> = raw
            .split(';')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .collect();
        let Some(&keyword) = fields.first() else {
            continue;
        };
        let num = |k: usize, name: &str| -> Result<f64, SupplyError> {
            let f = fields
                .get(k)
                .ok_or_else(|| SupplyError(format!("line {line}: missing {name}")))?;
            f.parse::<f64>()
                .map_err(|_| SupplyError(format!("line {line}: {name} `{f}` is not a number")))
        };
        match keyword.to_ascii_lowercase().as_str() {
            "valve" => sc.valves.push(
                fields
                    .get(1)
                    .ok_or_else(|| SupplyError(format!("line {line}: missing valve ID")))?
                    .to_string(),
            ),
            "norm" => sc.norm_lpcd = num(1, "litres per person per day")?,
            "house" => {
                if fields.len() < 8 {
                    return err(format!(
                        "line {line}: house needs JUNCTION CLASS HOUSES PERSONS TANK_L INLET_M CONN_LPM"
                    ));
                }
                let g = HouseGroup {
                    junction: fields[1].to_string(),
                    class: fields[2].to_string(),
                    houses: num(3, "houses")? as u32,
                    persons: num(4, "persons")?,
                    tank_litres: num(5, "tank litres")?,
                    inlet_height: num(6, "inlet height")?,
                    connection_lpm: num(7, "connection flow")?,
                    initial_fill: if fields.len() > 8 {
                        num(8, "initial fill")?
                    } else {
                        0.2
                    },
                };
                if g.houses == 0
                    || g.persons <= 0.0
                    || g.tank_litres <= 0.0
                    || g.connection_lpm <= 0.0
                    || !(0.0..=1.0).contains(&g.initial_fill)
                {
                    return err(format!("line {line}: house values out of range"));
                }
                sc.groups.push(g);
            }
            other => return err(format!("line {line}: unknown entry `{other}`")),
        }
    }
    if sc.groups.is_empty() {
        return err("the scenario has no `house` lines");
    }
    Ok(sc)
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Window opens at this time of day, seconds.
    pub open: f64,
    /// Window length, seconds.
    pub duration: f64,
    /// Time step, seconds.
    pub step: f64,
}

#[derive(Debug, Clone)]
pub struct GroupResult {
    pub group: HouseGroup,
    /// Seconds after opening when the float valve closed, if it did.
    pub filled_after: Option<f64>,
    /// Litres per person delivered into the tanks during the window.
    pub litres_per_person: f64,
    /// Tank fill at close, 0 to 1.
    pub fill_at_close: f64,
    /// Seconds the connection had water at the tap.
    pub water_seconds: f64,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub options: Options,
    pub valves: Vec<String>,
    pub groups: Vec<GroupResult>,
    /// Share of houses whose tank is full at close.
    pub share_full: f64,
    /// Gini coefficient of litres per person delivered, over people.
    pub gini: f64,
    /// Share of people who received at least the daily norm in the window.
    pub share_meeting_norm: f64,
    pub norm_lpcd: f64,
    /// Total delivered into household tanks, m³.
    pub delivered_m3: f64,
    /// Network tanks: id, level at open, level at close, metres.
    pub tanks: Vec<(String, f64, f64)>,
    /// Steps where the network solve did not converge.
    pub unconverged_steps: usize,
}

/// Gini coefficient of `values` with `weights` (0 is equal shares, near 1
/// is one holder).
pub fn weighted_gini(values: &[f64], weights: &[f64]) -> f64 {
    let total: f64 = weights.iter().sum();
    let mass: f64 = values.iter().zip(weights).map(|(v, w)| v * w).sum();
    if total <= 0.0 || mass <= 0.0 {
        return 0.0;
    }
    let mut diff = 0.0;
    for (i, (vi, wi)) in values.iter().zip(weights).enumerate() {
        for (vj, wj) in values[..i].iter().zip(&weights[..i]) {
            diff += 2.0 * wi * wj * (vi - vj).abs();
        }
    }
    diff / (2.0 * (mass / total) * total * total)
}

struct State {
    node: usize,
    emitter_coeff: f64,
    threshold: f64,
    level: f64,
    filled_after: Option<f64>,
    delivered: f64,
    water_seconds: f64,
}

/// Simulates one supply window. The zone valves start closed, open at
/// `options.open`, and close at the end.
pub fn run(
    model: &mut Model,
    scenario: &Scenario,
    valves: &[String],
    options: Options,
) -> Result<Report, SupplyError> {
    if options.step <= 0.0 || options.duration <= 0.0 {
        return err("the window and the step must be positive");
    }
    let mut valve_ix = Vec::new();
    for v in valves {
        valve_ix.push(
            model
                .link_index(v)
                .ok_or_else(|| SupplyError(format!("no link named {v} in the network")))?,
        );
    }
    let mut states = Vec::new();
    for g in &scenario.groups {
        let node = model
            .node_index(&g.junction)
            .ok_or_else(|| SupplyError(format!("no node named {}", g.junction)))?;
        if !matches!(model.nodes[node].data, NodeData::Junction { .. }) {
            return err(format!("{} is not a junction", g.junction));
        }
        states.push(State {
            node,
            emitter_coeff: f64::from(g.houses) * g.connection_lpm / 60_000.0 / 10f64.sqrt(),
            threshold: model.nodes[node].elevation + g.inlet_height,
            level: g.tank_litres * g.initial_fill,
            filled_after: None,
            delivered: 0.0,
            water_seconds: 0.0,
        });
    }

    for &v in &valve_ix {
        model.user_closed[v] = false;
    }
    let tank_ids: Vec<usize> = (0..model.nodes.len())
        .filter(|&i| matches!(model.nodes[i].data, NodeData::Tank { .. }))
        .collect();
    let start_levels: Vec<f64> = tank_ids.iter().map(|&i| model.tank_level[i]).collect();

    let steps = (options.duration / options.step).ceil() as usize;
    let mut warm: Option<Solution> = None;
    let mut unconverged = 0;
    for s in 0..steps {
        let t = s as f64 * options.step;
        let dt = options.step.min(options.duration - t);
        let demands = model.demands_at(options.open + t);
        let mut emitters: Vec<Vec<Emitter>> = vec![Vec::new(); model.nodes.len()];
        for st in states.iter().filter(|st| st.filled_after.is_none()) {
            emitters[st.node].push(Emitter {
                coeff: st.emitter_coeff,
                threshold: st.threshold,
            });
        }
        let sol = model
            .solve(
                &Inputs {
                    demands: &demands,
                    emitters: &emitters,
                },
                warm.as_ref(),
            )
            .map_err(|e| SupplyError(e.to_string()))?;
        if !sol.converged {
            unconverged += 1;
        }
        for (st, g) in states.iter_mut().zip(&scenario.groups) {
            let draw = g.persons * scenario.norm_lpcd / 86_400.0 * dt;
            let mut inflow = 0.0;
            if st.filled_after.is_none() {
                let e = Emitter {
                    coeff: st.emitter_coeff,
                    threshold: st.threshold,
                };
                let per_house =
                    e.flow_and_slope(sol.heads[st.node]).0.max(0.0) * 1000.0 / f64::from(g.houses);
                if per_house > 0.0 {
                    st.water_seconds += dt;
                }
                inflow = per_house * dt;
                let room = g.tank_litres - st.level + draw.min(st.level);
                if inflow >= room {
                    let frac = if inflow > 0.0 { room / inflow } else { 0.0 };
                    st.filled_after = Some(t + frac * dt);
                    inflow = room;
                }
            }
            st.level = (st.level + inflow - draw).clamp(0.0, g.tank_litres);
            if st.filled_after.is_some() {
                st.level = g.tank_litres;
            }
            st.delivered += inflow;
        }
        model.advance_tanks(&sol, dt);
        warm = Some(sol);
    }
    for &v in &valve_ix {
        model.user_closed[v] = true;
    }

    let groups: Vec<GroupResult> = states
        .iter()
        .zip(&scenario.groups)
        .map(|(st, g)| GroupResult {
            group: g.clone(),
            filled_after: st.filled_after,
            litres_per_person: st.delivered / g.persons,
            fill_at_close: st.level / g.tank_litres,
            water_seconds: st.water_seconds,
        })
        .collect();
    let houses: f64 = groups.iter().map(|r| f64::from(r.group.houses)).sum();
    let full: f64 = groups
        .iter()
        .filter(|r| r.filled_after.is_some())
        .map(|r| f64::from(r.group.houses))
        .sum();
    let people: Vec<f64> = groups
        .iter()
        .map(|r| f64::from(r.group.houses) * r.group.persons)
        .collect();
    let per_person: Vec<f64> = groups.iter().map(|r| r.litres_per_person).collect();
    let meeting: f64 = groups
        .iter()
        .zip(&people)
        .filter(|(r, _)| r.litres_per_person >= scenario.norm_lpcd)
        .map(|(_, p)| p)
        .sum();
    let delivered_m3 = states
        .iter()
        .zip(&scenario.groups)
        .map(|(st, g)| st.delivered * f64::from(g.houses))
        .sum::<f64>()
        / 1000.0;
    Ok(Report {
        options,
        valves: valves.to_vec(),
        share_full: full / houses,
        gini: weighted_gini(&per_person, &people),
        share_meeting_norm: meeting / people.iter().sum::<f64>(),
        norm_lpcd: scenario.norm_lpcd,
        delivered_m3,
        tanks: tank_ids
            .iter()
            .zip(&start_levels)
            .map(|(&i, &l0)| (model.nodes[i].id.clone(), l0, model.tank_level[i]))
            .collect(),
        groups,
        unconverged_steps: unconverged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wncr_net::parse_inp;

    /// Reservoir at 40 m feeding one junction at 0 m through a 200 mm pipe
    /// behind a closed zone valve.
    const ONE_PIPE: &str = "[RESERVOIRS]\nR 40\n[JUNCTIONS]\nJ 0 0\nM 0 0\n\
        [PIPES]\nP R M 100 300 130\nZV M J 5 300 130\n[OPTIONS]\nUnits LPS\n";

    fn opts(hours: f64) -> Options {
        Options {
            open: 6.0 * 3600.0,
            duration: hours * 3600.0,
            step: 10.0,
        }
    }

    fn scenario(houses: u32) -> Scenario {
        parse_scenario(&format!("valve ZV\nhouse J flat {houses} 4 1000 6 20 0\n")).unwrap()
    }

    #[test]
    fn one_house_fills_at_the_connection_rate() {
        let mut model = Model::from_network(&parse_inp(ONE_PIPE).unwrap()).unwrap();
        let sc = scenario(1);
        let r = run(&mut model, &sc, &sc.valves, opts(1.0)).unwrap();
        // 34 m of head above the inlet: 20 L/min * sqrt(34/10) = 36.9 L/min,
        // so 1000 L takes about 27 minutes (the mains lose a little head).
        let minutes = r.groups[0].filled_after.unwrap() / 60.0;
        assert!(
            (26.0..29.0).contains(&minutes),
            "filled after {minutes} min"
        );
        assert_eq!(r.share_full, 1.0);
        // 1000 L fills the tank, plus a little the house drew meanwhile.
        assert!((250.0..256.0).contains(&r.groups[0].litres_per_person));
    }

    #[test]
    fn many_houses_fill_slower_because_they_share_the_main() {
        let fill = |houses: u32| {
            let mut model = Model::from_network(&parse_inp(ONE_PIPE).unwrap()).unwrap();
            let sc = scenario(houses);
            let r = run(&mut model, &sc, &sc.valves, opts(2.0)).unwrap();
            r.groups[0].filled_after.unwrap()
        };
        assert!(fill(2000) > fill(1) + 30.0);
    }

    #[test]
    fn a_short_window_leaves_tanks_unfilled() {
        let mut model = Model::from_network(&parse_inp(ONE_PIPE).unwrap()).unwrap();
        let sc = scenario(1);
        let r = run(&mut model, &sc, &sc.valves, opts(0.25)).unwrap();
        assert!(r.groups[0].filled_after.is_none());
        assert_eq!(r.share_full, 0.0);
        assert!((0.3..0.7).contains(&r.groups[0].fill_at_close));
    }

    #[test]
    fn a_house_above_the_pressure_gets_nothing() {
        let mut model = Model::from_network(&parse_inp(ONE_PIPE).unwrap()).unwrap();
        let sc = parse_scenario("valve ZV\nhouse J high 10 4 1000 60 20 0\n").unwrap();
        let r = run(&mut model, &sc, &sc.valves, opts(1.0)).unwrap();
        assert_eq!(r.groups[0].litres_per_person, 0.0);
    }

    #[test]
    fn the_gini_of_equal_shares_is_zero_and_of_one_holder_is_high() {
        assert!(weighted_gini(&[5.0, 5.0, 5.0], &[1.0, 2.0, 3.0]).abs() < 1e-12);
        let g = weighted_gini(&[0.0, 0.0, 0.0, 10.0], &[1.0; 4]);
        assert!((g - 0.75).abs() < 1e-12, "{g}");
    }

    #[test]
    fn scenario_errors_name_the_line() {
        let e = parse_scenario("valve ZV\nhouse J flat x 4 1000 6 20\n").unwrap_err();
        assert!(e.0.starts_with("line 2:"), "{e}");
        assert!(parse_scenario("nonsense 1\n").is_err());
        assert!(parse_scenario("valve ZV\n").is_err());
    }
}
