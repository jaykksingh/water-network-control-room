"""Reference results from EPANET, for checking this project's solver.

Runs an EPANET input file through EPANET (via the wntr package) and writes
junction pressures, heads and demands, and link flows, at every reporting
step, as CSV files:

    OUT_DIR/pressure.csv  OUT_DIR/head.csv  OUT_DIR/demand.csv  OUT_DIR/flow.csv

Usage:
    python3 tools/check/epanet_reference.py NETWORK.inp OUT_DIR

EPANET is used only as a checker; none of its code goes into this project.
If wntr is not available, build EPANET 2.2 from third_party/ instead and use
its command-line runner (see docs/THIRD_PARTY.md).
"""

import os
import sys


def main(argv):
    if len(argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    try:
        import wntr
    except ImportError:
        print(
            "wntr is not installed. Install it from the pip mirror, or build "
            "EPANET from third_party/ (see docs/THIRD_PARTY.md).",
            file=sys.stderr,
        )
        return 1

    inp_path, out_dir = argv[1], argv[2]
    os.makedirs(out_dir, exist_ok=True)
    wn = wntr.network.WaterNetworkModel(inp_path)
    sim = wntr.sim.EpanetSimulator(wn)
    results = sim.run_sim(file_prefix=os.path.join(out_dir, "epanet"))

    tables = {
        "pressure": results.node["pressure"],
        "head": results.node["head"],
        "demand": results.node["demand"],
        "flow": results.link["flowrate"],
    }
    for name, frame in tables.items():
        frame.to_csv(os.path.join(out_dir, f"{name}.csv"))
    print(f"wrote {', '.join(tables)} for {len(wn.node_name_list)} nodes to {out_dir}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
