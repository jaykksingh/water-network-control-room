//! `wncr`: command-line tools for Water Network Control Room.

use std::process::ExitCode;

use wncr_hydraulics::{hazen_williams, LinkState, Model, NodeData, Snapshot};
use wncr_net::{parse_inp, LinkKind, NodeKind};

const USAGE: &str = "\
Water Network Control Room

USAGE:
    wncr inp-info FILE.inp
    wncr headloss Q_LPS LENGTH_M DIAMETER_MM C
    wncr solve FILE.inp [--hours N] [--at HH:MM] [--csv DIR]
    wncr supply FILE.inp [--open HH:MM] [--hours N] [--houses FILE] [--valve ID]...

COMMANDS:
    inp-info   Read an EPANET input file and summarise the network
    headloss   Hazen-Williams head loss for one pipe
    solve      Solve the network: heads, pressures and flows (steady state, or
               extended period with --hours N, which adds a tank-level table)
    supply     Open the zone valves for a window and fill household tanks:
               when each group filled, share of full tanks, equity";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("inp-info") => inp_info(&args[1..]),
        Some("headloss") => headloss(&args[1..]),
        Some("solve") => solve(&args[1..]),
        Some("supply") => supply(&args[1..]),
        None | Some("help" | "--help" | "-h") => {
            println!("{USAGE}");
            Ok(())
        }
        Some(other) => Err(format!("unknown command `{other}`\n\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn inp_info(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("give an .inp file")?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let net = parse_inp(&text).map_err(|e| format!("{path}: {e}"))?;
    let units = net
        .options
        .get("UNITS")
        .map_or("GPM (default)", String::as_str);

    println!("{path}");
    if let Some(title) = net.title.first() {
        println!("  {title}");
    }
    println!(
        "  nodes: {} junctions, {} reservoirs, {} tanks",
        net.count_nodes(|k| matches!(k, NodeKind::Junction { .. })),
        net.count_nodes(|k| matches!(k, NodeKind::Reservoir { .. })),
        net.count_nodes(|k| matches!(k, NodeKind::Tank { .. })),
    );
    println!(
        "  links: {} pipes, {} pumps, {} valves",
        net.count_links(|k| matches!(k, LinkKind::Pipe { .. })),
        net.count_links(|k| matches!(k, LinkKind::Pump { .. })),
        net.count_links(|k| matches!(k, LinkKind::Valve { .. })),
    );
    println!(
        "  total base demand: {:.3} ({units})",
        net.total_base_demand()
    );
    println!(
        "  patterns: {}, curves: {}",
        net.patterns.len(),
        net.curves.len()
    );
    if !net.unsupported_sections.is_empty() {
        let names: Vec<&str> = net
            .unsupported_sections
            .iter()
            .map(String::as_str)
            .collect();
        println!("  not read yet: {}", names.join(", "));
    }
    Ok(())
}

fn headloss(args: &[String]) -> Result<(), String> {
    if args.len() != 4 {
        return Err(format!("headloss needs 4 numbers\n\n{USAGE}"));
    }
    let n: Vec<f64> = args
        .iter()
        .map(|a| {
            a.parse::<f64>()
                .map_err(|_| format!("`{a}` is not a number"))
        })
        .collect::<Result<_, _>>()?;
    let (q_lps, length, d_mm, c) = (n[0], n[1], n[2], n[3]);
    let h = hazen_williams(q_lps / 1000.0, length, d_mm / 1000.0, c);
    println!("head loss {h:.3} m ({:.2} m per km)", h / length * 1000.0);
    Ok(())
}

fn load_model(path: &str) -> Result<(wncr_net::Network, Model), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let net = parse_inp(&text).map_err(|e| format!("{path}: {e}"))?;
    let model = Model::from_network(&net).map_err(|e| format!("{path}: {e}"))?;
    Ok((net, model))
}

fn solve(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("give an .inp file")?;
    let (net, mut model) = load_model(path)?;
    let mut at = 0.0;
    let mut csv_dir: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        let value = args
            .get(i + 1)
            .ok_or(format!("{} needs a value", args[i]))?;
        match args[i].as_str() {
            "--hours" => {
                let h: f64 = value
                    .parse()
                    .map_err(|_| format!("`{value}` is not a number"))?;
                model.timing.duration = h * 3600.0;
            }
            "--at" => {
                at = wncr_net::parse_time(value).ok_or(format!("`{value}` is not a time"))?;
            }
            "--csv" => csv_dir = Some(value.clone()),
            other => return Err(format!("unknown option `{other}`\n\n{USAGE}")),
        }
        i += 2;
    }
    if at > model.timing.duration {
        model.timing.duration = at;
    }
    let snaps = model.run_extended().map_err(|e| e.to_string())?;
    if let Some(dir) = &csv_dir {
        write_csv(dir, &model, &snaps)?;
    }
    let snap = snaps
        .iter()
        .find(|s| (s.time - at).abs() < 1e-6)
        .ok_or("no result at that time; it must be a multiple of the report step")?;

    println!("{path}");
    if let Some(title) = net.title.first() {
        println!("  {title}");
    }
    let sol = &snap.solution;
    println!(
        "  time {}, {} iterations, {}",
        clock(snap.time),
        sol.iterations,
        if sol.converged {
            "converged"
        } else {
            "NOT converged"
        }
    );
    println!();
    println!(
        "{:<10} {:>9} {:>10} {:>10} {:>10}",
        "NODE", "ELEV m", "HEAD m", "PRESS m", "DEMAND L/s"
    );
    for (i, n) in model.nodes.iter().enumerate() {
        let (elev, press, demand) = match n.data {
            NodeData::Junction { .. } if sol.isolated[i] => (n.elevation, None, snap.demands[i]),
            NodeData::Junction { .. } => {
                (n.elevation, Some(model.pressure(sol, i)), snap.demands[i])
            }
            NodeData::Reservoir { .. } => (sol.heads[i], None, 0.0),
            NodeData::Tank { .. } => (n.elevation, Some(snap.tank_level[i]), 0.0),
        };
        let kind = match n.data {
            NodeData::Tank { .. } => " (tank: level)",
            NodeData::Reservoir { .. } => " (reservoir)",
            _ if sol.isolated[i] => " (no supply)",
            _ => "",
        };
        println!(
            "{:<10} {:>9.2} {:>10.3} {:>10} {:>10.3}{kind}",
            n.id,
            elev,
            sol.heads[i],
            press.map_or("-".to_string(), |p| format!("{p:.3}")),
            demand * 1000.0,
        );
    }
    println!();
    println!(
        "{:<10} {:<8} {:<8} {:>10} {:>10} {:>10}",
        "LINK", "FROM", "TO", "FLOW L/s", "VEL m/s", "STATUS"
    );
    for (k, l) in model.links.iter().enumerate() {
        let d = match l.data {
            wncr_hydraulics::model::LinkData::Pipe { diameter, .. }
            | wncr_hydraulics::model::LinkData::Tcv { diameter, .. }
            | wncr_hydraulics::model::LinkData::Prv { diameter, .. } => Some(diameter),
            _ => None,
        };
        let vel = d.map_or("-".to_string(), |d| {
            format!("{:.3}", sol.flows[k].abs() / wncr_hydraulics::pipe_area(d))
        });
        let status = match sol.states[k] {
            LinkState::Open => "open",
            LinkState::Closed => "closed",
            LinkState::Active => "active",
        };
        println!(
            "{:<10} {:<8} {:<8} {:>10.3} {:>10} {:>10}",
            l.id,
            model.nodes[l.from].id,
            model.nodes[l.to].id,
            sol.flows[k] * 1000.0,
            vel,
            status
        );
    }
    if snaps.len() > 1 {
        tank_table(&model, &snaps);
    }
    if !net.unsupported_sections.is_empty() {
        let names: Vec<&str> = net
            .unsupported_sections
            .iter()
            .map(String::as_str)
            .collect();
        println!("\nnot read yet, ignored: {}", names.join(", "));
    }
    Ok(())
}

fn tank_table(model: &Model, snaps: &[Snapshot]) {
    let tanks: Vec<usize> = (0..model.nodes.len())
        .filter(|&i| matches!(model.nodes[i].data, NodeData::Tank { .. }))
        .collect();
    if tanks.is_empty() {
        return;
    }
    println!();
    print!("{:<8}", "TIME");
    for &t in &tanks {
        print!(" {:>14}", format!("{} level m", model.nodes[t].id));
    }
    println!();
    for s in snaps {
        print!("{:<8}", clock(s.time));
        for &t in &tanks {
            print!(" {:>14.3}", s.tank_level[t]);
        }
        println!();
    }
}

fn clock(seconds: f64) -> String {
    let m = (seconds / 60.0).round() as i64;
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// Writes head.csv, pressure.csv, flow.csv (m³/s) and tank_level.csv, one
/// row per reported time, in the layout of tools/check/epanet_reference.py.
fn write_csv(dir: &str, model: &Model, snaps: &[Snapshot]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{dir}: {e}"))?;
    let node_ids: Vec<&str> = model.nodes.iter().map(|n| n.id.as_str()).collect();
    let link_ids: Vec<&str> = model.links.iter().map(|l| l.id.as_str()).collect();
    for name in ["head", "pressure", "flow", "tank_level"] {
        let ids = if name == "flow" { &link_ids } else { &node_ids };
        let mut out = format!("time_s,{}\n", ids.join(","));
        for s in snaps {
            let values: Vec<f64> = match name {
                "head" => s.solution.heads.clone(),
                "pressure" => (0..model.nodes.len())
                    .map(|i| model.pressure(&s.solution, i))
                    .collect(),
                "flow" => s.solution.flows.clone(),
                _ => s.tank_level.clone(),
            };
            let row: Vec<String> = values.iter().map(|v| format!("{v:.9}")).collect();
            out.push_str(&format!("{},{}\n", s.time, row.join(",")));
        }
        let path = format!("{dir}/{name}.csv");
        std::fs::write(&path, out).map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(())
}

fn supply(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("give an .inp file")?;
    let (_, mut model) = load_model(path)?;
    let mut open = 6.0 * 3600.0;
    let mut hours = 3.0;
    let mut step = 30.0;
    let mut houses_path = std::path::Path::new(path)
        .with_extension("houses")
        .to_string_lossy()
        .into_owned();
    let mut valves: Vec<String> = Vec::new();
    let mut i = 1;
    while i < args.len() {
        let value = args
            .get(i + 1)
            .ok_or(format!("{} needs a value", args[i]))?;
        let number = || {
            value
                .parse::<f64>()
                .map_err(|_| format!("`{value}` is not a number"))
        };
        match args[i].as_str() {
            "--open" => {
                open = wncr_net::parse_time(value).ok_or(format!("`{value}` is not a time"))?;
            }
            "--hours" => hours = number()?,
            "--step" => step = number()?,
            "--houses" => houses_path = value.clone(),
            "--valve" => valves.push(value.clone()),
            other => return Err(format!("unknown option `{other}`\n\n{USAGE}")),
        }
        i += 2;
    }
    let text = std::fs::read_to_string(&houses_path).map_err(|e| {
        format!("{houses_path}: {e} (the scenario file; give one with --houses FILE)")
    })?;
    let scenario = wncr_supply::parse_scenario(&text).map_err(|e| format!("{houses_path}: {e}"))?;
    if valves.is_empty() {
        valves = scenario.valves.clone();
    }
    for v in &valves {
        let k = model.link_index(v).ok_or(format!("no link named {v}"))?;
        model.user_closed[k] = true;
    }
    let opts = wncr_supply::Options {
        open,
        duration: hours * 3600.0,
        step,
    };
    let r = wncr_supply::run(&mut model, &scenario, &valves, opts).map_err(|e| e.to_string())?;

    println!("{path} with {houses_path}");
    println!(
        "  zone valves {} open {} to {} ({} h window)",
        if r.valves.is_empty() {
            "(none)".to_string()
        } else {
            r.valves.join(", ")
        },
        clock(open),
        clock(open + hours * 3600.0),
        hours
    );
    println!();
    println!(
        "{:<8} {:<9} {:>6} {:>7} {:>10} {:>9} {:>9} {:>8}",
        "JUNCTION", "CLASS", "HOUSES", "TANK L", "FILLED AT", "L/PERSON", "FULL %", "TAP MIN"
    );
    for g in &r.groups {
        let filled = g
            .filled_after
            .map_or("not full".to_string(), |s| clock(open + s));
        println!(
            "{:<8} {:<9} {:>6} {:>7.0} {:>10} {:>9.1} {:>9.0} {:>8.0}",
            g.group.junction,
            g.group.class,
            g.group.houses,
            g.group.tank_litres,
            filled,
            g.litres_per_person,
            g.fill_at_close * 100.0,
            g.water_seconds / 60.0
        );
    }
    println!();
    println!(
        "houses with a full tank at close: {:.1}%",
        r.share_full * 100.0
    );
    println!(
        "people who received at least {:.0} L each in the window: {:.1}%",
        r.norm_lpcd,
        r.share_meeting_norm * 100.0
    );
    println!(
        "equity (Gini of litres per person delivered): {:.3}",
        r.gini
    );
    println!("delivered into household tanks: {:.1} m3", r.delivered_m3);
    for (id, l0, l1) in &r.tanks {
        println!("network tank {id}: {l0:.2} m at open, {l1:.2} m at close");
    }
    if r.unconverged_steps > 0 {
        println!("warning: {} steps did not converge", r.unconverged_steps);
    }
    Ok(())
}
