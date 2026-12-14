//! Solver tests against hand calculations, and against EPANET 2.2 values
//! recorded with tools/check/compare_epanet.py on the example networks.

use wncr_hydraulics::{hazen_williams, Inputs, LinkState, Model, Solution, G};
use wncr_net::parse_inp;

fn model(text: &str) -> Model {
    Model::from_network(&parse_inp(text).unwrap()).unwrap()
}

fn solve(m: &Model, t: f64) -> Solution {
    let d = m.demands_at(t);
    let sol = m
        .solve(
            &Inputs {
                demands: &d,
                emitters: &[],
            },
            None,
        )
        .unwrap();
    assert!(sol.converged);
    sol
}

fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
}

#[test]
fn one_pipe_loses_the_hazen_williams_head() {
    let m = model(
        "[RESERVOIRS]\nR 100\n[JUNCTIONS]\nJ 10 100\n\
         [PIPES]\nP R J 1000 300 100\n[OPTIONS]\nUnits LPS\n",
    );
    let s = solve(&m, 0.0);
    close(s.flows[0], 0.1, 1e-9);
    let loss = hazen_williams(0.1, 1000.0, 0.3, 100.0);
    close(s.heads[1], 100.0 - loss, 1e-6);
}

#[test]
fn parallel_pipes_share_flow_by_their_resistance() {
    let m = model(
        "[RESERVOIRS]\nR 50\n[JUNCTIONS]\nJ 0 60\n\
         [PIPES]\nA R J 800 200 110\nB R J 800 300 110\n[OPTIONS]\nUnits LPS\n",
    );
    let s = solve(&m, 0.0);
    close(s.flows[0] + s.flows[1], 0.06, 1e-9);
    let ha = hazen_williams(s.flows[0], 800.0, 0.2, 110.0);
    let hb = hazen_williams(s.flows[1], 800.0, 0.3, 110.0);
    close(ha, hb, 1e-6);
    assert!(s.flows[1] > s.flows[0]);
}

#[test]
fn a_loop_conserves_flow_at_every_junction() {
    let m = model(
        "[RESERVOIRS]\nR 80\n[JUNCTIONS]\nA 10 10\nB 10 15\nC 10 20\nD 10 5\n\
         [PIPES]\nP1 R A 500 250 120\nP2 A B 400 150 100\nP3 A C 450 150 100\n\
         P4 B D 300 100 100\nP5 C D 350 100 100\nP6 B C 200 100 100\n\
         [OPTIONS]\nUnits LPS\n",
    );
    let s = solve(&m, 0.0);
    let demands = m.demands_at(0.0);
    for (i, n) in m.nodes.iter().enumerate() {
        if n.id == "R" {
            continue;
        }
        let mut net = 0.0;
        for (k, l) in m.links.iter().enumerate() {
            if l.to == i {
                net += s.flows[k];
            }
            if l.from == i {
                net -= s.flows[k];
            }
        }
        close(net, demands[i], 1e-9);
    }
}

#[test]
fn a_pump_runs_where_its_curve_meets_the_system() {
    // Reservoir at 0 m; the pump lifts water to a tank whose surface is at 32 m.
    let m = model(
        "[RESERVOIRS]\nR 0\n[JUNCTIONS]\nJ 0 0\n[TANKS]\nT 30 2 0 5 10\n\
         [PIPES]\nP1 R J 10 300 130\n\
         [PUMPS]\nPU J T HEAD C\n[CURVES]\nC 50 40\n[OPTIONS]\nUnits LPS\n",
    );
    let s = solve(&m, 0.0);
    let q = s.flows[1];
    assert!(q > 0.0);
    let h0 = 1.33334 * 40.0;
    let r = (h0 - 40.0) / (0.05 * 0.05);
    // Head gained across the pump equals the curve at the solved flow.
    close(h0 - r * q * q, s.heads[2] - s.heads[1], 1e-6);
    close(s.heads[2], 32.0, 1e-9);
}

#[test]
fn a_closed_pipe_cuts_off_what_is_behind_it() {
    let m = model(
        "[RESERVOIRS]\nR 50\n[JUNCTIONS]\nA 0 5\nB 0 5\n\
         [PIPES]\nP1 R A 100 200 120\nP2 A B 100 200 120 0 Closed\n[OPTIONS]\nUnits LPS\n",
    );
    let s = solve(&m, 0.0);
    assert!(s.isolated[2] && !s.isolated[1]);
    assert_eq!(s.heads[2], 0.0);
    assert_eq!(s.flows[1], 0.0);
}

#[test]
fn a_check_valve_stops_reverse_flow() {
    let m = model(
        "[RESERVOIRS]\nHI 60\nLO 20\n[JUNCTIONS]\nJ 0 0\n\
         [PIPES]\nP1 HI J 100 200 120\nCV1 LO J 100 200 120 0 CV\n[OPTIONS]\nUnits LPS\n",
    );
    let s = solve(&m, 0.0);
    assert_eq!(s.states[1], LinkState::Closed);
    close(s.flows[1], 0.0, 1e-9);
    close(s.heads[2], 60.0, 1e-3);
}

#[test]
fn a_pressure_reducing_valve_holds_its_setting() {
    let m = model(
        "[RESERVOIRS]\nR 100\n[JUNCTIONS]\nU 10 0\nD 10 20\nE 8 10\n\
         [PIPES]\nP1 R U 200 300 120\nP2 D E 300 150 120\n\
         [VALVES]\nV U D 200 PRV 25 0\n[OPTIONS]\nUnits LPS\n",
    );
    let s = solve(&m, 0.0);
    assert_eq!(s.states[2], LinkState::Active);
    close(s.heads[m.node_index("D").unwrap()], 35.0, 1e-6);
    close(s.flows[2], 0.030, 1e-9);
}

#[test]
fn a_throttle_valve_adds_its_loss() {
    let m = model(
        "[RESERVOIRS]\nR 50\n[JUNCTIONS]\nA 0 0\nJ 0 20\n\
         [PIPES]\nP R A 100 200 120\n\
         [VALVES]\nV A J 200 TCV 10 0\n[OPTIONS]\nUnits LPS\n",
    );
    let s = solve(&m, 0.0);
    let pipe = hazen_williams(0.02, 100.0, 0.2, 120.0);
    let valve = 8.0 * 10.0 * 0.02f64.powi(2) / (std::f64::consts::PI.powi(2) * G * 0.2f64.powi(4));
    close(
        s.heads[m.node_index("J").unwrap()],
        50.0 - pipe - valve,
        1e-6,
    );
}

#[test]
fn a_tank_drains_at_the_demand_rate_and_stops_at_its_minimum() {
    let mut m = model(
        "[RESERVOIRS]\nR 0\n[JUNCTIONS]\nJ 0 10\n[TANKS]\nT 20 2 0.5 5 10\n\
         [PIPES]\nP T J 100 200 120\nCL R J 100 200 120 0 Closed\n\
         [TIMES]\nDuration 6:00\nHydraulic Timestep 1:00\nReport Timestep 1:00\n\
         [OPTIONS]\nUnits LPS\n",
    );
    let snaps = m.run_extended().unwrap();
    assert_eq!(snaps.len(), 7);
    let area = std::f64::consts::PI * 25.0;
    let t = m.node_index("T").unwrap();
    // 10 L/s for one hour from a 10 m wide tank.
    close(snaps[1].tank_level[t], 2.0 - 0.010 * 3600.0 / area, 1e-6);
    // 1.5 m above the minimum lasts 1.5 * area / 0.01 s, about 3.27 h.
    close(snaps[4].tank_level[t], 0.5, 1e-6);
    assert!(snaps[6].solution.flows[0].abs() < 1e-9);
}

#[test]
fn demands_follow_the_pattern() {
    let mut m = model(
        "[RESERVOIRS]\nR 50\n[JUNCTIONS]\nJ 0 10 P\n[PIPES]\nA R J 100 200 120\n\
         [PATTERNS]\nP 0.5 1 2\n[TIMES]\nDuration 3:00\nPattern Timestep 1:00\n\
         [OPTIONS]\nUnits LPS\n",
    );
    let snaps = m.run_extended().unwrap();
    let flows: Vec<f64> = snaps.iter().map(|s| s.solution.flows[0]).collect();
    close(flows[0], 0.005, 1e-9);
    close(flows[1], 0.010, 1e-9);
    close(flows[2], 0.020, 1e-9);
    close(flows[3], 0.005, 1e-9);
}

#[test]
fn unsupported_input_is_refused_not_guessed() {
    let gpm =
        parse_inp("[RESERVOIRS]\nR 5\n[JUNCTIONS]\nJ 0 1\n[PIPES]\nP R J 10 10 100\n").unwrap();
    assert!(Model::from_network(&gpm).unwrap_err().0.contains("GPM"));
    let psv = parse_inp(
        "[RESERVOIRS]\nR 5\n[JUNCTIONS]\nJ 0 1\n[VALVES]\nV R J 100 PSV 10 0\n[OPTIONS]\nUnits LPS\n",
    )
    .unwrap();
    assert!(Model::from_network(&psv).unwrap_err().0.contains("PSV"));
}

const TWO_ZONE: &str = include_str!("../../../examples/two-zone.inp");
const WARD: &str = include_str!("../../../examples/ward.inp");

#[test]
fn two_zone_matches_epanet_at_the_start() {
    // EPANET 2.2 through wntr 1.5.0: heads in m, pump flow in L/s.
    let m = model(TWO_ZONE);
    let s = solve(&m, 0.0);
    let head = |id: &str| s.heads[m.node_index(id).unwrap()];
    close(head("J-PUMP"), 11.986122, 2e-3);
    close(head("J-A1"), 50.998062, 2e-3);
    close(head("J-A2"), 50.994347, 2e-3);
    close(head("J-B1"), 50.998051, 2e-3);
    close(
        s.flows[m.link_index("PUMP-1").unwrap()] * 1000.0,
        59.141,
        5e-3,
    );
}

#[test]
fn ward_pressure_reducing_valve_is_active_and_holds_28_m() {
    let m = model(WARD);
    let s = solve(&m, 0.0);
    let k = m.link_index("PRV-S").unwrap();
    assert_eq!(s.states[k], LinkState::Active);
    let sp = m.node_index("J-SP").unwrap();
    close(s.heads[sp] - m.nodes[sp].elevation, 28.0, 1e-6);
}

#[test]
fn two_zone_tank_fills_then_holds_near_full() {
    let mut m = model(TWO_ZONE);
    let snaps = m.run_extended().unwrap();
    assert_eq!(snaps.len(), 25);
    let t = m.node_index("TANK-1").unwrap();
    close(snaps[1].tank_level[t], 4.16, 0.01);
    for s in &snaps[3..] {
        assert!(s.tank_level[t] > 5.7 && s.tank_level[t] <= 6.0);
    }
}
