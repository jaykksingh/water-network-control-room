# Roadmap

## What exists now

- Network model and EPANET `.inp` reader (junctions, reservoirs, tanks, pipes,
  pumps, valves, patterns, curves, times, status).
- Head-loss formulas: Hazen-Williams and Darcy-Weisbach.
- Own sparse Cholesky with minimum-degree ordering.
- Steady-state solver (global gradient method) with pipes, check valves,
  pumps on a head curve, throttle and pressure-reducing valves, reservoirs
  and tanks.
- Extended-period loop with demand patterns and tank levels.
- Household tank with a float valve, and the supply-window simulation with
  fill times, share of full tanks and a Gini equity number (`wncr supply`).
- Checker scripts against EPANET 2.2 through `wntr`.
- 37 tests. On the two example networks, a 24-hour run agrees with EPANET to
  0.00007 m in head and 0.09 L/s in flow (see the README).

## Next phase: steady state against EPANET at scale

Scope:

- An EPANET `.inp` writer, so generated networks can be run through both
  programs.
- A city generator that makes valid networks of any size from a seed.
- Close the gaps that stop common EPANET files from loading: US customary
  units, Darcy-Weisbach in the solver, and the other valve types.

Done when:

- Pressures and flows match EPANET 2.2 within 0.1%, and tank levels within
  0.5%, on Net1, Net2 and Net3 and on 200 generated networks.

## Out of scope

Leak localisation and water quality. Water hammer, and the air-filled stage
when empty pipes first refill.
