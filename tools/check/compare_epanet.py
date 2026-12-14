"""Compare this project's steady-state and extended-period results with EPANET.

Runs the network through EPANET (via wntr) and through `wncr solve --csv`,
then prints the largest differences in head (m), link flow (L/s) and tank
level (m) over all reported times, and where they occur.

Usage:
    python3 tools/check/compare_epanet.py NETWORK.inp

Needs wntr (see tools/check/epanet_reference.py) and a built wncr
(`cargo build`). EPANET is used only as a checker.
"""

import os
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def read_csv(path):
    with open(path) as f:
        header = f.readline().strip().split(",")[1:]
        rows = {}
        for line in f:
            parts = line.strip().split(",")
            rows[float(parts[0])] = dict(zip(header, map(float, parts[1:])))
    return rows


def main(argv):
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    import wntr

    inp = argv[1]
    wn = wntr.network.WaterNetworkModel(inp)
    ref = wntr.sim.EpanetSimulator(wn).run_sim()

    with tempfile.TemporaryDirectory() as tmp:
        exe = os.path.join(ROOT, "target", "debug", "wncr")
        subprocess.run([exe, "solve", inp, "--csv", tmp], check=True, stdout=subprocess.DEVNULL)
        mine = {n: read_csv(os.path.join(tmp, n + ".csv")) for n in ("head", "flow", "tank_level")}

    tanks = set(wn.tank_name_list)
    worst = {"head (m)": (0.0, ""), "flow (L/s)": (0.0, ""), "tank level (m)": (0.0, "")}

    def note(kind, diff, where):
        if diff > worst[kind][0]:
            worst[kind] = (diff, where)

    times = sorted(mine["head"])
    compared = 0
    for t in times:
        if t not in set(ref.node["head"].index):
            continue
        compared += 1
        for node, h in mine["head"][t].items():
            note("head (m)", abs(h - float(ref.node["head"].loc[t, node])), f"{node} at {t / 3600:.1f} h")
        for link, q in mine["flow"][t].items():
            diff = abs(q - float(ref.link["flowrate"].loc[t, link])) * 1000.0
            note("flow (L/s)", diff, f"{link} at {t / 3600:.1f} h")
        for node in tanks:
            lvl = float(ref.node["head"].loc[t, node]) - wn.get_node(node).elevation
            note("tank level (m)", abs(mine["tank_level"][t][node] - lvl), f"{node} at {t / 3600:.1f} h")
    print(f"{inp}: {compared} reported times compared")
    for kind, (diff, where) in worst.items():
        print(f"  max difference in {kind}: {diff:.6f}  ({where or 'n/a'})")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
