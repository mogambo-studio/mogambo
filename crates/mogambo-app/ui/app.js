// @ts-check
// The application's interface. It speaks to the native shell in JSON
// messages; every change to the model goes through the document builder
// and the engine's commands (record 0016).

import { parseView } from "./view-format.js";
import { Viewport } from "./viewport.js";

/**
 * @typedef {{ line: number, column: number }} At
 * @typedef {{ at: At, code: string, message: string, hint?: string }} BuildError
 * @typedef {{ id?: string, measure: string, body: string, expected: number,
 *   actual: number | null, allowed: number, met: boolean }} Expectation
 * @typedef {{ faces: number, edges: number, vertices: number }} BodyInfo
 * @typedef {{ kind: string, name: string, body: string | null, line: number,
 *   curves?: { kind: string, id: string, points: string[] }[], movable?: string[] }} TreeItem
 * @typedef {{ origin: number[], normal: number[], x_axis: number[],
 *   points: Record<string, [number, number]>, radii: Record<string, number> }} SketchInfo
 * @typedef {{ import: string, vertices: number, edges: number, furthest: number,
 *   moved: { what: string, by: number }[] }} HealedImport
 * @typedef {{ ok: boolean, error?: BuildError, expectations: Expectation[], healed?: HealedImport[],
 *   document?: { bodies: Record<string, BodyInfo>, sketches: Record<string, SketchInfo> },
 *   view: string | null, ms: number,
 *   tree: TreeItem[] }} BuildReply
 */

/** @type {any} */
const host = window;
/** The shell's channel: WebKit's on macOS and Linux, WebView2's on Windows.
 * @type {{ postMessage(message: string): void } | undefined} */
const native =
  host.webkit?.messageHandlers?.mogambo ??
  (host.chrome?.webview ? { postMessage: (/** @type {string} */ m) => host.chrome.webview.postMessage(m) } : undefined);

// WebView2 takes keystrokes before the window's menus see them, so on
// Windows the page passes the shortcuts on.
const routesShortcuts = Boolean(host.chrome?.webview);
/** @type {Record<string, string>} */
const SHORTCUTS = { n: "new", o: "open", s: "save", S: "saveas", e: "export", b: "build", q: "quit",
  "0": "fit", "1": "front", "2": "top", "3": "right", "4": "iso" };
window.addEventListener("keydown", (e) => {
  if (!routesShortcuts || !e.ctrlKey || e.altKey) {
    return;
  }
  const key = e.shiftKey && e.key.toLowerCase() === "s" ? "S" : e.key.toLowerCase();
  const item = SHORTCUTS[key];
  if (item) {
    e.preventDefault();
    request("menu", { item });
  }
});

/** @param {string} id */
const $ = (id) => /** @type {HTMLElement} */ (document.getElementById(id));

const source = /** @type {HTMLTextAreaElement} */ ($("source"));

/**
 * Replaces the source with what a tool made, as an edit that Undo takes
 * back: through the editing commands, which keep the text area's undo
 * history, where assigning its value would clear it. Focus goes back to
 * where it was, so the sketcher's keys still reach the sketcher.
 * @param {string} text
 */
function replaceSource(text) {
  if (source.value === text) return;
  const active = document.activeElement;
  const [start, end] = [source.selectionStart, source.selectionEnd];
  const scroll = source.scrollTop;
  source.focus();
  source.select();
  if (!document.execCommand("insertText", false, text)) {
    source.value = text;
  }
  // The caller builds at once; the edit's own input event need not.
  clearTimeout(buildTimer);
  if (active === source) {
    source.setSelectionRange(Math.min(start, text.length), Math.min(end, text.length));
  } else {
    source.setSelectionRange(0, 0);
    source.blur();
    if (active instanceof HTMLElement && active !== document.body) active.focus();
  }
  source.scrollTop = scroll;
}
const buildState = $("build-state");
const errorBox = $("error");
const bodiesList = $("bodies");
const expectationsList = $("expectations");
const healedList = $("healed");
const healedTitle = $("healed-title");
const treeList = $("tree");
/** @type {string | null} */
let selected = null;
/** @type {BuildReply | null} */
let lastReply = null;
const hover = $("hover");
const stats = $("stats");

const viewport = new Viewport(/** @type {HTMLCanvasElement} */ ($("canvas")), ({ face, body }) => {
  hover.textContent = face ? `${face}  ·  ${body}` : "Drag to orbit · Shift-drag to pan · Scroll or pinch to zoom";
});

// ---- Requests to the shell ------------------------------------------------

let nextId = 1;
/** @type {Map<number, (reply: any) => void>} */
const pending = new Map();

/**
 * @param {string} op
 * @param {Record<string, unknown>} [fields]
 * @returns {Promise<any>}
 */
function request(op, fields = {}) {
  if (!native) {
    return Promise.reject(new Error("not running inside the Mogambo application"));
  }
  const id = nextId++;
  return new Promise((resolve) => {
    pending.set(id, resolve);
    native.postMessage(JSON.stringify({ id, op, ...fields }));
  });
}

let snapshotWanted = false;
/** View commands to run once the model shows. @type {string[]} */
let viewsWanted = [];
/** @type {string | null} */
let selectWanted = null;

// Errors in the page go to the shell, which prints them.
window.addEventListener("error", (e) => {
  request("log", { message: `${e.message} at ${e.filename}:${e.lineno}` });
});
window.addEventListener("unhandledrejection", (e) => {
  request("log", { message: String(e.reason?.stack ?? e.reason) });
});
let firstModel = true;

// ---- Building -------------------------------------------------------------

let building = false;
let again = false;

async function build() {
  if (building) {
    again = true;
    return;
  }
  building = true;
  buildState.textContent = "Building…";
  buildState.className = "pill";
  try {
    /** @type {BuildReply} */
    const reply = await request("build", { source: source.value });
    lastReply = reply;
    showReport(reply);
    if (selectWanted) {
      const item = reply.tree.find((t) => t.name === selectWanted);
      selectWanted = null;
      if (item && selected !== item.name) {
        select(item);
      }
    }
    refreshSketch();
    if (!reply.view && snapshotWanted) {
      // Nothing to show: take the picture anyway, so a test run ends.
      snapshotWanted = false;
      request("snapshot", { png: viewport.snapshot(), status: hover.textContent ?? "" });
    }
    if (reply.view) {
      const response = await fetch(reply.view);
      if (response.ok) {
        const view = parseView(await response.arrayBuffer());
        viewport.show(view, firstModel);
        firstModel = false;
        // A sketcher command changes the document, which builds again:
        // the rest, and the snapshot, wait for that build.
        let edited = false;
        while (viewsWanted.length > 0 && !edited) {
          const command = /** @type {string} */ (viewsWanted.shift());
          const places = command
            .split(":")
            .slice(command.startsWith("sketch:") ? 2 : 1)
            .map((at) => /** @type {[number, number]} */ (at.split(",").map(Number)));
          if (command.startsWith("measure:")) {
            // `measure:x,y:x,y` clicks those points of the canvas.
            if (!measure.on) measure.toggle();
            for (const [px, py] of places) {
              const q = viewport.pointAt(px, py);
              if (q) measure.add(q);
            }
          } else if (command.startsWith("sketch:")) {
            // `sketch:slot:x,y:x,y:x,y` chooses a tool of the sketcher and
            // clicks those places of the sketch, in its own coordinates.
            sketcher.setTool(command.split(":")[1]);
            for (const p of places) {
              const [px, py] = viewport.sketchToCanvas(p);
              sketcher.click(p, viewport.sketchHit(px, py), false);
            }
            // A spline left open is ended as Enter would end it.
            if (sketcher.tool === "spline") {
              await sketcher.finishSpline(false);
            }
            edited = true;
            // If the edit is refused nothing builds again: the snapshot is
            // then taken as things stand, with the refusal in the status.
            setTimeout(() => {
              if (snapshotWanted && !building) {
                snapshotWanted = false;
                request("snapshot", { png: viewport.snapshot(), status: hover.textContent ?? "" });
              }
            }, 5000);
          } else {
            viewport.command(command);
          }
        }
        stats.textContent = `${view.bodies.length} ${view.bodies.length === 1 ? "body" : "bodies"} · ${viewport.triangles.toLocaleString()} triangles · built in ${reply.ms.toFixed(0)} ms`;
        if (snapshotWanted && !edited) {
          snapshotWanted = false;
          // A timer, not an animation frame: a window the system thinks
          // unseen, as on a locked screen, gets no frames, and the
          // snapshot renders on its own.
          setTimeout(() => request("snapshot", { png: viewport.snapshot(), status: hover.textContent ?? "" }), 0);
        }
      }
    }
  } catch (e) {
    request("log", { message: `build failed: ${/** @type {any} */ (e)?.stack ?? e}` });
  } finally {
    building = false;
    if (again) {
      again = false;
      build();
    }
  }
}

/** @param {BuildReply} reply */
function showReport(reply) {
  if (reply.error) {
    const e = reply.error;
    buildState.textContent = "Error";
    buildState.className = "pill bad";
    errorBox.hidden = false;
    errorBox.textContent = `Line ${e.at.line}, column ${e.at.column}: ${e.message}${e.hint ? `\n${e.hint}` : ""}`;
  } else {
    const unmet = reply.expectations.filter((x) => !x.met).length;
    buildState.textContent = unmet ? `${unmet} expectation${unmet === 1 ? "" : "s"} not met` : "Built";
    buildState.className = unmet ? "pill bad" : "pill ok";
    errorBox.hidden = true;
  }
  treeList.replaceChildren(
    ...reply.tree.map((item) => {
      const li = document.createElement("li");
      li.setAttribute("role", "option");
      li.setAttribute("aria-selected", String(item.name === selected));
      const kind = document.createElement("span");
      kind.className = "kind";
      kind.textContent = item.kind;
      const name = document.createElement("span");
      name.textContent = item.name;
      li.append(kind, name);
      li.addEventListener("click", () => select(item));
      return li;
    }),
  );
  bodiesList.replaceChildren(
    ...Object.entries(reply.document?.bodies ?? {}).map(([name, b]) =>
      row(name, `${b.faces} faces · ${b.edges} edges`),
    ),
  );
  expectationsList.replaceChildren(
    ...reply.expectations.map((x) => {
      const li = row(`${x.measure} of ${x.body}`, x.actual === null ? "not measured" : `${fmt(x.actual)} (want ${fmt(x.expected)})`);
      li.className = x.met ? "met" : "unmet";
      return li;
    }),
  );
  // A part read from a loose file was changed to read it: say so, and
  // what moved and how far.
  const healed = reply.healed ?? [];
  healedTitle.hidden = healed.length === 0;
  healedList.hidden = healed.length === 0;
  healedList.replaceChildren(
    ...healed.flatMap((h) => {
      const count = (/** @type {number} */ n, /** @type {string} */ one, /** @type {string} */ many) =>
        `${n} ${n === 1 ? one : many}`;
      const head = row(
        h.import,
        `${count(h.vertices, "vertex", "vertices")}, ${count(h.edges, "edge", "edges")} moved, by up to ${fmt(h.furthest)}`,
      );
      head.className = "caution";
      return [head, ...h.moved.map((m) => row(`  ${m.what}`, fmt(m.by)))];
    }),
  );
}

/**
 * Selects a sketch or feature: its statement in the editor, its faces in
 * the viewport. A feature's faces are those its name begins, including
 * the copies a pattern names `<pattern>.<k>`.
 * @param {TreeItem} item
 */
function select(item) {
  selected = selected === item.name ? null : item.name;
  for (const li of treeList.children) {
    const name = li.lastElementChild?.textContent;
    li.setAttribute("aria-selected", String(name === selected));
  }
  const prefix = selected;
  refreshSketch();
  viewport.highlight(prefix ? (face) => face.startsWith(`${prefix}:`) || face.startsWith(`${prefix}.`) || face.includes(`(${prefix}:`) : null);
  if (prefix) {
    const lines = source.value.split("\n");
    const start = lines.slice(0, item.line - 1).reduce((n, l) => n + l.length + 1, 0);
    source.focus();
    source.setSelectionRange(start, start + (lines[item.line - 1] ?? "").length);
    const lineHeight = parseFloat(getComputedStyle(source).lineHeight) || 18;
    source.scrollTop = Math.max(0, (item.line - 3) * lineHeight);
  }
}

/** Shows the chosen sketch over the model, if a sketch is chosen. */
function refreshSketch() {
  const item = lastReply?.tree.find((t) => t.name === selected && t.kind === "sketch");
  const info = item ? lastReply?.document?.sketches?.[item.name] : undefined;
  if (!item || !info) {
    if (viewport.sketch) {
      viewport.showSketch(null);
    }
    sketcher.leave();
    return;
  }
  const already = viewport.sketch !== null;
  viewport.showSketch(
    {
      ...info,
      points: Object.fromEntries(Object.entries(info.points).map(([k, v]) => [k, [v[0], v[1]]])),
      curves: item.curves ?? [],
      movable: item.movable ?? [],
    },
    async (point, x, y) => {
      const reply = await request("movePoint", { sketch: item.name, point, x, y });
      if (reply.source) {
        replaceSource(reply.source);
        build();
      } else if (reply.error) {
        hover.textContent = reply.error;
      }
    },
  );
  if (!already) {
    viewport.fit();
  }
  sketcher.enter(item.name, item.curves ?? []);
}

// ---- Drawing in a sketch --------------------------------------------------
//
// Every tool turns into an edit of the document's text, made by the shell
// (sketchDraw, sketchConstrain, sketchDelete), which is then built like any
// other change. Clicking an existing point reuses it, so lines join.

/**
 * A place a tool was clicked: an existing point's name, or coordinates.
 * @typedef {string | [number, number]} Place
 */

const sketchTools = $("sketch-tools");
const newSketch = /** @type {HTMLSelectElement} */ ($("new-sketch"));
const dimensionInput = /** @type {HTMLInputElement} */ ($("dimension-value"));
const deleteButton = /** @type {HTMLButtonElement} */ ($("sketch-delete"));
const offsetButton = /** @type {HTMLButtonElement} */ ($("sketch-offset"));

/** Points of each tool before it makes its shape. */
const CLICKS = /** @type {Record<string, number>} */ ({ line: 2, rectangle: 2, circle: 2, arc: 3, slot: 3 });

/**
 * The smooth curve through `pts` as it will be drawn: the cubic spline
 * that does not bend at its ends, walked by the distances between the
 * points, sixteen steps to each. The engine makes the real one; this is
 * the tool's preview.
 * @param {[number, number][]} pts @returns {[number, number][]}
 */
function splineWalk(pts) {
  const p = pts.filter((q, i) => i === 0 || Math.hypot(q[0] - pts[i - 1][0], q[1] - pts[i - 1][1]) > 1e-9);
  const n = p.length;
  if (n < 3) {
    return p;
  }
  /** @type {number[]} */
  const h = [];
  for (let i = 0; i + 1 < n; i++) {
    h.push(Math.hypot(p[i + 1][0] - p[i][0], p[i + 1][1] - p[i][1]));
  }
  // The second derivative at each point, nothing at the two ends.
  const bend = [0, 1].map((axis) => {
    const x = new Array(n).fill(0);
    const cp = new Array(n).fill(0);
    let pivot = 1;
    for (let i = 1; i < n - 1; i++) {
      const b = 2 * (h[i - 1] + h[i]);
      const r = 6 * ((p[i + 1][axis] - p[i][axis]) / h[i] - (p[i][axis] - p[i - 1][axis]) / h[i - 1]);
      if (i === 1) {
        pivot = b;
        x[i] = r / pivot;
      } else {
        cp[i] = h[i - 1] / pivot;
        pivot = b - h[i - 1] * cp[i];
        x[i] = (r - h[i - 1] * x[i - 1]) / pivot;
      }
    }
    for (let i = n - 3; i >= 1; i--) {
      x[i] -= cp[i + 1] * x[i + 1];
    }
    return x;
  });
  /** @type {[number, number][]} */
  const out = [];
  for (let i = 0; i + 1 < n; i++) {
    for (let k = 0; k < 16; k++) {
      const b = k / 16;
      const a = 1 - b;
      const at = (/** @type {number} */ axis) =>
        a * p[i][axis] +
        b * p[i + 1][axis] +
        (((a * a * a - a) * bend[axis][i] + (b * b * b - b) * bend[axis][i + 1]) * h[i] * h[i]) / 6;
      out.push([at(0), at(1)]);
    }
  }
  out.push(p[n - 1]);
  return out;
}

/**
 * Half a slot's width: how far `q` is from the line through its centres.
 * @param {[number, number]} a @param {[number, number]} b @param {[number, number]} q
 */
function slotRadius(a, b, q) {
  const l = Math.hypot(b[0] - a[0], b[1] - a[1]);
  return l > 0 ? Math.abs((b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])) / l : 0;
}

const sketcher = {
  /** @type {string | null} */
  sketch: null,
  /** @type {{ kind: string, id: string, points: string[] }[]} */
  curves: [],
  tool: "select",
  /** @type {Set<string>} */
  chosen: new Set(),
  /** @type {Place[]} */
  clicks: [],
  /** @type {[number, number] | null} */
  cursor: null,
  /** @type {{ kind: string, refs: string[] } | null} */
  pendingDimension: null,

  /** @param {string} name @param {{ kind: string, id: string, points: string[] }[]} curves */
  enter(name, curves) {
    if (this.sketch !== name) {
      this.sketch = name;
      this.chosen = new Set();
      this.clicks = [];
      this.setTool("select");
    }
    this.curves = curves;
    // Forget what is no longer there.
    const s = viewport.sketch;
    for (const id of [...this.chosen]) {
      if (!curves.some((c) => c.id === id) && !(s && id in s.points)) {
        this.chosen.delete(id);
      }
    }
    viewport.onSketchClick = (p, hit, shift) => this.click(p, hit, shift);
    viewport.onSketchHover = (p, hit) => this.hover(p, hit);
    for (const el of sketchTools.querySelectorAll("[data-in-sketch]")) {
      /** @type {HTMLElement} */ (el).hidden = false;
    }
    this.update();
  },

  leave() {
    if (this.sketch === null) {
      return;
    }
    this.sketch = null;
    this.chosen = new Set();
    this.clicks = [];
    this.hideDimension();
    viewport.onSketchClick = null;
    viewport.onSketchHover = null;
    viewport.dragPoints = true;
    for (const el of sketchTools.querySelectorAll("[data-in-sketch]")) {
      /** @type {HTMLElement} */ (el).hidden = true;
    }
  },

  /** @param {string} tool */
  setTool(tool) {
    this.tool = tool;
    this.clicks = [];
    viewport.dragPoints = tool === "select";
    for (const b of sketchTools.querySelectorAll("[data-tool]")) {
      b.setAttribute("aria-pressed", String(/** @type {HTMLElement} */ (b).dataset.tool === tool));
    }
    hover.textContent =
      tool === "select"
        ? "Click to choose · Shift-click to add · Drag points to move them"
        : tool === "trim"
          ? "Trim: click the piece of a curve to cut away · Esc to stop"
          : tool === "extend"
            ? "Extend: click a line near the end to carry on to the next curve · Esc to stop"
            : tool === "slot"
              ? "Slot: click its two centres, then its width · Esc to stop"
              : tool === "spline"
                ? "Spline: click its points · click the first again to close it · Enter or a second click on the last to end it · Esc to stop"
              : `${tool[0].toUpperCase()}${tool.slice(1)}: click to place · Esc to stop`;
    this.update();
  },

  /** The coordinates of a place.
   * @param {Place} place @returns {[number, number] | null} */
  where(place) {
    if (typeof place !== "string") {
      return place;
    }
    return viewport.sketch?.points[place] ?? null;
  },

  /** @param {string} id */
  kindOf(id) {
    return this.curves.find((c) => c.id === id)?.kind ?? (viewport.sketch && id in viewport.sketch.points ? "point" : null);
  },

  /** @param {[number, number]} p @param {import("./viewport.js").SketchHit} hit @param {boolean} shift */
  click(p, hit, shift) {
    if (this.tool === "select") {
      const id = hit.point ?? hit.curve;
      if (!id) {
        this.chosen.clear();
      } else if (shift) {
        if (this.chosen.has(id)) {
          this.chosen.delete(id);
        } else {
          this.chosen.add(id);
        }
      } else if (this.chosen.size === 1 && this.chosen.has(id)) {
        this.chosen.clear();
      } else {
        this.chosen = new Set([id]);
      }
      this.hideDimension();
      this.update();
      return;
    }
    if (this.tool === "extend") {
      // The end of the line nearer the click goes on to the next curve.
      if (hit.curve) {
        this.chosen.clear();
        this.edit("sketchExtend", { sketch: this.sketch, curve: hit.curve, at: p });
      }
      return;
    }
    if (this.tool === "trim") {
      // The piece clicked goes, up to where other curves cross it.
      if (hit.curve) {
        this.chosen.clear();
        this.edit("sketchTrim", { sketch: this.sketch, curve: hit.curve, at: p });
      }
      return;
    }
    if (this.tool === "spline") {
      // As many places as wanted: a click on the first again closes the
      // curve, and a second click on the last ends it there.
      const place = hit.point ?? p;
      const here = this.where(place);
      const near = (/** @type {Place} */ other) => {
        const there = this.where(other);
        if (!here || !there) return false;
        const [ax, ay] = viewport.sketchToCanvas(here);
        const [bx, by] = viewport.sketchToCanvas(there);
        return Math.hypot(ax - bx, ay - by) < 6;
      };
      const n = this.clicks.length;
      if (n > 0 && near(this.clicks[n - 1])) {
        this.finishSpline(false);
      } else if (n >= 3 && near(this.clicks[0])) {
        this.finishSpline(true);
      } else {
        this.clicks.push(place);
        this.update();
      }
      return;
    }
    this.clicks.push(hit.point ?? p);
    if (this.clicks.length >= CLICKS[this.tool]) {
      const at = this.clicks;
      this.clicks = [];
      this.draw(at);
    }
    this.update();
  },

  /** @param {[number, number]} p @param {import("./viewport.js").SketchHit} hit */
  hover(p, hit) {
    this.cursor = hit.point ? this.where(hit.point) : p;
    if (this.tool !== "select" && this.clicks.length > 0) {
      this.update();
    }
  },

  /** Ends the spline being drawn through the places clicked so far.
   * @param {boolean} closed */
  async finishSpline(closed) {
    const at = this.clicks;
    this.clicks = [];
    if (this.tool === "spline" && at.length >= (closed ? 3 : 2)) {
      await this.edit("sketchDraw", { sketch: this.sketch, kind: "spline", at, closed });
    }
    this.update();
  },

  /** Makes the current tool's shape from its places.
   * @param {Place[]} at */
  async draw(at) {
    /** @type {Record<string, unknown>} */
    const fields = { sketch: this.sketch, kind: this.tool, at };
    if (this.tool === "circle") {
      const c = this.where(at[0]);
      const r = this.where(at[1]);
      if (!c || !r) {
        return;
      }
      fields.at = [at[0]];
      fields.radius = Math.hypot(r[0] - c[0], r[1] - c[1]);
    }
    if (this.tool === "slot") {
      const [a, b, q] = at.map((p) => this.where(p));
      if (!a || !b || !q) {
        return;
      }
      fields.at = [at[0], at[1]];
      fields.radius = slotRadius(a, b, q);
    }
    const tool = this.tool;
    const reply = await this.edit("sketchDraw", fields);
    // Lines go on from where the last one ended.
    if (reply && tool === "line" && this.tool === "line" && reply.points?.[1]) {
      this.clicks = [reply.points[1]];
    }
  },

  /** Sends an edit; on success shows the new source and builds.
   * @param {string} op @param {Record<string, unknown>} fields */
  async edit(op, fields) {
    const reply = await request(op, fields);
    if (reply.error) {
      hover.textContent = reply.error;
      return null;
    }
    replaceSource(reply.source);
    build();
    return reply;
  },

  /** The chosen things, by kind.
   * @returns {{ point: string[], line: string[], round: string[], n: number }} */
  sorted() {
    /** @type {string[]} */ const point = [];
    /** @type {string[]} */ const line = [];
    /** @type {string[]} */ const round = [];
    for (const id of this.chosen) {
      const k = this.kindOf(id);
      if (k === "point") point.push(id);
      else if (k === "line") line.push(id);
      else if (k === "circle" || k === "arc") round.push(id);
    }
    return { point, line, round, n: this.chosen.size };
  },

  /**
   * What a constraint button would add for the chosen things, or null.
   * @param {string} name
   * @returns {{ kind: string, refs: string[] }[] | null}
   */
  constraintFor(name) {
    const { point: P, line: L, round: R, n } = this.sorted();
    switch (name) {
      case "horizontal":
      case "vertical":
        return L.length > 0 && L.length === n ? L.map((l) => ({ kind: name, refs: [l] })) : null;
      case "coincident":
        if (n !== 2) return null;
        if (P.length === 2) return [{ kind: "coincident", refs: P }];
        if (P.length === 1 && L.length === 1) return [{ kind: "point_on_line", refs: [P[0], L[0]] }];
        if (P.length === 1 && R.length === 1) return [{ kind: "point_on_circle", refs: [P[0], R[0]] }];
        return null;
      case "parallel":
      case "perpendicular":
        return L.length === 2 && n === 2 ? [{ kind: name, refs: L }] : null;
      case "equal":
        if (L.length === 2 && n === 2) return [{ kind: "equal_length", refs: L }];
        if (R.length === 2 && n === 2) return [{ kind: "equal_radius", refs: R }];
        return null;
      case "tangent":
        return L.length === 1 && R.length === 1 && n === 2 ? [{ kind: "tangent", refs: [L[0], R[0]] }] : null;
      case "dimension": {
        const d = this.dimension();
        return d ? [{ kind: d.kind, refs: d.refs }] : null;
      }
    }
    return null;
  },

  /** The dimension the chosen things take, with its current value.
   * @returns {{ kind: string, refs: string[], value: number } | null} */
  dimension() {
    const { point: P, line: L, round: R, n } = this.sorted();
    const pt = (/** @type {string} */ id) => viewport.sketch?.points[id];
    const ends = (/** @type {string} */ l) => this.curves.find((c) => c.id === l)?.points ?? [];
    if (n === 1 && L.length === 1) {
      const [a, b] = ends(L[0]);
      const pa = pt(a);
      const pb = pt(b);
      return pa && pb ? { kind: "distance", refs: [a, b], value: Math.hypot(pb[0] - pa[0], pb[1] - pa[1]) } : null;
    }
    if (n === 2 && P.length === 2) {
      const pa = pt(P[0]);
      const pb = pt(P[1]);
      return pa && pb ? { kind: "distance", refs: P, value: Math.hypot(pb[0] - pa[0], pb[1] - pa[1]) } : null;
    }
    if (n === 1 && R.length === 1) {
      const c = this.curves.find((x) => x.id === R[0]);
      if (!c) return null;
      if (c.kind === "circle") {
        return { kind: "diameter", refs: R, value: 2 * (viewport.sketch?.radii[R[0]] ?? 0) };
      }
      const cen = pt(c.points[0]);
      const from = pt(c.points[1]);
      return cen && from ? { kind: "radius", refs: R, value: Math.hypot(from[0] - cen[0], from[1] - cen[1]) } : null;
    }
    if (n === 2 && L.length === 2) {
      const dir = (/** @type {string} */ l) => {
        const [a, b] = ends(l).map(pt);
        return a && b ? Math.atan2(b[1] - a[1], b[0] - a[0]) : 0;
      };
      let deg = Math.abs(((dir(L[1]) - dir(L[0])) * 180) / Math.PI) % 180;
      return { kind: "angle", refs: L, value: deg };
    }
    if (n === 2 && P.length === 1 && L.length === 1) {
      const p = pt(P[0]);
      const [a, b] = ends(L[0]).map(pt);
      if (!p || !a || !b) return null;
      const len = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
      const value = Math.abs((b[0] - a[0]) * (a[1] - p[1]) - (a[0] - p[0]) * (b[1] - a[1])) / len;
      return { kind: "point_line_distance", refs: [P[0], L[0]], value };
    }
    return null;
  },

  /** The chosen curves, if everything chosen is a curve. @returns {string[] | null} */
  chosenCurves() {
    const ids = [...this.chosen];
    const curve = (/** @type {string} */ id) => this.kindOf(id) !== "point" && this.kindOf(id) !== null;
    return ids.length > 0 && ids.every(curve) ? ids : null;
  },

  /** Asks for the distance to offset the chosen curves by. */
  startOffset() {
    const ids = this.chosenCurves();
    if (!ids) return;
    this.pendingDimension = { kind: "offset", refs: ids };
    features.pending = null;
    dimensionInput.hidden = false;
    dimensionInput.title = "Offset distance: outward, or inward if negative (Enter)";
    dimensionInput.value = "2";
    dimensionInput.focus();
    dimensionInput.select();
  },

  /** @param {string} name */
  async constrain(name) {
    if (name === "dimension") {
      const d = this.dimension();
      if (!d) return;
      this.pendingDimension = { kind: d.kind, refs: d.refs };
      features.pending = null;
      dimensionInput.hidden = false;
      dimensionInput.title = "Dimension value (Enter)";
      dimensionInput.value = String(Math.round(d.value * 100) / 100);
      dimensionInput.focus();
      dimensionInput.select();
      return;
    }
    const all = this.constraintFor(name);
    if (!all) return;
    for (const c of all) {
      const reply = await request("sketchConstrain", { sketch: this.sketch, kind: c.kind, refs: c.refs });
      if (reply.error) {
        hover.textContent = reply.error;
        break;
      }
      replaceSource(reply.source);
    }
    build();
  },

  hideDimension() {
    this.pendingDimension = null;
    dimensionInput.hidden = true;
  },

  async applyDimension() {
    const d = this.pendingDimension;
    const value = Number(dimensionInput.value);
    if (!d || !Number.isFinite(value)) {
      hover.textContent = "A dimension is a number";
      return;
    }
    this.hideDimension();
    if (d.kind === "offset") {
      const reply = await this.edit("sketchOffset", { sketch: this.sketch, ids: d.refs, distance: value });
      if (reply?.curves) {
        this.chosen = new Set(reply.curves);
        this.update();
      }
      return;
    }
    await this.edit("sketchConstrain", { sketch: this.sketch, kind: d.kind, refs: d.refs, value });
  },

  async remove() {
    if (this.chosen.size === 0) return;
    const ids = [...this.chosen];
    this.chosen = new Set();
    await this.edit("sketchDelete", { sketch: this.sketch, ids });
  },

  /** Stops the tool's shape, or lets go of what is chosen. */
  escape() {
    if (this.clicks.length > 0) {
      this.clicks = [];
    } else if (this.tool !== "select") {
      this.setTool("select");
    } else {
      this.chosen.clear();
    }
    this.hideDimension();
    this.update();
  },

  /** The tool's preview from its places so far to the cursor.
   * @returns {[number, number][][]} */
  preview() {
    const pts = this.clicks.map((c) => this.where(c));
    const q = this.cursor;
    if (pts.length === 0 || !q || pts.some((p) => !p)) {
      return [];
    }
    const [a, b] = /** @type {[number, number][]} */ (pts);
    /** @param {[number, number]} c @param {number} r @param {number} a0 @param {number} a1 */
    const arc = (c, r, a0, a1) => {
      /** @type {[number, number][]} */
      const out = [];
      for (let i = 0; i <= 64; i++) {
        const t = a0 + ((a1 - a0) * i) / 64;
        out.push([c[0] + r * Math.cos(t), c[1] + r * Math.sin(t)]);
      }
      return out;
    };
    switch (this.tool) {
      case "spline":
        return [splineWalk([.../** @type {[number, number][]} */ (pts), q])];
      case "line":
        return [[a, q]];
      case "rectangle":
        return [[a, [q[0], a[1]], q, [a[0], q[1]], a]];
      case "circle":
        return [arc(a, Math.hypot(q[0] - a[0], q[1] - a[1]), 0, 2 * Math.PI)];
      case "slot": {
        if (!b) return [[a, q]];
        const r = slotRadius(a, b, q);
        const t = Math.atan2(b[1] - a[1], b[0] - a[0]);
        if (!(r > 0)) return [[a, b]];
        // One outline: about the far centre, then about the near one.
        const far = arc(b, r, t - Math.PI / 2, t + Math.PI / 2);
        const near = arc(a, r, t + Math.PI / 2, t + (3 * Math.PI) / 2);
        return [[...far, ...near, far[0]]];
      }
      case "arc": {
        if (!b) return [[a, q]];
        const r = Math.hypot(b[0] - a[0], b[1] - a[1]);
        const a0 = Math.atan2(b[1] - a[1], b[0] - a[0]);
        let a1 = Math.atan2(q[1] - a[1], q[0] - a[0]);
        if (a1 <= a0) a1 += 2 * Math.PI;
        return [[a, b], arc(a, r, a0, a1)];
      }
    }
    return [];
  },

  /** Shows the chosen things, the preview and which buttons apply. */
  update() {
    if (this.sketch === null) return;
    viewport.markSketch(new Set(this.chosen), this.tool === "select" ? [] : this.preview());
    for (const b of sketchTools.querySelectorAll("[data-constraint]")) {
      const name = /** @type {HTMLElement} */ (b).dataset.constraint ?? "";
      /** @type {HTMLButtonElement} */ (b).disabled = this.constraintFor(name) === null;
    }
    deleteButton.disabled = this.chosen.size === 0;
    offsetButton.disabled = this.chosenCurves() === null;
  },
};

for (const b of sketchTools.querySelectorAll("[data-tool]")) {
  b.addEventListener("click", () => sketcher.setTool(/** @type {HTMLElement} */ (b).dataset.tool ?? "select"));
}
for (const b of sketchTools.querySelectorAll("[data-constraint]")) {
  b.addEventListener("click", () => sketcher.constrain(/** @type {HTMLElement} */ (b).dataset.constraint ?? ""));
}
deleteButton.addEventListener("click", () => sketcher.remove());
offsetButton.addEventListener("click", () => sketcher.startOffset());
/**
 * The feature buttons: each asks for a size where it needs one, then adds
 * its statement to the document.
 */
const features = {
  /** @type {{ face: string, body: string } | null} */
  face: null,
  /** @type {string | null} */
  pending: null,
  /** @type {Record<string, [string, string] | null>} */
  sizes: {
    extrude: ["10", "Distance (Enter)"],
    cut: null,
    revolve: null,
    hole: ["5", "Hole diameter (Enter)"],
    shell: ["2", "Wall thickness (Enter)"],
    fillet: ["2", "Fillet radius (Enter)"],
  },

  /** @param {string} kind */
  start(kind) {
    const size = this.sizes[kind];
    if (!size) {
      this.apply(kind, 0);
      return;
    }
    sketcher.hideDimension();
    this.pending = kind;
    dimensionInput.hidden = false;
    [dimensionInput.value, dimensionInput.title] = size;
    dimensionInput.focus();
    dimensionInput.select();
  },

  cancel() {
    this.pending = null;
    dimensionInput.hidden = true;
  },

  /** @param {string} kind @param {number} value */
  async apply(kind, value) {
    this.cancel();
    const reply = await request("featureAdd", {
      kind,
      value,
      sketch: sketcher.sketch,
      face: this.face?.face ?? null,
      body: this.face?.body ?? null,
    });
    if (reply.error) {
      hover.textContent = reply.error;
      return;
    }
    replaceSource(reply.source);
    selectWanted = reply.feature;
    this.face = null;
    build();
  },
};
for (const b of sketchTools.querySelectorAll("[data-feature]")) {
  b.addEventListener("click", () => features.start(/** @type {HTMLElement} */ (b).dataset.feature ?? ""));
}
/**
 * Measuring: two clicks on the model, each on the end of an edge if one is
 * near and else on the face under it, and the distance between them.
 */
const measure = {
  button: /** @type {HTMLElement} */ (document.querySelector('[data-view="measure"]')),
  /** @type {[number, number, number][]} */
  points: [],
  on: false,
  toggle() {
    this.on = !this.on;
    this.points = [];
    this.button.setAttribute("aria-pressed", String(this.on));
    viewport.onMeasure = this.on ? (q) => this.add(q) : null;
    viewport.showMeasure([]);
    hover.textContent = this.on ? "Measure: click two points; edge ends are snapped to" : "";
  },
  /** @param {[number, number, number]} q */
  add(q) {
    if (this.points.length >= 2) {
      this.points = [];
    }
    this.points.push(q);
    viewport.showMeasure(this.points);
    const unit = /^units\s+(\S+)/m.exec(source.value)?.[1] ?? "";
    const n = (/** @type {number} */ v) => {
      const t = v.toFixed(4).replace(/\.?0+$/, "");
      return t === "-0" ? "0" : t;
    };
    if (this.points.length === 1) {
      hover.textContent = `From (${q.map(n).join(", ")}) · click a second point`;
    } else {
      const [a, b] = this.points;
      const d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
      hover.textContent = `Distance ${n(Math.hypot(d[0], d[1], d[2]))} ${unit} · Δx ${n(d[0])} · Δy ${n(d[1])} · Δz ${n(d[2])}`;
    }
  },
};

viewport.onFaceClick = (/** @type {{ face: string | null, body: string | null }} */ { face, body }) => {
  features.face = face && body ? { face, body } : null;
  viewport.highlight(face ? (f) => f === face : null);
  hover.textContent = face ? `Chosen: ${face} · Fillet rounds its edges` : "";
};

/**
 * The assistant's panel: what the person writes goes to the shell, which
 * sends it with their key; the shell answers with what was said and, when
 * the assistant built something, the document's new text.
 */
const assistant = {
  body: $("assistant-body"),
  log: $("assistant-log"),
  input: /** @type {HTMLTextAreaElement} */ ($("assistant-input")),
  sendButton: /** @type {HTMLButtonElement} */ ($("assistant-send")),
  toggle: $("assistant-toggle"),
  working: false,

  /** @param {string} kind @param {string} text */
  add(kind, text) {
    const li = document.createElement("li");
    li.className = kind;
    li.textContent = text;
    this.log.append(li);
    this.log.scrollTop = this.log.scrollHeight;
    return li;
  },

  /** @param {boolean} on */
  busy(on) {
    this.working = on;
    this.sendButton.disabled = on;
    this.log.querySelector("li.note.working")?.remove();
    if (on) {
      this.add("note working", "Working…");
    }
  },

  /** @param {boolean} open */
  show(open) {
    this.body.hidden = !open;
    this.toggle.setAttribute("aria-expanded", String(open));
    $("assistant-new").hidden = !open;
    $("assistant-key").hidden = !open;
    if (open) this.input.focus();
  },

  async send() {
    const text = this.input.value.trim();
    if (!text || this.working) return;
    const reply = await request("assistantSay", { text });
    if (reply.error) {
      this.add("failed", reply.error);
      return;
    }
    this.add("you", text);
    this.input.value = "";
    this.busy(true);
  },

  /** @param {{ source?: string, say?: string, error?: string, note?: string, working?: boolean }} message */
  receive(message) {
    if (typeof message.source === "string") {
      // What the assistant built, as an edit Undo takes back.
      replaceSource(message.source);
      build();
    }
    if (message.note) this.add("note", message.note);
    if (message.working) {
      this.busy(true);
      this.add("note", "Built; checking the result…");
      return;
    }
    if (message.say || message.error) this.busy(false);
    if (message.say) this.add("it", message.say);
    if (message.error) this.add("failed", message.error);
  },
};
assistant.toggle.addEventListener("click", () => assistant.show(assistant.body.hidden));
assistant.sendButton.addEventListener("click", () => assistant.send());
assistant.input.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
    e.preventDefault();
    assistant.send();
  }
});
$("assistant-key").addEventListener("click", () => request("assistantKey"));
$("assistant-new").addEventListener("click", async () => {
  if (assistant.working) return;
  await request("assistantNew");
  assistant.log.replaceChildren();
});

// The value field makes its own edits, so its typing stays out of the undo
// history: Undo after a dimension then takes back the dimension, not the
// keys typed into a field that has gone.
dimensionInput.addEventListener("beforeinput", (e) => {
  e.preventDefault();
  if (e.inputType.startsWith("history")) return;
  const v = dimensionInput.value;
  let start = dimensionInput.selectionStart ?? v.length;
  let end = dimensionInput.selectionEnd ?? v.length;
  let text = "";
  if (e.inputType.startsWith("insert")) {
    text = e.data ?? e.dataTransfer?.getData("text/plain") ?? "";
  } else if (start === end && e.inputType === "deleteContentBackward") {
    start = Math.max(0, start - 1);
  } else if (start === end && e.inputType === "deleteContentForward") {
    end = Math.min(v.length, end + 1);
  } else if (start === end && e.inputType.startsWith("delete")) {
    // Word and line deletions: the whole field is one short number.
    [start, end] = e.inputType.endsWith("Backward") ? [0, start] : [start, v.length];
  }
  dimensionInput.value = v.slice(0, start) + text + v.slice(end);
  dimensionInput.setSelectionRange(start + text.length, start + text.length);
});
dimensionInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    if (features.pending) {
      const value = Number(dimensionInput.value);
      if (Number.isFinite(value)) {
        features.apply(features.pending, value);
      } else {
        hover.textContent = "A size is a number";
      }
    } else {
      sketcher.applyDimension();
    }
  } else if (e.key === "Escape") {
    e.preventDefault();
    features.cancel();
    sketcher.hideDimension();
  }
});
newSketch.addEventListener("change", async () => {
  const plane = newSketch.value;
  newSketch.value = "";
  if (!plane) return;
  const reply = await request("sketchNew", { plane });
  if (reply.error) {
    hover.textContent = reply.error;
    return;
  }
  replaceSource(reply.source);
  selectWanted = reply.sketch;
  build();
});

/** @type {Record<string, string>} */
const TOOL_KEYS = { l: "line", r: "rectangle", c: "circle", a: "arc", s: "slot", p: "spline", t: "trim", e: "extend" };
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && measure.on) {
    measure.toggle();
  }
});
window.addEventListener("keydown", (e) => {
  const typing = e.target instanceof HTMLTextAreaElement || e.target instanceof HTMLInputElement;
  if (sketcher.sketch === null || typing || e.metaKey || e.ctrlKey || e.altKey) {
    return;
  }
  if (e.key === "Escape") {
    sketcher.escape();
  } else if (e.key === "Enter" && sketcher.tool === "spline") {
    sketcher.finishSpline(false);
  } else if (e.key === "Delete" || e.key === "Backspace") {
    e.preventDefault();
    sketcher.remove();
  } else if (e.key === "d") {
    sketcher.constrain("dimension");
  } else if (e.key === "o") {
    sketcher.startOffset();
  } else if (TOOL_KEYS[e.key]) {
    sketcher.setTool(TOOL_KEYS[e.key]);
  }
});

/** @param {number} v */
const fmt = (v) => (Math.abs(v) >= 1000 ? v.toFixed(1) : v.toPrecision(6));

/** @param {string} label @param {string} value */
function row(label, value) {
  const li = document.createElement("li");
  const a = document.createElement("span");
  a.textContent = label;
  const b = document.createElement("span");
  b.className = "muted";
  b.textContent = value;
  li.append(a, b);
  return li;
}

// ---- Editing --------------------------------------------------------------

/** @type {number | undefined} */
let editTimer;
/** @type {number | undefined} */
let buildTimer;

source.addEventListener("input", (e) => {
  // Undoing a tool's edit selects the whole text it replaced: leave a
  // caret instead, so the next key does not replace the document.
  const history = e instanceof InputEvent && e.inputType.startsWith("history");
  if (history && source.selectionStart === 0 && source.selectionEnd === source.value.length) {
    const scroll = source.scrollTop;
    source.setSelectionRange(0, 0);
    source.scrollTop = scroll;
  }
  clearTimeout(editTimer);
  clearTimeout(buildTimer);
  editTimer = window.setTimeout(() => request("edit", { source: source.value }), 150);
  // Rebuild once typing pauses: models build in milliseconds.
  buildTimer = window.setTimeout(build, 500);
});

source.addEventListener("keydown", (e) => {
  if (e.key === "Tab" && !e.metaKey && !e.ctrlKey && !e.altKey) {
    e.preventDefault();
    source.setRangeText("  ", source.selectionStart, source.selectionEnd, "end");
    source.dispatchEvent(new Event("input"));
  }
});

for (const button of document.querySelectorAll("#view-buttons button")) {
  button.addEventListener("click", () => {
    const view = /** @type {HTMLElement} */ (button).dataset.view ?? "fit";
    if (view === "measure") {
      measure.toggle();
      return;
    }
    viewport.command(view);
    if (view === "edges") {
      button.setAttribute("aria-pressed", String(viewport.showEdges));
    }
    if (view === "section") {
      button.setAttribute("aria-pressed", String(viewport.section > 0));
      button.textContent = ["Section", "Section X", "Section Y", "Section Z"][viewport.section];
    }
  });
}

// ---- Messages from the shell ----------------------------------------------

/** @param {any} message */
function receive(message) {
  if (typeof message.id === "number" && pending.has(message.id)) {
    const resolve = /** @type {(reply: any) => void} */ (pending.get(message.id));
    pending.delete(message.id);
    resolve(message);
    return;
  }
  switch (message.event) {
    case "assistant":
      assistant.receive(message);
      break;
    case "document":
      source.value = message.source;
      snapshotWanted = Boolean(message.snapshot);
      selectWanted = message.select ?? null;
      viewsWanted = message.views ?? [];
      firstModel = true;
      build();
      break;
    case "build":
      build();
      break;
    case "view": {
      viewport.command(message.command);
      const button = document.querySelector(`#view-buttons button[data-view="${message.command}"]`);
      if (button && message.command === "edges") {
        button.setAttribute("aria-pressed", String(viewport.showEdges));
      }
      break;
    }
  }
}

// The shell calls `window.mogambo.receive`.
host.mogambo = { receive };

request("hello").then(receive, (e) => {
  hover.textContent = String(e.message ?? e);
});
