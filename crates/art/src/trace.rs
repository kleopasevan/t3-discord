//! A very small path tracer: the logo, oriented boxes, spheres, one soft key light, one
//! diffuse bounce. Just enough physics for blocks that light each other up.

use crate::logo::Piece;
use rayon::prelude::*;
use std::ops::{Add, AddAssign, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V(pub f32, pub f32, pub f32);

impl Add for V {
    type Output = V;
    fn add(self, o: V) -> V {
        V(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
}
impl AddAssign for V {
    fn add_assign(&mut self, o: V) {
        *self = *self + o;
    }
}
impl Sub for V {
    type Output = V;
    fn sub(self, o: V) -> V {
        V(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
}
impl Mul for V {
    type Output = V;
    fn mul(self, o: V) -> V {
        V(self.0 * o.0, self.1 * o.1, self.2 * o.2)
    }
}
impl Mul<f32> for V {
    type Output = V;
    fn mul(self, k: f32) -> V {
        V(self.0 * k, self.1 * k, self.2 * k)
    }
}
impl Neg for V {
    type Output = V;
    fn neg(self) -> V {
        self * -1.0
    }
}

impl V {
    pub fn dot(self, o: V) -> f32 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    pub fn cross(self, o: V) -> V {
        V(
            self.1 * o.2 - self.2 * o.1,
            self.2 * o.0 - self.0 * o.2,
            self.0 * o.1 - self.1 * o.0,
        )
    }
    pub fn norm(self) -> V {
        self * (1.0 / self.dot(self).sqrt())
    }
    pub fn mix(self, o: V, k: f32) -> V {
        self * (1.0 - k) + o * k
    }
}

/// `#rrggbb` to linear light.
pub fn hex(c: u32) -> V {
    let f = |s: u32| (((c >> s) & 255) as f32 / 255.0).powf(2.2);
    V(f(16), f(8), f(0))
}

#[derive(Clone, Copy)]
pub struct Mat {
    pub albedo: V,
    pub glow: V,
}

pub struct Cube {
    pub at: V,
    pub half: V,
    /// Row vectors of the rotation from world to local space.
    pub rot: [V; 3],
    pub mat: Mat,
}

pub struct Ball {
    pub at: V,
    pub r: f32,
    /// Colour at the bottom, blending into `mat` at the top.
    pub base: V,
    pub mat: Mat,
}

pub struct Star {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub light: f32,
    /// Drawn as the small plus signs from the app icon.
    pub plus: bool,
}

pub struct Scene {
    pub logo: Vec<Piece>,
    pub cubes: Vec<Cube>,
    pub balls: Vec<Ball>,
    pub stars: Vec<Star>,
    /// Sky at the top and at the horizon.
    pub sky: (V, V),
    /// Soft light behind the letters: colour, centre (screen, -1..1), radius.
    pub halo: (V, f32, f32, f32),
    pub sun_dir: V,
    pub sun: V,
    pub ambient: f32,
}

struct Hit {
    t: f32,
    n: V,
    mat: Mat,
}

struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }
}

impl Cube {
    /// Entry distance and the local axis that was crossed.
    fn hit(&self, o: V, d: V) -> Option<(f32, usize, f32)> {
        let rel = o - self.at;
        // Bounding sphere first: most rays miss most blocks.
        let b = rel.dot(d);
        if rel.dot(rel) - b * b > self.half.dot(self.half) {
            return None;
        }
        let h = [self.half.0, self.half.1, self.half.2];
        let (mut near, mut far, mut axis, mut sign) = (f32::MIN, f32::MAX, 0, 1.0);
        for i in 0..3 {
            let (lo, ld) = (rel.dot(self.rot[i]), d.dot(self.rot[i]));
            let ld = if ld.abs() < 1e-7 { 1e-7 } else { ld };
            let (a, b) = ((-h[i] - lo) / ld, (h[i] - lo) / ld);
            if a.min(b) > near {
                near = a.min(b);
                axis = i;
                sign = -ld.signum();
            }
            far = far.min(a.max(b));
        }
        (near < far && near > 1e-3).then_some((near, axis, sign))
    }
}

impl Ball {
    fn hit(&self, o: V, d: V) -> Option<f32> {
        let rel = o - self.at;
        let b = rel.dot(d);
        let disc = b * b - rel.dot(rel) + self.r * self.r;
        if disc < 0.0 {
            return None;
        }
        let t = -b - disc.sqrt();
        (t > 1e-3).then_some(t)
    }
}

impl Scene {
    fn cast(&self, o: V, d: V) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for p in &self.logo {
            if let Some((t, n)) = p.hit(o, d)
                && best.as_ref().is_none_or(|h| t < h.t)
            {
                best = Some(Hit { t, n, mat: p.mat });
            }
        }
        for c in &self.cubes {
            if let Some((t, axis, sign)) = c.hit(o, d)
                && best.as_ref().is_none_or(|h| t < h.t)
            {
                best = Some(Hit {
                    t,
                    n: c.rot[axis] * sign,
                    mat: c.mat,
                });
            }
        }
        for b in &self.balls {
            if let Some(t) = b.hit(o, d)
                && best.as_ref().is_none_or(|h| t < h.t)
            {
                let n = (o + d * t - b.at) * (1.0 / b.r);
                let up = (n.1 * 0.5 + 0.5).clamp(0.0, 1.0);
                let mat = Mat {
                    albedo: b.base.mix(b.mat.albedo, up * up),
                    ..b.mat
                };
                best = Some(Hit { t, n, mat });
            }
        }
        best
    }

    fn blocked(&self, o: V, d: V) -> bool {
        self.logo.iter().any(|p| p.hit(o, d).is_some())
            || self.cubes.iter().any(|c| c.hit(o, d).is_some())
            || self.balls.iter().any(|b| b.hit(o, d).is_some())
    }

    fn sunlight(&self, p: V, n: V, rng: &mut Rng) -> V {
        let j = V(rng.next() - 0.5, rng.next() - 0.5, rng.next() - 0.5) * 0.34;
        let l = (self.sun_dir + j).norm();
        let k = n.dot(l);
        if k <= 0.0 || self.blocked(p, l) {
            V::default()
        } else {
            self.sun * k
        }
    }

    fn sky_at(&self, d: V) -> V {
        self.sky
            .1
            .mix(self.sky.0, (d.1 * 0.5 + 0.5).clamp(0.0, 1.0))
    }

    fn shade(&self, o: V, d: V, backdrop: V, rng: &mut Rng) -> V {
        let Some(h) = self.cast(o, d) else {
            return backdrop;
        };
        let p = o + d * h.t + h.n * 2e-3;
        let mut light = self.sunlight(p, h.n, rng);

        let (z, a) = (rng.next() * 2.0 - 1.0, rng.next() * std::f32::consts::TAU);
        let r = (1.0 - z * z).max(0.0).sqrt();
        let bounce = (h.n * 1.001 + V(r * a.cos(), r * a.sin(), z)).norm();
        light += match self.cast(p, bounce) {
            None => self.sky_at(bounce) * self.ambient,
            Some(b) => {
                let q = p + bounce * b.t + b.n * 2e-3;
                let sun = self.sunlight(q, b.n, rng);
                b.mat.glow + b.mat.albedo * (sun + self.sky_at(b.n) * (self.ambient * 0.5))
            }
        };
        // A little rim light separates the silhouette from the sky.
        let rim = (1.0 + h.n.dot(d)).clamp(0.0, 1.0).powi(3);
        h.mat.glow + h.mat.albedo * light + self.halo.0 * (rim * 0.5)
    }

    fn backdrop(&self, x: f32, y: f32) -> V {
        let mut c = self.sky.1.mix(self.sky.0, (y * 0.5 + 0.5).clamp(0.0, 1.0));
        let (hx, hy, r) = (self.halo.1, self.halo.2, self.halo.3);
        let q = ((x - hx).powi(2) + (y - hy).powi(2)) / (r * r);
        c += self.halo.0 * (-q * 2.0).exp();
        for s in &self.stars {
            let (dx, dy) = ((x - s.x).abs(), (y - s.y).abs());
            let k = if s.plus {
                let arm = dx.max(dy) < 0.030 && dx.min(dy) < 0.0042;
                if arm { 0.8 } else { 0.0 }
            } else {
                let q = (dx * dx + dy * dy) / (s.size * s.size);
                if q < 9.0 { (-q * 1.5).exp() } else { 0.0 }
            };
            c += V(1.0, 0.97, 0.92) * (k * s.light);
        }
        c
    }

    /// Renders a square sRGBA frame. Sampling noise is fixed per pixel, so it
    /// reads as paper grain instead of shimmering between frames.
    pub fn render(&self, size: usize, samples: u32) -> Vec<u8> {
        const REACH: f32 = 5.9;
        let (yaw, pitch) = (-0.22f32, 0.16f32);
        let fwd = V(
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            -yaw.cos() * pitch.cos(),
        )
        .norm();
        let right = fwd.cross(V(0.0, 1.0, 0.0)).norm();
        let up = right.cross(fwd);

        let mut img: Vec<V> = (0..size * size)
            .into_par_iter()
            .map(|i| {
                let mut rng = Rng((i as u32).wrapping_mul(0x9E37_79B9) | 1);
                for _ in 0..4 {
                    rng.next();
                }
                let mut sum = V::default();
                for _ in 0..samples {
                    let x = ((i % size) as f32 + rng.next()) / size as f32 * 2.0 - 1.0;
                    let y = 1.0 - ((i / size) as f32 + rng.next()) / size as f32 * 2.0;
                    let o = right * (x * REACH) + up * (y * REACH) - fwd * 40.0;
                    sum += self.shade(o, fwd, self.backdrop(x, y), &mut rng);
                }
                sum * (1.0 / samples as f32)
            })
            .collect();
        bloom(&mut img, size);
        img.iter()
            .flat_map(|c| {
                let f = |v: f32| ((1.0 - (-v * 1.35).exp()).powf(1.0 / 2.2) * 255.0 + 0.5) as u8;
                [f(c.0), f(c.1), f(c.2), 255]
            })
            .collect()
    }
}

fn bloom(img: &mut [V], size: usize) {
    let sigma = size as f32 / 34.0;
    let reach = (sigma * 2.5) as isize;
    let kernel: Vec<f32> = (-reach..=reach)
        .map(|i| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp())
        .collect();
    let total: f32 = kernel.iter().sum();
    let over = |v: f32| (v - 1.15).clamp(0.0, 4.0);
    let mut buf: Vec<V> = img
        .iter()
        .map(|c| V(over(c.0), over(c.1), over(c.2)))
        .collect();
    for step in [1isize, size as isize] {
        buf = (0..size * size)
            .into_par_iter()
            .map(|i| {
                let pos = if step == 1 { i % size } else { i / size } as isize;
                let mut sum = V::default();
                for (k, w) in kernel.iter().enumerate() {
                    let off = k as isize - reach;
                    let clamped = (pos + off).clamp(0, size as isize - 1) - pos;
                    sum += buf[(i as isize + clamped * step) as usize] * *w;
                }
                sum * (1.0 / total)
            })
            .collect();
    }
    img.iter_mut().zip(buf).for_each(|(c, b)| *c += b * 0.75);
}
