# 0021. Healing imported geometry: the surfaces are the truth

Status: Accepted

## Context

Record 0006 gives every body one resolution, 10 nm, and no looser parts:
a vertex lies on its edges and faces, and an edge on its faces, to within
it. It also says what follows for files from elsewhere: "imported data
that cannot be repaired to the resolution is kept outside the modelling
world".

Until now nothing was repaired. A STEP file whose parts agreed to within
the resolution was read; any other was refused, naming what was out and by
how much. That is safe, and the stress set for loose files shows it: no
loose file was ever read as a wrong solid. But files from other systems
are commonly loose by a thousandth of a millimetre or more, because those
systems carry a tolerance on every edge and vertex, and all of them were
refused.

The forces:

- A healed body must be an ordinary body: exact surfaces, the one
  resolution, no tolerance kept on anything (record 0006).
- Healing must never invent a shape. A person must be able to tell what was
  changed and by how much, and a file too far out must be refused, not
  bent into something.
- The same file must heal the same way on every platform (record 0004).

## Options considered

1. **Keep each entity's tolerance** and let every operation cope with it,
   as tolerant modellers do. Rejected by record 0006.
2. **Move the surfaces** to fit the vertices and edges. The vertices and
   edges are the least reliable part of a loose file, being the computed
   part; the surfaces are what the designer drew.
3. **Take the surfaces as the truth and make the rest again from them.**

## Decision

Option 3. As a file is read:

- A vertex that is further than the resolution from any face it bounds is
  moved to the point nearest it that lies on all of them. Where its faces
  leave a direction free, as two faces do, it is not moved along it.
- An edge that is further than the resolution from either of its two
  faces, anywhere along it, is replaced by the curve those two surfaces
  meet along: of the curves they meet in, the one nearest the edge the
  file gives. Where the two surfaces' meeting has no form the kernel can
  make, the edge is not healed and the file is refused.
- What is within the resolution already is left exactly as written, so a
  file Mogambo wrote reads back unchanged.
- Nothing moves further than the distance the file is **healed within**.
  That is the accuracy the file states for itself
  (`UNCERTAINTY_MEASURE_WITH_UNIT`), unless whoever reads it gives another.
  What would have to move further is refused, by its number in the file,
  with the distance it would move and the distance allowed.
- The body is then checked in full, as every body is, at the resolution.
  Healing does not excuse anything the check would refuse.
- What was healed is counted and reported: how many vertices, how many
  edges, and the furthest any was moved.

A consequence worth stating: when a surface itself is where it should not
be, the healed body follows the surface. A plane written a hundredth
inside its edges gives a part a hundredth narrower. That is the reading
that is exact and repeatable; the report says four vertices and four
edges moved a hundredth, which is how a person finds out.

## Not healed

Gaps between faces that do not share an edge in the file, faces turned
inside out, faces missing or given twice, and slivers: all are refused,
as before, each by the check that finds it. Sewing faces that do not share
edges is a separate piece of work, and needs each edge kept as a curve in
its faces' own parameters, which meshing needs too (record 0020).

## Consequences

- Loose files from other systems read where their surfaces meet in lines,
  circles, ellipses and the traced curves the booleans make. Freeform
  faces whose meeting cannot be made again are still refused.
- Reading a file may now change it, within a stated distance, and says so.
  A document that imports a file can state the distance; without one the
  file's own figure is used, and a file that states none is healed by
  nothing.
- The stress set holds the rule: every loosened file is read right, healed
  to its hand figure, or refused by name.
