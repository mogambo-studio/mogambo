"""Mogambo, an open-source 3D CAD system.

A document is changed only by commands: plain dictionaries such as
``{"op": "sketch.create", "id": "s", "plane": "xy"}``. ``reference()``
lists them all.

>>> import mogambo
>>> with mogambo.Document(units="mm") as doc:
...     report = doc.run([
...         {"op": "sketch.create", "id": "s"},
...         {"op": "sketch.add", "sketch": "s", "entities": [
...             {"kind": "point", "id": "o", "at": [0, 0]},
...             {"kind": "circle", "id": "c", "center": "o", "radius": 5}]},
...         {"op": "feature.extrude", "id": "disc", "sketch": "s", "distance": 2},
...     ])
>>> report["document"]["bodies"]["disc"]["faces"]
3

The package is pure Python. It drives the ``mogambo`` executable that ships
beside it, through the same JSON commands that scripts and agents use, so
everything the engine can do is available here as soon as it exists.
"""

from __future__ import annotations

import base64
import json
import os
import shutil
import subprocess
import sys
from typing import Any, Dict, Iterable, List, Optional

__all__ = ["CommandError", "Document", "executable", "reference", "run_script"]
__version__ = "0.1.0"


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


def executable() -> str:
    """The path of the ``mogambo`` executable used: ``MOGAMBO_EXECUTABLE``
    if set, else the one shipped in this package, else one on the path."""
    named = os.environ.get("MOGAMBO_EXECUTABLE")
    if named:
        return named
    name = "mogambo.exe" if sys.platform == "win32" else "mogambo"
    shipped = os.path.join(os.path.dirname(__file__), "bin", name)
    if os.path.exists(shipped):
        return shipped
    found = shutil.which("mogambo")
    if found:
        return found
    raise FileNotFoundError(
        "the mogambo executable was not found; install a wheel that includes it, "
        "or set MOGAMBO_EXECUTABLE"
    )


class _Engine:
    """One `mogambo serve` process and the requests sent to it."""

    def __init__(self) -> None:
        self._process = subprocess.Popen(
            [executable(), "serve"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
            encoding="utf-8",
        )
        self._next = 0

    def request(self, method: str, **fields: Any) -> Dict[str, Any]:
        if self._process.poll() is not None:
            raise RuntimeError("the mogambo engine has stopped")
        self._next += 1
        message = {"id": self._next, "method": method, **fields}
        assert self._process.stdin is not None and self._process.stdout is not None
        self._process.stdin.write(json.dumps(message) + "\n")
        self._process.stdin.flush()
        line = self._process.stdout.readline()
        if not line:
            raise RuntimeError("the mogambo engine stopped without replying")
        reply = json.loads(line)
        if "error" in reply:
            raise ValueError(reply["error"])
        return reply

    def close(self) -> None:
        if self._process.poll() is None:
            assert self._process.stdin is not None
            self._process.stdin.close()
            self._process.wait()
        if self._process.stdout is not None and not self._process.stdout.closed:
            self._process.stdout.close()


class Document:
    """A Mogambo document and the engine that changes it.

    Close it with ``close()``, or use it in a ``with`` block.
    """

    def __init__(self, units: str = "mm") -> None:
        self._engine = _Engine()
        try:
            self._engine.request("new", units=units)
        except ValueError:
            self._engine.close()
            raise

    def run(self, commands: Iterable[Dict[str, Any]], check: bool = True) -> Dict[str, Any]:
        """Runs commands, all or nothing, and returns the report.

        With ``check`` (the default) a failure raises ``CommandError``;
        otherwise the report carries it under ``"error"``. Either way a
        failed batch leaves the document unchanged.
        """
        report = self._engine.request("run", commands=list(commands))["report"]
        if check and "error" in report:
            raise CommandError(report)
        return report

    @property
    def document(self) -> Dict[str, Any]:
        """The document: its unit, points, sketches and bodies."""
        return self._engine.request("document")["document"]

    @property
    def files(self) -> Dict[str, bytes]:
        """Files exported so far, by name."""
        files = self._engine.request("files")["files"]
        return {name: base64.b64decode(data) for name, data in files.items()}

    def save_files(self, directory: str) -> List[str]:
        """Writes every exported file into ``directory`` and returns the
        paths."""
        paths = []
        for name, data in self.files.items():
            path = os.path.join(directory, name)
            with open(path, "wb") as f:
                f.write(data)
            paths.append(path)
        return paths

    def close(self) -> None:
        """Stops the engine. The document is gone afterwards."""
        self._engine.close()

    def __enter__(self) -> "Document":
        return self

    def __exit__(self, *exc: Any) -> None:
        self.close()

    def __del__(self) -> None:
        try:
            self.close()
        except Exception:
            pass


def run_script(script: Any) -> Dict[str, Any]:
    """Runs a whole script, a dictionary or JSON text of the form
    ``{"mogambo": 0, "commands": [...]}``, on a new document. Returns the
    report, with the exported files under ``"files"``."""
    text = script if isinstance(script, str) else json.dumps(script)
    engine = _Engine()
    try:
        reply = engine.request("script", script=text)
    finally:
        engine.close()
    report = reply["report"]
    report["files"] = {name: base64.b64decode(d) for name, d in reply["files"].items()}
    return report


def reference() -> str:
    """The command reference, as Markdown."""
    engine = _Engine()
    try:
        return engine.request("reference")["reference"]
    finally:
        engine.close()
