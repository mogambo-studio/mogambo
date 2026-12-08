// @ts-check
// Reads the view format the engine writes with `export.view`; see
// crates/mogambo-exchange/src/view.rs for the layout.

/**
 * @typedef {{ name: string, vertices: Float32Array, indices: Uint32Array }} ViewFace
 *   `vertices` holds x y z nx ny nz per vertex.
 * @typedef {{ name: string, points: Float32Array }} ViewEdge
 * @typedef {{ name: string, faces: ViewFace[], edges: ViewEdge[] }} ViewBody
 * @typedef {{ bodies: ViewBody[], min: number[], max: number[] }} View
 */

const MAGIC = "MOGVIEW1";

/**
 * @param {ArrayBuffer} buffer
 * @returns {View}
 */
export function parseView(buffer) {
  const data = new DataView(buffer);
  const decoder = new TextDecoder();
  let at = 0;
  const magic = decoder.decode(new Uint8Array(buffer, 0, 8));
  if (magic !== MAGIC) {
    throw new Error("not a Mogambo view file");
  }
  at = 8;
  const u32 = () => {
    const v = data.getUint32(at, true);
    at += 4;
    return v;
  };
  const string = () => {
    const n = u32();
    const s = decoder.decode(new Uint8Array(buffer, at, n));
    at += n;
    return s;
  };
  /** @param {number} n */
  const floats = (n) => {
    const out = new Float32Array(n);
    for (let i = 0; i < n; i++) {
      out[i] = data.getFloat32(at, true);
      at += 4;
    }
    return out;
  };
  /** @param {number} n */
  const uints = (n) => {
    const out = new Uint32Array(n);
    for (let i = 0; i < n; i++) {
      out[i] = data.getUint32(at, true);
      at += 4;
    }
    return out;
  };

  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  /** @type {ViewBody[]} */
  const bodies = [];
  const bodyCount = u32();
  for (let b = 0; b < bodyCount; b++) {
    const name = string();
    /** @type {ViewFace[]} */
    const faces = [];
    const faceCount = u32();
    for (let f = 0; f < faceCount; f++) {
      const faceName = string();
      const vertices = floats(u32() * 6);
      for (let i = 0; i < vertices.length; i += 6) {
        for (let k = 0; k < 3; k++) {
          min[k] = Math.min(min[k], vertices[i + k]);
          max[k] = Math.max(max[k], vertices[i + k]);
        }
      }
      const indices = uints(u32() * 3);
      faces.push({ name: faceName, vertices, indices });
    }
    /** @type {ViewEdge[]} */
    const edges = [];
    const edgeCount = u32();
    for (let e = 0; e < edgeCount; e++) {
      const edgeName = string();
      const points = floats(u32() * 3);
      edges.push({ name: edgeName, points });
    }
    bodies.push({ name, faces, edges });
  }
  return { bodies, min, max };
}
