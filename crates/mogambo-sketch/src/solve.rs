//! Decomposition, solving and diagnosis.
//!
//! See `docs/decisions/0011-sketch-constraint-solver.md`.

use core::fmt;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use mogambo_math::Tolerance;

use crate::linalg::{
    Matrix, damped_least_squares, largest_column_norm, null_space_below, pivoted_qr,
    pivoted_qr_below,
};
use crate::model::{Constraint, Entity, Sketch};
use crate::system::System;

/// Relative threshold for numerical rank.
const RANK_TOLERANCE: f64 = 1e-9;
/// Iterations allowed for one block at one continuation step.
const MAX_ITERATIONS: usize = 100;
/// The most continuation steps one solve may take.
const MAX_STEPS: usize = 64;

/// The result of a successful solve.
#[derive(Debug, Clone, PartialEq)]
pub struct SolveReport {
    /// Degrees of freedom left in the whole sketch. Zero means fully defined.
    pub degrees_of_freedom: usize,
    /// Every entity, in order of identifier, with its own freedom.
    pub entities: Vec<EntityStatus>,
    /// Constraints that are satisfied but redundant: removing one of each
    /// listed group would change nothing.
    pub redundant: Vec<String>,
    /// Continuation steps taken.
    pub steps: usize,
    /// Newton iterations taken, over all blocks and steps.
    pub iterations: usize,
}

impl SolveReport {
    /// True if nothing in the sketch can move.
    pub fn is_fully_defined(&self) -> bool {
        self.degrees_of_freedom == 0
    }
}

/// How free one entity still is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityStatus {
    /// The entity.
    pub id: String,
    /// Independent ways it can still move. Zero means fully defined.
    pub free: usize,
}

/// Why a solve failed. The sketch is left exactly as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SolveFailure {
    /// The kind of failure.
    pub kind: FailureKind,
    /// The constraints involved, in order of identifier.
    pub constraints: Vec<String>,
    /// What went wrong.
    pub message: String,
}

impl fmt::Display for SolveFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.constraints.join(", "))
    }
}

impl std::error::Error for SolveFailure {}

/// Kinds of solve failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    /// More constraints than the geometry can satisfy at once.
    Conflict,
    /// The constraints may be satisfiable, but not by any shape continuously
    /// connected to the current one.
    Unreachable,
}

impl Sketch {
    /// Moves the geometry so that every constraint holds, keeping the
    /// solution continuously connected to the current shape.
    ///
    /// On failure the sketch is unchanged.
    pub fn solve(&mut self) -> Result<SolveReport, SolveFailure> {
        let original = self.entities.clone();
        let steps = continuation_steps(&self.solved, &self.constraints, &self.tolerance);
        let mut iterations = 0;
        for step in 1..=steps {
            let t = step as f64 / steps as f64;
            let mut stage = self.constraints.clone();
            for (id, c) in stage.iter_mut() {
                if let (Some(new), Some(&old)) = (c.value(), self.solved.get(id)) {
                    c.set_value(old + (new - old) * t);
                }
            }
            let mut system = System::build(&self.entities, &stage);
            match solve_system(&mut system, &self.entities, &stage, &self.tolerance) {
                Ok(n) => {
                    iterations += n;
                    system.store(&mut self.entities);
                }
                Err(failure) => {
                    self.entities = original;
                    return Err(failure);
                }
            }
        }
        let report = diagnose(self, steps, iterations);
        self.solved = self
            .constraints
            .iter()
            .filter_map(|(id, c)| c.value().map(|v| (id.clone(), v)))
            .collect();
        Ok(report)
    }
}

/// Large changes to dimensions are applied in steps, so that the solution
/// follows the same branch instead of jumping to a mirror image.
fn continuation_steps(
    solved: &BTreeMap<String, f64>,
    constraints: &BTreeMap<String, Constraint>,
    tol: &Tolerance,
) -> usize {
    let mut worst: f64 = 0.0;
    for (id, c) in constraints {
        let (Some(new), Some(&old)) = (c.value(), solved.get(id)) else {
            continue;
        };
        let change = if c.is_angle() {
            (new - old).abs() / 15.0
        } else {
            (new - old).abs() / (0.25 * old.abs().max(new.abs()).max(tol.resolution()))
        };
        worst = worst.max(change);
    }
    (worst.ceil() as usize).clamp(1, MAX_STEPS)
}

/// The Dulmage–Mendelsohn decomposition of the equation–unknown graph.
#[derive(Debug, Default)]
struct Decomposition {
    over_rows: Vec<usize>,
    over_cols: Vec<usize>,
    /// Square blocks in the order they must be solved.
    blocks: Vec<(Vec<usize>, Vec<usize>)>,
    under_rows: Vec<usize>,
    under_cols: Vec<usize>,
}

const NONE: usize = usize::MAX;

fn decompose(rows: usize, cols: usize, adj: &[Vec<usize>]) -> Decomposition {
    let mut col_adj = vec![Vec::new(); cols];
    for (r, cs) in adj.iter().enumerate() {
        for &c in cs {
            col_adj[c].push(r);
        }
    }

    // Maximum matching by breadth-first augmenting paths.
    let mut match_row = vec![NONE; rows];
    let mut match_col = vec![NONE; cols];
    for root in 0..rows {
        let mut parent = vec![NONE; cols];
        let mut queue = VecDeque::from([root]);
        let mut found = NONE;
        'search: while let Some(u) = queue.pop_front() {
            for &c in &adj[u] {
                if parent[c] == NONE {
                    parent[c] = u;
                    if match_col[c] == NONE {
                        found = c;
                        break 'search;
                    }
                    queue.push_back(match_col[c]);
                }
            }
        }
        let mut c = found;
        while c != NONE {
            let u = parent[c];
            let previous = match_row[u];
            match_row[u] = c;
            match_col[c] = u;
            c = if u == root { NONE } else { previous };
        }
    }

    // Under-determined: reachable from unmatched unknowns by alternating paths.
    let mut under_row = vec![false; rows];
    let mut under_col = vec![false; cols];
    let mut queue: VecDeque<usize> = (0..cols).filter(|&c| match_col[c] == NONE).collect();
    for &c in &queue {
        under_col[c] = true;
    }
    while let Some(c) = queue.pop_front() {
        for &r in &col_adj[c] {
            if !under_row[r] {
                under_row[r] = true;
                let m = match_row[r];
                if m != NONE && !under_col[m] {
                    under_col[m] = true;
                    queue.push_back(m);
                }
            }
        }
    }

    // Over-determined: reachable from unmatched equations.
    let mut over_row = vec![false; rows];
    let mut over_col = vec![false; cols];
    let mut queue: VecDeque<usize> = (0..rows).filter(|&r| match_row[r] == NONE).collect();
    for &r in &queue {
        over_row[r] = true;
    }
    while let Some(r) = queue.pop_front() {
        for &c in &adj[r] {
            if !over_col[c] {
                over_col[c] = true;
                let m = match_col[c];
                if m != NONE && !over_row[m] {
                    over_row[m] = true;
                    queue.push_back(m);
                }
            }
        }
    }

    // The square part, split into strongly connected blocks. An equation
    // depends on the equation matched to each unknown it uses.
    let square: Vec<usize> = (0..rows)
        .filter(|&r| !under_row[r] && !over_row[r])
        .collect();
    let in_square: BTreeSet<usize> = square.iter().copied().collect();
    let successors: Vec<Vec<usize>> = (0..rows)
        .map(|r| {
            if !in_square.contains(&r) {
                return Vec::new();
            }
            let mut s: Vec<usize> = adj[r]
                .iter()
                .filter(|&&c| !under_col[c] && !over_col[c])
                .map(|&c| match_col[c])
                .filter(|&r2| r2 != r && r2 != NONE)
                .collect();
            s.sort_unstable();
            s.dedup();
            s
        })
        .collect();

    let mut blocks = Vec::new();
    for component in strongly_connected(&square, &successors, rows) {
        let mut cols: Vec<usize> = component.iter().map(|&r| match_row[r]).collect();
        cols.sort_unstable();
        blocks.push((component, cols));
    }

    let pick = |flags: &[bool]| -> Vec<usize> {
        flags
            .iter()
            .enumerate()
            .filter(|(_, f)| **f)
            .map(|(i, _)| i)
            .collect()
    };
    Decomposition {
        over_rows: pick(&over_row),
        over_cols: pick(&over_col),
        blocks,
        under_rows: pick(&under_row),
        under_cols: pick(&under_col),
    }
}

/// Tarjan's algorithm, iteratively. Components come out with every
/// component they depend on before them.
fn strongly_connected(nodes: &[usize], successors: &[Vec<usize>], size: usize) -> Vec<Vec<usize>> {
    let mut index = vec![NONE; size];
    let mut low = vec![0; size];
    let mut on_stack = vec![false; size];
    let mut stack = Vec::new();
    let mut counter = 0;
    let mut out = Vec::new();
    for &start in nodes {
        if index[start] != NONE {
            continue;
        }
        let mut calls: Vec<(usize, usize)> = vec![(start, 0)];
        index[start] = counter;
        low[start] = counter;
        counter += 1;
        stack.push(start);
        on_stack[start] = true;
        while let Some(&mut (v, ref mut pos)) = calls.last_mut() {
            if *pos < successors[v].len() {
                let w = successors[v][*pos];
                *pos += 1;
                if index[w] == NONE {
                    index[w] = counter;
                    low[w] = counter;
                    counter += 1;
                    stack.push(w);
                    on_stack[w] = true;
                    calls.push((w, 0));
                } else if on_stack[w] {
                    low[v] = low[v].min(index[w]);
                }
            } else {
                calls.pop();
                if let Some(&(u, _)) = calls.last() {
                    low[u] = low[u].min(low[v]);
                }
                if low[v] == index[v] {
                    let mut component = Vec::new();
                    loop {
                        let w = stack.pop().expect("v is on the stack");
                        on_stack[w] = false;
                        component.push(w);
                        if w == v {
                            break;
                        }
                    }
                    component.sort_unstable();
                    out.push(component);
                }
            }
        }
    }
    out
}

fn sources_of(system: &System, rows: &[usize]) -> Vec<String> {
    let set: BTreeSet<String> = rows
        .iter()
        .map(|&r| system.groups[system.equation_group[r]].source.describe())
        .collect();
    set.into_iter().collect()
}

fn solve_system(
    system: &mut System,
    entities: &BTreeMap<String, Entity>,
    constraints: &BTreeMap<String, Constraint>,
    tol: &Tolerance,
) -> Result<usize, SolveFailure> {
    let adj: Vec<Vec<usize>> = (0..system.equations())
        .map(|e| {
            let mut v = system.groups[system.equation_group[e]].locals.clone();
            v.sort_unstable();
            v
        })
        .collect();
    let dm = decompose(system.equations(), system.values.len(), &adj);
    let mut iterations = 0;

    let run =
        |system: &mut System, rows: &[usize], cols: &[usize], kind: FailureKind, what: &str| {
            solve_block(system, entities, constraints, tol, rows, cols).map_err(|()| SolveFailure {
                kind,
                constraints: sources_of(system, rows),
                message: what.to_owned(),
            })
        };

    iterations += run(
        system,
        &dm.over_rows,
        &dm.over_cols,
        FailureKind::Conflict,
        "these constraints over-determine the geometry and cannot all hold",
    )?;
    for (rows, cols) in &dm.blocks {
        iterations += run(
            system,
            rows,
            cols,
            FailureKind::Unreachable,
            "no shape connected to the current one satisfies these constraints together",
        )?;
    }
    iterations += run(
        system,
        &dm.under_rows,
        &dm.under_cols,
        FailureKind::Unreachable,
        "no shape connected to the current one satisfies these constraints together",
    )?;
    Ok(iterations)
}

/// Residuals and Jacobian of `rows` with respect to `cols`.
fn evaluate(
    system: &System,
    entities: &BTreeMap<String, Entity>,
    constraints: &BTreeMap<String, Constraint>,
    values: &[f64],
    rows: &[usize],
    cols: &[usize],
) -> (Vec<f64>, Matrix) {
    let column: BTreeMap<usize, usize> = cols.iter().enumerate().map(|(i, &c)| (c, i)).collect();
    let mut cache: BTreeMap<usize, Vec<crate::dual::Dual>> = BTreeMap::new();
    let mut r = Vec::with_capacity(rows.len());
    let mut j = Matrix::zeros(rows.len(), cols.len());
    for (i, &e) in rows.iter().enumerate() {
        let g = system.equation_group[e];
        let group = &system.groups[g];
        let duals = cache.entry(g).or_insert_with(|| {
            system
                .evaluate(&group.source, entities, constraints, values)
                .0
                .into_iter()
                .map(|(d, _)| d)
                .collect()
        });
        let d = duals[e - group.first];
        r.push(d.v);
        for (local, &global) in group.locals.iter().enumerate() {
            if let Some(&c) = column.get(&global) {
                j.set(i, c, j.get(i, c) + d.g[local]);
            }
        }
    }
    (r, j)
}

fn cost(r: &[f64]) -> f64 {
    let c: f64 = r.iter().map(|x| x * x).sum();
    if c.is_finite() { c } else { f64::INFINITY }
}

/// Damped Newton (Levenberg–Marquardt) on one block, starting from the
/// current values.
fn solve_block(
    system: &mut System,
    entities: &BTreeMap<String, Entity>,
    constraints: &BTreeMap<String, Constraint>,
    tol: &Tolerance,
    rows: &[usize],
    cols: &[usize],
) -> Result<usize, ()> {
    if rows.is_empty() {
        return Ok(0);
    }
    let converged = |r: &[f64]| {
        rows.iter()
            .zip(r)
            .all(|(&e, x)| x.abs() <= system.measures[e].tolerance(tol))
    };
    let mut lambda = 1e-6;
    for iteration in 0..MAX_ITERATIONS {
        let (r, j) = evaluate(system, entities, constraints, &system.values, rows, cols);
        if converged(&r) {
            polish(system, entities, constraints, rows, cols, &r, &j);
            return Ok(iteration);
        }
        let current = cost(&r);
        loop {
            let step = damped_least_squares(&j, &r, lambda);
            let mut trial = system.values.clone();
            for (k, &c) in cols.iter().enumerate() {
                trial[c] += step[k];
            }
            let (r2, _) = evaluate(system, entities, constraints, &trial, rows, cols);
            if cost(&r2) < current {
                system.values = trial;
                lambda = (lambda * 0.1).max(1e-15);
                break;
            }
            lambda *= 10.0;
            if lambda > 1e10 {
                return Err(());
            }
        }
    }
    let (r, _) = evaluate(system, entities, constraints, &system.values, rows, cols);
    if converged(&r) {
        Ok(MAX_ITERATIONS)
    } else {
        Err(())
    }
}

/// One more Newton step once the tolerance is met. Convergence is quadratic,
/// so this takes the residual from just inside the tolerance to rounding
/// level, which makes the result independent of exactly where the iteration
/// crossed the tolerance. Kept only if it improves the residual.
fn polish(
    system: &mut System,
    entities: &BTreeMap<String, Entity>,
    constraints: &BTreeMap<String, Constraint>,
    rows: &[usize],
    cols: &[usize],
    r: &[f64],
    j: &Matrix,
) {
    let step = damped_least_squares(j, r, 1e-15);
    let mut trial = system.values.clone();
    for (k, &c) in cols.iter().enumerate() {
        trial[c] += step[k];
    }
    let (r2, _) = evaluate(system, entities, constraints, &trial, rows, cols);
    if cost(&r2) < cost(r) {
        system.values = trial;
    }
}

fn diagnose(sketch: &Sketch, steps: usize, iterations: usize) -> SolveReport {
    let system = System::build(&sketch.entities, &sketch.constraints);
    let n = system.values.len();
    // The Jacobian falls apart into blocks: unknowns joined by equations,
    // directly or through others. Each block's rank and free directions
    // are its own, so they are found block by block, which keeps a sketch
    // of many separate profiles fast. Every block uses the threshold the
    // whole Jacobian would, so the decisions are the same.
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for e in 0..system.equations() {
        let locals = &system.groups[system.equation_group[e]].locals;
        for w in locals.windows(2) {
            let (a, b) = (root(&mut parent, w[0]), root(&mut parent, w[1]));
            if a != b {
                parent[a.max(b)] = a.min(b);
            }
        }
    }
    let mut blocks: BTreeMap<usize, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
    for c in 0..n {
        let r = root(&mut parent, c);
        blocks.entry(r).or_default().1.push(c);
    }
    // An equation that involves no unknown can only repeat others.
    let mut dependent = Vec::new();
    for e in 0..system.equations() {
        match system.groups[system.equation_group[e]].locals.first() {
            Some(&first) => {
                let r = root(&mut parent, first);
                blocks.entry(r).or_default().0.push(e);
            }
            None => dependent.push(e),
        }
    }
    let jacobians: Vec<(&Vec<usize>, &Vec<usize>, Matrix)> = blocks
        .values()
        .map(|(rows, cols)| {
            let (_, j) = evaluate(
                &system,
                &sketch.entities,
                &sketch.constraints,
                &system.values,
                rows,
                cols,
            );
            (rows, cols, j)
        })
        .collect();
    let columns = jacobians
        .iter()
        .map(|(_, _, j)| largest_column_norm(j))
        .fold(0.0, f64::max);
    let rows_norm = jacobians
        .iter()
        .map(|(_, _, j)| largest_column_norm(&j.transpose()))
        .fold(0.0, f64::max);
    let mut free_directions = Vec::new();
    for (rows, cols, j) in &jacobians {
        for d in null_space_below(j, RANK_TOLERANCE * columns.max(1.0)) {
            let mut v = vec![0.0; n];
            for (k, &c) in cols.iter().enumerate() {
                v[c] = d[k];
            }
            free_directions.push(v);
        }
        if !rows.is_empty() {
            let qr = pivoted_qr_below(&j.transpose(), RANK_TOLERANCE * rows_norm.max(1.0));
            dependent.extend(qr.perm[qr.rank..].iter().map(|&k| rows[k]));
        }
    }

    let entities = sketch
        .entities
        .keys()
        .map(|id| {
            let unknowns = system.entity_unknowns(id, &sketch.entities);
            let free = if free_directions.is_empty() {
                0
            } else {
                let mut m = Matrix::zeros(unknowns.len(), free_directions.len());
                for (i, &u) in unknowns.iter().enumerate() {
                    for (k, d) in free_directions.iter().enumerate() {
                        m.set(i, k, d[u]);
                    }
                }
                pivoted_qr(&m, RANK_TOLERANCE).rank
            };
            EntityStatus {
                id: id.clone(),
                free,
            }
        })
        .collect();

    let redundant = sources_of(&system, &dependent);

    SolveReport {
        degrees_of_freedom: free_directions.len(),
        entities,
        redundant,
        steps,
        iterations,
    }
}
