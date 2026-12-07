"""Tests of the Python interface, run with the standard library only."""

import json
import math
import os
import tempfile
import unittest

import mogambo

GOLDEN = os.path.join(os.path.dirname(__file__), "..", "..", "crates", "mogambo-cli", "tests", "golden")


def plate(width, height, depth):
    return [
        {"op": "sketch.create", "id": "s"},
        {"op": "sketch.add", "sketch": "s", "entities": [
            {"kind": "point", "id": "a", "at": [0, 0]},
            {"kind": "point", "id": "b", "at": [width, 0]},
            {"kind": "point", "id": "c", "at": [width, height]},
            {"kind": "point", "id": "d", "at": [0, height]},
            {"kind": "line", "id": "ab", "from": "a", "to": "b"},
            {"kind": "line", "id": "bc", "from": "b", "to": "c"},
            {"kind": "line", "id": "cd", "from": "c", "to": "d"},
            {"kind": "line", "id": "da", "from": "d", "to": "a"},
        ]},
        {"op": "feature.extrude", "id": "plate", "sketch": "s", "distance": depth},
    ]


class DocumentTests(unittest.TestCase):
    def test_build_measure_and_export(self):
        doc = mogambo.Document()
        doc.run(plate(40, 20, 5))
        doc.run([
            {"op": "sketch.create", "id": "h", "plane": {"origin": [0, 0, -1], "normal": [0, 0, 1], "x_axis": [1, 0, 0]}},
            {"op": "sketch.add", "sketch": "h", "entities": [
                {"kind": "point", "id": "o", "at": [20, 10]},
                {"kind": "circle", "id": "c", "center": "o", "radius": 3}]},
            {"op": "feature.extrude", "id": "drill", "sketch": "h", "distance": 7, "operation": "cut", "body": "plate"},
        ])
        mass = doc.run([{"op": "measure.mass", "body": "plate"}])["results"][0]
        self.assertAlmostEqual(mass["volume"], 40 * 20 * 5 - math.pi * 9 * 5, places=9)
        doc.run([{"op": "export.step", "bodies": ["plate"], "file": "plate.step"}])
        self.assertTrue(doc.files["plate.step"].startswith(b"ISO-10303-21;"))
        with tempfile.TemporaryDirectory() as d:
            (path,) = doc.save_files(d)
            self.assertTrue(os.path.getsize(path) > 0)

    def test_failures_raise_and_change_nothing(self):
        doc = mogambo.Document(units="in")
        doc.run(plate(4, 2, 0.5))
        before = doc.document
        with self.assertRaises(mogambo.CommandError) as caught:
            doc.run([
                {"op": "sketch.dimension", "sketch": "s", "constraint": "nothing", "value": 1},
            ])
        self.assertEqual(caught.exception.code, "unknown_entity")
        self.assertEqual(caught.exception.command, 0)
        self.assertEqual(doc.document, before)
        report = doc.run([{"op": "measure.mass", "body": "nope"}], check=False)
        self.assertEqual(report["error"]["code"], "unknown_entity")
        self.assertEqual(doc.document["units"], "in")

    def test_bad_units_are_refused(self):
        with self.assertRaises(ValueError):
            mogambo.Document(units="furlong")

    def test_closing(self):
        doc = mogambo.Document()
        doc.close()
        with self.assertRaises(RuntimeError):
            doc.document


class ScriptTests(unittest.TestCase):
    def test_the_golden_bracket(self):
        with open(os.path.join(GOLDEN, "bracket.json")) as f:
            report = mogambo.run_script(f.read())
        with open(os.path.join(GOLDEN, "bracket.expected.json")) as f:
            expected = json.load(f)
        files = report.pop("files")
        self.assertEqual(report, expected)
        self.assertIn("bracket.step", files)

    def test_reference(self):
        self.assertIn("feature.extrude", mogambo.reference())


if __name__ == "__main__":
    unittest.main()
