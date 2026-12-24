//! Bodies, and the builder that is the only way to make one.
//!
//! See `docs/decisions/0009-boundary-representation.md`.

use mogambo_geometry::{Curve, Surface};
use mogambo_math::{Point3, Tolerance, Transform3};

use crate::check::{self, Problem};
use crate::name::{NameId, NameTable};

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident;)*) => {$(
        $(#[$doc])*
        ///
        /// An index into one body's arrays. Never written out, never identity:
        /// use the entity's name for that.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub(crate) u32);

        impl $name {
            pub(crate) fn index(self) -> usize {
                self.0 as usize
            }
        }
    )*};
}

ids! {
    /// A lump of a solid body.
    LumpId;
    /// A shell.
    ShellId;
    /// A face.
    FaceId;
    /// A loop.
    LoopId;
    /// A coedge.
    CoedgeId;
    /// An edge.
    EdgeId;
    /// A vertex.
    VertexId;
    /// A surface in a body's geometry table.
    SurfaceId;
    /// A curve in a body's geometry table.
    CurveId;
}

fn next_id(len: usize) -> u32 {
    u32::try_from(len).expect("fewer than 2^32 entities")
}

/// Whether an entity runs with, or against, the geometry or entity it uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sense {
    /// The same direction.
    Same,
    /// The opposite direction.
    Reversed,
}

impl Sense {
    /// The other sense.
    pub fn flipped(self) -> Self {
        match self {
            Self::Same => Self::Reversed,
            Self::Reversed => Self::Same,
        }
    }
}

/// What kind of body this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyKind {
    /// Closed volumes: lumps of closed shells.
    Solid,
    /// Faces without volume: open or closed shells, no lumps.
    Sheet,
    /// Edges and vertices only.
    Wire,
}

/// A connected volume of a solid: an outer shell and any void shells.
#[derive(Debug, Clone, PartialEq)]
pub struct Lump {
    pub(crate) shells: Vec<ShellId>,
}

impl Lump {
    /// The shells; the first is the outer boundary, the rest bound voids.
    pub fn shells(&self) -> &[ShellId] {
        &self.shells
    }
}

/// A connected set of faces.
#[derive(Debug, Clone, PartialEq)]
pub struct Shell {
    pub(crate) faces: Vec<FaceId>,
    pub(crate) lump: Option<LumpId>,
}

impl Shell {
    /// The faces.
    pub fn faces(&self) -> &[FaceId] {
        &self.faces
    }

    /// The lump this shell bounds, in a solid.
    pub fn lump(&self) -> Option<LumpId> {
        self.lump
    }
}

/// A bounded region of a surface.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    pub(crate) surface: SurfaceId,
    pub(crate) sense: Sense,
    pub(crate) loops: Vec<LoopId>,
    pub(crate) shell: Option<ShellId>,
    pub(crate) name: NameId,
}

impl Face {
    /// The surface the face lies on.
    pub fn surface(&self) -> SurfaceId {
        self.surface
    }

    /// Whether the face's normal agrees with the surface's natural normal.
    pub fn sense(&self) -> Sense {
        self.sense
    }

    /// The loops bounding the face.
    pub fn loops(&self) -> &[LoopId] {
        &self.loops
    }

    /// The shell the face belongs to.
    pub fn shell(&self) -> Option<ShellId> {
        self.shell
    }

    /// The face's name.
    pub fn name(&self) -> NameId {
        self.name
    }
}

/// A closed chain of coedges bounding a face. The face lies to the left of
/// the loop, seen from the side the face's normal points to.
#[derive(Debug, Clone, PartialEq)]
pub struct Loop {
    pub(crate) face: FaceId,
    pub(crate) coedges: Vec<CoedgeId>,
}

impl Loop {
    /// The face the loop bounds.
    pub fn face(&self) -> FaceId {
        self.face
    }

    /// The coedges, in order around the loop.
    pub fn coedges(&self) -> &[CoedgeId] {
        &self.coedges
    }
}

/// One use of an edge by one loop.
#[derive(Debug, Clone, PartialEq)]
pub struct Coedge {
    pub(crate) edge: EdgeId,
    pub(crate) sense: Sense,
    pub(crate) lp: LoopId,
}

impl Coedge {
    /// The edge used.
    pub fn edge(&self) -> EdgeId {
        self.edge
    }

    /// Whether the coedge runs with the edge.
    pub fn sense(&self) -> Sense {
        self.sense
    }

    /// The loop the coedge belongs to.
    pub fn owner(&self) -> LoopId {
        self.lp
    }
}

/// A bounded piece of a curve between two vertices.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub(crate) curve: CurveId,
    pub(crate) interval: [f64; 2],
    pub(crate) start: VertexId,
    pub(crate) end: VertexId,
    pub(crate) coedges: Vec<CoedgeId>,
    pub(crate) name: NameId,
}

impl Edge {
    /// The curve the edge lies on.
    pub fn curve(&self) -> CurveId {
        self.curve
    }

    /// The curve parameters at the start and end of the edge.
    pub fn interval(&self) -> [f64; 2] {
        self.interval
    }

    /// The vertex at the start of the interval.
    pub fn start(&self) -> VertexId {
        self.start
    }

    /// The vertex at the end of the interval.
    pub fn end(&self) -> VertexId {
        self.end
    }

    /// The coedges using this edge.
    pub fn coedges(&self) -> &[CoedgeId] {
        &self.coedges
    }

    /// The edge's name.
    pub fn name(&self) -> NameId {
        self.name
    }
}

/// A point where edges meet.
#[derive(Debug, Clone, PartialEq)]
pub struct Vertex {
    pub(crate) point: Point3,
    pub(crate) name: NameId,
}

impl Vertex {
    /// The position.
    pub fn point(&self) -> Point3 {
        self.point
    }

    /// The vertex's name.
    pub fn name(&self) -> NameId {
        self.name
    }
}

/// A valid body. The only way to make one is [`BodyBuilder::finish`], which
/// checks it completely.
#[derive(Debug, Clone)]
pub struct Body {
    pub(crate) kind: BodyKind,
    pub(crate) tolerance: Tolerance,
    pub(crate) names: NameTable,
    pub(crate) surfaces: Vec<Surface>,
    pub(crate) curves: Vec<Curve>,
    pub(crate) lumps: Vec<Lump>,
    pub(crate) shells: Vec<Shell>,
    pub(crate) faces: Vec<Face>,
    pub(crate) loops: Vec<Loop>,
    pub(crate) coedges: Vec<Coedge>,
    pub(crate) edges: Vec<Edge>,
    pub(crate) vertices: Vec<Vertex>,
}

macro_rules! accessors {
    ($($get:ident, $all:ident, $field:ident, $id:ident, $ty:ty;)*) => {$(
        #[doc = concat!("The ", stringify!($get), " with the given id.")]
        pub fn $get(&self, id: $id) -> &$ty {
            &self.$field[id.index()]
        }

        #[doc = concat!("Every ", stringify!($get), " id, in storage order.")]
        pub fn $all(&self) -> impl ExactSizeIterator<Item = $id> + '_ {
            (0..self.$field.len()).map(|i| $id(i as u32))
        }
    )*};
}

impl Body {
    accessors! {
        lump, lump_ids, lumps, LumpId, Lump;
        shell, shell_ids, shells, ShellId, Shell;
        face, face_ids, faces, FaceId, Face;
        loop_, loop_ids, loops, LoopId, Loop;
        coedge, coedge_ids, coedges, CoedgeId, Coedge;
        edge, edge_ids, edges, EdgeId, Edge;
        vertex, vertex_ids, vertices, VertexId, Vertex;
    }

    /// The kind of body.
    pub fn kind(&self) -> BodyKind {
        self.kind
    }

    /// The tolerances the body was checked against.
    pub fn tolerance(&self) -> &Tolerance {
        &self.tolerance
    }

    /// The table holding every name in the body.
    pub fn names(&self) -> &NameTable {
        &self.names
    }

    /// A surface from the body's geometry table.
    pub fn surface(&self, id: SurfaceId) -> &Surface {
        &self.surfaces[id.index()]
    }

    /// A curve from the body's geometry table.
    pub fn curve(&self, id: CurveId) -> &Curve {
        &self.curves[id.index()]
    }

    /// The body moved by a rigid motion. Topology, names and parameters
    /// are unchanged: every curve and surface moves with its
    /// parameterisation, so edge intervals still hold.
    pub fn moved(&self, motion: &Transform3) -> Body {
        let mut b = self.clone();
        for s in &mut b.surfaces {
            *s = s.transformed(motion);
        }
        for c in &mut b.curves {
            *c = c.transformed(motion);
        }
        for v in &mut b.vertices {
            v.point = motion.apply_point(v.point);
        }
        b
    }

    /// The body as instance `index` of the feature `pattern`: the same
    /// shape, with each face, edge and vertex named as that instance of
    /// what it was, so that a copy can stand beside its original and its
    /// parts still be told from the original's.
    pub fn instance(&self, pattern: &str, index: &[u32]) -> Result<Body, crate::NameError> {
        let mut b = self.clone();
        for k in 0..b.faces.len() {
            b.faces[k].name = b.names.instance(pattern, index, b.faces[k].name)?;
        }
        for k in 0..b.edges.len() {
            b.edges[k].name = b.names.instance(pattern, index, b.edges[k].name)?;
        }
        for k in 0..b.vertices.len() {
            b.vertices[k].name = b.names.instance(pattern, index, b.vertices[k].name)?;
        }
        Ok(b)
    }

    /// Gives a face the name written as `text`.
    pub fn rename_face(&mut self, face: FaceId, text: &str) -> Result<(), crate::ParseError> {
        let name = self.names.parse(text)?;
        self.faces[face.index()].name = name;
        Ok(())
    }

    /// The face with the given canonical name, if any.
    pub fn face_named(&self, name: &str) -> Option<FaceId> {
        let id = self.names.lookup(name)?;
        self.face_ids().find(|&f| self.face(f).name == id)
    }

    /// The edge with the given canonical name, if any.
    pub fn edge_named(&self, name: &str) -> Option<EdgeId> {
        let id = self.names.lookup(name)?;
        self.edge_ids().find(|&e| self.edge(e).name == id)
    }

    /// The vertex with the given canonical name, if any.
    pub fn vertex_named(&self, name: &str) -> Option<VertexId> {
        let id = self.names.lookup(name)?;
        self.vertex_ids().find(|&v| self.vertex(v).name == id)
    }

    /// The vertex a coedge starts at, following its sense.
    pub fn coedge_start(&self, id: CoedgeId) -> VertexId {
        let c = self.coedge(id);
        let e = self.edge(c.edge);
        match c.sense {
            Sense::Same => e.start,
            Sense::Reversed => e.end,
        }
    }

    /// The vertex a coedge ends at, following its sense.
    pub fn coedge_end(&self, id: CoedgeId) -> VertexId {
        let c = self.coedge(id);
        let e = self.edge(c.edge);
        match c.sense {
            Sense::Same => e.end,
            Sense::Reversed => e.start,
        }
    }
}

/// Assembles a body. Entities may be added in any order; nothing is checked
/// until [`BodyBuilder::finish`], which checks everything.
#[derive(Debug, Clone)]
pub struct BodyBuilder {
    body: Body,
}

impl BodyBuilder {
    /// Starts a body of the given kind, to be checked against `tolerance`.
    pub fn new(kind: BodyKind, tolerance: Tolerance) -> Self {
        Self {
            body: Body {
                kind,
                tolerance,
                names: NameTable::new(),
                surfaces: Vec::new(),
                curves: Vec::new(),
                lumps: Vec::new(),
                shells: Vec::new(),
                faces: Vec::new(),
                loops: Vec::new(),
                coedges: Vec::new(),
                edges: Vec::new(),
                vertices: Vec::new(),
            },
        }
    }

    /// The body's name table, for making the names of its entities.
    pub fn names(&mut self) -> &mut NameTable {
        &mut self.body.names
    }

    /// Adds a surface to the geometry table.
    pub fn add_surface(&mut self, surface: Surface) -> SurfaceId {
        let id = SurfaceId(next_id(self.body.surfaces.len()));
        self.body.surfaces.push(surface);
        id
    }

    /// Adds a curve to the geometry table.
    pub fn add_curve(&mut self, curve: Curve) -> CurveId {
        let id = CurveId(next_id(self.body.curves.len()));
        self.body.curves.push(curve);
        id
    }

    /// Adds a vertex.
    pub fn add_vertex(&mut self, point: Point3, name: NameId) -> VertexId {
        let id = VertexId(next_id(self.body.vertices.len()));
        self.body.vertices.push(Vertex { point, name });
        id
    }

    /// Adds an edge on `curve` from parameter `interval[0]` at `start` to
    /// `interval[1]` at `end`.
    pub fn add_edge(
        &mut self,
        curve: CurveId,
        interval: [f64; 2],
        start: VertexId,
        end: VertexId,
        name: NameId,
    ) -> EdgeId {
        let id = EdgeId(next_id(self.body.edges.len()));
        self.body.edges.push(Edge {
            curve,
            interval,
            start,
            end,
            coedges: Vec::new(),
            name,
        });
        id
    }

    /// Gives an edge already added a new name.
    pub fn rename_edge(&mut self, edge: EdgeId, name: NameId) {
        self.body.edges[edge.index()].name = name;
    }

    /// Gives a vertex already added a new name.
    pub fn rename_vertex(&mut self, vertex: VertexId, name: NameId) {
        self.body.vertices[vertex.index()].name = name;
    }

    /// Tells apart edges, and vertices, that were given the same name: each
    /// group sharing a name gets ordinals (`name#0`, `name#1`, ...) in the
    /// order of the keys given with them, which the caller chooses to
    /// survive edits, such as the identifiers of the sketch points they
    /// come from (record 0007). Entities whose names are already unique
    /// keep them; entities not listed are left alone.
    pub fn give_ordinals(
        &mut self,
        edges: &[(EdgeId, String)],
        vertices: &[(VertexId, String)],
    ) -> Result<(), crate::NameError> {
        let mut by_name: std::collections::BTreeMap<NameId, Vec<(String, EdgeId)>> =
            std::collections::BTreeMap::new();
        for (e, key) in edges {
            by_name
                .entry(self.body.edges[e.index()].name)
                .or_default()
                .push((key.clone(), *e));
        }
        for (base, mut group) in by_name {
            if group.len() < 2 {
                continue;
            }
            group.sort();
            for (k, (_, e)) in group.into_iter().enumerate() {
                let name = self.body.names.ordinal(base, k as u32)?;
                self.body.edges[e.index()].name = name;
            }
        }
        let mut by_name: std::collections::BTreeMap<NameId, Vec<(String, VertexId)>> =
            std::collections::BTreeMap::new();
        for (v, key) in vertices {
            by_name
                .entry(self.body.vertices[v.index()].name)
                .or_default()
                .push((key.clone(), *v));
        }
        for (base, mut group) in by_name {
            if group.len() < 2 {
                continue;
            }
            group.sort();
            for (k, (_, v)) in group.into_iter().enumerate() {
                let name = self.body.names.ordinal(base, k as u32)?;
                self.body.vertices[v.index()].name = name;
            }
        }
        Ok(())
    }

    /// The start and end vertices of an edge already added.
    pub fn edge_ends(&self, edge: EdgeId) -> [VertexId; 2] {
        let e = &self.body.edges[edge.index()];
        [e.start, e.end]
    }

    /// Adds a face on `surface`. Its loops are added with
    /// [`BodyBuilder::add_loop`].
    pub fn add_face(&mut self, surface: SurfaceId, sense: Sense, name: NameId) -> FaceId {
        let id = FaceId(next_id(self.body.faces.len()));
        self.body.faces.push(Face {
            surface,
            sense,
            loops: Vec::new(),
            shell: None,
            name,
        });
        id
    }

    /// Adds a loop to `face`, using each edge in the given sense, in order.
    pub fn add_loop(&mut self, face: FaceId, uses: &[(EdgeId, Sense)]) -> LoopId {
        let lp = LoopId(next_id(self.body.loops.len()));
        let mut coedges = Vec::with_capacity(uses.len());
        for &(edge, sense) in uses {
            let id = CoedgeId(next_id(self.body.coedges.len()));
            self.body.coedges.push(Coedge { edge, sense, lp });
            coedges.push(id);
        }
        self.body.loops.push(Loop { face, coedges });
        lp
    }

    /// Adds a shell made of `faces`.
    pub fn add_shell(&mut self, faces: &[FaceId]) -> ShellId {
        let id = ShellId(next_id(self.body.shells.len()));
        self.body.shells.push(Shell {
            faces: faces.to_vec(),
            lump: None,
        });
        id
    }

    /// Adds a lump bounded by `shells`, the first being the outer one.
    pub fn add_lump(&mut self, shells: &[ShellId]) -> LumpId {
        let id = LumpId(next_id(self.body.lumps.len()));
        self.body.lumps.push(Lump {
            shells: shells.to_vec(),
        });
        id
    }

    /// Checks the body completely and returns it, or every problem found.
    pub fn finish(self) -> Result<Body, Vec<Problem>> {
        check::finish(self.body)
    }
}
