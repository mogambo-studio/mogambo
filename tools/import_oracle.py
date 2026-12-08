"""Has OpenCASCADE write parts as STEP, then reads them with Mogambo.

Usage: python import_oracle.py MOGAMBO_BINARY OUTPUT_DIR

Each part is made and measured by OpenCASCADE, written as STEP, and read by
`mogambo import`, which must find one solid of the same volume to a part in
a million. This checks the reader against another kernel's files, with
their own names, orderings and conventions. Parts whose geometry Mogambo
does not read yet are reported, not failed.
"""

import json
import subprocess
import sys
from pathlib import Path

from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.BRepFilletAPI import BRepFilletAPI_MakeFillet
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import (
    BRepPrimAPI_MakeBox,
    BRepPrimAPI_MakeCone,
    BRepPrimAPI_MakeCylinder,
    BRepPrimAPI_MakeSphere,
    BRepPrimAPI_MakeTorus,
)
from OCP.GProp import GProp_GProps
from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
from OCP.TopAbs import TopAbs_EDGE
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.GeomAbs import GeomAbs_Line


def box_with_hole():
    box = BRepPrimAPI_MakeBox(60.0, 40.0, 20.0).Shape()
    hole = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(30, 20, -1), gp_Dir(0, 0, 1)), 6.0, 22.0).Shape()
    return BRepAlgoAPI_Cut(box, hole).Shape()


def filleted_box():
    box = BRepPrimAPI_MakeBox(50.0, 30.0, 10.0).Shape()
    fillet = BRepFilletAPI_MakeFillet(box)
    explorer = TopExp_Explorer(box, TopAbs_EDGE)
    while explorer.More():
        edge = TopoDS.Edge_s(explorer.Current())
        curve = BRepAdaptor_Curve(edge)
        if curve.GetType() == GeomAbs_Line and abs(curve.Line().Direction().Z()) > 0.99:
            fillet.Add(4.0, edge)
        explorer.Next()
    return fillet.Shape()


REQUIRED = {
    "box_with_hole": box_with_hole,
    "filleted_box": filleted_box,
    "cylinder": lambda: BRepPrimAPI_MakeCylinder(10.0, 25.0).Shape(),
    "frustum": lambda: BRepPrimAPI_MakeCone(12.0, 5.0, 20.0).Shape(),
}
INFORMATIONAL = {
    "sphere": lambda: BRepPrimAPI_MakeSphere(15.0).Shape(),
    "torus": lambda: BRepPrimAPI_MakeTorus(20.0, 5.0).Shape(),
}


def volume(shape):
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props, 1e-9)
    return props.Mass()


def main(binary, out):
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    failed = []
    for name, make in {**REQUIRED, **INFORMATIONAL}.items():
        shape = make()
        path = out / f"{name}.step"
        writer = STEPControl_Writer()
        writer.Transfer(shape, STEPControl_AsIs)
        if writer.Write(str(path)) != IFSelect_RetDone:
            sys.exit(f"OpenCASCADE could not write {path}")
        want = volume(shape)
        run = subprocess.run([binary, "import", str(path)], capture_output=True, text=True)
        try:
            report = json.loads(run.stdout)
        except json.JSONDecodeError:
            report = {"ok": False, "error": run.stderr}
        if report.get("ok") and len(report["bodies"]) == 1:
            got = report["bodies"][0]["volume"]
            good = abs(got - want) <= 1e-6 * abs(want)
            print(f"{name}: volume {got} (OpenCASCADE {want}) {'ok' if good else 'DIFFERS'}")
        else:
            good = False
            print(f"{name}: not read: {report.get('error')}")
        if not good and name in REQUIRED:
            failed.append(name)
    if failed:
        sys.exit(f"not read correctly: {', '.join(failed)}")


if __name__ == "__main__":
    main(*sys.argv[1:])
