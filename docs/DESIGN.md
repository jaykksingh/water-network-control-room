# Design

## The problem

Many Indian cities supply water intermittently: each zone gets water for a
few hours a day, switched by valves on a schedule. While a zone is supplied,
demand is high because households fill their storage. Elsewhere, pressure
drops, and zones far from the source may get too little. A control room has
to decide who gets water when, keep pumps and tanks within limits, and see
which households are left short.

## Model

| Element | Role |
| --- | --- |
| Junction | Pipe joint with an elevation and a demand, which follows a daily pattern |
| Reservoir | Fixed-head source such as a river intake or treatment plant |
| Tank | Storage whose level rises and falls over the day |
| Pipe | Head loss by Hazen-Williams or Darcy-Weisbach; open, closed or check valve |
| Pump | Adds head along its curve; switched by control rules |
| Valve | Pressure-reducing, pressure-sustaining, flow-control or throttle; zone valves switch supply |

**Hydraulics.** At each time step, flows and heads satisfy two sets of
equations. At every junction, inflow equals outflow plus demand. Along every
link, the head difference equals the head loss. Head loss is nonlinear in
flow, so the system is solved by Newton-type iteration with the global
gradient method, which needs one sparse symmetric linear solve per
iteration.

**Pressure-driven demand.** When pressure falls below what a tap needs, a
junction receives only part of its demand. This is what makes intermittent
supply realistic, and it is how EPANET 2.2 models it too.

**Household storage.** Each household fills its own tank through its
connection. The inflow depends on the pressure in the main and stops when the
float valve closes; the household then uses water from its tank on its own
daily pattern. Some connections have suction pumps, which add head and draw
more than their share. A city has hundreds of thousands of households, so
they are grouped by class at each junction in an aggregated model, which is
checked against a household-by-household model.

**Incremental city solver.** The network is split into zones. Each zone's
interior junctions are eliminated down to its boundary junctions (a Schur
complement), leaving a small system over the boundaries. After an event (a
zone valve opening, float valves closing), zones whose flows changed by less
than the tolerance keep their factorisation, and only the rest are
refactored. A full re-solve checks every result.

**Equity.** Every run reports supply hours and litres per person per day for
each household class, the share below the 135 litres per person per day
norm, and a Gini coefficient.

**Time.** Tanks integrate their net inflow; patterns and control rules
change demands, pump states and valve settings; the solver re-runs at each
event or step.

## Crates

| Crate | Role |
| --- | --- |
| `wncr-net` | Network model and EPANET `.inp` reader |
| `wncr-hydraulics` | Head-loss formulas; next the network solver |
| `wncr-cli` | The `wncr` command: `inp-info`, `headloss` |

Planned: a sparse Cholesky factorisation, time simulation, the household
tank engine and aggregated house-class model, the incremental zone solver,
equity measures, a zone scheduler (optional), a WebSocket server, and a
`web/` control room.

## Checking

| What | Reference |
| --- | --- |
| Pressures, flows, tank levels | EPANET 2.2, through `wntr` or built from source |
| Household tank model | Equivalent EPANET model with explicit small tanks and valves |
| Aggregated house-class model | House-by-house runs on small and medium zones |
| Incremental solver | Full re-solve after each of 10,000 random events (heads within 0.001 m) |
| Determinism | Same seed, identical checksum |
