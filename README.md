# Water Network Control Room

A control room for a city's piped water supply, built around intermittent
supply, common in Indian cities, where water reaches each zone for a few hours
a day. It solves the hydraulics of networks with thousands of pipes,
simulates a full day of tanks, pumps, valves and control rules, schedules
zone-by-zone supply fairly, locates leaks from a few pressure sensors, and
tracks chlorine through the network. Every result is checked against EPANET,
the standard open-source tool for water networks.

## Status

Early. Working today:

- **Network model:** junctions, reservoirs, tanks, pipes, pumps and valves.
- **EPANET input reader:** reads `.inp` files with patterns, curves and
  options. Links may come before their nodes, errors give the line number,
  and any section it can't read yet is reported, never silently dropped.
- **Head loss:** Hazen-Williams and Darcy-Weisbach (Swamee-Jain), signed for
  either flow direction, tested against hand-calculated values.
- **Checker:** an EPANET reference script that writes pressures, heads,
  demands and flows at every reporting step as CSV.

The plan and the targets are in [docs/ROADMAP.md](docs/ROADMAP.md), and the
design is in [docs/DESIGN.md](docs/DESIGN.md).

## Try it

You need Rust (stable). The crates have no external dependencies, so the
build works offline.

```sh
cargo test --workspace

# Summarise a network
cargo run -p wncr-cli -- inp-info examples/two-zone.inp

# Head loss: 100 L/s through 1 km of 300 mm pipe, C = 100
cargo run -p wncr-cli -- headloss 100 1000 300 100
```

Reference results from EPANET (checker only):

```sh
pip install wntr
python3 tools/check/epanet_reference.py examples/two-zone.inp out/two-zone
```

## Third-party material

EPANET and its example networks are used only as checkers. They live in
`third_party/`, which is never committed. See
[docs/THIRD_PARTY.md](docs/THIRD_PARTY.md). The example network in
`examples/` is original.

## License

MIT. See [LICENSE](LICENSE).
