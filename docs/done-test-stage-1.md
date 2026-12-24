# Stage 1's done test

> An agent builds a bracket with holes from a text prompt in under a second
> and exports valid STEP.

## The prompt

> A wall-mount L-bracket in millimetres: a base 80 wide and 50 deep and an
> upright 60 tall, both 5 thick. Four countersunk M5 holes in the base, with
> 90° countersinks 10 mm across, and a 22 mm hole for a cable gland centred
> in the upright. Export STEP.

## What the agent wrote

An agent connected to `mogambo mcp` reads the format with the
`document_format` tool and writes
[`examples/wall-bracket.mogprt`](format/examples/wall-bracket.mogprt): parameters
for every dimension in the prompt, an extruded base and upright, a revolved
cut for each countersunk hole, an extruded cut for the gland hole, and
expectations for the volume, area and number of faces. The expected volume
is the closed form, worked out separately from the model:

```
80·50·5 + 80·5·55 − π·11²·5 − 4·(π·2.75²·2.75 + π·2.25/3·(2.75² + 2.75·5 + 5²))
= 39 401.5102 mm³
```

It then calls `build_document` with the text and `export: ["part.step"]`.

## Result

- The build meets every expectation. The volume agrees with the closed
  form to 3 parts in 10¹⁵, and the part has 17 faces: eight for the L, a
  bore and a cone for each countersunk hole, and the gland hole.
- The whole session takes about 50 ms on a laptop: starting the server,
  the MCP handshake, building, checking, and writing the STEP file.
- OpenCASCADE reads the STEP file as one valid solid whose volume and area
  match Mogambo's to within one part in a million.

## Reproducing it

```
cargo build --release --bin mogambo
python3 tools/done_test.py target/release/mogambo docs/format/examples/wall-bracket.mogprt out/done
python3 tools/check_step.py out/done/part.step out/done/part.json   # needs cadquery-ocp
```

`done_test.py` drives the MCP server exactly as an agent does and fails if
the session takes a second or more. Continuous integration runs both
scripts on every change, so the test keeps passing or the build goes red.
