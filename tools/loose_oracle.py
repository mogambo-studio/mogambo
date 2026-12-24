"""Reads loose STEP files with Mogambo and with OpenCASCADE and compares.

Usage: python loose_oracle.py MOGAMBO_BINARY PLATE.step OUTPUT_DIR

The plate with two holes, as Mogambo writes it, is loosened four ways by a
thousandth: a vertex off its edges, a line off its face, a plane off its
edges, a circle off its cylinder. Mogambo heals each within a hundredth and
measures it. OpenCASCADE, which keeps a tolerance on every edge and vertex
and so reads loose files as they are, measures the same file. The two must
agree to within the looseness over the plate's area, which is all a loose
file's volume is good to; and Mogambo must say that it healed something.
"""

import json
import subprocess
import sys
from pathlib import Path

from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader

OFF = 1e-3
# The plate's outside, less the holes' four openings, and the holes' walls.
AREA = 2 * (1200 + 400 + 300) - 2 * 3.141592653589793 * 13 + 2 * 3.141592653589793 * 5 * 10

LOOSE = {
    "vertex": ("#3=CARTESIAN_POINT('',(40.0,0.0,0.0));", f"#3=CARTESIAN_POINT('',(40.0,0.0,{OFF!r}));"),
    "line": ("#13=CARTESIAN_POINT('',(40.0,0.0,0.0));", f"#13=CARTESIAN_POINT('',(40.0,{OFF!r},0.0));"),
    "plane": ("#35=CARTESIAN_POINT('',(0.0,0.0,0.0));", f"#35=CARTESIAN_POINT('',(0.0,{OFF!r},0.0));"),
    "circle": ("#137=CIRCLE('',#136,2.0);", f"#137=CIRCLE('',#136,{2.0 + OFF!r});"),
}


def by_opencascade(path):
    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone:
        sys.exit(f"{path}: OpenCASCADE could not read the file")
    reader.TransferRoots()
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(reader.OneShape(), props, 1e-9)
    return props.Mass()


def main(mogambo, plate, out):
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    text = Path(plate).read_text()
    failed = False
    for name, (line, loose) in LOOSE.items():
        if text.count(line) != 1:
            sys.exit(f"{plate}: `{line}` is not in the file once")
        path = out / f"loose-{name}.step"
        path.write_text(text.replace(line, loose))
        run = subprocess.run(
            [mogambo, "import", str(path), "--within", "0.01"], capture_output=True, text=True
        )
        report = json.loads(run.stdout)
        if not report.get("ok"):
            print(f"FAIL {name}: Mogambo refused it: {report.get('error')}")
            failed = True
            continue
        ours = sum(b["volume"] for b in report["bodies"])
        theirs = by_opencascade(path)
        healed = report.get("healed")
        ok = abs(ours - theirs) <= OFF * AREA and healed is not None
        failed |= not ok
        moved = f"{healed['vertices']} vertices, {healed['edges']} edges" if healed else "nothing"
        print(
            f"{'ok  ' if ok else 'FAIL'} {name}: Mogambo {ours!r} healing {moved}; "
            f"OpenCASCADE {theirs!r}; apart by {abs(ours - theirs):.3g}, allowed {OFF * AREA:.3g}"
        )
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
