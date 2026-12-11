# Roadmap

## Done when

1. The hydraulic core matches EPANET 2.2 within 0.1 percent on pressures and flows, and within 0.5 percent on tank levels at every reporting step, on EPANET's example networks and 200 generated networks, with the same options on both sides.
2. The household tank model (filling through the connection, float valve, own daily use) matches an equivalent EPANET model built with explicit small tanks and valves, within 1 percent on water delivered per household, on 50 small networks.
3. The aggregated household model matches the household-by-household model within 2 percent on water delivered per zone, and within 5 percent on the share of households below the 135 litres per person per day norm, on 100 generated zones, while running at least 50 times faster.
4. Equity is measured for every run: supply hours and litres per person per day for each household class, the share below 135, and a Gini coefficient. The suction-pump and tail-end effects show up in clear numbers.
5. On small instances (up to 4 zones and 6 time slots), the scheduler finds the valve schedule that exhaustive search rates best, with every candidate schedule run through the full simulator, within 1 percent on the equity score.
6. A 24-hour run on a generated city of 10,000 junctions and 300,000 households finishes in under 5 minutes, and the same seed replays to an identical checksum.

## Sessions

0. Basic setup (done): network model, EPANET input reader, head-loss formulas, EPANET reference script.
1. EPANET reader and writer, network generator with households, and the steady-state solver matched to EPANET.
2. 24-hour simulation: tanks, pumps, all valve types, controls and pressure-driven demand, matched to EPANET.
3. Intermittent-supply physics: household tanks with float valves, suction pumps, zone valve schedules, checked against explicit EPANET equivalents.
4. The aggregated household model, checked against household-by-household runs, and the equity measures.
5. Scheduler for fairer zone timings, checked by exhaustive search on small instances, plus what-if runs (for example, moving one zone to 24-hour supply).
6. Control room: city map coloured by water received, zone timeline, step-through replay of a supply day, and a benchmark dashboard.

## Out of scope

Leak localisation and water quality, dropped to give the intermittent-supply physics more depth. The air-filled stage when empty pipes first refill, and water hammer.
