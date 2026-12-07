# 0005. What is written here and what is used

Status: Accepted; its dependency rules are superseded by record 0015

## Context

Mogambo is written from scratch. That needs a precise meaning, or every
dependency becomes a debate. It also needs a rule about learning from existing
systems, several of which are published under copyleft licences that are
incompatible with this project's Apache-2.0 licence.

## Decision

**Everything that is CAD is written here.** That means anything whose
behaviour determines the shape, identity or validity of a model: the geometry
kernel, booleans, the constraint solver, the feature history, persistent
naming, meshing and triangulation, the document format, readers and writers
for CAD exchange formats such as STEP, the renderer, and the robotics and
printing pipelines.

The test is: *if this code had a bug, could a model come out the wrong
shape?* If yes, it is ours, so that it can be understood, fixed and made
deterministic.

**Everything else may be a dependency**, when it is:

- under a permissive licence (MIT, Apache-2.0, BSD or similar);
- widely used and maintained;
- deterministic where its output can reach a model or a file;
- pinned to an exact version by `Cargo.lock`.

This covers the language and standard library, GPU access, windowing, the
user interface framework, argument parsing, and generic containers and
encodings: JSON, XML, ZIP, image formats. An encoding is a container; what goes
inside it is ours.

One case sits on the line. Elementary functions (`sin`, `exp`) do affect
shape. They are general mathematics rather than CAD, so a dependency is
allowed, but only behind `mogambo_math::scalar` and with its exact results
pinned by tests (record 0004).

**Reference systems may be used as test oracles.** Running another kernel or
CAD system as a separate program to check Mogambo's output, for example to
confirm that an exported STEP file loads with the expected volume, is testing,
not dependence. No such system is linked into or shipped with Mogambo.

**Learn freely, copy nothing.** Papers, textbooks, standards and the observed
behaviour of existing systems are studied freely. Source code under LGPL, GPL
or any licence incompatible with Apache-2.0 is not copied, translated or
closely followed. Algorithms and ideas are free; their expression in code is
not. Where an implementation follows a published source, the code cites it.

## Consequences

Much has to be built that could have been borrowed, including some large
pieces such as a STEP reader. That is the point of the project.

The dependency list stays short and each entry is easy to justify. Current
dependencies: `libm` (elementary functions), `serde` and `serde_json` (the
JSON wire format).
