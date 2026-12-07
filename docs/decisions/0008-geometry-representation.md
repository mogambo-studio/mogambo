# 0008. Geometry representation

Status: Accepted

## Context

The topology says how faces, edges and vertices connect; the geometry says
where they are. Every face lies on a surface, every edge on a curve, every
vertex at a point. This record settles which curves and surfaces exist, how
they are parameterised, and how geometry that has no closed form is held
exactly, as record 0006 requires.

The forces:

- **Exactness.** Design intent is mostly analytic: planes, cylinders, cones,
  spheres, tori, lines, circles. Holding these exactly, rather than as
  splines, keeps intersections exact, measurements exact and data small.
- **Exchange.** STEP (ISO 10303-42) defines the curve and surface types that
  the rest of the industry uses. If Mogambo's types and parameterisations
  match STEP's, export is exact and import loses nothing.
- **Freeform.** Real products need free-form surfaces. NURBS are the
  universal representation.
- **Generated geometry.** Extruding or revolving a spline profile produces a
  surface with an exact description that is not a NURBS of reasonable size.
  Intersections and offsets have no closed form at all.
- **Exhaustiveness.** Every operation must handle every type. With a closed
  set of types, the compiler can check that nothing is forgotten.

## Decision

### The types

**Curves** (in 3D, and the same forms in 2D for sketches and parameter space):

| Type | Definition |
|---|---|
| Line | `P(t) = o + t·d`, `d` a unit vector, so `t` is arc length |
| Circle | `P(t) = c + r(cos t·x + sin t·y)` |
| Ellipse | `P(t) = c + a cos t·x + b sin t·y`, `a >= b` |
| NURBS curve | Rational B-spline: degree, knots with multiplicities, control points, positive weights |
| Intersection curve | The intersection of two surfaces, a chosen branch, an approximation and a certified error bound |
| Offset curve | A curve offset by a distance in a reference direction, with approximation and bound |

**Surfaces**:

| Type | Definition |
|---|---|
| Plane | `S(u,v) = o + u·x + v·y` |
| Cylinder | `S(u,v) = o + r(cos u·x + sin u·y) + v·z` |
| Cone | `S(u,v) = o + (r + v tan α)(cos u·x + sin u·y) + v·z`, `0 < α < π/2` |
| Sphere | `S(u,v) = o + r(cos v cos u·x + cos v sin u·y + sin v·z)`, `v ∈ [-π/2, π/2]` |
| Torus | `S(u,v) = o + (R + r cos v)(cos u·x + sin u·y) + r sin v·z`, `R > r` |
| NURBS surface | Rational B-spline in `u` and `v` |
| Extrusion surface | A curve swept along a direction: `S(u,v) = C(u) + v·d` |
| Revolution surface | A curve revolved about an axis |
| Offset surface | A surface offset along its normal, with approximation and bound |

Hyperbolas, parabolas and further surface types are added when an operation
needs them, under the same rules. The set is closed: curves and surfaces are
enums, not open trait objects, so adding a type makes the compiler point at
every operation that must learn to handle it.

### Placement

Every analytic type is placed by a **frame**: an origin and a right-handed
orthonormal basis `x`, `y`, `z`, with `y = z × x`. A frame is built from an
origin, a `z` direction and an approximate `x` direction; `x` is made exactly
perpendicular to `z` at construction. Analytic geometry is defined in its
frame's local coordinates, which keeps formulas simple and makes rigid motion
exact in type: a moved cylinder is a cylinder with a moved frame.

The kernel's transforms are rigid (record 0004). Scaling, which is needed only
where documents of different units meet (record 0006), is a separate
operation that rescales radii and positions explicitly.

### Parameterisation

The parameterisations above are those of ISO 10303-42 wherever STEP defines
the type, so that exchange is exact. Angles are in radians inside the kernel;
the API speaks degrees. Periodic parameters (the angle of a circle, of a
cylinder, the `u` of a torus) have period `2π`, and the kernel treats any
parameter and that parameter plus a whole number of periods as the same
point.

A surface's **natural normal** is `∂S/∂u × ∂S/∂v`, normalised. A face records
whether it agrees with its surface's natural normal; an edge records whether
it runs with its curve's natural direction. Surfaces and curves never need to
be reversed to suit a face.

### NURBS

Knot vectors are stored as distinct knot values with multiplicities, as STEP
does, never as a flat list in which repeated knots are separately rounded.
Weights must be positive. Evaluation works in homogeneous coordinates. Degree
is limited to 25, which exceeds any degree in practical use and keeps
evaluation cost and numerical error bounded. Clamped curves and surfaces come
first; periodic ones follow under the same representation.

### Generated geometry is held by its definition

Extrusion and revolution surfaces are exact descriptions of what extrude and
revolve make from any profile, so they are never converted to NURBS inside
the kernel.

Intersection and offset curves and surfaces have no closed form. Each holds:

1. its **definition**: the surfaces it comes from and which branch is meant;
2. an **approximation**: a NURBS of modest degree;
3. a **certified bound** on the distance between the approximation and the
   true geometry.

The bound is certified: it comes from a proof, such as derivative bounds over
subdivided intervals or bounds on Bernstein coefficients, never from
sampling. Sampling is used only in tests that check the bound. When a
decision needs more accuracy than the bound gives, the kernel refines by
projecting onto the definition with Newton's method, rather than loosening
the decision (record 0006).

### Evaluation

Every curve and surface provides, through one interface:

- evaluation and derivatives up to second order;
- its parameter domain and, if periodic, its period;
- the closest parameter to a given point, which is what "does this point lie
  on this curve?" is built on.

For analytic types the closest parameter is computed in closed form or by a
method with a proven convergence guarantee. Where a closest point is not
unique, such as a point on the axis of a cylinder, a fixed rule chooses the
answer (the smallest parameter), so the result is deterministic.

Construction validates its input against the document's tolerance (record
0006): radii larger than the resolution, frames that are genuinely
orthonormal, cone angles strictly between 0 and 90 degrees, tori with the
major radius larger than the minor. Invalid geometry is an error, never a
value that fails later.

## Consequences

Each operation must handle each type, and analytic special cases (a plane
meeting a cylinder) are written as such. That is more code than treating
everything as NURBS, and it is what keeps simple models exact.

Matching STEP's conventions constrains a few choices, such as the cone's
parameterisation, that might otherwise be made slightly differently. Lossless
exchange is worth more.

Certified bounds need careful mathematics for each generated type. That work
is part of writing the type, not something added later.
