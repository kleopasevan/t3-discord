//! The T3 Code mark as solid geometry. The outline is the app's own vector
//! logo, extruded and cut into pieces that move on their own. Put together,
//! the pieces meet exactly and the cuts disappear.

use crate::trace::{Mat, V};
use std::sync::LazyLock;

const OUTLINE: &str = "M33.4509 93V47.56H15.5309V37H64.3309V47.56H46.4109V93H33.4509ZM86.7253 93.96C82.832 93.96 78.9653 93.4533 75.1253 92.44C71.2853 91.3733 68.032 89.88 65.3653 87.96L70.4053 78.04C72.5386 79.5867 75.0186 80.8133 77.8453 81.72C80.672 82.6267 83.5253 83.08 86.4053 83.08C89.6586 83.08 92.2186 82.44 94.0853 81.16C95.952 79.88 96.8853 78.12 96.8853 75.88C96.8853 73.7467 96.0586 72.0667 94.4053 70.84C92.752 69.6133 90.0853 69 86.4053 69H80.4853V60.44L96.0853 42.76L97.5253 47.4H68.1653V37H107.365V45.4L91.8453 63.08L85.2853 59.32H89.0453C95.9253 59.32 101.125 60.8667 104.645 63.96C108.165 67.0533 109.925 71.0267 109.925 75.88C109.925 79.0267 109.099 81.9867 107.445 84.76C105.792 87.48 103.259 89.6933 99.8453 91.4C96.432 93.1067 92.0586 93.96 86.7253 93.96Z";

/// World units per outline unit, and the outline point that lands on x = y = 0.
const SCALE: f32 = 0.104;
const CENTRE: (f32, f32) = (62.73, 71.6);

/// Cuts follow the strokes, so no piece is a sliver of the T's stem.
const COLUMNS: [&[f32]; 2] = [
    &[15.5, 24.5, 33.4509, 46.4109, 55.4, 64.4],
    &[65.3, 76.0, 87.0, 98.0, 110.0],
];
const ROWS: [f32; 6] = [36.9, 47.56, 59.0, 70.4, 82.0, 94.0];

type P = (f32, f32);

static EDGES: LazyLock<Vec<(P, P)>> = LazyLock::new(|| edges(OUTLINE));
static CELLS: LazyLock<Vec<Cell>> = LazyLock::new(cells);

pub struct Cell {
    lo: P,
    hi: P,
    /// Outline edges that can cross this cell, and those level with it.
    walls: Vec<(P, P)>,
    level: Vec<(P, P)>,
    /// 0 for the T, 1 for the 3.
    pub letter: usize,
    /// Centre of the piece in world units.
    pub x: f32,
    pub y: f32,
    /// Position in building order, 0..1: letter by letter, from the ground up.
    pub order: f32,
}

pub struct Piece {
    cell: &'static Cell,
    pub shift: V,
    pub size: f32,
    pub depth: f32,
    pub mat: Mat,
}

pub fn pieces() -> &'static [Cell] {
    &CELLS
}

pub fn piece(cell: &'static Cell, shift: V, depth: f32, mat: Mat) -> Piece {
    Piece {
        cell,
        shift,
        size: 1.0,
        depth,
        mat,
    }
}

fn edges(path: &str) -> Vec<(P, P)> {
    let mut out = Vec::new();
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    let world = |p: P| ((p.0 - CENTRE.0) * SCALE, (CENTRE.1 - p.1) * SCALE);
    let mut rest = path;
    while let Some(cmd) = rest.chars().next() {
        let end = rest[1..]
            .find(|c: char| c.is_ascii_alphabetic())
            .map_or(rest.len(), |i| i + 1);
        let n: Vec<f32> = rest[1..end]
            .split_whitespace()
            .filter_map(|v| v.parse().ok())
            .collect();
        rest = &rest[end..];
        let from = at;
        let mut to = |next: P| {
            out.push((world(at), world(next)));
            at = next;
        };
        match cmd {
            'M' => {
                at = (n[0], n[1]);
                start = at;
            }
            'H' => to((n[0], from.1)),
            'V' => to((from.0, n[0])),
            'L' => to((n[0], n[1])),
            'C' => {
                for i in 1..=14 {
                    let t = i as f32 / 14.0;
                    let u = 1.0 - t;
                    let mix = |a: f32, b: f32, c: f32, d: f32| {
                        u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                    };
                    to((mix(from.0, n[0], n[2], n[4]), mix(from.1, n[1], n[3], n[5])));
                }
            }
            'Z' => to(start),
            other => unreachable!("path command {other}"),
        }
    }
    out.retain(|(a, b)| a != b);
    out
}

/// Even-odd test. `edges` must hold every edge at the height of `p`.
fn solid(edges: &[(P, P)], p: P) -> bool {
    edges
        .iter()
        .filter(|(a, b)| {
            (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0
        })
        .count()
        % 2
        == 1
}

fn cells() -> Vec<Cell> {
    let mut out = Vec::new();
    for (letter, columns) in COLUMNS.iter().enumerate() {
        for row in ROWS.windows(2).rev() {
            for col in columns.windows(2) {
                let lo = ((col[0] - CENTRE.0) * SCALE, (CENTRE.1 - row[1]) * SCALE);
                let hi = ((col[1] - CENTRE.0) * SCALE, (CENTRE.1 - row[0]) * SCALE);
                let used = (0..24 * 24).any(|i| {
                    let f = |k: usize, a: f32, b: f32| a + (b - a) * (k as f32 + 0.5) / 24.0;
                    solid(&EDGES, (f(i % 24, lo.0, hi.0), f(i / 24, lo.1, hi.1)))
                });
                if used {
                    let (x, y) = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
                    let near = |axis: fn(&P) -> f32, lo: f32, hi: f32| {
                        move |(a, b): &(P, P)| {
                            axis(a).max(axis(b)) >= lo && axis(a).min(axis(b)) <= hi
                        }
                    };
                    let across = near(|p| p.0, lo.0 - 1e-3, hi.0 + 1e-3);
                    let level: Vec<_> = EDGES
                        .iter()
                        .copied()
                        .filter(near(|p| p.1, lo.1 - 1e-3, hi.1 + 1e-3))
                        .collect();
                    let walls = level.iter().copied().filter(across).collect();
                    out.push(Cell {
                        lo,
                        hi,
                        walls,
                        level,
                        letter,
                        x,
                        y,
                        order: 0.0,
                    });
                }
            }
        }
    }
    let n = out.len() as f32;
    out.iter_mut()
        .enumerate()
        .for_each(|(i, c)| c.order = i as f32 / n);
    out
}

impl Piece {
    /// Entry distance and normal. The piece is its cell's box, minus whatever
    /// the outline leaves empty.
    pub fn hit(&self, o: V, d: V) -> Option<(f32, V)> {
        let c = self.cell;
        let pivot = V(c.x, c.y, 0.0);
        // Bounding sphere first: most rays miss most pieces.
        let rel = o - self.shift - pivot;
        let b = rel.dot(d);
        let half = V(c.hi.0 - c.x, c.hi.1 - c.y, self.depth / 2.0);
        if rel.dot(rel) - b * b > half.dot(half) {
            return None;
        }
        let k = 1.0 / self.size;
        let (o, d) = ((o - self.shift - pivot) * k + pivot, d * k);
        let (lo, hi) = (
            [c.lo.0, c.lo.1, -self.depth / 2.0],
            [c.hi.0, c.hi.1, self.depth / 2.0],
        );
        let (oo, dd) = ([o.0, o.1, o.2], [d.0, d.1, d.2]);
        let (mut near, mut far, mut n) = (f32::MIN, f32::MAX, V::default());
        for i in 0..3 {
            let di = if dd[i].abs() < 1e-7 { 1e-7 } else { dd[i] };
            let (a, b) = ((lo[i] - oo[i]) / di, (hi[i] - oo[i]) / di);
            if a.min(b) > near {
                near = a.min(b);
                let s = -di.signum();
                n = [V(s, 0.0, 0.0), V(0.0, s, 0.0), V(0.0, 0.0, s)][i];
            }
            far = far.min(a.max(b));
        }
        if near >= far || far <= 1e-3 {
            return None;
        }
        if near > 1e-3 {
            let p = o + d * (near + 1e-4);
            if solid(&c.level, (p.0, p.1)) {
                return Some((near, n));
            }
        }
        let from = near.max(1e-3);
        let mut best: Option<(f32, V)> = None;
        for (a, b) in &c.walls {
            let e = (b.0 - a.0, b.1 - a.1);
            let den = d.0 * e.1 - d.1 * e.0;
            if den.abs() < 1e-9 {
                continue;
            }
            let w = (a.0 - o.0, a.1 - o.1);
            let t = (w.0 * e.1 - w.1 * e.0) / den;
            let s = (w.0 * d.1 - w.1 * d.0) / den;
            if t > from && t < far && (0.0..=1.0).contains(&s) && best.is_none_or(|(h, _)| t < h) {
                let m = V(e.1, -e.0, 0.0).norm();
                best = Some((t, if m.dot(d) > 0.0 { -m } else { m }));
            }
        }
        best
    }
}
