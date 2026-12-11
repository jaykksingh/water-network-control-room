# Roadmap

## Done when

1. Junction pressures and pipe flows match EPANET 2.2 within 0.1 percent on EPANET's example networks (Net1, Net2, Net3) and on 200 generated networks, using the same options on both sides (head-loss formula, accuracy, demand model).
2. 24-hour runs with tanks, pumps, valves and control rules match EPANET's tank levels within 0.5 percent at every reporting step, and every pump switches at the same time step.
3. Under pressure-driven demand, the water delivered to each junction matches EPANET within 1 percent, including zones whose valves are closed for part of the day.
4. Chlorine and water age match EPANET within 1 percent at every junction.
5. On 200 generated leak scenarios, the leak is placed within two pipes of its true location in at least 90 percent of cases, using no more than 20 pressure sensors whose positions my own placement algorithm chooses.
6. On small instances, the zone supply schedule matches the best schedule found by SciPy's MILP solver (HiGHS, preinstalled) and by an independent brute-force enumerator, and every zone gets its minimum supply hours.
7. A 24-hour run on a 10,000-junction generated network finishes in under 2 minutes, and the same seed replays to an identical checksum.

## Sessions

0. Basic setup (done): network model, EPANET input reader, head-loss formulas, EPANET reference script.
1. Network model, EPANET input reader and writer, a city network generator, and the checker set up.
2. Hydraulic solver: all head-loss formulas, pumps, every valve type, status checks, matched to EPANET on steady state.
3. 24-hour simulation: tanks, demand patterns, simple and rule-based controls, then pressure-driven demand and zone valves for intermittent supply.
4. Water quality (chlorine decay, water age), then sensor placement and leak localisation.
5. Fair zone-by-zone supply scheduler, checked against SciPy MILP and brute force, and the large-network performance work.
6. Live control room: network map coloured by pressure and flow, step-through replay, alarms, and a benchmark dashboard.
