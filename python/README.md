# Mogambo for Python

Python interface to [Mogambo](https://github.com/mogambo-studio/mogambo), an
open-source 3D CAD system written in Rust and built headless first.

```python
import mogambo

doc = mogambo.Document(units="mm")
doc.run([
    {"op": "sketch.create", "id": "s", "plane": "xy"},
    {"op": "sketch.add", "sketch": "s", "entities": [
        {"kind": "point", "id": "o", "at": [0, 0]},
        {"kind": "circle", "id": "rim", "center": "o", "radius": 20}]},
    {"op": "feature.extrude", "id": "disc", "sketch": "s", "distance": 5},
    {"op": "export.step", "bodies": ["disc"], "file": "disc.step"},
])
doc.save_files(".")
```

Every operation is a command, the same as in scripts and for AI agents;
`mogambo.reference()` lists them. A batch of commands runs all or nothing,
and a failure raises `mogambo.CommandError` with a stable `code`, a `hint`
and the identifiers `involved`.

The package is pure Python: it drives the `mogambo` executable that ships
inside the wheel. The project is in early development; the interface will
change.
