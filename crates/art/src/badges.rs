//! Small round marks for whoever is driving. Our own simple glyphs, not the
//! vendors' logos. A bright arc circles the rim so the badge reads as live.

use rayon::prelude::*;
use std::f32::consts::TAU;

pub const SIZE: usize = 160;
pub const FRAMES: usize = 40;

pub struct Badge {
    pub name: &'static str,
    disc: [u8; 3],
    ink: [u8; 3],
    /// Negative inside the glyph, in a -1..1 disc.
    glyph: fn(f32, f32) -> f32,
}

pub const BADGES: &[Badge] = &[
    Badge {
        name: "claude",
        disc: [217, 119, 87],
        ink: [255, 247, 240],
        glyph: burst,
    },
    Badge {
        name: "codex",
        disc: [18, 18, 22],
        ink: [255, 255, 255],
        glyph: prompt,
    },
    Badge {
        name: "gemini",
        disc: [58, 104, 238],
        ink: [255, 255, 255],
        glyph: spark,
    },
    Badge {
        name: "opencode",
        disc: [240, 238, 232],
        ink: [24, 22, 26],
        glyph: frame,
    },
    Badge {
        name: "cursor",
        disc: [34, 34, 40],
        ink: [235, 235, 240],
        glyph: arrow,
    },
    Badge {
        name: "agent",
        disc: [110, 86, 240],
        ink: [255, 255, 255],
        glyph: block,
    },
];

fn segment(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (px, py, bx, by) = (x - a.0, y - a.1, b.0 - a.0, b.1 - a.1);
    let h = ((px * bx + py * by) / (bx * bx + by * by)).clamp(0.0, 1.0);
    ((px - bx * h).powi(2) + (py - by * h).powi(2)).sqrt()
}
fn square(x: f32, y: f32, w: f32, h: f32) -> f32 {
    (x.abs() - w).max(y.abs() - h)
}

fn burst(x: f32, y: f32) -> f32 {
    (0..5)
        .map(|i| {
            let (s, c) = (i as f32 * TAU / 10.0 + 0.16).sin_cos();
            segment(x, y, (-0.52 * c, -0.52 * s), (0.52 * c, 0.52 * s)) - 0.075
        })
        .fold(f32::MAX, f32::min)
}
fn prompt(x: f32, y: f32) -> f32 {
    let chevron =
        segment(x, y, (-0.42, 0.34), (-0.06, 0.0)).min(segment(x, y, (-0.42, -0.34), (-0.06, 0.0)));
    chevron.min(segment(x, y, (0.08, -0.34), (0.46, -0.34))) - 0.09
}
fn spark(x: f32, y: f32) -> f32 {
    (x.abs().powf(0.55) + y.abs().powf(0.55) - 0.64f32.powf(0.55)) * 0.45
}
fn frame(x: f32, y: f32) -> f32 {
    square(x, y, 0.40, 0.50).max(-square(x, y, 0.19, 0.28))
}
fn arrow(x: f32, y: f32) -> f32 {
    // A paper-plane pointer: two triangles sharing the fold from tip to notch.
    let side = |a: (f32, f32), b: (f32, f32)| (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
    let inside = |a, b, c| {
        let (p, q, r) = (side(a, b), side(b, c), side(c, a));
        (p >= 0.0 && q >= 0.0 && r >= 0.0) || (p <= 0.0 && q <= 0.0 && r <= 0.0)
    };
    let (tip, notch) = ((-0.46, 0.50), (0.04, -0.02));
    if inside(tip, notch, (-0.10, -0.56)) || inside(tip, notch, (0.56, 0.10)) {
        -1.0
    } else {
        1.0
    }
}
fn block(x: f32, y: f32) -> f32 {
    square(x, y, 0.36, 0.36)
}

impl Badge {
    pub fn render(&self, t: f32) -> Vec<u8> {
        const SUB: usize = 4;
        (0..SIZE * SIZE)
            .into_par_iter()
            .flat_map_iter(|i| {
                let (mut rgb, mut alpha) = ([0f32; 3], 0f32);
                for s in 0..SUB * SUB {
                    let at = |p: usize, s: usize| {
                        (p as f32 + (s as f32 + 0.5) / SUB as f32) / SIZE as f32 * 2.0 - 1.0
                    };
                    let (x, y) = (at(i % SIZE, s % SUB), -at(i / SIZE, s / SUB));
                    let r = (x * x + y * y).sqrt();
                    if r > 1.0 {
                        continue;
                    }
                    let mut c = self.disc.map(f32::from);
                    if (self.glyph)(x / 0.92, y / 0.92) < 0.0 {
                        c = self.ink.map(f32::from);
                    }
                    if r > 0.86 {
                        // Clockwise sweep with a fading tail.
                        let a = (-y.atan2(x) / TAU - t).rem_euclid(1.0);
                        let k = 0.16 + 0.84 * a.powi(3);
                        c = [0, 1, 2].map(|j| c[j] + (f32::from(self.ink[j]) - c[j]) * k);
                    }
                    alpha += 1.0;
                    (0..3).for_each(|j| rgb[j] += c[j]);
                }
                let n = alpha.max(1.0);
                let a = alpha / (SUB * SUB) as f32 * 255.0;
                [
                    (rgb[0] / n) as u8,
                    (rgb[1] / n) as u8,
                    (rgb[2] / n) as u8,
                    a as u8,
                ]
            })
            .collect()
    }
}
