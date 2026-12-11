# Roadmap

## Done when

1. Pressures and flows match EPANET 2.2 within 0.1%, tank levels within 0.5%, on Net1-3 and 200 generated networks.
2. The household tank element matches an explicit EPANET model of small tanks and valves within 1% on litres per house, on 50 small networks.
3. The aggregated house-class model matches house-by-house within 2% on litres per zone and 5% on share below 135 L/person/day, on 100 zones, at least 20x faster.
4. The incremental Schur-complement solver matches a full re-solve within 0.001 m on 10,000 random events.
5. On 100,000 junctions and 1,000,000 houses (using the aggregated house model), a valve event re-solves in under 1 s, a 24-hour day runs in under 10 min, and the same seed replays to the same checksum.

## Sessions

0. Basic setup (done): network model, EPANET input reader, head-loss formulas, EPANET reference script.
1. Reader/writer, city generator, steady state.
2. 24-hour simulation, pumps, valves, controls, pressure-driven demand.
3. Household tanks, float valves, suction pumps.
4. Aggregation and equity measures.
5. Incremental solver and scale runs.
6. Control room, what-ifs, benchmarks.

## Notes

- The exact house-by-house model is the reference for the aggregate. It runs on small and medium zones and is not expected to finish at city scale.
- The zone scheduler is optional. If it slips, it is dropped; the equity measures carry the result.

## Out of scope

Leak localisation and water quality. Water hammer, and the air-filled stage when empty pipes first refill.
