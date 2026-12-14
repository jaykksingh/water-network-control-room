# Water Network Control Room

A control room for intermittent water supply, the way most Indian cities
deliver water: each zone gets water for a few hours a day, and every house
fills its own tank. When a zone's valve opens, thousands of tanks fill at once.
Houses near the source and on low ground fill first, the tail end waits. This
project models that physics and measures who gets how much water and when.

It is written in Rust with no external crates. The hydraulic solver is checked
against EPANET, the standard open-source tool for water networks.

## What works today

- **Network model and EPANET input reader:** junctions, reservoirs, tanks,
  pipes, pumps and valves, with patterns, curves, `[TIMES]` and `[STATUS]`.
  Errors give the line number, and any section it can't read yet is reported,
  never silently dropped.
- **Steady-state solver:** the global gradient method (Todini-Pilati) on top of
  an own sparse Cholesky factorisation with a minimum-degree ordering. It
  handles Hazen-Williams pipes (open, closed, check valve), pumps with a
  head curve (one or three points), throttle valves (TCV) and
  pressure-reducing valves (PRV), reservoirs and tanks. Parts of the network
  cut off by closed links are reported as having no supply.
- **Extended-period simulation:** demand patterns and tank levels over time,
  with time steps shortened so a tank never overfills or overdraws.
- **Household tank:** each house group fills a roof tank through its
  connection, at a rate that depends on the pressure in the main; a float
  valve closes it when full; the house draws its daily use meanwhile. The
  flow the houses take is part of the network solve, so they compete for water.
- **Supply window:** `wncr supply` opens the zone valves for a few hours and
  reports when each house group filled, the share of full tanks at close, and
  an equity number (Gini coefficient of litres per person).
- **Checker:** scripts that run the same network through EPANET (via `wntr`)
  and compare.

Not yet: US customary units (metric flow units only), Darcy-Weisbach in the
solver (the formulas are in `wncr-hydraulics`), PSV, PBV, FCV and GPV valves,
power pumps, controls and rules, pressure-driven base demand, suction pumps,
and anything at city scale. Unsupported input is refused with a message, not
guessed.

## Try it

You need Rust (stable). The crates have no external dependencies, so the
build works offline. Everything below runs in a few seconds.

```sh
cargo test --workspace        # 37 tests
```

### Solve a network

```sh
cargo run -q -p wncr-cli -- solve examples/two-zone.inp
```

```
examples/two-zone.inp
  Two-zone example: one reservoir pumps to a tank that feeds two supply zones.
  time 00:00, 8 iterations, converged

NODE          ELEV m     HEAD m    PRESS m DEMAND L/s
J-PUMP         10.00     11.986      1.986      0.000
J-ZA           40.00     50.998     10.998      0.000
J-ZB           40.00     50.998     10.998      0.000
J-A1           22.00     50.998     28.998      0.600
J-A2           24.00     50.994     26.994      0.800
J-B1           18.00     50.998     32.998      0.480
J-B2           20.00     50.998     30.998      0.320
SOURCE         12.00     12.000          -      0.000 (reservoir)
TANK-1         48.00     51.000      3.000      0.000 (tank: level)

LINK       FROM     TO         FLOW L/s    VEL m/s     STATUS
P-1        SOURCE   J-PUMP       59.141      0.471       open
P-2        TANK-1   J-ZA          1.400      0.020       open
ZV-A       J-ZA     J-A1          1.400      0.020       open
P-3        J-A1     J-A2          0.800      0.025       open
P-4        TANK-1   J-ZB          0.800      0.016       open
ZV-B       J-ZB     J-B1          0.800      0.016       open
P-5        J-B1     J-B2          0.089      0.005       open
P-6        J-A2     J-B2          0.000      0.000     closed
PUMP-1     J-PUMP   TANK-1       59.141          -       open
V-B        J-B1     J-B2          0.231      0.013       open

TIME     TANK-1 level m
00:00             3.000
01:00             4.160
```

`--hours 6` or `--at 07:00` pick other times; `--csv DIR` writes heads,
pressures, flows and tank levels for every reported time.

### Simulate a supply window

`examples/two-zone.houses` lists the zone valves and the houses on each
junction (class, count, persons, tank size, inlet height, connection flow).

```sh
cargo run -q -p wncr-cli -- supply examples/two-zone.inp --open 06:00 --hours 3
```

```
examples/two-zone.inp with examples/two-zone.houses
  zone valves ZV-A, ZV-B open 06:00 to 09:00 (3 h window)

JUNCTION CLASS     HOUSES  TANK L  FILLED AT  L/PERSON    FULL %  TAP MIN
J-A1     plain        220    1000      07:06     166.2       100       54
J-A1     large         80    2000      08:27     333.8       100      102
J-A2     plain        420    1000      08:45     175.5       100      120
J-B1     plain        260     750      07:03     155.9       100       53
J-B2     plain        300     750      07:56     160.9       100       80
J-B2     low          120     500      06:50     104.7       100       46

houses with a full tank at close: 100.0%
people who received at least 135 L each in the window: 92.4%
equity (Gini of litres per person delivered): 0.101
delivered into household tanks: 1090.2 m3
network tank TANK-1: 3.00 m at open, 0.78 m at close
```

The larger `examples/ward.inp` has a pump, an overhead tank, a
pressure-reducing valve and two zones of 20 and 15 junctions, with
about 2,300 houses. Not every tank fills in three hours:

```sh
cargo run -q -p wncr-cli -- supply examples/ward.inp --open 06:00 --hours 3
```

```
examples/ward.inp with examples/ward.houses
  zone valves ZV-N, ZV-S open 06:00 to 09:00 (3 h window)

JUNCTION CLASS     HOUSES  TANK L  FILLED AT  L/PERSON    FULL %  TAP MIN
N11      plain         57    1000   not full     106.1        65      178
N12      plain         64    1000   not full      79.3        51      178
N12      large         16    2000   not full      79.3        36      178
N13      plain         41    1000   not full      77.4        50      178
N14      plain         48    1000   not full      81.6        52      178
...
S35      low           15     500      07:22     107.7       100       82

houses with a full tank at close: 47.9%
people who received at least 135 L each in the window: 31.9%
equity (Gini of litres per person delivered): 0.164
delivered into household tanks: 1181.3 m3
network tank OHT: 3.00 m at open, 1.00 m at close
```

Options: `--valve ID` (repeatable) picks the zone valves instead of the ones in
the `.houses` file, `--houses FILE` points at another scenario, and `--step
SECONDS` changes the time step (default 30).

### Compare with EPANET

```sh
python3 -m venv .venv && .venv/bin/pip install wntr six
.venv/bin/python tools/check/compare_epanet.py examples/two-zone.inp
.venv/bin/python tools/check/compare_epanet.py examples/ward.inp
```

This runs the network through EPANET 2.2 and through `wncr solve`, over the
whole 24-hour run, and prints the largest differences. Results on this
machine (wntr 1.5.0, Python 3.12):

| Network | Max head difference | Max flow difference | Max tank level difference |
| --- | --- | --- | --- |
| `two-zone.inp` (24 h) | 0.000066 m | 0.083 L/s (of 59 L/s) | 0.000061 m |
| `ward.inp` (24 h, PRV) | 0.000017 m | 0.046 L/s (of 85 L/s) | 0.000013 m |

The largest flow differences come at the hour a tank fills, where the two
programs place the event slightly differently. This is a check on two example
networks plus a few small test networks, not a claim of exact agreement with
EPANET across a suite.

`tools/check/epanet_reference.py` writes EPANET's own results as CSV.

## Third-party material

EPANET and its example networks are used only as checkers. They live in
`third_party/`, which is never committed. See
[docs/THIRD_PARTY.md](docs/THIRD_PARTY.md). The example networks in
`examples/` are original.

The design is in [docs/DESIGN.md](docs/DESIGN.md) and the next steps are in
[docs/ROADMAP.md](docs/ROADMAP.md).

## License

MIT. See [LICENSE](LICENSE).
