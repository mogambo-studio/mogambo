"""Reads a STEP file with OpenCASCADE and checks it against a Mogambo report.

Usage: python check_step.py FILE.step REPORT.json

The file must hold valid solids whose total volume and area match the last
`measure.mass` result in a script's report, or the volume and area measured
for the expectations in a document's build report. This is an independent check: the file
is read by another kernel, not by Mogambo.
"""

import json
import sys

from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer


def count(shape, kind):
    explorer = TopExp_Explorer(shape, kind)
    n = 0
    while explorer.More():
        n += 1
        explorer.Next()
    return n


def main(step_path, report_path):
    reader = STEPControl_Reader()
    if reader.ReadFile(step_path) != IFSelect_RetDone:
        sys.exit(f"{step_path}: OpenCASCADE could not read the file")
    reader.TransferRoots()
    shape = reader.OneShape()
    if not BRepCheck_Analyzer(shape).IsValid():
        sys.exit(f"{step_path}: the shape is not valid")
    solids, faces = count(shape, TopAbs_SOLID), count(shape, TopAbs_FACE)
    if solids < 1:
        sys.exit(f"{step_path}: no solid in the file")

    volume_props, area_props = GProp_GProps(), GProp_GProps()
    # The adaptive integration, to a stated relative error: the default
    # rule is not accurate on faces bounded by B-spline curves.
    BRepGProp.VolumeProperties_s(shape, volume_props, 1e-9)
    BRepGProp.SurfaceProperties_s(shape, area_props, 1e-9)
    volume, area = volume_props.Mass(), area_props.Mass()

    with open(report_path) as f:
        report = json.load(f)
    if "results" in report:
        # A script's report: the last measure.mass result.
        masses = [r for r in report["results"] if "volume" in r]
        if not masses:
            sys.exit(f"{report_path}: no measure.mass result to compare with")
        expected = masses[-1]
    else:
        # A document's build report: the volume and area it measured for
        # its expectations.
        expected = {e["measure"]: e["actual"] for e in report["expectations"]}
        if "volume" not in expected or "area" not in expected:
            sys.exit(f"{report_path}: the document must expect a volume and an area")
    print(f"{step_path}: {solids} solid(s), {faces} faces")
    print(f"  volume {volume!r} (Mogambo {expected['volume']!r})")
    print(f"  area   {area!r} (Mogambo {expected['area']!r})")
    for name, got, want in (("volume", volume, expected["volume"]), ("area", area, expected["area"])):
        if abs(got - want) > 1e-6 * abs(want):
            sys.exit(f"{step_path}: {name} differs from Mogambo's by more than 1 part in a million")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2])
