//! Persistent names for faces, edges and vertices.
//!
//! Every topological entity has a [`Name`] that says how it came to exist:
//! which feature made it, in what role, from which input, and what has been
//! done to it since (split, merged, patterned). Names never contain
//! positions, sizes, counters or indices into lists of results, so editing a
//! dimension leaves them unchanged.
//!
//! Names are interned in a [`NameTable`]. Each name has a canonical text
//! form, such as `edge(boss:cap.end; boss:side(sk1:l3))`, which is how it
//! appears in documents and messages. Sets inside a name are kept in order of
//! canonical text, so the same name is always written the same way.
//!
//! After a model is rebuilt, a stored name is [resolved](NameTable::resolve)
//! against the names of the new entities. An entity matches if it is the
//! same, or a fragment of it, or a merger containing it.
//!
//! ```
//! use mogambo_topology::NameTable;
//!
//! let mut names = NameTable::new();
//! let segment = names.generated("sk1", "l3", &[]).unwrap();
//! let side = names.generated("boss", "side", &[segment]).unwrap();
//! let top = names.generated("boss", "cap.end", &[]).unwrap();
//! let edge = names.edge(side, top).unwrap();
//! assert_eq!(names.text(edge), "edge(boss:cap.end; boss:side(sk1:l3))");
//! assert_eq!(names.parse("edge(boss:side(sk1:l3); boss:cap.end)"), Ok(edge));
//! ```

use core::fmt;
use std::collections::BTreeMap;

/// A handle to a name in a [`NameTable`].
///
/// Handles are only meaningful within the table that issued them and are
/// never written out; the canonical text is the name's identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NameId(u32);

/// The structure of a name. Child names are referred to by [`NameId`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Name {
    /// Created by `feature` in `role`, from the inputs `from`, in order.
    /// Written `feature:role` or `feature:role(input; input)`.
    Generated {
        /// Identifier of the feature or sketch that created the entity.
        feature: String,
        /// The role the entity plays in that feature, such as `cap.end`.
        role: String,
        /// The inputs it was made from, in the order the feature defines.
        from: Vec<NameId>,
    },
    /// A piece of `parent`, which was split. The piece is identified by the
    /// entities that bound it which were not there before.
    /// Written `split(parent; by; by)`.
    Fragment {
        /// The entity that was split.
        parent: NameId,
        /// The new bounding entities, in canonical order.
        by: Vec<NameId>,
    },
    /// One entity that replaced several. Written `merge(part; part)`.
    Merger {
        /// The entities that were united, in canonical order. Never itself
        /// contains a merger: nested mergers are flattened.
        parts: Vec<NameId>,
    },
    /// The edge where two faces meet. Written `edge(face; face)`.
    Edge {
        /// The two faces, in canonical order.
        faces: [NameId; 2],
    },
    /// The vertex where several faces meet. Written `vertex(face; face; ...)`.
    Vertex {
        /// The faces, in canonical order.
        faces: Vec<NameId>,
    },
    /// One instance of a pattern. Written `pattern[i,j]{of}`.
    Instance {
        /// Identifier of the pattern feature.
        pattern: String,
        /// The instance's position in the pattern's own terms.
        index: Vec<u32>,
        /// What was patterned.
        of: NameId,
    },
    /// The `ordinal`-th of several entities that share the name `base` and
    /// that no rule could tell apart. Written `base#ordinal`. A last resort:
    /// references to such names are weak.
    Ordinal {
        /// The shared name.
        base: NameId,
        /// Zero-based position in a deterministic geometric order.
        ordinal: u32,
    },
}

/// How a stored name matched an entity after a rebuild.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Match {
    /// The referenced entity was split, and this is one of the pieces.
    pub fragment: bool,
    /// The referenced entity was merged, and this is the larger entity.
    pub merger: bool,
}

impl Match {
    /// The entity has exactly the stored name, or one that differs only in
    /// parts that themselves matched exactly.
    pub const EXACT: Self = Self {
        fragment: false,
        merger: false,
    };

    /// True if neither a split nor a merge was involved.
    pub fn is_exact(self) -> bool {
        self == Self::EXACT
    }

    fn union(self, other: Self) -> Self {
        Self {
            fragment: self.fragment || other.fragment,
            merger: self.merger || other.merger,
        }
    }

    fn with_fragment(self) -> Self {
        Self {
            fragment: true,
            ..self
        }
    }

    fn with_merger(self) -> Self {
        Self {
            merger: true,
            ..self
        }
    }
}

/// Why a name could not be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameError {
    /// A feature or pattern identifier is not 1 to 128 characters from
    /// `A-Z a-z 0-9 _ - .`.
    InvalidIdentifier(String),
    /// A role is not dot-separated parts of identifier characters.
    InvalidRole(String),
    /// A fragment was given no new bounding entities.
    FragmentWithoutBoundary,
    /// A merger has fewer than two distinct parts.
    MergerOfOne,
    /// An edge was given the same face twice.
    EdgeOfOneFace,
    /// A vertex has fewer than two distinct faces.
    VertexOfOneFace,
    /// A pattern instance has an empty index.
    EmptyIndex,
    /// An ordinal was applied to a name that already has one.
    NestedOrdinal,
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidIdentifier(s) => write!(
                f,
                "\"{s}\" is not a valid identifier: use 1 to 128 characters from A-Z, a-z, 0-9, '_', '-' and '.'"
            ),
            Self::InvalidRole(s) => write!(
                f,
                "\"{s}\" is not a valid role: use up to 128 characters from A-Z, a-z, 0-9, '_' and '-', in parts separated by single '.'"
            ),
            Self::FragmentWithoutBoundary => {
                write!(f, "a fragment needs at least one new bounding entity")
            }
            Self::MergerOfOne => write!(f, "a merger needs at least two distinct parts"),
            Self::EdgeOfOneFace => write!(f, "an edge needs two distinct faces"),
            Self::VertexOfOneFace => write!(f, "a vertex needs at least two distinct faces"),
            Self::EmptyIndex => write!(f, "a pattern instance needs a non-empty index"),
            Self::NestedOrdinal => write!(f, "a name cannot have two ordinals"),
        }
    }
}

impl std::error::Error for NameError {}

/// Why a text could not be read as a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// Byte offset in the text where the problem was found.
    pub position: usize,
    /// What was wrong.
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "at byte {}: {}", self.position, self.message)
    }
}

impl std::error::Error for ParseError {}

/// Interned names and their canonical texts.
///
/// Making the same name twice returns the same [`NameId`]. Handles are issued
/// in the order names are first made, which is deterministic for a
/// deterministic computation, but nothing should depend on handle order;
/// order by [`NameTable::text`] instead.
#[derive(Debug, Clone, Default)]
pub struct NameTable {
    names: Vec<Name>,
    texts: Vec<String>,
    // Ordered map: no hash seed can influence anything.
    index: BTreeMap<String, NameId>,
}

impl NameTable {
    /// Creates an empty table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of distinct names in the table.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// True if the table holds no names.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// The structure of a name.
    pub fn get(&self, id: NameId) -> &Name {
        &self.names[id.0 as usize]
    }

    /// The canonical text of a name.
    pub fn text(&self, id: NameId) -> &str {
        &self.texts[id.0 as usize]
    }

    /// True if `id` was issued by this table.
    pub(crate) fn contains(&self, id: NameId) -> bool {
        (id.0 as usize) < self.names.len()
    }

    /// Finds a name by its canonical text, without parsing.
    pub fn lookup(&self, text: &str) -> Option<NameId> {
        self.index.get(text).copied()
    }

    /// The name of an entity created by `feature` in `role` from `from`.
    pub fn generated(
        &mut self,
        feature: &str,
        role: &str,
        from: &[NameId],
    ) -> Result<NameId, NameError> {
        check_identifier(feature)?;
        check_role(role)?;
        Ok(self.intern(Name::Generated {
            feature: feature.to_owned(),
            role: role.to_owned(),
            from: from.to_vec(),
        }))
    }

    /// The name of the piece of `parent` bounded by the new entities `by`.
    pub fn fragment(&mut self, parent: NameId, by: &[NameId]) -> Result<NameId, NameError> {
        let by = self.canonical_set(by);
        if by.is_empty() {
            return Err(NameError::FragmentWithoutBoundary);
        }
        Ok(self.intern(Name::Fragment { parent, by }))
    }

    /// The name of one entity that replaced all of `parts`.
    pub fn merger(&mut self, parts: &[NameId]) -> Result<NameId, NameError> {
        let mut flat = Vec::with_capacity(parts.len());
        for &part in parts {
            match self.get(part) {
                Name::Merger { parts } => flat.extend_from_slice(parts),
                _ => flat.push(part),
            }
        }
        let parts = self.canonical_set(&flat);
        if parts.len() < 2 {
            return Err(NameError::MergerOfOne);
        }
        Ok(self.intern(Name::Merger { parts }))
    }

    /// The name of the edge where faces `a` and `b` meet.
    pub fn edge(&mut self, a: NameId, b: NameId) -> Result<NameId, NameError> {
        let faces = self.canonical_set(&[a, b]);
        match faces[..] {
            [a, b] => Ok(self.intern(Name::Edge { faces: [a, b] })),
            _ => Err(NameError::EdgeOfOneFace),
        }
    }

    /// The name of the vertex where `faces` meet.
    pub fn vertex(&mut self, faces: &[NameId]) -> Result<NameId, NameError> {
        let faces = self.canonical_set(faces);
        if faces.len() < 2 {
            return Err(NameError::VertexOfOneFace);
        }
        Ok(self.intern(Name::Vertex { faces }))
    }

    /// The name of instance `index` of pattern `pattern` applied to `of`.
    pub fn instance(
        &mut self,
        pattern: &str,
        index: &[u32],
        of: NameId,
    ) -> Result<NameId, NameError> {
        check_identifier(pattern)?;
        if index.is_empty() {
            return Err(NameError::EmptyIndex);
        }
        Ok(self.intern(Name::Instance {
            pattern: pattern.to_owned(),
            index: index.to_vec(),
            of,
        }))
    }

    /// The name of the `ordinal`-th of several entities sharing `base`.
    pub fn ordinal(&mut self, base: NameId, ordinal: u32) -> Result<NameId, NameError> {
        if matches!(self.get(base), Name::Ordinal { .. }) {
            return Err(NameError::NestedOrdinal);
        }
        Ok(self.intern(Name::Ordinal { base, ordinal }))
    }

    /// Reads a name from text. Whitespace is allowed around separators; the
    /// result's canonical text may therefore differ from the input.
    pub fn parse(&mut self, text: &str) -> Result<NameId, ParseError> {
        let mut parser = Parser {
            text: text.as_bytes(),
            pos: 0,
            depth: 0,
        };
        parser.skip_whitespace();
        let id = parser.name(self)?;
        parser.skip_whitespace();
        if parser.pos != text.len() {
            return Err(parser.error("unexpected text after the name"));
        }
        Ok(id)
    }

    /// True if the name, or any name inside it, is an ordinal. References to
    /// weak names may resolve to the wrong entity after an edit and should be
    /// replaced with something more meaningful when possible.
    pub fn is_weak(&self, id: NameId) -> bool {
        match self.get(id) {
            Name::Ordinal { .. } => true,
            Name::Generated { from, .. } => from.iter().any(|&n| self.is_weak(n)),
            Name::Fragment { parent, by } => {
                self.is_weak(*parent) || by.iter().any(|&n| self.is_weak(n))
            }
            Name::Merger { parts } => parts.iter().any(|&n| self.is_weak(n)),
            Name::Edge { faces } => faces.iter().any(|&n| self.is_weak(n)),
            Name::Vertex { faces } => faces.iter().any(|&n| self.is_weak(n)),
            Name::Instance { of, .. } => self.is_weak(*of),
        }
    }

    /// Whether the entity named `entity` is what the stored name `reference`
    /// refers to, and if so how.
    ///
    /// It is if the names are the same; if `entity` is a fragment of
    /// something that matches, or one of several that share a name that
    /// matches; if `entity` is a merger with a part that matches; or if
    /// both names have the same form and their parts match.
    pub fn matches(&self, entity: NameId, reference: NameId) -> Option<Match> {
        if entity == reference {
            return Some(Match::EXACT);
        }
        if let Some(found) = self.matches_structurally(entity, reference) {
            return Some(found);
        }
        match self.get(entity) {
            Name::Fragment { parent, .. } => {
                self.matches(*parent, reference).map(Match::with_fragment)
            }
            Name::Merger { parts } => parts
                .iter()
                .find_map(|&part| self.matches(part, reference))
                .map(Match::with_merger),
            // One of several that share a name is what the name refers
            // to, as each of the others is: a face cut into pieces that
            // nothing tells apart answers to its name as all of them.
            Name::Ordinal { base, .. } => self.matches(*base, reference).map(Match::with_fragment),
            _ => None,
        }
    }

    /// Every candidate that the stored name `reference` matches, in order of
    /// canonical text.
    pub fn resolve(&self, reference: NameId, candidates: &[NameId]) -> Vec<(NameId, Match)> {
        let mut found: Vec<(NameId, Match)> = candidates
            .iter()
            .filter_map(|&c| self.matches(c, reference).map(|m| (c, m)))
            .collect();
        found.sort_by(|a, b| self.text(a.0).cmp(self.text(b.0)));
        found.dedup_by_key(|(id, _)| *id);
        found
    }

    fn matches_structurally(&self, entity: NameId, reference: NameId) -> Option<Match> {
        match (self.get(entity), self.get(reference)) {
            (
                Name::Generated {
                    feature: fe,
                    role: re,
                    from: xe,
                },
                Name::Generated {
                    feature: fr,
                    role: rr,
                    from: xr,
                },
            ) if fe == fr && re == rr && xe.len() == xr.len() => {
                xe.iter().zip(xr).try_fold(Match::EXACT, |acc, (&e, &r)| {
                    self.matches(e, r).map(|m| acc.union(m))
                })
            }
            (Name::Fragment { parent: pe, by: be }, Name::Fragment { parent: pr, by: br })
                if be.len() == br.len() =>
            {
                let parent = self.matches(*pe, *pr)?;
                Some(parent.union(self.match_sets(be, br)?))
            }
            (Name::Merger { parts: pe }, Name::Merger { parts: pr }) if pe.len() >= pr.len() => {
                let found = self.match_sets(pe, pr)?;
                Some(if pe.len() > pr.len() {
                    found.with_merger()
                } else {
                    found
                })
            }
            (Name::Edge { faces: fe }, Name::Edge { faces: fr }) => self.match_sets(fe, fr),
            (Name::Vertex { faces: fe }, Name::Vertex { faces: fr }) if fe.len() == fr.len() => {
                self.match_sets(fe, fr)
            }
            (
                Name::Instance {
                    pattern: pe,
                    index: ie,
                    of: oe,
                },
                Name::Instance {
                    pattern: pr,
                    index: ir,
                    of: or,
                },
            ) if pe == pr && ie == ir => self.matches(*oe, *or),
            (
                Name::Ordinal {
                    base: be,
                    ordinal: oe,
                },
                Name::Ordinal {
                    base: br,
                    ordinal: or,
                },
            ) if oe == or => self.matches(*be, *br),
            _ => None,
        }
    }

    /// Matches every name in `reference` to a distinct name in `entity`.
    /// Order is ignored, because renaming can change canonical order.
    fn match_sets(&self, entity: &[NameId], reference: &[NameId]) -> Option<Match> {
        let mut used = vec![false; entity.len()];
        self.assign(entity, reference, &mut used)
    }

    fn assign(&self, entity: &[NameId], reference: &[NameId], used: &mut [bool]) -> Option<Match> {
        let Some((&first, rest)) = reference.split_first() else {
            return Some(Match::EXACT);
        };
        for (i, &candidate) in entity.iter().enumerate() {
            if used[i] {
                continue;
            }
            if let Some(m) = self.matches(candidate, first) {
                used[i] = true;
                if let Some(others) = self.assign(entity, rest, used) {
                    return Some(m.union(others));
                }
                used[i] = false;
            }
        }
        None
    }

    fn canonical_set(&self, ids: &[NameId]) -> Vec<NameId> {
        let mut set = ids.to_vec();
        set.sort_by(|&a, &b| self.text(a).cmp(self.text(b)));
        set.dedup();
        set
    }

    fn intern(&mut self, name: Name) -> NameId {
        let text = self.render(&name);
        if let Some(&id) = self.index.get(&text) {
            return id;
        }
        let id = NameId(u32::try_from(self.names.len()).expect("fewer than 2^32 names"));
        self.names.push(name);
        self.texts.push(text.clone());
        self.index.insert(text, id);
        id
    }

    fn render(&self, name: &Name) -> String {
        let join = |ids: &[NameId]| {
            ids.iter()
                .map(|&id| self.text(id))
                .collect::<Vec<_>>()
                .join("; ")
        };
        match name {
            Name::Generated {
                feature,
                role,
                from,
            } => {
                if from.is_empty() {
                    format!("{feature}:{role}")
                } else {
                    format!("{feature}:{role}({})", join(from))
                }
            }
            Name::Fragment { parent, by } => {
                format!("split({}; {})", self.text(*parent), join(by))
            }
            Name::Merger { parts } => format!("merge({})", join(parts)),
            Name::Edge { faces } => format!("edge({})", join(faces)),
            Name::Vertex { faces } => format!("vertex({})", join(faces)),
            Name::Instance { pattern, index, of } => {
                let index: Vec<String> = index.iter().map(u32::to_string).collect();
                format!("{pattern}[{}]{{{}}}", index.join(","), self.text(*of))
            }
            Name::Ordinal { base, ordinal } => format!("{}#{ordinal}", self.text(*base)),
        }
    }
}

fn check_identifier(s: &str) -> Result<(), NameError> {
    let valid = !s.is_empty() && s.len() <= 128 && s.bytes().all(is_identifier_byte);
    if valid {
        Ok(())
    } else {
        Err(NameError::InvalidIdentifier(s.to_owned()))
    }
}

fn check_role(s: &str) -> Result<(), NameError> {
    // Roles are either an operation's own vocabulary (`cap.end`) or the
    // identifier of a sketch entity (`L1`), so they take identifier
    // characters, with no empty dot-separated part.
    let valid = s.len() <= 128
        && s.split('.')
            .all(|word| !word.is_empty() && word.bytes().all(is_identifier_byte));
    if valid {
        Ok(())
    } else {
        Err(NameError::InvalidRole(s.to_owned()))
    }
}

fn is_identifier_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
}

/// Deepest nesting the parser accepts. Each split, merge or pattern adds a
/// level, so real names stay far below this; the limit keeps hostile input
/// from exhausting the stack.
const MAX_DEPTH: usize = 256;

struct Parser<'a> {
    text: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn name(&mut self, table: &mut NameTable) -> Result<NameId, ParseError> {
        if self.depth == MAX_DEPTH {
            return Err(self.error("names are nested too deeply"));
        }
        self.depth += 1;
        let result = self.ordinal_or_atom(table);
        self.depth -= 1;
        result
    }

    fn ordinal_or_atom(&mut self, table: &mut NameTable) -> Result<NameId, ParseError> {
        let start = self.pos;
        let atom = self.atom(table)?;
        if self.peek() == Some(b'#') {
            self.pos += 1;
            let ordinal = self.number()?;
            return table
                .ordinal(atom, ordinal)
                .map_err(|e| self.error_at(start, e));
        }
        Ok(atom)
    }

    fn atom(&mut self, table: &mut NameTable) -> Result<NameId, ParseError> {
        let start = self.pos;
        let word = self.take_while(is_identifier_byte);
        if word.is_empty() {
            return Err(self.error("expected a name"));
        }
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                let items = self.list(table, b')')?;
                let made = match word {
                    "split" => table.fragment(items[0], &items[1..]),
                    "merge" => table.merger(&items),
                    "edge" if items.len() == 2 => table.edge(items[0], items[1]),
                    "edge" => {
                        return Err(self.error_at_text(start, "an edge names exactly two faces"));
                    }
                    "vertex" => table.vertex(&items),
                    _ => {
                        return Err(self.error_at_text(
                            start,
                            &format!("\"{word}\" is not split, merge, edge or vertex; a feature name is followed by ':'"),
                        ));
                    }
                };
                made.map_err(|e| self.error_at(start, e))
            }
            Some(b':') => {
                self.pos += 1;
                let role = self.take_while(is_identifier_byte);
                let from = if self.peek() == Some(b'(') {
                    self.pos += 1;
                    self.list(table, b')')?
                } else {
                    Vec::new()
                };
                table
                    .generated(word, role, &from)
                    .map_err(|e| self.error_at(start, e))
            }
            Some(b'[') => {
                self.pos += 1;
                let mut index = Vec::new();
                loop {
                    self.skip_whitespace();
                    index.push(self.number()?);
                    self.skip_whitespace();
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b']') => {
                            self.pos += 1;
                            break;
                        }
                        _ => return Err(self.error("expected ',' or ']'")),
                    }
                }
                self.expect(b'{')?;
                self.skip_whitespace();
                let of = self.name(table)?;
                self.skip_whitespace();
                self.expect(b'}')?;
                table
                    .instance(word, &index, of)
                    .map_err(|e| self.error_at(start, e))
            }
            _ => Err(self.error("expected ':', '(' or '[' after an identifier")),
        }
    }

    fn list(&mut self, table: &mut NameTable, close: u8) -> Result<Vec<NameId>, ParseError> {
        let mut items = Vec::new();
        loop {
            self.skip_whitespace();
            items.push(self.name(table)?);
            self.skip_whitespace();
            match self.peek() {
                Some(b';') => self.pos += 1,
                Some(b) if b == close => {
                    self.pos += 1;
                    return Ok(items);
                }
                _ => return Err(self.error(&format!("expected ';' or '{}'", char::from(close)))),
            }
        }
    }

    fn number(&mut self) -> Result<u32, ParseError> {
        let start = self.pos;
        let digits = self.take_while(|b| b.is_ascii_digit());
        digits
            .parse()
            .map_err(|_| self.error_at_text(start, "expected a whole number below 2^32"))
    }

    fn expect(&mut self, byte: u8) -> Result<(), ParseError> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.error(&format!("expected '{}'", char::from(byte))))
        }
    }

    fn take_while(&mut self, keep: impl Fn(u8) -> bool) -> &'a str {
        let start = self.pos;
        while self.peek().is_some_and(&keep) {
            self.pos += 1;
        }
        // Only ASCII bytes are ever accepted, so this slice is valid UTF-8.
        let text: &'a [u8] = self.text;
        core::str::from_utf8(&text[start..self.pos]).expect("ASCII")
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(|b| b.is_ascii_whitespace()) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.text.get(self.pos).copied()
    }

    fn error(&self, message: &str) -> ParseError {
        self.error_at_text(self.pos, message)
    }

    fn error_at(&self, position: usize, error: NameError) -> ParseError {
        self.error_at_text(position, &error.to_string())
    }

    fn error_at_text(&self, position: usize, message: &str) -> ParseError {
        ParseError {
            position,
            message: message.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block extruded from a four-segment sketch: the names an extrusion's
    /// naming contract would give it.
    struct Block {
        top: NameId,
        bottom: NameId,
        sides: Vec<NameId>,
    }

    fn block(t: &mut NameTable) -> Block {
        let sides = (1..=4)
            .map(|i| {
                let segment = t.generated("sk1", &format!("l{i}"), &[]).unwrap();
                t.generated("boss", "side", &[segment]).unwrap()
            })
            .collect();
        Block {
            top: t.generated("boss", "cap.end", &[]).unwrap(),
            bottom: t.generated("boss", "cap.start", &[]).unwrap(),
            sides,
        }
    }

    #[test]
    fn interning_and_canonical_order() {
        let mut t = NameTable::new();
        let b = block(&mut t);
        let e1 = t.edge(b.top, b.sides[0]).unwrap();
        let e2 = t.edge(b.sides[0], b.top).unwrap();
        assert_eq!(e1, e2);
        assert_eq!(t.text(e1), "edge(boss:cap.end; boss:side(sk1:l1))");
        let v = t.vertex(&[b.sides[1], b.top, b.sides[0], b.top]).unwrap();
        assert_eq!(
            t.text(v),
            "vertex(boss:cap.end; boss:side(sk1:l1); boss:side(sk1:l2))"
        );
    }

    #[test]
    fn names_do_not_depend_on_construction_order() {
        let mut forward = NameTable::new();
        let mut backward = NameTable::new();
        let f = block(&mut forward);
        let _unrelated = backward.generated("other", "side", &[]).unwrap();
        let b = block(&mut backward);
        let ef = forward.edge(f.bottom, f.sides[2]).unwrap();
        let eb = backward.edge(b.sides[2], b.bottom).unwrap();
        assert_eq!(forward.text(ef), backward.text(eb));
    }

    #[test]
    fn text_round_trips_through_the_parser() {
        let texts = [
            "boss:cap.end",
            "boss:side(sk1:l3)",
            "edge(boss:cap.end; boss:side(sk1:l3))",
            "vertex(boss:cap.end; boss:side(sk1:l1); boss:side(sk1:l2))",
            "split(boss:cap.end; hole1:side(sk2:c1))",
            "merge(boss:cap.end; rib:cap.end)",
            "pat1[2,0]{hole1:side(sk2:c1)}",
            "edge(boss:cap.end; boss:side(sk1:l1))#1",
            "edge(pat1[3]{rib.v2:cap.start}; split(boss:cap.end; cut:side(sk2:l1)))",
            "loft1:side(sk1:l1; sk2:l1)",
        ];
        let mut t = NameTable::new();
        for text in texts {
            let id = t.parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(t.text(id), text);
        }
    }

    #[test]
    fn parser_normalises_whitespace_and_order() {
        let mut t = NameTable::new();
        let id = t
            .parse("  edge( boss:side(sk1:l3) ;boss:cap.end )  ")
            .unwrap();
        assert_eq!(t.text(id), "edge(boss:cap.end; boss:side(sk1:l3))");
        let id = t.parse("merge(a:x; merge(c:x; b:x))").unwrap();
        assert_eq!(t.text(id), "merge(a:x; b:x; c:x)");
    }

    #[test]
    fn keywords_are_valid_feature_names() {
        let mut t = NameTable::new();
        let id = t.parse("edge(edge:side; split:cap)").unwrap();
        assert_eq!(t.text(id), "edge(edge:side; split:cap)");
    }

    #[test]
    fn parse_errors_say_where() {
        let mut t = NameTable::new();
        let cases = [
            ("", 0),
            ("boss", 4),
            ("boss:", 0),
            ("edge(a:x)", 0),
            ("edge(a:x; a:x)", 0),
            ("edge(a:x; b:x", 13),
            ("thing(a:x; b:x)", 0),
            ("p[]{a:x}", 2),
            ("a:x#1#2", 5),
            ("a:x#1 b", 6),
            ("a:x#99999999999", 4),
        ];
        for (text, position) in cases {
            let error = t.parse(text).expect_err(text);
            assert_eq!(error.position, position, "{text}: {error}");
        }
    }

    #[test]
    fn deep_nesting_is_refused_not_overflowed() {
        let mut t = NameTable::new();
        let mut text = String::from("a:x");
        for _ in 0..10_000 {
            text = format!("split({text}; b:y)");
        }
        let error = t.parse(&text).unwrap_err();
        assert!(error.message.contains("nested too deeply"));
    }

    /// Random and mutated input must give a name or an error, never a panic,
    /// and anything accepted must round-trip through its canonical text.
    #[test]
    fn arbitrary_input_never_panics() {
        let alphabet = b"abz09_.-:;()[]{},# \t";
        let seeds = [
            "edge(boss:cap.end; boss:side(sk1:l3))",
            "pat1[2,0]{split(a:x; merge(b:y; c:z))}#3",
        ];
        // A fixed linear congruential generator: deterministic everywhere.
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut random = move |n: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) as usize % n
        };
        let mut t = NameTable::new();
        for round in 0..20_000 {
            let mut bytes: Vec<u8> = seeds[round % seeds.len()].bytes().collect();
            for _ in 0..1 + random(4) {
                let at = random(bytes.len() + 1);
                match random(3) {
                    0 if at < bytes.len() => {
                        bytes.remove(at);
                    }
                    1 => bytes.insert(at, alphabet[random(alphabet.len())]),
                    _ if at < bytes.len() => bytes[at] = alphabet[random(alphabet.len())],
                    _ => {}
                }
            }
            let text = String::from_utf8(bytes).unwrap();
            if let Ok(id) = t.parse(&text) {
                let canonical = t.text(id).to_owned();
                assert_eq!(t.parse(&canonical), Ok(id), "{text}");
            }
        }
    }

    #[test]
    fn construction_rules_are_enforced() {
        let mut t = NameTable::new();
        let a = t.generated("a", "x", &[]).unwrap();
        assert_eq!(t.fragment(a, &[]), Err(NameError::FragmentWithoutBoundary));
        assert_eq!(t.merger(&[a, a]), Err(NameError::MergerOfOne));
        assert_eq!(t.edge(a, a), Err(NameError::EdgeOfOneFace));
        assert_eq!(t.vertex(&[a]), Err(NameError::VertexOfOneFace));
        assert_eq!(t.instance("p", &[], a), Err(NameError::EmptyIndex));
        let o = t.ordinal(a, 0).unwrap();
        assert_eq!(t.ordinal(o, 1), Err(NameError::NestedOrdinal));
        assert!(matches!(
            t.generated("has space", "x", &[]),
            Err(NameError::InvalidIdentifier(_))
        ));
        assert!(matches!(
            t.generated("a", "x..y", &[]),
            Err(NameError::InvalidRole(_))
        ));
    }

    /// Changing a dimension changes no topology, so a rebuild makes exactly
    /// the same names and every reference resolves exactly.
    #[test]
    fn a_dimension_change_preserves_every_name() {
        let mut t = NameTable::new();
        let before = block(&mut t);
        let fillet_edge = t.edge(before.top, before.sides[0]).unwrap();
        let after = block(&mut t);
        let rebuilt_edge = t.edge(after.top, after.sides[0]).unwrap();
        assert_eq!(
            t.resolve(fillet_edge, &[rebuilt_edge]),
            vec![(rebuilt_edge, Match::EXACT)]
        );
    }

    /// A slot cut across the top face splits it, and splits the edges along
    /// it. A reference to the top face finds both pieces; a reference to an
    /// edge of the top face finds the edge of the piece that kept it.
    #[test]
    fn a_split_face_is_found_through_its_fragments() {
        let mut t = NameTable::new();
        let b = block(&mut t);
        let top_ref = t.generated("boss", "cap.end", &[]).unwrap();
        let edge_ref = t.edge(b.top, b.sides[0]).unwrap();

        let wall_l = t.parse("slot:side(sk2:l1)").unwrap();
        let wall_r = t.parse("slot:side(sk2:l3)").unwrap();
        let left = t.fragment(b.top, &[wall_l]).unwrap();
        let right = t.fragment(b.top, &[wall_r]).unwrap();
        let left_edge = t.edge(left, b.sides[0]).unwrap();
        let slot_edge = t.edge(left, wall_l).unwrap();

        let fragment = Match {
            fragment: true,
            merger: false,
        };
        let candidates = [b.bottom, left, right, left_edge, slot_edge];
        assert_eq!(
            t.resolve(top_ref, &candidates),
            vec![(left, fragment), (right, fragment)]
        );
        assert_eq!(
            t.resolve(edge_ref, &candidates),
            vec![(left_edge, fragment)]
        );
    }

    #[test]
    fn a_merged_face_is_found_through_its_parts() {
        let mut t = NameTable::new();
        let a = t.generated("boss", "cap.end", &[]).unwrap();
        let b = t.generated("rib", "cap.end", &[]).unwrap();
        let merged = t.merger(&[a, b]).unwrap();
        assert_eq!(
            t.matches(merged, a),
            Some(Match {
                fragment: false,
                merger: true
            })
        );
        let three = t.generated("lug", "cap.end", &[]).unwrap();
        let bigger = t.merger(&[merged, three]).unwrap();
        assert_eq!(
            t.text(bigger),
            "merge(boss:cap.end; lug:cap.end; rib:cap.end)"
        );
        assert_eq!(t.matches(bigger, merged).map(Match::is_exact), Some(false));
        assert_eq!(t.matches(merged, bigger), None);
    }

    /// Growing a pattern from 4 to 6 keeps the first four names; shrinking it
    /// loses only the instances that are gone.
    #[test]
    fn pattern_instances_survive_count_changes() {
        let mut t = NameTable::new();
        let hole = t.parse("hole1:side(sk2:c1)").unwrap();
        let four: Vec<NameId> = (0..4)
            .map(|i| t.instance("pat1", &[i], hole).unwrap())
            .collect();
        let six: Vec<NameId> = (0..6)
            .map(|i| t.instance("pat1", &[i], hole).unwrap())
            .collect();
        for (i, &reference) in four.iter().enumerate() {
            assert_eq!(t.resolve(reference, &six), vec![(six[i], Match::EXACT)]);
        }
        assert!(t.resolve(six[5], &four).is_empty());
    }

    #[test]
    fn edges_match_when_renaming_changes_canonical_order() {
        let mut t = NameTable::new();
        let a = t.generated("boss", "cap.end", &[]).unwrap();
        let z = t.generated("zed", "side", &[]).unwrap();
        let reference = t.edge(a, z).unwrap();
        // "split(..." sorts after "boss..." but before "zed...": order flips.
        let cut = t.generated("cut", "side", &[]).unwrap();
        let z_piece = t.fragment(z, &[cut]).unwrap();
        let rebuilt = t.edge(a, z_piece).unwrap();
        assert_eq!(
            t.text(rebuilt),
            "edge(boss:cap.end; split(zed:side; cut:side))"
        );
        assert_eq!(
            t.matches(rebuilt, reference).map(|m| m.fragment),
            Some(true)
        );
    }

    #[test]
    fn ordinals_make_names_weak() {
        let mut t = NameTable::new();
        let a = t.generated("boss", "cap.end", &[]).unwrap();
        let half = t.ordinal(a, 1).unwrap();
        let side = t.generated("boss", "side", &[]).unwrap();
        let edge = t.edge(half, side).unwrap();
        assert!(!t.is_weak(a));
        assert!(t.is_weak(half));
        assert!(t.is_weak(edge));
        let other = t.ordinal(a, 0).unwrap();
        assert_eq!(t.matches(other, half), None);
    }

    #[test]
    fn unrelated_names_do_not_match() {
        let mut t = NameTable::new();
        let b = block(&mut t);
        let e1 = t.edge(b.top, b.sides[0]).unwrap();
        let e2 = t.edge(b.top, b.sides[1]).unwrap();
        assert_eq!(t.matches(e1, e2), None);
        assert_eq!(t.matches(b.top, b.bottom), None);
        assert_eq!(t.matches(b.top, e1), None);
    }
}
