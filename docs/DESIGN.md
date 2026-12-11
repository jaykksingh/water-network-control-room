# Design

## The problem

Many Indian cities supply water intermittently: each zone gets water for a
few hours a day, switched by valves on a schedule. While a zone is supplied,
demand is high because households fill their storage. Elsewhere, pressure
drops, and zones far from the source may get too little. A control room has
to decide who gets water when, keep pumps and tanks within limits, and find
leaks that waste scarce supply.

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

**Time.** Tanks integrate their net inflow; patterns and control rules
change demands, pump states and valve settings; the solver re-runs at each
event or step.

## Crates

| Crate | Role |
| --- | --- |
| `wncr-net` | Network model and EPANET `.inp` reader |
| `wncr-hydraulics` | Head-loss formulas; next the network solver |
| `wncr-cli` | The `wncr` command: `inp-info`, `headloss` |

Planned: a sparse linear-equation solver, time simulation, water quality,
leak localisation, the supply scheduler, a WebSocket server, and a `web/`
control room.

## Checking

| What | Reference |
| --- | --- |
| Pressures, flows, tank levels, chlorine | EPANET 2.2, through `wntr` or built from source |
| Supply schedule | SciPy MILP (HiGHS) and a brute-force enumerator on small instances |
| Leak localisation | Generated scenarios with known leak positions |
| Determinism | Same seed, identical checksum |
