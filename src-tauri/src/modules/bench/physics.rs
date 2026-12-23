//! CPU physics: hundreds of thousands of grains that collide with each other, with ledges and spinning wheels.
//!
//! Position-based dynamics: at each step the grains move forward, are sorted into a grid with cells the size of a grain
//! and push each other until they no longer overlap. The number of steps is fixed: every PC does the same math, only
//! the time changes.

use super::pool::{Pool, Slots};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const W: f32 = 16.0;
const H: f32 = 9.0;
const DT: f32 = 1.0 / 240.0;
const GRAVITY: f32 = 2.0;
const VMAX: f32 = 1.6;
const ITERATIONS: usize = 2;
/// Friction between touching grains.
const RUB: f32 = 0.35;
/// Area taken up by the grains, the same for any quantity.
const FILL: f32 = 52.0;
/// Size of the image.
pub const VIEW: (usize, usize) = (960, 540);

type P = [f32; 2];

struct Bar {
    a: P,
    b: P,
    r: f32,
}

struct Wheel {
    c: P,
    r: f32,
    speed: f32,
    arms: usize,
}

/// Radius of the blades.
const ARM: f32 = 0.05;

const BARS: [Bar; 10] = [
    Bar { a: [-0.1, 4.05], b: [3.3, 5.0], r: 0.06 },
    Bar { a: [16.1, 4.05], b: [12.7, 5.0], r: 0.06 },
    Bar { a: [7.6, 3.6], b: [6.3, 4.4], r: 0.06 },
    Bar { a: [8.4, 3.6], b: [9.7, 4.4], r: 0.06 },
    Bar { a: [-0.1, 7.75], b: [2.7, 8.7], r: 0.06 },
    Bar { a: [16.1, 7.75], b: [13.3, 8.7], r: 0.06 },
    Bar { a: [5.35, 8.05], b: [3.5, 8.7], r: 0.06 },
    Bar { a: [10.65, 8.05], b: [12.5, 8.7], r: 0.06 },
    Bar { a: [5.35, 8.05], b: [7.55, 8.75], r: 0.06 },
    Bar { a: [10.65, 8.05], b: [8.45, 8.75], r: 0.06 },
];

const WHEELS: [Wheel; 3] = [
    Wheel { c: [4.75, 6.15], r: 1.2, speed: 1.15, arms: 5 },
    Wheel { c: [11.25, 6.15], r: 1.2, speed: -1.15, arms: 5 },
    Wheel { c: [8.0, 6.3], r: 1.05, speed: 1.5, arms: 4 },
];

pub struct World {
    n: usize,
    /// Diameter of the grain, which is also the side of the cell.
    d: f32,
    cols: usize,
    rows: usize,
    pos: Vec<P>,
    prev: Vec<P>,
    pos2: Vec<P>,
    prev2: Vec<P>,
    key: Vec<u32>,
    /// Start of each cell in the sorted list.
    start: Vec<AtomicU32>,
    steps: u32,
}

/// Pseudorandom number from 0 to 1 from an index.
fn noise(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B1) ^ 0x5BD1_E995;
    x = (x ^ (x >> 15)).wrapping_mul(0x85EB_CA77);
    x = (x ^ (x >> 13)).wrapping_mul(0xC2B2_AE3D);
    ((x ^ (x >> 16)) >> 8) as f32 / 16_777_216.0
}

impl World {
    pub fn new(n: usize) -> Self {
        let d = (FILL / n as f32).sqrt();
        let (cols, rows) = ((W / d) as usize + 5, (H / d) as usize + 7);
        let per_row = ((W - 0.8) / (d * 1.04)) as usize;
        let pos: Vec<P> = (0..n)
            .map(|i| {
                let (x, y) = ((i % per_row) as f32, (i / per_row) as f32);
                let j = 0.03 * d;
                [0.4 + (x + 0.5) * d * 1.04 + j * noise(i as u32), 3.3 - (y + 0.5) * d + j * noise(!(i as u32))]
            })
            .collect();
        Self {
            n,
            d,
            cols,
            rows,
            prev: pos.clone(),
            pos2: pos.clone(),
            prev2: pos.clone(),
            pos,
            key: vec![0; n],
            start: (0..cols * rows + 1).map(|_| AtomicU32::new(0)).collect(),
            steps: 0,
        }
    }

    #[inline(always)]
    fn cell(&self, p: P) -> usize {
        let x = ((p[0] / self.d) as i32 + 2).clamp(1, self.cols as i32 - 2) as usize;
        let y = ((p[1] / self.d) as i32 + 3).clamp(1, self.rows as i32 - 2) as usize;
        y * self.cols + x
    }

    /// Direction of each blade at the current instant.
    fn arms(&self) -> Vec<(usize, P)> {
        let t = self.steps as f32 * DT;
        let arm = |(w, wheel): (usize, &Wheel)| {
            let step = std::f32::consts::TAU / wheel.arms as f32;
            let at = wheel.speed * t;
            (0..wheel.arms).map(move |k| {
                let (s, c) = (at + k as f32 * step).sin_cos();
                (w, [c, s])
            })
        };
        WHEELS.iter().enumerate().flat_map(arm).collect()
    }

    pub fn step(&mut self, pool: &Pool) {
        let (n, d) = (self.n, self.d);
        let cells = self.cols * self.rows;
        self.steps += 1;

        // Moving forward: the speed is the difference between the current position and the previous one.
        {
            let far = (VMAX * DT).min(d * 0.95);
            let (pos, prev) = (Slots::new(&mut self.pos), Slots::new(&mut self.prev));
            let (now, old) = (&pos, &prev);
            let seed = self.steps.wrapping_mul(7919);
            pool.each(n, 16384, |r| {
                for i in r {
                    // SAFETY: each thread reads and writes only its own indexes.
                    unsafe {
                        let (p, q) = (now.get(i), old.get(i));
                        let (mut vx, mut vy) = (p[0] - q[0], p[1] - q[1] + GRAVITY * DT * DT);
                        let v2 = vx * vx + vy * vy;
                        if v2 > far * far {
                            let k = far / v2.sqrt();
                            (vx, vy) = (vx * k, vy * k);
                        }
                        let mut to = [p[0] + vx, p[1] + vy];
                        let mut from = p;
                        if to[1] > H + d {
                            // Left through the bottom: comes back as rain at the top.
                            let x = 0.3 + (W - 0.6) * noise(seed.wrapping_add(i as u32));
                            to = [x, -d * (1.0 + noise(i as u32))];
                            from = [x, to[1] - far * 0.5];
                        }
                        now.set(i, to);
                        old.set(i, from);
                    }
                }
            });
        }

        // Sorting by cell: count, add up and distribute.
        let this = &*self;
        pool.each(cells + 1, 65536, |r| this.start[r].iter().for_each(|c| c.store(0, Relaxed)));
        let mut key = std::mem::take(&mut self.key);
        {
            let (this, key) = (&*self, Slots::new(&mut key));
            pool.each(n, 16384, |r| {
                for i in r {
                    let c = this.cell(this.pos[i]);
                    // SAFETY: index exclusive to this thread.
                    unsafe { key.set(i, c as u32) };
                    this.start[c].fetch_add(1, Relaxed);
                }
            });
        }
        let blocks = pool.len() * 4;
        let size = (cells + 1).div_ceil(blocks);
        let mut sums = vec![0u32; blocks];
        {
            let (this, sums) = (&*self, Slots::new(&mut sums));
            pool.each(blocks, 1, |r| {
                for b in r {
                    let part = &this.start[(b * size).min(cells + 1)..((b + 1) * size).min(cells + 1)];
                    // SAFETY: one block per thread.
                    unsafe { sums.set(b, part.iter().map(|c| c.load(Relaxed)).sum()) };
                }
            });
        }
        let mut total = 0;
        for s in &mut sums {
            (*s, total) = (total, total + *s);
        }
        {
            let this = &*self;
            pool.each(blocks, 1, |r| {
                for b in r {
                    let mut at = sums[b];
                    for c in &this.start[(b * size).min(cells + 1)..((b + 1) * size).min(cells + 1)] {
                        at += c.load(Relaxed);
                        c.store(at, Relaxed);
                    }
                }
            });
        }
        let (mut pos2, mut prev2) = (std::mem::take(&mut self.pos2), std::mem::take(&mut self.prev2));
        {
            let (this, key) = (&*self, &key);
            let (pos2, prev2) = (Slots::new(&mut pos2), Slots::new(&mut prev2));
            pool.each(n, 16384, |r| {
                for i in r {
                    let to = this.start[key[i] as usize].fetch_sub(1, Relaxed) as usize - 1;
                    // SAFETY: the atomic counter hands out each position only once.
                    unsafe {
                        pos2.set(to, this.pos[i]);
                        prev2.set(to, this.prev[i]);
                    }
                }
            });
        }
        self.key = key;
        self.pos2 = std::mem::replace(&mut self.pos, pos2);
        self.prev2 = std::mem::replace(&mut self.prev, prev2);

        // Collisions between grains and with the scenery.
        let arms = self.arms();
        for it in 0..ITERATIONS {
            let last = it + 1 == ITERATIONS;
            let (mut out, mut prev) = (std::mem::take(&mut self.pos2), std::mem::take(&mut self.prev2));
            {
                let (this, out, prev) = (&*self, Slots::new(&mut out), Slots::new(&mut prev));
                pool.each(self.rows, 4, |r| {
                    for y in r {
                        this.solve_row(y, &arms, last, &out, &prev);
                    }
                });
            }
            self.pos2 = std::mem::replace(&mut self.pos, out);
            self.prev2 = if last { std::mem::replace(&mut self.prev, prev) } else { prev };
        }
    }

    /// Solves the contacts of the grains of one row of the grid. `prev` is only written in the last iteration.
    fn solve_row(&self, y: usize, arms: &[(usize, P)], last: bool, out: &Slots<P>, prev: &Slots<P>) {
        let at = |c: usize| self.start[c].load(Relaxed) as usize;
        let (first, end) = (y * self.cols, (y + 1) * self.cols);
        let d = self.d;
        let mut i = at(first);
        let row_end = at(end);
        let mut c = first;
        while i < row_end {
            while at(c + 1) <= i {
                c += 1;
            }
            let near = [
                (at(c - self.cols - 1), at(c - self.cols + 2)),
                (at(c - 1), at(c + 2)),
                (at(c + self.cols - 1), at(c + self.cols + 2)),
            ];
            for i in i..at(c + 1) {
                let p = self.pos[i];
                let (mut sx, mut sy, mut k) = (0.0f32, 0.0f32, 0.0f32);
                let mut flow = [0.0f32; 2];
                for (a, b) in near {
                    for (j, q) in self.pos[a..b].iter().enumerate() {
                        let (dx, dy) = (p[0] - q[0], p[1] - q[1]);
                        let d2 = dx * dx + dy * dy;
                        if d2 < d * d && d2 > 1e-14 {
                            let l = d2.sqrt();
                            let m = (d - l) / l;
                            sx += dx * m;
                            sy += dy * m;
                            k += 1.0;
                            if last {
                                let o = self.prev[a + j];
                                flow = [flow[0] + q[0] - o[0], flow[1] + q[1] - o[1]];
                            }
                        }
                    }
                }
                let mut p = p;
                if k > 0.0 {
                    // Average of the corrections with over-relaxation: stable even in tall piles.
                    let w = 1.5 / k.max(2.0);
                    p = [p[0] + sx * w, p[1] + sy * w];
                }
                let hit = scenery(&mut p, d * 0.5, arms);
                // SAFETY: each row of the grid belongs to one thread, and its grains with it.
                unsafe {
                    if last {
                        let q = self.prev[i];
                        let mut v = [p[0] - q[0], p[1] - q[1]];
                        if k > 0.0 {
                            // Friction between grains: the speed of each one moves towards the average of its
                            // neighbors.
                            let m = [flow[0] / k, flow[1] / k];
                            v = [v[0] + (m[0] - v[0]) * RUB, v[1] + (m[1] - v[1]) * RUB];
                        }
                        let f = if hit { 0.93 } else { 0.9995 };
                        prev.set(i, [p[0] - v[0] * f, p[1] - v[1] * f]);
                    }
                    out.set(i, p);
                }
            }
            i = at(c + 1);
        }
    }

    /// Grains inside the screen and with a valid position.
    #[cfg(test)]
    fn valid(&self) -> usize {
        let ok = |p: &&P| p[0] >= 0.0 && p[0] <= W && p[1] > -5.0 && p[1] < H + 1.0;
        self.pos.iter().filter(ok).count()
    }

    /// RGBA image: the lighter grains are the faster ones.
    pub fn view(&self, pool: &Pool) -> Vec<u8> {
        const BAND: usize = 20;
        let (w, h) = VIEW;
        let scale = w as f32 / W;
        let mut rgba = vec![0u32; w * h];
        let out = Slots::new(&mut rgba);
        let arms = self.arms();
        // How much of a pixel a grain covers.
        let cover = (self.d * scale).powi(2) * 1.15;
        let fast = VMAX * DT;
        pool.each(h / BAND, 1, |r| {
            for b in r {
                let (y0, y1) = (b * BAND, (b + 1) * BAND);
                let mut acc = vec![(0.0f32, 0.0f32); w * BAND];
                let row = |y: usize| ((y as f32 / scale / self.d) as i32 + 3).clamp(0, self.rows as i32) as usize;
                let (a, z) = (row(y0).saturating_sub(3), (row(y1) + 4).min(self.rows));
                let (a, z) = (self.start[a * self.cols].load(Relaxed), self.start[z * self.cols].load(Relaxed));
                for i in a as usize..z as usize {
                    let (p, q) = (self.pos[i], self.prev[i]);
                    let (x, y) = ((p[0] * scale) as i32, (p[1] * scale) as i32);
                    if x >= 0 && x < w as i32 && y >= y0 as i32 && y < y1 as i32 && p[1] >= 0.0 {
                        let s = &mut acc[(y as usize - y0) * w + x as usize];
                        s.0 += 1.0;
                        s.1 += (p[0] - q[0]).hypot(p[1] - q[1]);
                    }
                }
                for y in 0..BAND {
                    for x in 0..w {
                        let (k, v) = acc[y * w + x];
                        let mut c = [22.0f32, 25.0, 28.0];
                        if k > 0.0 {
                            let a = (k * cover).min(1.0);
                            let t = (v / k / fast).clamp(0.0, 1.0);
                            let g = [92.0 + 150.0 * t, 100.0 + 145.0 * t, 110.0 + 138.0 * t];
                            for i in 0..3 {
                                c[i] += (g[i] - c[i]) * a;
                            }
                        }
                        let at = [(x as f32 + 0.5) / scale, ((y0 + y) as f32 + 0.5) / scale];
                        let s = (distance(at, &arms) * scale + 0.5).clamp(0.0, 1.0);
                        if s < 1.0 {
                            let g = [198.0, 204.0, 211.0];
                            for i in 0..3 {
                                c[i] = g[i] + (c[i] - g[i]) * s;
                            }
                        }
                        let px = u32::from_le_bytes([c[0] as u8, c[1] as u8, c[2] as u8, 255]);
                        // SAFETY: each strip of rows belongs to one thread.
                        unsafe { out.set((y0 + y) * w + x, px) };
                    }
                }
            }
        });
        rgba.iter().flat_map(|p| p.to_le_bytes()).collect()
    }
}

/// Closest point of a segment: returns the vector to it and the squared distance.
#[inline(always)]
fn segment(p: P, a: P, b: P) -> (P, f32) {
    let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1])).clamp(0.0, 1.0);
    let v = [ap[0] - ab[0] * t, ap[1] - ab[1] * t];
    (v, v[0] * v[0] + v[1] * v[1])
}

/// Pushes the grain out of the walls, ledges and blades. Returns whether there was contact.
#[inline(always)]
fn scenery(p: &mut P, r: f32, arms: &[(usize, P)]) -> bool {
    let mut hit = false;
    let mut push = |p: &mut P, v: P, d2: f32, min: f32| {
        if d2 < min * min && d2 > 1e-14 {
            let k = min / d2.sqrt() - 1.0;
            *p = [p[0] + v[0] * k, p[1] + v[1] * k];
            hit = true;
        }
    };
    for b in &BARS {
        let m = b.r + r;
        if p[1] > b.a[1] - m && p[1] < b.b[1] + m && p[0] > b.a[0].min(b.b[0]) - m && p[0] < b.a[0].max(b.b[0]) + m {
            let (v, d2) = segment(*p, b.a, b.b);
            push(p, v, d2, m);
        }
    }
    for (i, w) in WHEELS.iter().enumerate() {
        let v = [p[0] - w.c[0], p[1] - w.c[1]];
        let m = w.r + ARM + r;
        if v[0] * v[0] + v[1] * v[1] < m * m {
            for (_, dir) in arms.iter().filter(|a| a.0 == i) {
                let (v, d2) = segment(*p, w.c, [w.c[0] + dir[0] * w.r, w.c[1] + dir[1] * w.r]);
                push(p, v, d2, ARM + r);
            }
        }
    }
    if p[0] < r || p[0] > W - r {
        p[0] = p[0].clamp(r, W - r);
        hit = true;
    }
    hit
}

/// Distance to the scenery, negative inside it.
fn distance(p: P, arms: &[(usize, P)]) -> f32 {
    let bars = BARS.iter().map(|b| segment(p, b.a, b.b).1.sqrt() - b.r);
    let arms = arms.iter().map(|(i, dir)| {
        let w = &WHEELS[*i];
        segment(p, w.c, [w.c[0] + dir[0] * w.r, w.c[1] + dir[1] * w.r]).1.sqrt() - ARM
    });
    let hubs = WHEELS.iter().map(|w| (p[0] - w.c[0]).hypot(p[1] - w.c[1]) - 0.12);
    bars.chain(arms).chain(hubs).fold(f32::MAX, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_grain_is_lost() {
        let pool = Pool::new(3);
        let mut w = World::new(20_000);
        for _ in 0..240 {
            w.step(&pool);
        }
        assert_eq!(w.valid(), 20_000);
        assert_eq!(w.start[w.cols * w.rows].load(Relaxed), 20_000);
        let v = w.view(&pool);
        assert_eq!(v.len(), VIEW.0 * VIEW.1 * 4);
    }

    /// Two overlapping grains move apart until they only touch.
    #[test]
    fn grains_do_not_overlap() {
        let pool = Pool::new(2);
        let mut w = World::new(20_000);
        for _ in 0..400 {
            w.step(&pool);
        }
        let mut deep = 0;
        for y in 1..w.rows - 1 {
            for c in y * w.cols + 1..(y + 1) * w.cols - 1 {
                let at = |c: usize| w.start[c].load(Relaxed) as usize;
                for i in at(c)..at(c + 1) {
                    for j in i + 1..at(c + 2) {
                        let (p, q) = (w.pos[i], w.pos[j]);
                        deep += ((p[0] - q[0]).hypot(p[1] - q[1]) < w.d * 0.6) as usize;
                    }
                }
            }
        }
        assert!(deep < 400, "{deep} pairs overlapping too much");
    }
}
