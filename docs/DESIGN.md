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
gradient method (Todini and Pilati), which needs one sparse symmetric
positive-definite solve per iteration. The solve is a sparse Cholesky
factorisation with a minimum-degree ordering, written for this project.
Between iterations the solver checks link statuses: check valves, pumps
(closed if flow would reverse or the head needed exceeds shut-off) and
pressure-reducing valves (active, open or closed, as in EPANET; an active
valve fixes the head at its downstream node). Junctions with no open path
to a reservoir or tank are reported as having no supply. A full tank
stops taking water and an empty one stops giving it.

**Household storage.** Each household fills its own tank through its
connection. The inflow is `k * sqrt(head)`, where head is the pressure in the
main above the tank's inlet height, and it stops when the float valve closes;
the house uses its daily water from the tank meanwhile. Houses with the same
junction, class and tank are simulated as one representative house times a
count, and their draw is a pressure-driven demand inside the network solve,
so houses compete for the same water.

**Equity.** A supply run reports, for each house group, when the float valve
closed, the litres per person delivered and the minutes with water at the
tap. Over all houses it reports the share with a full tank at close, the
share of people who received at least 135 litres in the window, and the Gini
coefficient of litres per person.

**Time.** Tanks integrate their net inflow and demands follow their patterns;
the solver re-runs at each step, and steps are shortened at tank limits.

## Crates

| Crate | Role |
| --- | --- |
| `wncr-net` | Network model and EPANET `.inp` reader |
| `wncr-hydraulics` | Head-loss formulas, sparse Cholesky, the network solver and the extended-period loop |
| `wncr-supply` | Household tanks and the supply-window simulation |
| `wncr-cli` | The `wncr` command: `inp-info`, `headloss`, `solve`, `supply` |

## Checking

| What | Reference |
| --- | --- |
| Pressures, flows, tank levels | EPANET 2.2 through `wntr` (`tools/check/compare_epanet.py`), plus hand-calculated cases in the tests |
| Sparse solver | Residual checks and a hand-solved system in the unit tests |
| Household tank | Hand-calculated fill times in the unit tests |
