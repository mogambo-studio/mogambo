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
 * @typedef {{ ok: boolean, error?: BuildError, expectations: Expectation[],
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
const buildState = $("build-state");
const errorBox = $("error");
const bodiesList = $("bodies");
const expectationsList = $("expectations");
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
    refreshSketch();
    if (!reply.view && snapshotWanted) {
      // Nothing to show: take the picture anyway, so a test run ends.
      snapshotWanted = false;
      request("snapshot", { png: viewport.snapshot() });
    }
    if (reply.view) {
      const response = await fetch(reply.view);
      if (response.ok) {
        const view = parseView(await response.arrayBuffer());
        viewport.show(view, firstModel);
        firstModel = false;
        stats.textContent = `${view.bodies.length} ${view.bodies.length === 1 ? "body" : "bodies"} · ${viewport.triangles.toLocaleString()} triangles · built in ${reply.ms.toFixed(0)} ms`;
        if (selectWanted) {
          const item = reply.tree.find((t) => t.name === selectWanted);
          selectWanted = null;
          if (item) {
            select(item);
          }
        }
        if (snapshotWanted) {
          snapshotWanted = false;
          // A timer, not an animation frame: a window the system thinks
          // unseen, as on a locked screen, gets no frames, and the
          // snapshot renders on its own.
          setTimeout(() => request("snapshot", { png: viewport.snapshot() }), 0);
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
        source.value = reply.source;
        build();
      } else if (reply.error) {
        hover.textContent = reply.error;
      }
    },
  );
  if (!already) {
    viewport.fit();
  }
}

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

source.addEventListener("input", () => {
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
    viewport.command(view);
    if (view === "edges") {
      button.setAttribute("aria-pressed", String(viewport.showEdges));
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
    case "document":
      source.value = message.source;
      snapshotWanted = Boolean(message.snapshot);
      selectWanted = message.select ?? null;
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
