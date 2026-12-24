//! CPU render: path tracing with BVH, area lights, metal, glass and diffuse.
//!
//! The score counts rays per second. The cost per ray is almost the same in any part of the image, so the result
//! doesn't depend on how many passes fit in the time.

use std::arch::x86_64::*;
use std::f32::consts::PI;
use std::ops::{Add, Mul, Neg, Sub};

pub const WIDTH: usize = 960;
pub const HEIGHT: usize = 540;
pub const TILE: usize = 30;
const EPS: f32 = 1e-3;
const MAX_BOUNCES: u32 = 7;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V(f32, f32, f32);

impl Add for V {
    type Output = V;
    #[inline(always)]
    fn add(self, o: V) -> V {
        V(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
}
impl Sub for V {
    type Output = V;
    #[inline(always)]
    fn sub(self, o: V) -> V {
        V(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
}
impl Mul<f32> for V {
    type Output = V;
    #[inline(always)]
    fn mul(self, k: f32) -> V {
        V(self.0 * k, self.1 * k, self.2 * k)
    }
}
impl Mul for V {
    type Output = V;
    #[inline(always)]
    fn mul(self, o: V) -> V {
        V(self.0 * o.0, self.1 * o.1, self.2 * o.2)
    }
}
impl Neg for V {
    type Output = V;
    #[inline(always)]
    fn neg(self) -> V {
        V(-self.0, -self.1, -self.2)
    }
}

impl V {
    #[inline(always)]
    fn dot(self, o: V) -> f32 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    #[inline(always)]
    fn cross(self, o: V) -> V {
        V(self.1 * o.2 - self.2 * o.1, self.2 * o.0 - self.0 * o.2, self.0 * o.1 - self.1 * o.0)
    }
    #[inline(always)]
    fn norm(self) -> V {
        self * (1.0 / self.dot(self).sqrt())
    }
    fn min(self, o: V) -> V {
        V(self.0.min(o.0), self.1.min(o.1), self.2.min(o.2))
    }
    fn max(self, o: V) -> V {
        V(self.0.max(o.0), self.1.max(o.1), self.2.max(o.2))
    }
    fn axis(self, a: usize) -> f32 {
        [self.0, self.1, self.2][a]
    }
    #[inline(always)]
    fn reflect(self, n: V) -> V {
        self - n * (2.0 * self.dot(n))
    }
}

/// Small and fast generator (PCG), with one seed per pixel and pass.
struct Rng(u64);

impl Rng {
    fn new(pixel: u64, pass: u64) -> Self {
        let mut r =
            Self((pixel + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (pass + 1).wrapping_mul(0xD1B5_4A32_D192_ED03));
        r.next();
        r
    }
    #[inline(always)]
    fn next(&mut self) -> f32 {
        let s = self.0;
        self.0 = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let x = (((s >> 18) ^ s) >> 27) as u32;
        let x = x.rotate_right((s >> 59) as u32);
        (x >> 8) as f32 * (1.0 / 16_777_216.0)
    }
}

#[derive(Clone, Copy)]
enum Material {
    Diffuse(V),
    /// Color and roughness.
    Metal(V, f32),
    Glass,
    Light(V),
    /// Floor with a slight sheen.
    Floor,
}

#[derive(Clone, Copy)]
struct Tri {
    v0: V,
    e1: V,
    e2: V,
}

#[derive(Clone, Copy)]
struct Shade {
    n: [V; 3],
    material: u8,
}

#[repr(C, align(32))]
#[derive(Clone, Copy, Default)]
struct Node {
    min: [f32; 3],
    /// Leaf: first triangle. Inner node: left child (the right one is the next).
    first: u32,
    max: [f32; 3],
    /// Zero on inner nodes.
    count: u32,
}

struct Hit {
    t: f32,
    u: f32,
    v: f32,
    tri: u32,
}

pub struct Scene {
    tris: Vec<Tri>,
    shade: Vec<Shade>,
    nodes: Vec<Node>,
    materials: Vec<Material>,
    lights: Vec<Quad>,
}

#[derive(Clone, Copy)]
struct Quad {
    p: V,
    u: V,
    v: V,
    n: V,
    area: f32,
    emit: V,
}

#[derive(Default)]
struct Builder {
    tris: Vec<Tri>,
    shade: Vec<Shade>,
    materials: Vec<Material>,
}

impl Builder {
    fn material(&mut self, m: Material) -> u8 {
        self.materials.push(m);
        self.materials.len() as u8 - 1
    }

    fn tri(&mut self, p: [V; 3], n: [V; 3], material: u8) {
        self.tris.push(Tri { v0: p[0], e1: p[1] - p[0], e2: p[2] - p[0] });
        self.shade.push(Shade { n, material });
    }

    fn quad(&mut self, p: V, u: V, v: V, material: u8) {
        let n = u.cross(v).norm();
        self.tri([p, p + u, p + u + v], [n; 3], material);
        self.tri([p, p + u + v, p + v], [n; 3], material);
    }

    /// Parametric surface closed in both directions, with smooth normals.
    fn surface(&mut self, nu: usize, nv: usize, material: u8, f: impl Fn(f32, f32) -> (V, V)) {
        let grid: Vec<(V, V)> =
            (0..nu * nv).map(|i| f((i / nv) as f32 / nu as f32, (i % nv) as f32 / nv as f32)).collect();
        let at = |i: usize, j: usize| grid[(i % nu) * nv + j % nv];
        for i in 0..nu {
            for j in 0..nv {
                let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                self.tri([a.0, b.0, c.0], [a.1, b.1, c.1], material);
                self.tri([a.0, c.0, d.0], [a.1, c.1, d.1], material);
            }
        }
    }

    fn sphere(&mut self, c: V, r: f32, material: u8) {
        let (nu, nv) = (96, 48);
        let p = |i: usize, j: usize| {
            let (a, b) = (i as f32 / nu as f32 * 2.0 * PI, j as f32 / nv as f32 * PI);
            V(b.sin() * a.cos(), b.cos(), b.sin() * a.sin())
        };
        for i in 0..nu {
            for j in 0..nv {
                let q = [p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1)];
                let w = |n: V| c + n * r;
                if j > 0 {
                    self.tri([w(q[0]), w(q[1]), w(q[2])], [q[0], q[1], q[2]], material);
                }
                if j + 1 < nv {
                    self.tri([w(q[0]), w(q[2]), w(q[3])], [q[0], q[2], q[3]], material);
                }
            }
        }
    }
}

/// Torus knot: the curve (p, q) = (2, 3) followed by a tube with grooves.
fn knot(u: f32, v: f32, center: V, scale: f32) -> (V, V) {
    let curve = |t: f32| {
        let a = t * 2.0 * PI;
        let r = 1.0 + 0.42 * (3.0 * a).cos();
        V(r * (2.0 * a).cos(), 0.52 * (3.0 * a).sin(), r * (2.0 * a).sin())
    };
    let point = |u: f32, v: f32| {
        let (c, d) = (curve(u), curve(u + 1e-3));
        let t = (d - c).norm();
        let b = t.cross(V(0.0, 1.0, 0.0)).norm();
        let n = b.cross(t);
        let a = v * 2.0 * PI;
        let r = 0.235 + 0.018 * (a * 9.0 + u * 2.0 * PI * 10.0).sin().max(-0.35);
        c + n * (a.cos() * r) + b * (a.sin() * r)
    };
    let p = point(u, v);
    let (du, dv) = (point(u + 5e-4, v) - point(u - 5e-4, v), point(u, v + 5e-3) - point(u, v - 5e-3));
    (center + p * scale, dv.cross(du).norm())
}

impl Default for Scene {
    fn default() -> Self {
        let mut b = Builder::default();
        let floor = b.material(Material::Floor);
        let wall = b.material(Material::Diffuse(V(0.30, 0.31, 0.33)));
        let steel = b.material(Material::Metal(V(0.74, 0.755, 0.78), 0.24));
        let chrome = b.material(Material::Metal(V(0.86, 0.87, 0.89), 0.015));
        let glass = b.material(Material::Glass);
        let clay = b.material(Material::Diffuse(V(0.62, 0.62, 0.61)));
        let dark = b.material(Material::Diffuse(V(0.07, 0.074, 0.08)));

        b.quad(V(-30.0, 0.0, 30.0), V(60.0, 0.0, 0.0), V(0.0, 0.0, -60.0), floor);
        b.quad(V(-30.0, 0.0, -9.0), V(60.0, 0.0, 0.0), V(0.0, 30.0, 0.0), wall);
        b.surface(720, 72, steel, |u, v| knot(u, v, V(0.0, 1.72, -0.55), 1.5));
        b.sphere(V(-3.15, 0.86, 0.75), 0.86, chrome);
        b.sphere(V(3.1, 0.95, 0.65), 0.95, glass);
        b.sphere(V(1.42, 0.36, 2.0), 0.36, clay);
        b.sphere(V(-1.35, 0.3, 2.15), 0.3, dark);
        b.sphere(V(-0.35, 0.24, 2.6), 0.24, chrome);
        for i in 0..7 {
            let (x, h) = (-5.4 + i as f32 * 1.8, 1.0 + 0.55 * ((i * 5) % 4) as f32);
            let c = V(x - 0.36, 0.0, -5.4);
            b.quad(c, V(0.72, 0.0, 0.0), V(0.0, h, 0.0), clay);
            b.quad(c + V(0.72, 0.0, 0.0), V(0.0, 0.0, -0.72), V(0.0, h, 0.0), clay);
            b.quad(c + V(0.0, 0.0, -0.72), V(0.0, 0.0, 0.72), V(0.0, h, 0.0), clay);
            b.quad(c + V(0.0, h, 0.0), V(0.72, 0.0, 0.0), V(0.0, 0.0, -0.72), clay);
        }
        let mut lights = vec![];
        for (p, u, v, k) in [
            (V(-6.4, 6.0, 3.0), V(3.2, 1.9, 0.0), V(0.0, 0.0, -4.4), 11.5),
            (V(4.4, 5.6, 5.0), V(0.0, 0.0, -3.4), V(1.9, -2.2, 0.0), 6.0),
            (V(-2.0, 7.2, -2.6), V(4.0, 0.0, 0.0), V(0.0, 0.0, -1.2), 9.0),
        ] {
            let n = u.cross(v);
            // The light shines on its bottom side.
            let (u, v, n) = if n.1 > 0.0 { (v, u, -n) } else { (u, v, n) };
            let emit = V(1.0, 0.985, 0.96) * k;
            let m = b.material(Material::Light(emit));
            b.quad(p, u, v, m);
            let area = n.dot(n).sqrt();
            lights.push(Quad { p, u, v, n: n.norm(), area, emit });
        }
        let (tris, shade, nodes) = build(b.tris, b.shade);
        Self { tris, shade, nodes, materials: b.materials, lights }
    }
}

/// Splits the triangles into a tree with the surface area heuristic, in 16 bins per axis.
fn build(tris: Vec<Tri>, shade: Vec<Shade>) -> (Vec<Tri>, Vec<Shade>, Vec<Node>) {
    const BINS: usize = 16;
    #[derive(Clone, Copy)]
    struct Box3 {
        lo: V,
        hi: V,
    }
    let empty = Box3 { lo: V(1e30, 1e30, 1e30), hi: V(-1e30, -1e30, -1e30) };
    let join = |a: Box3, b: Box3| Box3 { lo: a.lo.min(b.lo), hi: a.hi.max(b.hi) };
    let area = |b: Box3| {
        let d = b.hi - b.lo;
        if d.0 < 0.0 {
            0.0
        } else {
            d.0 * d.1 + d.1 * d.2 + d.2 * d.0
        }
    };
    let boxes: Vec<Box3> = tris
        .iter()
        .map(|t| {
            let (a, b, c) = (t.v0, t.v0 + t.e1, t.v0 + t.e2);
            Box3 { lo: a.min(b).min(c), hi: a.max(b).max(c) }
        })
        .collect();
    let center: Vec<V> = boxes.iter().map(|b| (b.lo + b.hi) * 0.5).collect();
    let mut order: Vec<u32> = (0..tris.len() as u32).collect();
    let mut nodes = vec![Node::default(); 1];
    let mut stack = vec![(0usize, 0usize, tris.len())];
    while let Some((node, from, to)) = stack.pop() {
        let all = order[from..to].iter().fold(empty, |b, &i| join(b, boxes[i as usize]));
        let mid = order[from..to].iter().fold(empty, |b, &i| {
            let c = center[i as usize];
            join(b, Box3 { lo: c, hi: c })
        });
        nodes[node] = Node {
            min: [all.lo.0, all.lo.1, all.lo.2],
            max: [all.hi.0, all.hi.1, all.hi.2],
            first: from as u32,
            count: (to - from) as u32,
        };
        if to - from <= 2 {
            continue;
        }
        let mut best = (area(all) * (to - from) as f32, 0, 0.0);
        for a in 0..3 {
            let (lo, hi) = (mid.lo.axis(a), mid.hi.axis(a));
            if hi - lo < 1e-6 {
                continue;
            }
            let mut bins = [(empty, 0usize); BINS];
            let k = BINS as f32 / (hi - lo);
            for &i in &order[from..to] {
                let n = (((center[i as usize].axis(a) - lo) * k) as usize).min(BINS - 1);
                bins[n] = (join(bins[n].0, boxes[i as usize]), bins[n].1 + 1);
            }
            for s in 1..BINS {
                let side = |r: &[(Box3, usize)]| r.iter().fold((empty, 0), |x, y| (join(x.0, y.0), x.1 + y.1));
                let (l, r) = (side(&bins[..s]), side(&bins[s..]));
                let cost = area(l.0) * l.1 as f32 + area(r.0) * r.1 as f32;
                if l.1 > 0 && r.1 > 0 && cost < best.0 {
                    best = (cost, a + 1, lo + s as f32 / k);
                }
            }
        }
        if best.1 == 0 {
            continue;
        }
        let (a, at) = (best.1 - 1, best.2);
        let part = &mut order[from..to];
        let mut m = 0;
        for i in 0..part.len() {
            if center[part[i] as usize].axis(a) < at {
                part.swap(i, m);
                m += 1;
            }
        }
        if m == 0 || m == part.len() {
            continue;
        }
        let left = nodes.len();
        nodes.extend([Node::default(); 2]);
        nodes[node].first = left as u32;
        nodes[node].count = 0;
        stack.push((left, from, from + m));
        stack.push((left + 1, from + m, to));
    }
    let pick = |i: &u32| *i as usize;
    (order.iter().map(|i| tris[pick(i)]).collect(), order.iter().map(|i| shade[pick(i)]).collect(), nodes)
}

struct Ray {
    o: V,
    d: V,
}

impl Scene {
    /// Closest triangle before `far`. With `any`, stops at the first one it finds (shadow).
    fn trace(&self, r: &Ray, far: f32, any: bool) -> Option<Hit> {
        let mut hit = Hit { t: far, u: 0.0, v: 0.0, tri: u32::MAX };
        // SAFETY: SSE2 exists on every 64-bit CPU; the nodes have 32 aligned bytes.
        unsafe {
            let o = _mm_set_ps(0.0, r.o.2, r.o.1, r.o.0);
            let inv = _mm_set_ps(0.0, 1.0 / r.d.2, 1.0 / r.d.1, 1.0 / r.d.0);
            let slab = |n: &Node, t: f32| -> f32 {
                let lo = _mm_mul_ps(_mm_sub_ps(_mm_loadu_ps(n.min.as_ptr()), o), inv);
                let hi = _mm_mul_ps(_mm_sub_ps(_mm_loadu_ps(n.max.as_ptr()), o), inv);
                let (a, b) = (_mm_min_ps(lo, hi), _mm_max_ps(lo, hi));
                let near = _mm_max_ss(_mm_max_ss(a, _mm_shuffle_ps(a, a, 1)), _mm_shuffle_ps(a, a, 2));
                let end = _mm_min_ss(_mm_min_ss(b, _mm_shuffle_ps(b, b, 1)), _mm_shuffle_ps(b, b, 2));
                let (near, end) = (_mm_cvtss_f32(near), _mm_cvtss_f32(end));
                if end >= near.max(0.0) && near < t {
                    near
                } else {
                    f32::INFINITY
                }
            };
            let mut stack = [0u32; 48];
            let mut top = 0;
            let mut at = 0usize;
            if slab(&self.nodes[0], far) == f32::INFINITY {
                return None;
            }
            loop {
                let n = self.nodes.get_unchecked(at);
                if n.count > 0 {
                    for i in n.first..n.first + n.count {
                        let t = self.tris.get_unchecked(i as usize);
                        let p = r.d.cross(t.e2);
                        let det = t.e1.dot(p);
                        if det.abs() < 1e-9 {
                            continue;
                        }
                        let k = 1.0 / det;
                        let s = r.o - t.v0;
                        let u = s.dot(p) * k;
                        if !(0.0..=1.0).contains(&u) {
                            continue;
                        }
                        let q = s.cross(t.e1);
                        let v = r.d.dot(q) * k;
                        if v < 0.0 || u + v > 1.0 {
                            continue;
                        }
                        let d = t.e2.dot(q) * k;
                        if d > EPS && d < hit.t {
                            hit = Hit { t: d, u, v, tri: i };
                            if any {
                                return Some(hit);
                            }
                        }
                    }
                } else {
                    let (l, r) = (n.first as usize, n.first as usize + 1);
                    let (a, b) = (slab(self.nodes.get_unchecked(l), hit.t), slab(self.nodes.get_unchecked(r), hit.t));
                    let (near, far_i, dn, df) = if a <= b { (l, r, a, b) } else { (r, l, b, a) };
                    if dn < f32::INFINITY {
                        if df < f32::INFINITY && top < stack.len() {
                            stack[top] = far_i as u32;
                            top += 1;
                        }
                        at = near;
                        continue;
                    }
                }
                if top == 0 {
                    break;
                }
                top -= 1;
                at = stack[top] as usize;
            }
        }
        (hit.tri != u32::MAX).then_some(hit)
    }

    /// Color of a light path. Adds to `rays` how many rays were traced.
    fn path(&self, mut ray: Ray, rng: &mut Rng, rays: &mut u64) -> V {
        let mut out = V::default();
        let mut gain = V(1.0, 1.0, 1.0);
        // Diffuse surfaces sample the lights directly; only reflections and refractions can "see" the lamp.
        let mut sees_light = true;
        let mut indirect = false;
        for bounce in 0..MAX_BOUNCES {
            *rays += 1;
            let Some(h) = self.trace(&ray, 1e30, false) else {
                return out + gain * sky(ray.d);
            };
            let s = &self.shade[h.tri as usize];
            let p = ray.o + ray.d * h.t;
            let mut n = (s.n[0] * (1.0 - h.u - h.v) + s.n[1] * h.u + s.n[2] * h.v).norm();
            let into = ray.d.dot(n) < 0.0;
            let mat = self.materials[s.material as usize];
            if let Material::Light(e) = mat {
                // Light that arrives by reflection after a diffuse point becomes strong noise: it goes in well
                // attenuated.
                let e = if indirect { e * (1.4 / e.0) } else { e };
                return if sees_light && into { out + gain * e } else { out };
            }
            if !into {
                n = -n;
            }
            let diffuse = |c: V, rng: &mut Rng, out: &mut V, rays: &mut u64| {
                for l in &self.lights {
                    let q = l.p + l.u * rng.next() + l.v * rng.next();
                    let to = q - p;
                    let d2 = to.dot(to);
                    let d = d2.sqrt();
                    let w = to * (1.0 / d);
                    let (cs, cl) = (n.dot(w), -l.n.dot(w));
                    if cs > 0.0 && cl > 0.0 {
                        *rays += 1;
                        if self.trace(&Ray { o: p + n * EPS, d: w }, d - 2.0 * EPS, true).is_none() {
                            *out = *out + gain * c * l.emit * (cs * cl * l.area / (d2 * PI));
                        }
                    }
                }
            };
            match mat {
                Material::Diffuse(c) => {
                    diffuse(c, rng, &mut out, rays);
                    gain = gain * c;
                    ray = Ray { o: p + n * EPS, d: cosine(n, rng) };
                    (sees_light, indirect) = (false, true);
                }
                Material::Floor => {
                    let f = 0.035 + 0.965 * (1.0 + ray.d.dot(n)).clamp(0.0, 1.0).powi(5);
                    if rng.next() < f {
                        ray = Ray { o: p + n * EPS, d: glossy(ray.d.reflect(n), n, 0.07, rng) };
                        sees_light = true;
                    } else {
                        let c = V(0.115, 0.12, 0.13);
                        diffuse(c, rng, &mut out, rays);
                        gain = gain * c;
                        ray = Ray { o: p + n * EPS, d: cosine(n, rng) };
                        (sees_light, indirect) = (false, true);
                    }
                }
                Material::Metal(c, rough) => {
                    gain = gain * c;
                    ray = Ray { o: p + n * EPS, d: glossy(ray.d.reflect(n), n, rough, rng) };
                    sees_light = true;
                }
                Material::Glass => {
                    let eta = if into { 1.0 / 1.5 } else { 1.5 };
                    let c = -ray.d.dot(n);
                    let k = 1.0 - eta * eta * (1.0 - c * c);
                    let r0 = 0.04;
                    let cos = if into { c } else { k.max(0.0).sqrt() };
                    let f = r0 + (1.0 - r0) * (1.0 - cos).clamp(0.0, 1.0).powi(5);
                    ray = if k < 0.0 || rng.next() < f {
                        Ray { o: p + n * EPS, d: ray.d.reflect(n) }
                    } else {
                        Ray { o: p - n * EPS, d: (ray.d * eta + n * (eta * c - k.sqrt())).norm() }
                    };
                    sees_light = true;
                }
                Material::Light(_) => unreachable!(),
            }
            if bounce > 2 {
                let q = gain.0.max(gain.1).max(gain.2).min(0.95);
                if rng.next() > q {
                    return out;
                }
                gain = gain * (1.0 / q);
            }
        }
        out
    }

    /// Adds one sample per pixel to a block of the image. Returns how many rays were traced.
    pub fn tile(&self, tile: usize, pass: u32, sum: &mut [[f32; 3]]) -> u64 {
        let (tx, ty) = (tile % (WIDTH / TILE) * TILE, tile / (WIDTH / TILE) * TILE);
        let eye = V(0.0, 2.2, 9.2);
        let look = (V(0.0, 1.38, 0.0) - eye).norm();
        let right = look.cross(V(0.0, 1.0, 0.0)).norm();
        let up = right.cross(look);
        let zoom = 2.55;
        let mut rays = 0;
        for y in 0..TILE {
            for x in 0..TILE {
                let (px, py) = (tx + x, ty + y);
                let mut rng = Rng::new((py * WIDTH + px) as u64, pass as u64);
                let sx = (2.0 * (px as f32 + rng.next()) - WIDTH as f32) / HEIGHT as f32;
                let sy = (HEIGHT as f32 - 2.0 * (py as f32 + rng.next())) / HEIGHT as f32;
                let d = (right * sx + up * sy + look * zoom).norm();
                let c = self.path(Ray { o: eye, d }, &mut rng, &mut rays);
                let s = &mut sum[y * TILE + x];
                // Limits isolated highlights, which would show up as white dots.
                for (s, c) in s.iter_mut().zip([c.0, c.1, c.2]) {
                    *s += c.min(12.0);
                }
            }
        }
        rays
    }
}

/// Half-light of the studio: gets a little lighter towards the top, so that metals don't reflect only black.
fn sky(d: V) -> V {
    V(0.96, 0.98, 1.0) * (0.018 + 0.16 * d.1.max(0.0))
}

fn basis(n: V) -> (V, V) {
    let s = if n.2 >= 0.0 { 1.0 } else { -1.0 };
    let a = -1.0 / (s + n.2);
    let b = n.0 * n.1 * a;
    (V(1.0 + s * n.0 * n.0 * a, s * b, -s * n.0), V(b, s + n.1 * n.1 * a, -n.1))
}

fn cosine(n: V, rng: &mut Rng) -> V {
    let (r, a) = (rng.next().sqrt(), rng.next() * 2.0 * PI);
    let (x, y) = (r * a.cos(), r * a.sin());
    let (t, b) = basis(n);
    t * x + b * y + n * (1.0 - x * x - y * y).max(0.0).sqrt()
}

/// Deflects the reflection according to the roughness, without letting the ray enter the surface.
fn glossy(d: V, n: V, rough: f32, rng: &mut Rng) -> V {
    let (u, a) = (rng.next(), rng.next() * 2.0 * PI);
    let e = 2.0 / (rough * rough) - 2.0;
    let c = u.powf(1.0 / (e + 1.0));
    let s = (1.0 - c * c).max(0.0).sqrt();
    let (t, b) = basis(d);
    let w = t * (s * a.cos()) + b * (s * a.sin()) + d * c;
    if w.dot(n) > 0.0 {
        w
    } else {
        d
    }
}

pub const TILES: usize = (WIDTH / TILE) * (HEIGHT / TILE);

/// Blocks in order of distance from the center: the image forms from the inside out.
pub fn order() -> Vec<usize> {
    let (w, h) = (WIDTH / TILE, HEIGHT / TILE);
    let key = |t: &usize| {
        let (x, y) = ((t % w) as f32 - (w as f32 - 1.0) / 2.0, (t / w) as f32 - (h as f32 - 1.0) / 2.0);
        (((x * x * 0.4 + y * y).sqrt() * 2.0) as i32, (y.atan2(x) * 1000.0) as i32)
    };
    let mut v: Vec<usize> = (0..TILES).collect();
    v.sort_by_key(key);
    v
}

/// Tone curve and gamma, for 8-bit RGBA.
fn tone(sum: &[f32; 3], samples: u32) -> [u8; 4] {
    if samples == 0 {
        return [0x16, 0x19, 0x1C, 255];
    }
    let k = 1.0 / samples as f32;
    let f = |x: f32| {
        let x = x * k * 1.15;
        let y = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
        (y.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8
    };
    [f(sum[0]), f(sum[1]), f(sum[2]), 255]
}

/// Copies a block to the RGBA image.
pub fn paint(tile: usize, sum: &[[f32; 3]], samples: u32, image: &mut [u8]) {
    let (tx, ty) = (tile % (WIDTH / TILE) * TILE, tile / (WIDTH / TILE) * TILE);
    for (y, row) in sum.as_chunks::<TILE>().0.iter().enumerate() {
        let at = ((ty + y) * WIDTH + tx) * 4;
        for (px, c) in image[at..at + TILE * 4].as_chunks_mut::<4>().0.iter_mut().zip(row) {
            px.copy_from_slice(&tone(c, samples));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tree has to give the same answer as testing every triangle.
    #[test]
    fn bvh_equals_brute_force() {
        let s = Scene::default();
        assert!(s.tris.len() > 100_000);
        let flat = Scene {
            nodes: vec![Node { min: [-1e9; 3], max: [1e9; 3], first: 0, count: s.tris.len() as u32 }],
            tris: s.tris.clone(),
            shade: vec![],
            materials: vec![],
            lights: vec![],
        };
        let mut rng = Rng::new(7, 7);
        let mut hits = 0;
        for _ in 0..150 {
            let o = V(rng.next() * 8.0 - 4.0, rng.next() * 4.0 + 0.1, 8.0);
            let d = (V(rng.next() * 6.0 - 3.0, rng.next() * 3.0, 0.0) - o).norm();
            let (a, b) = (s.trace(&Ray { o, d }, 1e30, false), flat.trace(&Ray { o, d }, 1e30, false));
            match (&a, &b) {
                (Some(a), Some(b)) => assert!((a.t - b.t).abs() < 1e-4),
                (None, None) => {}
                _ => panic!("divergence"),
            }
            hits += a.is_some() as u32;
        }
        assert!(hits > 100);
    }

    #[test]
    fn deterministic_block() {
        let s = Scene::default();
        let run = || {
            let mut v = vec![[0.0; 3]; TILE * TILE];
            let r = s.tile(TILES / 2 + WIDTH / TILE / 2, 3, &mut v);
            (r, v)
        };
        let (a, b) = (run(), run());
        assert_eq!(a.0, b.0);
        assert!(a.1 == b.1 && a.1.iter().flatten().all(|v| v.is_finite()));
        let mut o = order();
        o.sort_unstable();
        assert!(o.iter().enumerate().all(|(i, t)| i == *t));
    }
}
