//! A picture of a model: its meshes drawn from above a corner, shaded, with
//! dark lines where faces turn or end, as a PNG.
//!
//! This is what an assistant building a part through the connector is
//! shown, so that it, and the person it works for, can see the result
//! without opening anything. It is drawn in software, the same on every
//! platform, at twice the size and averaged down so edges are smooth.
//!
//! The PNG is written here too (PNG specification, second edition): one
//! IDAT chunk of DEFLATE data (RFC 1951) with the fixed Huffman codes and
//! matches found through a hash of three bytes, which suits flat-shaded
//! pictures well.

use mogambo_math::{Point3, Vec3, scalar};
use mogambo_modeling::Mesh;

use crate::zip::crc32;

const BACKGROUND: [f64; 3] = [0.96, 0.97, 0.98];
const SURFACE: [f64; 3] = [0.62, 0.70, 0.80];
const LINE: [f64; 3] = [0.13, 0.16, 0.21];

/// Draws `meshes` into a PNG `width` by `height` pixels, seen from above
/// the corner at +x, −y, +z, fitted to the picture.
pub fn to_png(meshes: &[&Mesh], width: usize, height: usize) -> Vec<u8> {
    let (w, h) = (2 * width, 2 * height);
    // Towards the eye, to the right and up, in the picture.
    let eye = unit(Vec3::new(1.0, -1.0, 0.8));
    let right = unit(Vec3::Z.cross(eye));
    let up = eye.cross(right);
    let light = unit(Vec3::new(0.35, -0.45, 0.82));
    let flat = |p: Point3| {
        let v = p.to_vec();
        [v.dot(right), v.dot(up), v.dot(eye)]
    };
    // The picture's frame: the model's extent, with a margin.
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for m in meshes {
        for &p in &m.positions {
            let q = flat(p);
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
    }
    let mut depth = vec![f64::NEG_INFINITY; w * h];
    let mut normal = vec![Vec3::ZERO; w * h];
    if lo[0].is_finite() {
        let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9);
        let scale =
            0.86 * (w as f64 / (hi[0] - lo[0]).max(1e-9)).min(h as f64 / (hi[1] - lo[1]).max(1e-9));
        let (cx, cy) = (0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1]));
        let screen = |q: [f64; 3]| {
            [
                0.5 * w as f64 + (q[0] - cx) * scale,
                0.5 * h as f64 - (q[1] - cy) * scale,
                q[2],
            ]
        };
        for m in meshes {
            for t in &m.triangles {
                let p = t.map(|i| m.positions[i as usize]);
                let n = (p[1] - p[0]).cross(p[2] - p[0]);
                let Some(n) = n.normalized() else { continue };
                // Seen from behind, a face still shows: closed solids
                // never do, and open ones should not vanish.
                let n = if n.dot(eye) < 0.0 { -n } else { n };
                let s = p.map(|q| screen(flat(q)));
                let area = (s[1][0] - s[0][0]) * (s[2][1] - s[0][1])
                    - (s[1][1] - s[0][1]) * (s[2][0] - s[0][0]);
                if area == 0.0 {
                    continue;
                }
                let x0 = s
                    .iter()
                    .fold(f64::INFINITY, |a, q| a.min(q[0]))
                    .floor()
                    .max(0.0) as usize;
                let x1 = (s.iter().fold(0.0f64, |a, q| a.max(q[0])).ceil() as usize).min(w - 1);
                let y0 = s
                    .iter()
                    .fold(f64::INFINITY, |a, q| a.min(q[1]))
                    .floor()
                    .max(0.0) as usize;
                let y1 = (s.iter().fold(0.0f64, |a, q| a.max(q[1])).ceil() as usize).min(h - 1);
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                        let edge = |a: [f64; 3], b: [f64; 3]| {
                            (b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0])
                        };
                        let (b0, b1, b2) = (
                            edge(s[1], s[2]) / area,
                            edge(s[2], s[0]) / area,
                            edge(s[0], s[1]) / area,
                        );
                        if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                            continue;
                        }
                        let z = b0 * s[0][2] + b1 * s[1][2] + b2 * s[2][2];
                        if z > depth[y * w + x] {
                            depth[y * w + x] = z;
                            normal[y * w + x] = n;
                        }
                    }
                }
            }
        }
        // Lines where the surface ends, turns sharply or steps in depth.
        let step = 0.02 * span.max(hi[2] - lo[2]);
        let differs = |a: usize, b: usize| {
            let (fa, fb) = (depth[a].is_finite(), depth[b].is_finite());
            fa != fb
                || (fa && (normal[a].dot(normal[b]) < 0.92 || (depth[a] - depth[b]).abs() > step))
        };
        let mut line = vec![false; w * h];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if (x + 1 < w && differs(i, i + 1)) || (y + 1 < h && differs(i, i + w)) {
                    line[i] = true;
                    if x + 1 < w {
                        line[i + 1] = true;
                    }
                    if y + 1 < h {
                        line[i + w] = true;
                    }
                }
            }
        }
        return encode(width, height, &|x, y| {
            let mut sum = [0.0; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let i = (2 * y + dy) * w + 2 * x + dx;
                let c = if line[i] {
                    LINE
                } else if depth[i].is_finite() {
                    let lit = 0.42 + 0.58 * normal[i].dot(light).max(0.0);
                    SURFACE.map(|c| c * lit)
                } else {
                    BACKGROUND
                };
                for k in 0..3 {
                    sum[k] += 0.25 * c[k];
                }
            }
            sum
        });
    }
    encode(width, height, &|_, _| BACKGROUND)
}

fn unit(v: Vec3) -> Vec3 {
    v * (1.0 / scalar::sqrt(v.dot(v)))
}

/// A PNG of `width` by `height` pixels coloured by `pixel`, each channel
/// from 0 to 1.
fn encode(width: usize, height: usize, pixel: &dyn Fn(usize, usize) -> [f64; 3]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(height * (1 + 3 * width));
    for y in 0..height {
        raw.push(0); // no filter
        for x in 0..width {
            for c in pixel(x, y) {
                raw.push((c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            }
        }
    }
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&(width as u32).to_be_bytes());
    header.extend_from_slice(&(height as u32).to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]); // 8 bits, RGB
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    for (kind, data) in [
        (b"IHDR", header),
        (b"IDAT", zlib(&raw)),
        (b"IEND", Vec::new()),
    ] {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(&data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    }
    out
}

/// `data` as a zlib stream (RFC 1950) of one DEFLATE block.
fn zlib(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    out.extend(deflate(data));
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    out.extend_from_slice(&((b << 16) | a).to_be_bytes());
    out
}

/// Bits, least significant first, as DEFLATE packs them.
struct Bits {
    out: Vec<u8>,
    hold: u32,
    count: u32,
}

impl Bits {
    fn put(&mut self, value: u32, bits: u32) {
        self.hold |= value << self.count;
        self.count += bits;
        while self.count >= 8 {
            self.out.push(self.hold as u8);
            self.hold >>= 8;
            self.count -= 8;
        }
    }

    /// A Huffman code, which goes most significant bit first.
    fn code(&mut self, code: u32, bits: u32) {
        let mut r = 0;
        for k in 0..bits {
            r |= ((code >> k) & 1) << (bits - 1 - k);
        }
        self.put(r, bits);
    }

    /// A literal or length symbol in the fixed code.
    fn symbol(&mut self, s: u32) {
        match s {
            0..=143 => self.code(0x30 + s, 8),
            144..=255 => self.code(0x190 + s - 144, 9),
            256..=279 => self.code(s - 256, 7),
            _ => self.code(0xc0 + s - 280, 8),
        }
    }
}

const LENGTHS: [(u32, u32); 29] = [
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 1),
    (13, 1),
    (15, 1),
    (17, 1),
    (19, 2),
    (23, 2),
    (27, 2),
    (31, 2),
    (35, 3),
    (43, 3),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 4),
    (115, 4),
    (131, 5),
    (163, 5),
    (195, 5),
    (227, 5),
    (258, 0),
];
const DISTANCES: [(u32, u32); 30] = [
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 1),
    (7, 1),
    (9, 2),
    (13, 2),
    (17, 3),
    (25, 3),
    (33, 4),
    (49, 4),
    (65, 5),
    (97, 5),
    (129, 6),
    (193, 6),
    (257, 7),
    (385, 7),
    (513, 8),
    (769, 8),
    (1025, 9),
    (1537, 9),
    (2049, 10),
    (3073, 10),
    (4097, 11),
    (6145, 11),
    (8193, 12),
    (12289, 12),
    (16385, 13),
    (24577, 13),
];

/// `data` as one final DEFLATE block with the fixed Huffman codes.
fn deflate(data: &[u8]) -> Vec<u8> {
    const WINDOW: usize = 32768;
    const HASH: usize = 1 << 15;
    let mut bits = Bits {
        out: Vec::with_capacity(data.len() / 8 + 16),
        hold: 0,
        count: 0,
    };
    bits.put(1, 1); // the last block
    bits.put(1, 2); // fixed codes
    let key = |i: usize| {
        ((usize::from(data[i]) << 10) ^ (usize::from(data[i + 1]) << 5) ^ usize::from(data[i + 2]))
            & (HASH - 1)
    };
    let mut head = vec![usize::MAX; HASH];
    let mut prev = vec![usize::MAX; data.len()];
    let mut i = 0;
    while i < data.len() {
        let mut best = (0usize, 0usize);
        if i + 3 <= data.len() {
            let k = key(i);
            let mut at = head[k];
            let mut tries = 0;
            while at != usize::MAX && i - at <= WINDOW && tries < 24 {
                let limit = (data.len() - i).min(258);
                let mut n = 0;
                while n < limit && data[at + n] == data[i + n] {
                    n += 1;
                }
                if n > best.0 {
                    best = (n, i - at);
                    if n == limit {
                        break;
                    }
                }
                at = prev[at];
                tries += 1;
            }
        }
        let advance = if best.0 >= 3 {
            let (len, dist) = (best.0 as u32, best.1 as u32);
            let l = LENGTHS
                .iter()
                .rposition(|&(base, _)| base <= len)
                .expect("a length code");
            bits.symbol(257 + l as u32);
            bits.put(len - LENGTHS[l].0, LENGTHS[l].1);
            let d = DISTANCES
                .iter()
                .rposition(|&(base, _)| base <= dist)
                .expect("a distance code");
            bits.code(d as u32, 5);
            bits.put(dist - DISTANCES[d].0, DISTANCES[d].1);
            best.0
        } else {
            bits.symbol(u32::from(data[i]));
            1
        };
        let end = (i + advance).min(data.len().saturating_sub(2));
        for (j, slot) in prev.iter_mut().enumerate().take(end).skip(i) {
            let k = key(j);
            *slot = head[k];
            head[k] = j;
        }
        i += advance;
    }
    bits.symbol(256);
    if bits.count > 0 {
        bits.put(0, 8 - bits.count);
    }
    bits.out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a DEFLATE stream of one fixed-code block back, to check the
    /// writer against the format rather than against itself.
    fn inflate(data: &[u8]) -> Vec<u8> {
        let mut pos = 0usize;
        let mut bit = |n: u32| {
            let mut v = 0u32;
            for k in 0..n {
                v |= u32::from((data[pos / 8] >> (pos % 8)) & 1) << k;
                pos += 1;
            }
            v
        };
        assert_eq!(bit(1), 1);
        assert_eq!(bit(2), 1);
        let mut out: Vec<u8> = Vec::new();
        loop {
            // Fixed codes, read a bit at a time, most significant first.
            let mut code = 0u32;
            for _ in 0..7 {
                code = (code << 1) | bit(1);
            }
            let symbol = if code <= 0x17 {
                256 + code
            } else {
                code = (code << 1) | bit(1);
                if (0x30..=0xbf).contains(&code) {
                    code - 0x30
                } else if (0xc0..=0xc7).contains(&code) {
                    280 + code - 0xc0
                } else {
                    code = (code << 1) | bit(1);
                    144 + code - 0x190
                }
            };
            match symbol {
                256 => return out,
                s if s < 256 => out.push(s as u8),
                s => {
                    let (base, extra) = LENGTHS[(s - 257) as usize];
                    let len = base + bit(extra);
                    let mut d = 0u32;
                    for _ in 0..5 {
                        d = (d << 1) | bit(1);
                    }
                    let (base, extra) = DISTANCES[d as usize];
                    let dist = (base + bit(extra)) as usize;
                    for _ in 0..len {
                        out.push(out[out.len() - dist]);
                    }
                }
            }
        }
    }

    #[test]
    fn deflate_reads_back_and_shrinks_flat_data() {
        let mut data = Vec::new();
        for k in 0..20_000u32 {
            // Runs, repeats at a distance, and noise.
            data.push(match k % 700 {
                0..=399 => 200,
                400..=599 => (k % 7) as u8,
                _ => (k.wrapping_mul(2_654_435_761) >> 24) as u8,
            });
        }
        let packed = deflate(&data);
        assert_eq!(inflate(&packed), data);
        assert!(
            packed.len() < data.len() / 3,
            "{} of {}",
            packed.len(),
            data.len()
        );
        assert_eq!(inflate(&deflate(&[])), Vec::<u8>::new());
        assert_eq!(inflate(&deflate(&[1, 2])), vec![1, 2]);
    }

    #[test]
    fn a_picture_is_a_png_of_the_size_asked() {
        let mesh = Mesh {
            positions: vec![
                Point3::new(0.0, 0.0, 0.0),
                Point3::new(10.0, 0.0, 0.0),
                Point3::new(0.0, 10.0, 0.0),
                Point3::new(0.0, 0.0, 10.0),
            ],
            triangles: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]],
        };
        let png = to_png(&[&mesh], 64, 48);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        assert_eq!(&png[16..24], &[0, 0, 0, 64, 0, 0, 0, 48]);
        // The same model gives the same bytes, and an empty one a blank.
        assert_eq!(png, to_png(&[&mesh], 64, 48));
        assert!(to_png(&[], 64, 48).len() < png.len());
    }
}
