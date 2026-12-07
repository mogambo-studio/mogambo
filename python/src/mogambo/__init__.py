"""Mogambo, an open-source 3D CAD system.

A document is changed only by commands: plain dictionaries such as
``{"op": "sketch.create", "id": "s", "plane": "xy"}``. ``reference()``
lists them all.

>>> import mogambo
>>> doc = mogambo.Document(units="mm")
>>> doc.run([
...     {"op": "sketch.create", "id": "s"},
...     {"op": "sketch.add", "sketch": "s", "entities": [
...         {"kind": "point", "id": "o", "at": [0, 0]},
...         {"kind": "circle", "id": "c", "center": "o", "radius": 5}]},
...     {"op": "feature.extrude", "id": "disc", "sketch": "s", "distance": 2},
... ])["document"]["bodies"]["disc"]["faces"]
3
"""

from __future__ import annotations

import json
from typing import Any, Dict, Iterable, List, Optional

from . import _mogambo

__all__ = ["CommandError", "Document", "reference", "run_script"]
__version__ = _mogambo.__version__


class CommandError(Exception):
    """A command failed. The document is as it was before the batch.

    Attributes mirror the engine's structured error: ``code`` is stable and
    machine-readable, ``hint`` says what would fix it when known,
    ``involved`` names the entities concerned, ``command`` is the index of
    the failing command in its batch, and ``report`` is the whole report.
    """

    def __init__(self, report: Dict[str, Any]):
        error = report["error"]
        self.report = report
        self.code: str = error["code"]
        self.message: str = error["message"]
        self.hint: Optional[str] = error.get("hint")
        self.involved: List[str] = error.get("involved", [])
        self.command: Optional[int] = error.get("command")
        text = self.message if self.hint is None else f"{self.message} ({self.hint})"
        if self.command is not None:
            text = f"command {self.command}: {text}"
        super().__init__(f"{self.code}: {text}")


class Document:
    """A Mogambo document and the engine that changes it."""

    def __init__(self, units: str = "mm") -> None:
        self._doc = _mogambo.Document(units)

    def run(self, commands: Iterable[Dict[str, Any]], check: bool = True) -> Dict[str, Any]:
        """Runs commands, all or nothing, and returns the report.

        With ``check`` (the default) a failure raises ``CommandError``;
        otherwise the report carries it under ``"error"``. Either way a
        failed batch leaves the document unchanged.
        """
        report = json.loads(self._doc.run_json(json.dumps(list(commands))))
        if check and "error" in report:
            raise CommandError(report)
        return report

    @property
    def document(self) -> Dict[str, Any]:
        """The document: its unit, points, sketches and bodies."""
        return json.loads(self._doc.snapshot_json())

    @property
    def files(self) -> Dict[str, bytes]:
        """Files exported so far, by name."""
        return dict(self._doc.files())

    def save_files(self, directory: str) -> List[str]:
        """Writes every exported file into ``directory`` and returns the
        paths."""
        import os

        paths = []
        for name, data in self.files.items():
            path = os.path.join(directory, name)
            with open(path, "wb") as f:
                f.write(data)
            paths.append(path)
        return paths


def run_script(script: Any) -> Dict[str, Any]:
    """Runs a whole script, a dictionary or JSON text of the form
    ``{"mogambo": 0, "commands": [...]}``, on a new document. Returns the
    report, with the exported files under ``"files"``."""
    text = script if isinstance(script, str) else json.dumps(script)
    report_json, files = _mogambo.run_script_json(text)
    report = json.loads(report_json)
    report["files"] = dict(files)
    return report


def reference() -> str:
    """The command reference, as Markdown."""
    return _mogambo.reference()
