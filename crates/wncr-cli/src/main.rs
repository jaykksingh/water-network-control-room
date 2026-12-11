//! `wncr`: command-line tools for Water Network Control Room.

use std::process::ExitCode;

use wncr_hydraulics::hazen_williams;
use wncr_net::{parse_inp, LinkKind, NodeKind};

const USAGE: &str = "\
Water Network Control Room

USAGE:
    wncr inp-info FILE.inp
    wncr headloss Q_LPS LENGTH_M DIAMETER_MM C

COMMANDS:
    inp-info   Read an EPANET input file and summarise the network
    headloss   Hazen-Williams head loss for one pipe";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("inp-info") => inp_info(&args[1..]),
        Some("headloss") => headloss(&args[1..]),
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
