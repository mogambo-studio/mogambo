# Mogambo

[![CI](https://github.com/mogambo-studio/mogambo/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/mogambo-studio/mogambo/actions/workflows/ci.yml)

Mogambo is an open-source 3D CAD system for macOS, Windows and Linux, written
from scratch in Rust. It is built for the community.

It is built headless first. The modelling engine is a library with one command
API, and everything else is a client of that API: the desktop application, the
command line, Python and remote callers such as AI agents. Anything a person
can do with the mouse, a program can do with the same command.

| | | |
|---|---|---|
| ![An enclosure](docs/images/enclosure.png) | ![A flange](docs/images/flange.png) | ![A wall bracket](docs/images/wall-bracket.png) |
| [An enclosure](docs/format/examples/enclosure.mogprt): rounded with ball corners, hollowed to even walls, drilled | [A flange](docs/format/examples/flange.mogprt) with a patterned bolt circle | [A wall bracket](docs/format/examples/wall-bracket.mogprt) with countersunk holes |

Each of these is a short text document, built and checked on every change,
and drawn by Mogambo itself: `mogambo build enclosure.mogprt --export
enclosure.png`.

Stage 1, the headless kernel, is complete: an agent builds a bracket with
countersunk holes from a text prompt in about 50 ms and exports STEP that
another kernel reads as a valid solid
([the done test](docs/done-test-stage-1.md), run on every change). What
exists today:

- deterministic maths primitives and the tolerance model (`crates/mogambo-math`),
- exact analytic curves and surfaces, and traced curves where two surfaces
  meet with no closed form (`crates/mogambo-geometry`),
- the boundary representation, with persistent names and a complete
  validity check on every body (`crates/mogambo-topology`),
- 2D sketches and the constraint solver, with named diagnostics for
  free and conflicting geometry (`crates/mogambo-sketch`),
- modelling operations: extrusion and revolution of sketch profiles into
  valid, named solids; union, subtraction and intersection of solids bounded by
  planes, cylinders, cones, spheres and tori in any placement, including
  cross holes and tees; and exact mass properties (`crates/mogambo-modeling`),
- the engine and its command API: sketches, constraints, extrusions that
  make, join, cut or intersect bodies and rebuild when a dimension changes,
  and measurement (`crates/mogambo-engine`),
- STEP import of solids on analytic surfaces (`mogambo import`), checked in
  CI against files OpenCASCADE writes,
- meshing and binary STL and 3MF export, closed meshes for 3D printing, and STEP
  export with exact geometry and persistent face names, checked in CI by
  reading it back with OpenCASCADE (`crates/mogambo-modeling`,
  `crates/mogambo-exchange`),
- documents: the declarative source format of record 0010, with typed
  parameters and units, sketches, features and expectations checked on
  every build, and a canonical formatter (`crates/mogambo-document`,
  specified in [`docs/format`](docs/format/document.md)),
- the `mogambo` command line, which also serves the engine over the Model
  Context Protocol (`crates/mogambo-cli`),
- the start of the desktop application, on macOS so far: a native window
  and menus around the system's web view, with a document editor that
  rebuilds as you type and our own WebGL viewport (`crates/mogambo-app`,
  [record 0016](docs/decisions/0016-the-application-shell-and-viewport.md)),
- deterministic random inputs for property tests (`crates/mogambo-testkit`),
- continuous integration that proves identical output on Linux, macOS and
  Windows, on both x86-64 and ARM.

The name is provisional.

## Try it

You need [Rust](https://rustup.rs). The repository pins the exact toolchain.

```sh
cargo run --release --bin mogambo -- build docs/format/examples/bracket.mogprt --export bracket.step
```

[`bracket.mogprt`](docs/format/examples/bracket.mogprt) is a document: the source
of a part, readable and diffable, with its intended volume stated as an
expectation that every build checks. The same part as a command script, the
form agents and programs send, is
[`bracket.json`](crates/mogambo-cli/tests/golden/bracket.json):

```sh
cargo run --release --bin mogambo -- run crates/mogambo-cli/tests/golden/bracket.json
```

That script builds an L-shaped bracket: it sketches and extrudes a base,
joins an upright to it, drills two holes through each leg, measures it,
widens two of the holes, and exports the rebuilt part as STL and STEP. The
whole script runs in under 10 ms. Exported files go to the current
directory, or to the one given with `--files`.

A script is a list of commands. The report says what each command produced and
what the document holds afterwards:

```json
{
  "mogambo": 0,
  "commands": [
    {"op": "point.create", "id": "a", "at": [1, 0, 0]},
    {"op": "point.create", "id": "b", "at": [0, 0, 0]},
    {"op": "entity.transform", "targets": ["a"],
     "transform": {"kind": "rotate", "axis": [0, 0, 1], "angle_deg": 90}},
    {"op": "measure.distance", "from": "a", "to": "b"}
  ]
}
```

Lengths are in millimetres unless the script declares another unit, for
example `"units": "in"`.

The same script produces the same report, byte for byte, on every supported
platform. When a command fails, the report says which one, why, and what would
fix it.

## The application

On a Mac, `tools/macos-app.sh` builds `target/macos/Mogambo.app` and a disk
image to install it from; `cargo run --release -p mogambo-app -- FILE.mogprt`
runs it straight from the source tree. Edit the document on the left and
the model rebuilds as you type. Drag to orbit, shift-drag to pan, scroll or
pinch to zoom; the face under the cursor is named in the status bar.
Choose a sketch in the feature list, or start one from **New sketch**, to
draw lines, rectangles, circles and arcs on its plane, trim and offset
them, and add constraints and dimensions to the curves you choose. With a
sketch chosen, **Extrude**, **Cut**, **Revolve** and **Hole** make features
from it; **Shell** hollows the body, and **Fillet** rounds the edges of a
face you click. Every tool writes statements into the document, so the
text stays the model and Undo takes any edit back.

### Building with an assistant

The **Assistant** panel, at the bottom right of the view, builds what you
describe: it sends what you write, the conversation and the document to an
assistant's service, which answers by rewriting the document, and each of
its changes is an edit you can undo. It uses your own account with that
service: **Key…** asks for your API key in a secure field and keeps it in
your system's keeper for such things (the keychain on macOS, Credential
Manager on Windows, the keyring on Linux), and the key is used only by the
application itself to make those requests. Nothing is sent until you send
a message.

## From Python

The `python` directory holds the `mogambo` package: `mogambo.Document`
runs the same commands from Python. It is pure Python and drives the
`mogambo` executable shipped beside it in the wheel, over the same JSON
protocol agents use. `pip install mogambo` installs both on Linux, macOS
and Windows; with Rust installed, `pip install ./python` builds them from
this repository.

## Driving it from an agent

`mogambo mcp --files <dir>` serves the engine over the Model Context
Protocol on standard input and output. Register that command with any MCP
client. The server offers tools to read the command reference and run
batches of commands (all or nothing), to read or reset the session's
document, and to build a whole document source with its expectations
checked (`build_document`, with `document_format` describing the format).
Every build and every batch that leaves a body answers with a picture of
the model as well as the numbers, so the assistant, and you in its chat,
see what was made. Exported files are written to `<dir>` and nowhere else.

The command reference is
[`crates/mogambo-engine/src/reference.md`](crates/mogambo-engine/src/reference.md).

## Where this is going

| Stage | Scope |
|---|---|
| 0. Foundations | Repository, CI, decision records, maths primitives, command API, CLI |
| 1. Headless kernel | B-rep, sketch solver, extrude, revolve, booleans, persistent naming, meshing, STL/3MF/STEP export, Python |
| 2. The application | Viewport, sketcher, feature tree, fillets, shell, patterns, sweep, loft, STEP import |
| 3. Assemblies and robotics | Mates, joints, mass properties, collision geometry, URDF/MJCF/SDF/USD |
| 4. Printing and datasets | Printability checks, fit presets, slicer handoff, parametric variation |
| 5. Professional | Drawings, sheet metal, surfacing, configurations, branch and merge |
| 6. Manufacturing | CAM on the same kernel |
| 7. Simulation | Analysis on the same kernel |

The goal is parity with the established mechanical CAD systems, so that a
company can switch. [`docs/parity.md`](docs/parity.md) maps their features to
these stages and shows what is done.

## How decisions are made

Structural choices are written down, with the alternatives and the reasoning,
in [`docs/decisions`](docs/decisions/README.md). Read those to understand why
the code is the way it is.

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets
cargo test --workspace
```

Golden tests compare the output of the real binary with committed files. After
an intended change, regenerate them with `MOGAMBO_BLESS=1 cargo test` and
review the diff. A golden file records what was measured, not what was
meant, so each part's volume and area are also worked out by hand in
`tools/check_goldens.py`: add a new part's sum there before its file, and an
example document's as its own `expect` formula.

## Licence

Apache-2.0. See [LICENSE](LICENSE).
