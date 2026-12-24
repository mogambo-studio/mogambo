// @ts-check
// The viewport: Mogambo's own renderer on WebGL 2 (record 0016).
//
// Faces are shaded from the exact surface normals the engine sends. Edges
// are drawn as quads a fixed number of pixels wide, built on the GPU from
// each segment's ends, so they stay crisp at every zoom. Picking renders
// every face in a colour that encodes its index and reads the pixel under
// the cursor, which maps back to the face's persistent name.
//
// The interface to the rest of the application is small on purpose: show
// a view, run a camera command, report what is under the cursor. A WebGPU
// or native renderer can replace this one behind it.

/** @typedef {import("./view-format.js").View} View */
/**
 * A sketch as the viewport draws it: its plane, its solved points and
 * radii, its curves by the points they use, and which points may move.
 * @typedef {{ origin: number[], normal: number[], x_axis: number[],
 *   points: Record<string, [number, number]>, radii: Record<string, number>,
 *   ellipses?: Record<string, [number, number, number]>,
 *   splines?: Record<string, [number, number][]>,
 *   curves: { kind: string, id: string, points: string[] }[], movable: string[] }} Sketch2D
 * @typedef {{ point: string | null, curve: string | null }} SketchHit
 */

const FACE_VS = `#version 300 es
in vec3 position;
in vec3 normal;
in float face;
uniform mat4 viewProj;
uniform mat3 rotation;
out vec3 vNormal;
out vec3 vPos;
flat out float vFace;
void main() {
  vNormal = rotation * normal;
  vPos = position;
  vFace = face;
  gl_Position = viewProj * vec4(position, 1.0);
}`;

const FACE_FS = `#version 300 es
precision highp float;
in vec3 vNormal;
in vec3 vPos;
flat in float vFace;
// How far each face is chosen (red) and under the pointer (green), from
// 0 to 1: these fade, so a face lights up and dims and does not flick.
uniform sampler2D chosen;
// A section: what lies beyond the plane clip.xyz · p = clip.w is not drawn.
uniform vec4 clip;
out vec4 color;
void main() {
  if (dot(clip.xyz, vPos) > clip.w) discard;
  // Through a section the inside of the solid shows: drawn flat, as cut
  // material, facing the eye.
  bool inside = !gl_FrontFacing && clip.xyz != vec3(0.0);
  vec3 n = normalize(vNormal);
  if (!gl_FrontFacing) n = -n;
  // A light at the eye, a little above, and a soft sky above the model.
  vec3 light = normalize(vec3(0.25, 0.45, 1.0));
  float diffuse = max(dot(n, light), 0.0);
  float back = max(dot(n, vec3(0.0, 0.0, 1.0)), 0.0);
  vec3 halfway = normalize(light + vec3(0.0, 0.0, 1.0));
  float spec = pow(max(dot(n, halfway), 0.0), 48.0);
  int size = textureSize(chosen, 0).x;
  int id = int(vFace + 0.5);
  vec2 lit = texelFetch(chosen, ivec2(id % size, id / size), 0).rg;
  vec3 base = mix(vec3(0.70, 0.75, 0.82), vec3(0.36, 0.58, 0.95), lit.r);
  base = mix(base, vec3(0.95, 0.62, 0.26), lit.g);
  if (inside) base = vec3(0.83, 0.47, 0.36);
  vec3 c = base * (0.30 + 0.55 * diffuse + 0.15 * back) + vec3(0.18) * spec;
  color = vec4(pow(c, vec3(1.0 / 1.1)), 1.0);
}`;

const PICK_FS = `#version 300 es
precision highp float;
flat in float vFace;
in vec3 vNormal;
in vec3 vPos;
uniform vec4 clip;
out vec4 color;
void main() {
  if (dot(clip.xyz, vPos) > clip.w) discard;
  float id = vFace + 1.0;
  color = vec4(mod(id, 256.0), mod(floor(id / 256.0), 256.0), floor(id / 65536.0), 255.0) / 255.0;
}`;

const EDGE_VS = `#version 300 es
in vec2 corner;
in vec3 a;
in vec3 b;
uniform mat4 viewProj;
uniform vec2 size;
uniform float width;
out vec3 vPos;
void main() {
  vPos = mix(a, b, corner.x);
  vec4 pa = viewProj * vec4(a, 1.0);
  vec4 pb = viewProj * vec4(b, 1.0);
  vec2 sa = pa.xy / pa.w * size;
  vec2 sb = pb.xy / pb.w * size;
  vec2 dir = sb - sa;
  float len = length(dir);
  dir = len > 0.0 ? dir / len : vec2(1.0, 0.0);
  vec2 across = vec2(-dir.y, dir.x);
  vec4 p = mix(pa, pb, corner.x);
  // Out to the side by half the width, and past the ends by the same, so
  // joined segments leave no gaps.
  vec2 offset = (across * corner.y + dir * (corner.x * 2.0 - 1.0)) * width * 0.5;
  p.xy += offset / size * p.w;
  // Drawn just in front of the faces they lie on.
  p.z -= 0.0005 * p.w;
  gl_Position = p;
}`;

const EDGE_FS = `#version 300 es
precision highp float;
uniform vec3 tint;
uniform vec4 clip;
in vec3 vPos;
out vec4 color;
void main() {
  if (dot(clip.xyz, vPos) > clip.w) discard;
  color = vec4(tint, 1.0);
}`;

/**
 * @param {WebGL2RenderingContext} gl
 * @param {string} vs
 * @param {string} fs
 */
function program(gl, vs, fs) {
  const p = gl.createProgram();
  for (const [type, src] of /** @type {[number, string][]} */ ([[gl.VERTEX_SHADER, vs], [gl.FRAGMENT_SHADER, fs]])) {
    const s = /** @type {WebGLShader} */ (gl.createShader(type));
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
      throw new Error(gl.getShaderInfoLog(s) ?? "shader failed");
    }
    gl.attachShader(p, s);
  }
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
    throw new Error(gl.getProgramInfoLog(p) ?? "program failed");
  }
  return p;
}

// ---- Small vector helpers -------------------------------------------------

/** @typedef {[number, number, number]} V3 */

/** @param {number[]} a @param {number[]} b @returns {V3} */
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
/** @param {number[]} a @param {number[]} b */
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
/** @param {number[]} a @returns {V3} */
const unit = (a) => {
  const n = Math.hypot(a[0], a[1], a[2]) || 1;
  return [a[0] / n, a[1] / n, a[2] / n];
};
/** @param {V3} v @param {V3} axis @param {number} angle @returns {V3} */
function rotate(v, axis, angle) {
  // Rodrigues' formula.
  const k = unit(axis);
  const c = Math.cos(angle);
  const s = Math.sin(angle);
  const kv = cross(k, v);
  const kd = dot(k, v) * (1 - c);
  return [v[0] * c + kv[0] * s + k[0] * kd, v[1] * c + kv[1] * s + k[1] * kd, v[2] * c + kv[2] * s + k[2] * kd];
}

/** Named views: the direction to the eye and the up direction, Z up. */
/** The right, up and back (towards the eye) directions of a camera that
 * looks from `eye` with `up` upwards.
 * @param {V3} eye @param {V3} up @returns {{ x: V3, y: V3, z: V3 }} */
function basisOf(eye, up) {
  const z = unit(eye);
  let x = cross(up, z);
  if (Math.hypot(x[0], x[1], x[2]) < 1e-9) {
    x = cross([0, 1, 0], z);
  }
  x = unit(x);
  const y = cross(z, x);
  return { x, y, z };
}

/**
 * The single turn that carries one camera's directions onto another's:
 * its axis and its angle. A camera flown along it turns the short way
 * and never tumbles, whatever the two views are.
 * @param {{ x: V3, y: V3, z: V3 }} a @param {{ x: V3, y: V3, z: V3 }} b
 * @returns {{ axis: V3, angle: number }}
 */
function turnBetween(a, b) {
  // R = B Aᵀ, the matrices having the directions as columns.
  const r = [0, 1, 2].map((i) => [0, 1, 2].map((j) => b.x[i] * a.x[j] + b.y[i] * a.y[j] + b.z[i] * a.z[j]));
  const cos = Math.min(1, Math.max(-1, (r[0][0] + r[1][1] + r[2][2] - 1) / 2));
  const angle = Math.acos(cos);
  if (angle < 1e-6) {
    return { axis: [0, 0, 1], angle: 0 };
  }
  /** @type {V3} */
  let axis = [r[2][1] - r[1][2], r[0][2] - r[2][0], r[1][0] - r[0][1]];
  if (Math.hypot(axis[0], axis[1], axis[2]) < 1e-6) {
    // Half a turn: the axis is the direction the turn leaves alone,
    // which R + 1 has in its largest column.
    const k = [0, 1, 2].reduce((best, i) => (r[i][i] > r[best][best] ? i : best), 0);
    axis = [r[0][k] + (k === 0 ? 1 : 0), r[1][k] + (k === 1 ? 1 : 0), r[2][k] + (k === 2 ? 1 : 0)];
  }
  return { axis: unit(axis), angle };
}

/** Whether the person has asked their system for less motion. */
const still = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

const VIEWS = /** @type {Record<string, [V3, V3]>} */ ({
  front: [[0, -1, 0], [0, 0, 1]],
  top: [[0, 0, 1], [0, 1, 0]],
  right: [[1, 0, 0], [0, 0, 1]],
  iso: [unit([1, -1, 0.8]), [0, 0, 1]],
});

export class Viewport {
  /**
   * @param {HTMLCanvasElement} canvas
   * @param {(info: { face: string | null, body: string | null }) => void} onHover
   */
  constructor(canvas, onHover) {
    const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
    if (!gl) {
      throw new Error("WebGL 2 is not available");
    }
    this.gl = gl;
    this.canvas = canvas;
    this.onHover = onHover;
    this.faceProgram = program(gl, FACE_VS, FACE_FS);
    this.pickProgram = program(gl, FACE_VS, PICK_FS);
    this.edgeProgram = program(gl, EDGE_VS, EDGE_FS);
    /** @type {{ vao: WebGLVertexArrayObject, count: number } | null} */
    this.faces = null;
    /** @type {{ vao: WebGLVertexArrayObject, count: number } | null} */
    this.edges = null;
    /** @type {{ body: string, face: string }[]} */
    this.faceNames = [];
    this.hovered = -1;
    /** Which faces are chosen, one flag each. */
    this.chosenMask = new Uint8Array(0);
    /** How far each face is lit as chosen and as under the pointer, two
     * numbers a face from 0 to 1, which move towards what is so. */
    this.levels = new Float32Array(0);
    /** When the last frame was drawn, while anything is moving. */
    this.lastFrame = 0;
    /** The camera's flight to another view, while it lasts.
     * @type {{ start: number, eye: V3, up: V3, axis: V3, angle: number, target: V3, scale: number, to: { eye: V3, up: V3, target: V3, scale: number } } | null} */
    this.flight = null;
    this.showEdges = true;
    /** The section shown: 0 for none, 1 to 3 for a cut across x, y or z. */
    this.section = 0;
    /** @type {V3} */
    this.eye = VIEWS.iso[0];
    /** @type {V3} */
    this.up = VIEWS.iso[1];
    /** @type {V3} */
    this.target = [0, 0, 0];
    this.scale = 50;
    this.radius = 50;
    /** @type {V3} */
    this.center = [0, 0, 0];
    this.frame = 0;
    /** @type {{ fb: WebGLFramebuffer, color: WebGLRenderbuffer, depth: WebGLRenderbuffer, w: number, h: number } | null} */
    this.pickTarget = null;
    this.triangles = 0;
    /** Which faces are chosen, one texel each.
     * @type {((face: string) => boolean) | null} */
    this.chooser = null;
    /** @type {Sketch2D | null} */
    this.sketch = null;
    /** @type {{ vao: WebGLVertexArrayObject, count: number } | null} */
    this.sketchEdges = null;
    /** @type {((point: string, x: number, y: number) => void) | null} */
    this.onMove = null;
    /** The sketch's chosen points and curves, drawn highlighted.
     * @type {Set<string>} */
    this.chosenSketch = new Set();
    /** A drawing tool's preview, as segments in sketch coordinates.
     * @type {[number, number][][]} */
    this.preview = [];
    /** Whether movable points may be dragged. */
    this.dragPoints = true;
    /** Hears a click on the sketch's plane, with what was under it.
     * @type {((p: [number, number], hit: SketchHit, shift: boolean) => void) | null} */
    this.onSketchClick = null;
    /** A click on the model, with no sketch shown: the face under it.
     * @type {((info: { face: string | null, body: string | null }) => void) | null} */
    this.onFaceClick = null;
    /** While measuring, clicks on the model go here and choose no face.
     * @type {((point: V3) => void) | null} */
    this.onMeasure = null;
    /** @type {{ vertices: Float32Array, indices: Uint32Array } | null} */
    this.mesh = null;
    this.corners = new Float32Array(0);
    /** @type {{ vao: WebGLVertexArrayObject, count: number } | null} */
    this.measureLine = null;
    /** @type {{ vao: WebGLVertexArrayObject, count: number } | null} */
    this.measureDots = null;
    /** Hears the pointer moving over the sketch's plane.
     * @type {((p: [number, number], hit: SketchHit) => void) | null} */
    this.onSketchHover = null;
    /** @type {{ vao: WebGLVertexArrayObject, count: number } | null} */
    this.sketchMarks = null;
    this.chosenTexture = gl.createTexture();
    this.uploadChosen();
    this.listen();
    new ResizeObserver(() => this.draw()).observe(canvas);
  }

  /**
   * Shows a model, replacing the last. Keeps the camera unless `fit`.
   * @param {View} view
   * @param {boolean} fit
   */
  show(view, fit) {
    const gl = this.gl;
    // Every face into one buffer: x y z nx ny nz face.
    let vertexCount = 0;
    let indexCount = 0;
    let segmentCount = 0;
    for (const b of view.bodies) {
      for (const f of b.faces) {
        vertexCount += f.vertices.length / 6;
        indexCount += f.indices.length;
      }
      for (const e of b.edges) {
        segmentCount += Math.max(0, e.points.length / 3 - 1);
      }
    }
    const vertices = new Float32Array(vertexCount * 7);
    const indices = new Uint32Array(indexCount);
    this.faceNames = [];
    let v = 0;
    let i = 0;
    for (const b of view.bodies) {
      for (const f of b.faces) {
        const id = this.faceNames.length;
        this.faceNames.push({ body: b.name, face: f.name });
        const base = v;
        for (let k = 0; k < f.vertices.length; k += 6) {
          vertices.set(f.vertices.subarray(k, k + 6), v * 7);
          vertices[v * 7 + 6] = id;
          v++;
        }
        for (let k = 0; k < f.indices.length; k++) {
          indices[i++] = f.indices[k] + base;
        }
      }
    }
    const segments = new Float32Array(segmentCount * 6);
    let s = 0;
    for (const b of view.bodies) {
      for (const e of b.edges) {
        for (let k = 0; k + 5 < e.points.length; k += 3) {
          segments.set(e.points.subarray(k, k + 6), s * 6);
          s++;
        }
      }
    }
    this.release();
    this.faces = this.faceBuffers(vertices, indices);
    this.edges = this.edgeBuffers(segments);
    // Kept for measuring: the triangles a click lands on, and the ends of
    // the edges it snaps to.
    this.mesh = { vertices, indices };
    const corners = [];
    for (const b of view.bodies) {
      for (const e of b.edges) {
        const n = e.points.length;
        if (n >= 6) {
          corners.push(e.points[0], e.points[1], e.points[2], e.points[n - 3], e.points[n - 2], e.points[n - 1]);
        }
      }
    }
    this.corners = new Float32Array(corners);
    this.showMeasure([]);
    this.triangles = indexCount / 3;
    this.hovered = -1;
    this.uploadChosen();

    const finite = view.min.every(Number.isFinite);
    this.center = finite
      ? /** @type {V3} */ ([0, 1, 2].map((k) => (view.min[k] + view.max[k]) / 2))
      : [0, 0, 0];
    this.radius = finite
      ? Math.max(1e-3, Math.hypot(view.max[0] - view.min[0], view.max[1] - view.min[1], view.max[2] - view.min[2]) / 2)
      : 50;
    if (fit) {
      this.fit();
    }
    this.draw();
  }

  /**
   * Shows a sketch over the model, square to its plane, or none. Its
   * movable points can be dragged; `onMove` hears where one was let go.
   * @param {Sketch2D | null} sketch
   * @param {(point: string, x: number, y: number) => void} [onMove]
   */
  showSketch(sketch, onMove) {
    this.sketch = sketch;
    this.onMove = onMove ?? null;
    if (sketch) {
      const z = unit(sketch.normal);
      const x = unit(sketch.x_axis);
      this.eye = z;
      this.up = cross(z, x);
    }
    this.uploadSketch();
    this.draw();
  }

  /** The model-space position of sketch coordinates.
   * @param {[number, number]} p @returns {V3} */
  sketchPoint(p) {
    const s = /** @type {Sketch2D} */ (this.sketch);
    const x = unit(s.x_axis);
    const y = cross(unit(s.normal), x);
    return /** @type {V3} */ ([0, 1, 2].map((k) => s.origin[k] + x[k] * p[0] + y[k] * p[1]));
  }

  /**
   * A sketch curve as a polyline in sketch coordinates, or null if its
   * points are not solved.
   * @param {{ kind: string, id: string, points: string[] }} c
   * @returns {[number, number][] | null}
   */
  curvePolyline(c) {
    const s = /** @type {Sketch2D} */ (this.sketch);
    const p = c.points.map((id) => s.points[id]);
    if (p.some((q) => !q)) {
      return null;
    }
    /** @param {[number, number]} cen @param {number} r @param {number} a0 @param {number} a1 */
    const arc = (cen, r, a0, a1) => {
      const n = Math.max(8, Math.ceil(((a1 - a0) / (2 * Math.PI)) * 96));
      /** @type {[number, number][]} */
      const out = [];
      for (let i = 0; i <= n; i++) {
        const a = a0 + ((a1 - a0) * i) / n;
        out.push([cen[0] + r * Math.cos(a), cen[1] + r * Math.sin(a)]);
      }
      return out;
    };
    if (c.kind === "line") {
      return [p[0], p[1]];
    }
    if (c.kind === "circle") {
      return arc(p[0], s.radii[c.id] ?? 1, 0, 2 * Math.PI);
    }
    if (c.kind === "spline") {
      // Walked by the engine; straight through its points until it has.
      return s.splines?.[c.id] ?? p;
    }
    if (c.kind === "ellipse") {
      const [major, minor, angle] = s.ellipses?.[c.id] ?? [1, 1, 0];
      const [cos, sin] = [Math.cos((angle * Math.PI) / 180), Math.sin((angle * Math.PI) / 180)];
      /** @type {[number, number][]} */
      const out = [];
      for (let i = 0; i <= 64; i++) {
        const t = (i / 64) * 2 * Math.PI;
        const [x, y] = [major * Math.cos(t), minor * Math.sin(t)];
        out.push([p[0][0] + x * cos - y * sin, p[0][1] + x * sin + y * cos]);
      }
      return out;
    }
    const [cen, from, to] = p;
    const r = Math.hypot(from[0] - cen[0], from[1] - cen[1]);
    const a0 = Math.atan2(from[1] - cen[1], from[0] - cen[0]);
    let a1 = Math.atan2(to[1] - cen[1], to[0] - cen[0]);
    if (a1 <= a0) {
      a1 += 2 * Math.PI;
    }
    return arc(cen, r, a0, a1);
  }

  uploadSketch() {
    const gl = this.gl;
    for (const key of /** @type {const} */ (["sketchEdges", "sketchMarks"])) {
      const b = this[key];
      if (b) {
        gl.deleteVertexArray(b.vao);
        this[key] = null;
      }
    }
    const s = this.sketch;
    if (!s) {
      return;
    }
    /** @type {number[]} */
    const plain = [];
    /** @type {number[]} */
    const marked = [];
    /** @param {number[]} out @param {[number, number][]} line */
    const poly = (out, line) => {
      for (let i = 1; i < line.length; i++) {
        out.push(...this.sketchPoint(line[i - 1]), ...this.sketchPoint(line[i]));
      }
    };
    for (const c of s.curves) {
      const line = this.curvePolyline(c);
      if (line) {
        poly(this.chosenSketch.has(c.id) ? marked : plain, line);
      }
    }
    // Each point as a small cross, a hundredth of the view across.
    const size = this.scale * 0.015;
    for (const [id, p] of Object.entries(s.points)) {
      const k = s.movable.includes(id) ? size : size * 0.6;
      const out = this.chosenSketch.has(id) ? marked : plain;
      poly(out, [[p[0] - k, p[1]], [p[0] + k, p[1]]]);
      poly(out, [[p[0], p[1] - k], [p[0], p[1] + k]]);
    }
    for (const line of this.preview) {
      poly(marked, line);
    }
    this.sketchEdges = this.edgeBuffers(new Float32Array(plain));
    this.sketchMarks = this.edgeBuffers(new Float32Array(marked));
  }

  /**
   * Chooses sketch points and curves to highlight, and a tool's preview.
   * @param {Set<string>} chosen @param {[number, number][][]} preview
   */
  markSketch(chosen, preview) {
    this.chosenSketch = chosen;
    this.preview = preview;
    this.uploadSketch();
    this.draw();
  }

  /**
   * Highlights the faces whose names `test` accepts, or none.
   * @param {((face: string) => boolean) | null} test
   */
  highlight(test) {
    this.chooser = test;
    this.uploadChosen();
    this.draw();
  }

  uploadChosen() {
    const n = Math.max(1, this.faceNames.length);
    const mask = new Uint8Array(n);
    const test = this.chooser;
    if (test) {
      this.faceNames.forEach((f, i) => {
        mask[i] = test(f.face) ? 1 : 0;
      });
    }
    this.chosenMask = mask;
    if (this.levels.length !== 2 * n) {
      // Another model: there is nothing to fade from.
      this.levels = new Float32Array(2 * n);
      this.stepLevels(Infinity);
    }
    this.uploadLevels();
  }

  /**
   * Moves every face's light towards what it should be, `dt` milliseconds
   * on, and says whether any is still on its way.
   * @param {number} dt
   */
  stepLevels(dt) {
    const k = still() ? 1 : 1 - Math.exp(-dt / 45);
    let moving = false;
    const levels = this.levels;
    for (let i = 0; 2 * i < levels.length; i++) {
      for (let c = 0; c < 2; c++) {
        const want = c === 0 ? this.chosenMask[i] || 0 : i === this.hovered ? 1 : 0;
        const d = want - levels[2 * i + c];
        if (Math.abs(d) < 0.02 || k >= 1) {
          levels[2 * i + c] = want;
        } else {
          levels[2 * i + c] += d * k;
          moving = true;
        }
      }
    }
    return moving;
  }

  uploadLevels() {
    const gl = this.gl;
    const n = this.levels.length / 2;
    const size = Math.min(4096, Math.ceil(Math.sqrt(n)));
    const rows = Math.ceil(n / size);
    const data = new Uint8Array(size * rows * 2);
    for (let i = 0; i < 2 * n; i++) {
      data[i] = Math.round(this.levels[i] * 255);
    }
    gl.bindTexture(gl.TEXTURE_2D, this.chosenTexture);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RG8, size, rows, 0, gl.RG, gl.UNSIGNED_BYTE, data);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  }

  release() {
    const gl = this.gl;
    for (const part of [this.faces, this.edges]) {
      if (part) {
        gl.deleteVertexArray(part.vao);
      }
    }
    this.faces = null;
    this.edges = null;
  }

  /** @param {Float32Array} vertices @param {Uint32Array} indices */
  faceBuffers(vertices, indices) {
    const gl = this.gl;
    const vao = /** @type {WebGLVertexArrayObject} */ (gl.createVertexArray());
    gl.bindVertexArray(vao);
    const vb = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, vb);
    gl.bufferData(gl.ARRAY_BUFFER, vertices, gl.STATIC_DRAW);
    const ib = gl.createBuffer();
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ib);
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.STATIC_DRAW);
    for (const prog of [this.faceProgram, this.pickProgram]) {
      for (const [name, size, offset] of /** @type {[string, number, number][]} */ ([["position", 3, 0], ["normal", 3, 12], ["face", 1, 24]])) {
        const loc = gl.getAttribLocation(prog, name);
        if (loc >= 0) {
          gl.enableVertexAttribArray(loc);
          gl.vertexAttribPointer(loc, size, gl.FLOAT, false, 28, offset);
        }
      }
    }
    gl.bindVertexArray(null);
    return { vao, count: indices.length };
  }

  /** @param {Float32Array} segments */
  edgeBuffers(segments) {
    const gl = this.gl;
    const prog = this.edgeProgram;
    const vao = /** @type {WebGLVertexArrayObject} */ (gl.createVertexArray());
    gl.bindVertexArray(vao);
    // Two triangles per segment: along (0 or 1) and across (-1 or 1).
    const corners = new Float32Array([0, -1, 1, -1, 1, 1, 0, -1, 1, 1, 0, 1]);
    const cb = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, cb);
    gl.bufferData(gl.ARRAY_BUFFER, corners, gl.STATIC_DRAW);
    const corner = gl.getAttribLocation(prog, "corner");
    gl.enableVertexAttribArray(corner);
    gl.vertexAttribPointer(corner, 2, gl.FLOAT, false, 0, 0);
    const sb = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, sb);
    gl.bufferData(gl.ARRAY_BUFFER, segments, gl.STATIC_DRAW);
    for (const [name, offset] of /** @type {[string, number][]} */ ([["a", 0], ["b", 12]])) {
      const loc = gl.getAttribLocation(prog, name);
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, 3, gl.FLOAT, false, 24, offset);
      gl.vertexAttribDivisor(loc, 1);
    }
    gl.bindVertexArray(null);
    return { vao, count: segments.length / 6 };
  }

  // ---- Camera -------------------------------------------------------------

  /** The camera's right, up and back (towards the eye) directions. */
  basis() {
    return basisOf(this.eye, this.up);
  }

  /** Half the visible width and height, in model units. */
  extent() {
    const w = this.canvas.width || 1;
    const h = this.canvas.height || 1;
    const aspect = w / h;
    return { hw: this.scale * aspect, hh: this.scale };
  }

  /** The combined view and orthographic projection, column-major. */
  viewProj() {
    const { x, y, z } = this.basis();
    const { hw, hh } = this.extent();
    const depth = this.radius * 4 + Math.hypot(...this.target.map((t, k) => t - this.center[k]));
    const t = this.target;
    // Rows of the view rotation, scaled into clip space.
    const sx = 1 / hw;
    const sy = 1 / hh;
    const sz = -1 / depth;
    const m = new Float32Array(16);
    const rows = /** @type {[V3, number][]} */ ([[x, sx], [y, sy], [z, sz]]);
    rows.forEach(([r, s], row) => {
      m[0 + row] = r[0] * s;
      m[4 + row] = r[1] * s;
      m[8 + row] = r[2] * s;
      m[12 + row] = -dot(r, t) * s;
    });
    m[15] = 1;
    return m;
  }

  /** The view rotation, for normals, column-major. */
  rotation() {
    const { x, y, z } = this.basis();
    return new Float32Array([x[0], y[0], z[0], x[1], y[1], z[1], x[2], y[2], z[2]]);
  }

  /** Where the camera looks, and how closely, to show the whole model.
   * @returns {{ target: V3, scale: number }} */
  fitted() {
    const w = this.canvas.width || 1;
    const h = this.canvas.height || 1;
    const aspect = w / h;
    return {
      target: /** @type {V3} */ ([...this.center]),
      scale: (this.radius * 1.08) / Math.min(1, aspect),
    };
  }

  fit() {
    this.flight = null;
    const { target, scale } = this.fitted();
    this.target = target;
    this.scale = scale;
  }

  /**
   * Flies the camera to a view of the whole model from `eye` with `up`
   * upwards: one turn the short way, the model drawing in or out as it
   * goes, quick at first and settling. Where less motion is asked for it
   * is there at once.
   * @param {V3} eye @param {V3} up
   */
  flyTo(eye, up) {
    const to = { eye, up, ...this.fitted() };
    const from = this.basis();
    const { axis, angle } = turnBetween(from, basisOf(eye, up));
    this.flight = {
      start: performance.now(),
      eye: this.eye,
      up: from.y,
      axis,
      angle,
      target: this.target,
      scale: this.scale,
      to,
    };
    if (still()) {
      this.land();
    }
  }

  /** Ends a flight where it was going. */
  land() {
    const f = this.flight;
    if (f) {
      this.eye = f.to.eye;
      this.up = f.to.up;
      this.target = f.to.target;
      this.scale = f.to.scale;
      this.flight = null;
    }
  }

  /**
   * Moves the camera along its flight to where it is at `now`, and says
   * whether it is still flying.
   * @param {number} now
   */
  advanceFlight(now) {
    const f = this.flight;
    if (!f) {
      return false;
    }
    // A quarter of a second, the most a movement may take (record 0016).
    const t = (now - f.start) / 240;
    if (t >= 1) {
      this.land();
      return false;
    }
    // Fast away and gently in.
    const e = 1 - (1 - t) ** 3;
    this.eye = rotate(f.eye, f.axis, f.angle * e);
    this.up = rotate(f.up, f.axis, f.angle * e);
    this.target = /** @type {V3} */ (f.target.map((v, k) => v + (f.to.target[k] - v) * e));
    this.scale = f.scale * (f.to.scale / f.scale) ** e;
    return true;
  }

  /** @param {string} command */
  command(command) {
    if (command === "fit") {
      this.flyTo(this.eye, this.up);
    } else if (command === "edges") {
      this.showEdges = !this.showEdges;
    } else if (command === "section") {
      // Off, then across x, y and z through the middle of the model.
      this.section = (this.section + 1) % 4;
    } else if (VIEWS[command]) {
      const [eye, up] = VIEWS[command];
      this.flyTo(eye, up);
    }
    this.draw();
  }

  /** The section's plane, as a normal and a distance, or none. */
  clipPlane() {
    const k = this.section - 1;
    return k < 0 ? null : { axis: k, at: this.center[k] };
  }

  /**
   * The point of the model under a point of the canvas: the nearest end
   * of an edge within a few pixels, else where the line of sight first
   * meets a face. Null off the model.
   * @param {number} px @param {number} py @returns {V3 | null}
   */
  pointAt(px, py) {
    // The canvas's size may have changed since the last frame was drawn.
    this.resize();
    const clip = this.clipPlane();
    const shown = (/** @type {ArrayLike<number>} */ q, /** @type {number} */ o) => !clip || q[o + clip.axis] <= clip.at + 1e-9;
    const vp = this.viewProj();
    const w = this.canvas.clientWidth || 1;
    const h = this.canvas.clientHeight || 1;
    let best = 10;
    let bestDepth = -Infinity;
    const eye = this.basis().z;
    /** @type {V3 | null} */
    let snapped = null;
    const c = this.corners;
    for (let k = 0; k + 2 < c.length; k += 3) {
      if (!shown(c, k)) continue;
      const cx = vp[0] * c[k] + vp[4] * c[k + 1] + vp[8] * c[k + 2] + vp[12];
      const cy = vp[1] * c[k] + vp[5] * c[k + 1] + vp[9] * c[k + 2] + vp[13];
      const d = Math.hypot(((cx + 1) / 2) * w - px, ((1 - cy) / 2) * h - py);
      // Of ends that lie behind one another, the one nearest the eye.
      const depth = eye[0] * c[k] + eye[1] * c[k + 1] + eye[2] * c[k + 2];
      if (d < best - 0.5 || (d < best + 0.5 && depth > bestDepth)) {
        best = Math.min(best, d);
        bestDepth = depth;
        snapped = [c[k], c[k + 1], c[k + 2]];
      }
    }
    if (snapped) {
      return snapped;
    }
    const m = this.mesh;
    if (!m) {
      return null;
    }
    // The line of sight through the pixel: from p0, towards the eye along z.
    const { x, y, z } = this.basis();
    const per = (2 * this.scale) / h;
    const ox = (px - w / 2) * per;
    const oy = (h / 2 - py) * per;
    const p0 = /** @type {V3} */ ([0, 1, 2].map((k) => this.target[k] + x[k] * ox + y[k] * oy));
    const v = m.vertices;
    let nearest = -Infinity;
    /** @type {V3 | null} */
    let hit = null;
    for (let i = 0; i + 2 < m.indices.length; i += 3) {
      const a = m.indices[i] * 7;
      const b = m.indices[i + 1] * 7;
      const d = m.indices[i + 2] * 7;
      const e1 = /** @type {V3} */ ([v[b] - v[a], v[b + 1] - v[a + 1], v[b + 2] - v[a + 2]]);
      const e2 = /** @type {V3} */ ([v[d] - v[a], v[d + 1] - v[a + 1], v[d + 2] - v[a + 2]]);
      const pv = cross(z, e2);
      const det = dot(e1, pv);
      if (Math.abs(det) < 1e-12) continue;
      const tv = /** @type {V3} */ ([p0[0] - v[a], p0[1] - v[a + 1], p0[2] - v[a + 2]]);
      const s = dot(tv, pv) / det;
      if (s < 0 || s > 1) continue;
      const qv = cross(tv, e1);
      const r = dot(z, qv) / det;
      if (r < 0 || s + r > 1) continue;
      const t = dot(e2, qv) / det;
      const q = /** @type {V3} */ ([p0[0] + z[0] * t, p0[1] + z[1] * t, p0[2] + z[2] * t]);
      if (t > nearest && shown(q, 0)) {
        nearest = t;
        hit = q;
      }
    }
    return hit;
  }

  /**
   * Shows the points being measured, and a line between each pair.
   * @param {V3[]} points
   */
  showMeasure(points) {
    const gl = this.gl;
    for (const key of /** @type {const} */ (["measureLine", "measureDots"])) {
      const b = this[key];
      if (b) {
        gl.deleteVertexArray(b.vao);
        this[key] = null;
      }
    }
    if (points.length > 0) {
      const line = [];
      for (let k = 0; k + 1 < points.length; k++) {
        line.push(...points[k], ...points[k + 1]);
      }
      this.measureLine = this.edgeBuffers(new Float32Array(line));
      // A segment of no length draws as a square dot of its width.
      this.measureDots = this.edgeBuffers(new Float32Array(points.flatMap((q) => [...q, ...q])));
    }
    this.draw();
  }

  /** Sets the section's plane on a program in use: none if `off`.
   * @param {WebGLProgram} program @param {boolean} [off] */
  setClip(program, off = false) {
    const k = this.section - 1;
    const n = [0, 0, 0];
    if (k >= 0 && !off) n[k] = 1;
    const w = k >= 0 && !off ? this.center[k] : 0;
    this.gl.uniform4f(this.gl.getUniformLocation(program, "clip"), n[0], n[1], n[2], w);
  }

  // ---- Drawing ------------------------------------------------------------

  resize() {
    const dpr = window.devicePixelRatio || 1;
    const w = Math.max(1, Math.round(this.canvas.clientWidth * dpr));
    const h = Math.max(1, Math.round(this.canvas.clientHeight * dpr));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
  }

  draw() {
    if (this.frame) {
      return;
    }
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.render();
    });
  }

  render() {
    this.resize();
    const gl = this.gl;
    // What moves is moved on by the time since the last frame, and
    // another frame asked for while any of it is still on its way.
    const now = performance.now();
    const flying = this.advanceFlight(now);
    const fading = this.stepLevels(this.lastFrame ? now - this.lastFrame : 16);
    this.uploadLevels();
    this.lastFrame = flying || fading ? now : 0;
    if (flying || fading) {
      this.draw();
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    const dark = window.matchMedia("(prefers-color-scheme: dark)").matches;
    if (dark) {
      gl.clearColor(0.13, 0.14, 0.16, 1);
    } else {
      gl.clearColor(0.93, 0.94, 0.96, 1);
    }
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.enable(gl.DEPTH_TEST);
    const vp = this.viewProj();
    if (this.faces) {
      gl.useProgram(this.faceProgram);
      this.setClip(this.faceProgram);
      gl.uniformMatrix4fv(gl.getUniformLocation(this.faceProgram, "viewProj"), false, vp);
      gl.uniformMatrix3fv(gl.getUniformLocation(this.faceProgram, "rotation"), false, this.rotation());
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, this.chosenTexture);
      gl.uniform1i(gl.getUniformLocation(this.faceProgram, "chosen"), 0);
      gl.enable(gl.POLYGON_OFFSET_FILL);
      gl.polygonOffset(1, 1);
      gl.bindVertexArray(this.faces.vao);
      gl.drawElements(gl.TRIANGLES, this.faces.count, gl.UNSIGNED_INT, 0);
      gl.disable(gl.POLYGON_OFFSET_FILL);
    }
    if (this.edges && this.showEdges && this.edges.count > 0) {
      const dpr = window.devicePixelRatio || 1;
      gl.useProgram(this.edgeProgram);
      this.setClip(this.edgeProgram);
      gl.uniformMatrix4fv(gl.getUniformLocation(this.edgeProgram, "viewProj"), false, vp);
      gl.uniform2f(gl.getUniformLocation(this.edgeProgram, "size"), this.canvas.width / 2, this.canvas.height / 2);
      gl.uniform1f(gl.getUniformLocation(this.edgeProgram, "width"), 1.4 * dpr);
      const tint = dark ? [0.82, 0.85, 0.9] : [0.12, 0.13, 0.16];
      gl.uniform3f(gl.getUniformLocation(this.edgeProgram, "tint"), tint[0], tint[1], tint[2]);
      gl.bindVertexArray(this.edges.vao);
      gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, this.edges.count);
    }
    if (this.sketchEdges && this.sketchEdges.count > 0) {
      const dpr = window.devicePixelRatio || 1;
      gl.disable(gl.DEPTH_TEST);
      gl.useProgram(this.edgeProgram);
      this.setClip(this.edgeProgram, true); // a sketch is never cut
      gl.uniformMatrix4fv(gl.getUniformLocation(this.edgeProgram, "viewProj"), false, vp);
      gl.uniform2f(gl.getUniformLocation(this.edgeProgram, "size"), this.canvas.width / 2, this.canvas.height / 2);
      gl.uniform1f(gl.getUniformLocation(this.edgeProgram, "width"), 2.0 * dpr);
      gl.uniform3f(gl.getUniformLocation(this.edgeProgram, "tint"), 0.18, 0.44, 0.9);
      gl.bindVertexArray(this.sketchEdges.vao);
      gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, this.sketchEdges.count);
      gl.enable(gl.DEPTH_TEST);
    }
    if (this.sketchMarks && this.sketchMarks.count > 0) {
      const dpr = window.devicePixelRatio || 1;
      gl.disable(gl.DEPTH_TEST);
      gl.useProgram(this.edgeProgram);
      this.setClip(this.edgeProgram, true); // a sketch is never cut
      gl.uniformMatrix4fv(gl.getUniformLocation(this.edgeProgram, "viewProj"), false, vp);
      gl.uniform2f(gl.getUniformLocation(this.edgeProgram, "size"), this.canvas.width / 2, this.canvas.height / 2);
      gl.uniform1f(gl.getUniformLocation(this.edgeProgram, "width"), 2.6 * dpr);
      gl.uniform3f(gl.getUniformLocation(this.edgeProgram, "tint"), 0.95, 0.55, 0.15);
      gl.bindVertexArray(this.sketchMarks.vao);
      gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, this.sketchMarks.count);
      gl.enable(gl.DEPTH_TEST);
    }
    if (this.measureDots && this.measureLine) {
      const dpr = window.devicePixelRatio || 1;
      gl.disable(gl.DEPTH_TEST);
      gl.useProgram(this.edgeProgram);
      this.setClip(this.edgeProgram, true);
      gl.uniformMatrix4fv(gl.getUniformLocation(this.edgeProgram, "viewProj"), false, vp);
      gl.uniform2f(gl.getUniformLocation(this.edgeProgram, "size"), this.canvas.width / 2, this.canvas.height / 2);
      gl.uniform3f(gl.getUniformLocation(this.edgeProgram, "tint"), 0.2, 0.78, 0.45);
      for (const [part, width] of /** @type {[{ vao: WebGLVertexArrayObject, count: number }, number][]} */ ([[this.measureLine, 2], [this.measureDots, 8]])) {
        if (part.count > 0) {
          gl.uniform1f(gl.getUniformLocation(this.edgeProgram, "width"), width * dpr);
          gl.bindVertexArray(part.vao);
          gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, part.count);
        }
      }
      gl.enable(gl.DEPTH_TEST);
    }
    gl.bindVertexArray(null);
  }

  /**
   * The model-space point under a point of the canvas on the sketch's
   * plane, in sketch coordinates.
   * @param {number} px @param {number} py
   * @returns {[number, number] | null}
   */
  onSketch(px, py) {
    const s = this.sketch;
    if (!s) {
      return null;
    }
    const { x, y, z } = this.basis();
    const w = this.canvas.clientWidth || 1;
    const h = this.canvas.clientHeight || 1;
    const per = (2 * this.scale) / h;
    const ox = (px - w / 2) * per;
    const oy = (h / 2 - py) * per;
    const p0 = /** @type {V3} */ ([0, 1, 2].map((k) => this.target[k] + x[k] * ox + y[k] * oy));
    const n = unit(s.normal);
    const along = dot(z, n);
    if (Math.abs(along) < 1e-9) {
      return null;
    }
    const t = dot(/** @type {V3} */ ([0, 1, 2].map((k) => s.origin[k] - p0[k])), n) / along;
    const q = [0, 1, 2].map((k) => p0[k] + z[k] * t - s.origin[k]);
    const sx = unit(s.x_axis);
    const sy = cross(n, sx);
    return [dot(/** @type {V3} */ (q), sx), dot(/** @type {V3} */ (q), sy)];
  }

  /**
   * Where sketch coordinates appear on the canvas, in CSS pixels.
   * @param {[number, number]} p @returns {[number, number]}
   */
  sketchToCanvas(p) {
    const vp = this.viewProj();
    const q = this.sketchPoint(p);
    const cx = vp[0] * q[0] + vp[4] * q[1] + vp[8] * q[2] + vp[12];
    const cy = vp[1] * q[0] + vp[5] * q[1] + vp[9] * q[2] + vp[13];
    return [((cx + 1) / 2) * this.canvas.clientWidth, ((1 - cy) / 2) * this.canvas.clientHeight];
  }

  /**
   * The sketch point nearest a point of the canvas, within a few pixels:
   * any point, or only movable ones.
   * @param {number} px @param {number} py @param {boolean} [movable]
   */
  sketchPointAt(px, py, movable = true) {
    const s = this.sketch;
    if (!s) {
      return null;
    }
    let best = null;
    let bestD = 10;
    for (const id of movable ? s.movable : Object.keys(s.points)) {
      const p = s.points[id];
      if (!p) {
        continue;
      }
      const [sx, sy] = this.sketchToCanvas(p);
      const d = Math.hypot(sx - px, sy - py);
      if (d < bestD) {
        bestD = d;
        best = id;
      }
    }
    return best;
  }

  /**
   * What of the sketch lies under a point of the canvas: a point within
   * ten pixels, else a curve within six.
   * @param {number} px @param {number} py @returns {SketchHit}
   */
  sketchHit(px, py) {
    const s = this.sketch;
    if (!s) {
      return { point: null, curve: null };
    }
    const point = this.sketchPointAt(px, py, false);
    if (point) {
      return { point, curve: null };
    }
    let curve = null;
    let bestD = 6;
    for (const c of s.curves) {
      const line = this.curvePolyline(c);
      if (!line) {
        continue;
      }
      const pts = line.map((p) => this.sketchToCanvas(p));
      for (let i = 1; i < pts.length; i++) {
        const [ax, ay] = pts[i - 1];
        const [bx, by] = pts[i];
        const dx = bx - ax;
        const dy = by - ay;
        const len2 = dx * dx + dy * dy || 1;
        const t = Math.max(0, Math.min(1, ((px - ax) * dx + (py - ay) * dy) / len2));
        const d = Math.hypot(px - ax - t * dx, py - ay - t * dy);
        if (d < bestD) {
          bestD = d;
          curve = c.id;
        }
      }
    }
    return { point: null, curve };
  }

  /**
   * The index of the face under a point of the canvas, in CSS pixels, or
   * -1 for none.
   * @param {number} px
   * @param {number} py
   */
  pick(px, py) {
    if (!this.faces) {
      return -1;
    }
    const gl = this.gl;
    const w = this.canvas.width;
    const h = this.canvas.height;
    if (!this.pickTarget || this.pickTarget.w !== w || this.pickTarget.h !== h) {
      if (this.pickTarget) {
        gl.deleteFramebuffer(this.pickTarget.fb);
        gl.deleteRenderbuffer(this.pickTarget.color);
        gl.deleteRenderbuffer(this.pickTarget.depth);
      }
      const fb = /** @type {WebGLFramebuffer} */ (gl.createFramebuffer());
      const color = /** @type {WebGLRenderbuffer} */ (gl.createRenderbuffer());
      const depth = /** @type {WebGLRenderbuffer} */ (gl.createRenderbuffer());
      gl.bindRenderbuffer(gl.RENDERBUFFER, color);
      gl.renderbufferStorage(gl.RENDERBUFFER, gl.RGBA8, w, h);
      gl.bindRenderbuffer(gl.RENDERBUFFER, depth);
      gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT24, w, h);
      gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
      gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.RENDERBUFFER, color);
      gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, depth);
      this.pickTarget = { fb, color, depth, w, h };
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.pickTarget.fb);
    gl.viewport(0, 0, w, h);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.enable(gl.DEPTH_TEST);
    gl.useProgram(this.pickProgram);
    this.setClip(this.pickProgram);
    gl.uniformMatrix4fv(gl.getUniformLocation(this.pickProgram, "viewProj"), false, this.viewProj());
    gl.uniformMatrix3fv(gl.getUniformLocation(this.pickProgram, "rotation"), false, this.rotation());
    gl.bindVertexArray(this.faces.vao);
    gl.drawElements(gl.TRIANGLES, this.faces.count, gl.UNSIGNED_INT, 0);
    gl.bindVertexArray(null);
    const dpr = window.devicePixelRatio || 1;
    const x = Math.min(w - 1, Math.max(0, Math.round(px * dpr)));
    const y = Math.min(h - 1, Math.max(0, Math.round(h - 1 - py * dpr)));
    const pixel = new Uint8Array(4);
    gl.readPixels(x, y, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    return pixel[0] + pixel[1] * 256 + pixel[2] * 65536 - 1;
  }

  // ---- Input --------------------------------------------------------------

  listen() {
    const c = this.canvas;
    /** @type {{ x: number, y: number, pan: boolean } | null} */
    let drag = null;
    /** @type {string | null} */
    let dragging = null;
    /** Where the pointer went down and whether it has moved since.
     * @type {{ x: number, y: number, moved: boolean } | null} */
    let press = null;
    c.addEventListener("pointerdown", (e) => {
      // A hand on the camera ends its flight where it is.
      this.flight = null;
      c.setPointerCapture(e.pointerId);
      const rect = c.getBoundingClientRect();
      press = e.button === 0 ? { x: e.clientX, y: e.clientY, moved: false } : null;
      if (this.sketch && this.dragPoints && e.button === 0 && !e.shiftKey) {
        dragging = this.sketchPointAt(e.clientX - rect.left, e.clientY - rect.top);
        if (dragging) {
          return;
        }
      }
      drag = { x: e.clientX, y: e.clientY, pan: e.shiftKey || e.button === 2 || e.button === 1 };
    });
    c.addEventListener("pointerup", (e) => {
      const wasDragged = dragging !== null && press !== null && press.moved;
      if (wasDragged && this.sketch && this.onMove && dragging) {
        const p = this.sketch.points[dragging];
        this.onMove(dragging, p[0], p[1]);
      } else if (press && !press.moved && this.sketch && this.onSketchClick) {
        // A click, not a drag: the sketcher's.
        const rect = c.getBoundingClientRect();
        const px = e.clientX - rect.left;
        const py = e.clientY - rect.top;
        const p = this.onSketch(px, py);
        if (p) {
          this.onSketchClick(p, this.sketchHit(px, py), e.shiftKey);
        }
      } else if (press && !press.moved && !this.sketch && this.onMeasure) {
        const rect = c.getBoundingClientRect();
        const q = this.pointAt(e.clientX - rect.left, e.clientY - rect.top);
        if (q) {
          this.onMeasure(q);
        }
      } else if (press && !press.moved && !this.sketch && this.onFaceClick) {
        const rect = c.getBoundingClientRect();
        const n = this.faceNames[this.pick(e.clientX - rect.left, e.clientY - rect.top)];
        this.onFaceClick({ face: n ? n.face : null, body: n ? n.body : null });
      }
      dragging = null;
      drag = null;
      press = null;
    });
    c.addEventListener("contextmenu", (e) => e.preventDefault());
    c.addEventListener("pointermove", (e) => {
      if (press && Math.hypot(e.clientX - press.x, e.clientY - press.y) > 4) {
        press.moved = true;
      }
      if (this.sketch && this.onSketchHover && !drag && !dragging) {
        const rect = c.getBoundingClientRect();
        const px = e.clientX - rect.left;
        const py = e.clientY - rect.top;
        const p = this.onSketch(px, py);
        if (p) {
          this.onSketchHover(p, this.sketchHit(px, py));
        }
      }
      if (dragging && this.sketch) {
        if (press && !press.moved) {
          return;
        }
        const rect = c.getBoundingClientRect();
        const p = this.onSketch(e.clientX - rect.left, e.clientY - rect.top);
        if (p) {
          this.sketch.points[dragging] = p;
          this.uploadSketch();
          this.draw();
        }
        return;
      }
      if (drag) {
        const dx = e.clientX - drag.x;
        const dy = e.clientY - drag.y;
        drag.x = e.clientX;
        drag.y = e.clientY;
        if (drag.pan) {
          this.pan(dx, dy);
        } else {
          this.orbit(dx, dy);
        }
        this.draw();
        return;
      }
      const rect = c.getBoundingClientRect();
      const id = this.pick(e.clientX - rect.left, e.clientY - rect.top);
      if (id !== this.hovered) {
        this.hovered = id;
        const n = this.faceNames[id];
        this.onHover({ face: n ? n.face : null, body: n ? n.body : null });
        this.draw();
      }
    });
    c.addEventListener("pointerleave", () => {
      if (this.hovered !== -1) {
        this.hovered = -1;
        this.onHover({ face: null, body: null });
        this.draw();
      }
    });
    c.addEventListener(
      "wheel",
      (e) => {
        e.preventDefault();
        this.flight = null;
        const rect = c.getBoundingClientRect();
        // Pinching arrives as a wheel with the control key.
        const amount = e.ctrlKey ? e.deltaY * 0.01 : e.deltaY * 0.0015;
        this.zoom(Math.exp(amount), e.clientX - rect.left, e.clientY - rect.top);
        this.draw();
      },
      { passive: false },
    );
  }

  /** Turntable orbit: about the model's Z axis, then about the camera's right.
   * @param {number} dx @param {number} dy */
  orbit(dx, dy) {
    const k = 0.008;
    this.eye = rotate(this.eye, [0, 0, 1], -dx * k);
    this.up = rotate(this.up, [0, 0, 1], -dx * k);
    const { x } = this.basis();
    this.eye = rotate(this.eye, x, -dy * k);
    this.up = rotate(this.up, x, -dy * k);
  }

  /** @param {number} dx @param {number} dy */
  pan(dx, dy) {
    const { x, y } = this.basis();
    const perPixel = (2 * this.scale) / (this.canvas.clientHeight || 1);
    this.target = /** @type {V3} */ (this.target.map((t, k) => t - (x[k] * dx - y[k] * dy) * perPixel));
  }

  /** Zooms by `factor`, keeping the point under the cursor still.
   * @param {number} factor @param {number} px @param {number} py */
  zoom(factor, px, py) {
    const { x, y } = this.basis();
    const w = this.canvas.clientWidth || 1;
    const h = this.canvas.clientHeight || 1;
    const before = (2 * this.scale) / h;
    this.scale = Math.min(this.radius * 50, Math.max(this.radius * 1e-4, this.scale * factor));
    const after = (2 * this.scale) / h;
    const ox = px - w / 2;
    const oy = h / 2 - py;
    const d = before - after;
    this.target = /** @type {V3} */ (this.target.map((t, k) => t + (x[k] * ox + y[k] * oy) * d));
  }

  /** A PNG of the current frame, as a data URL. */
  snapshot() {
    // As it will be once everything has come to rest.
    this.land();
    this.stepLevels(Infinity);
    this.render();
    return this.canvas.toDataURL("image/png");
  }
}
