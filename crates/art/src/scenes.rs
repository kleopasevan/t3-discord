//! One place, eight kinds of weather. The T3 logo always floats above the same
//! clouds; what the agents are doing changes the light and how its pieces move.
//! Every scene is a pure function of `t` in 0..1 and returns to its start at 1.

use crate::{
    logo::{Cell, Piece, piece, pieces},
    trace::{Ball, Cube, Mat, Scene, Star, V, hex},
};
use std::f32::consts::{PI, TAU};

pub struct Spec {
    pub name: &'static str,
    pub frames: usize,
    pub build: fn(f32) -> Scene,
}

pub const SCENES: &[Spec] = &[
    Spec {
        name: "idle",
        frames: 72,
        build: idle,
    },
    Spec {
        name: "thinking",
        frames: 64,
        build: thinking,
    },
    Spec {
        name: "writing",
        frames: 80,
        build: writing,
    },
    Spec {
        name: "running",
        frames: 48,
        build: running,
    },
    Spec {
        name: "searching",
        frames: 64,
        build: searching,
    },
    Spec {
        name: "swarm",
        frames: 72,
        build: swarm,
    },
    Spec {
        name: "waiting",
        frames: 56,
        build: waiting,
    },
    Spec {
        name: "shipped",
        frames: 64,
        build: shipped,
    },
];

/// How thick the logo is, front to back.
const DEPTH: f32 = 1.05;
const UNIT: [V; 3] = [V(1.0, 0.0, 0.0), V(0.0, 1.0, 0.0), V(0.0, 0.0, 1.0)];
const PAPER: V = V(0.95, 0.95, 0.97);
/// The letters carry a little light of their own so they stay legible at 60 px.
const LIT: V = V(0.34, 0.34, 0.37);

fn wave(x: f32) -> f32 {
    (x * TAU).sin()
}
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
/// 1 at zero distance on a loop of length 1, falling to 0 at `width`.
fn pulse(x: f32, width: f32) -> f32 {
    let d = (x - x.round()).abs();
    smooth(1.0 - d / width)
}
fn noise(i: usize) -> f32 {
    ((i as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0)
}

/// Every piece of the logo, moved and lit by `f`.
fn logo(f: impl Fn(&'static Cell) -> (V, f32, V)) -> Vec<Piece> {
    pieces()
        .iter()
        .map(|c| {
            let (shift, depth, glow) = f(c);
            piece(
                c,
                shift,
                depth,
                Mat {
                    albedo: PAPER,
                    glow: LIT + glow,
                },
            )
        })
        .collect()
}

fn cube(at: V, size: f32, depth: f32, albedo: V, glow: V) -> Cube {
    let half = V(size * 0.485, size * 0.485, depth * 0.5);
    Cube {
        at,
        half,
        rot: UNIT,
        mat: Mat { albedo, glow },
    }
}

fn spin(mut c: Cube, a: f32, b: f32) -> Cube {
    let ((sa, ca), (sb, cb)) = (a.sin_cos(), b.sin_cos());
    c.rot = [
        V(ca, 0.0, -sa),
        V(sa * sb, cb, ca * sb),
        V(sa * cb, -sb, ca * cb),
    ];
    c
}

struct Weather {
    top: u32,
    horizon: u32,
    halo: u32,
    halo_power: f32,
    sun: u32,
    sun_power: f32,
    cloud: u32,
    /// Underside of the clouds.
    shade: u32,
    ambient: f32,
    stars: f32,
}

fn world(t: f32, w: Weather, logo: Vec<Piece>, cubes: Vec<Cube>) -> Scene {
    // (x, y, z, radius): clouds in front, then a higher bank behind.
    // Soft banks like the ones in the app icon: one rising behind the 3, one
    // rolling past in front.
    const PUFFS: [(f32, f32, f32, f32); 15] = [
        (-6.6, -4.9, 3.2, 2.7),
        (-3.6, -5.9, 3.8, 2.5),
        (-1.0, -5.6, 3.0, 2.1),
        (1.7, -6.1, 3.6, 2.5),
        (4.3, -5.8, 3.0, 2.1),
        (6.8, -5.6, 3.2, 2.6),
        (-9.0, -4.4, -5.0, 2.7),
        (-5.4, -5.2, -5.4, 2.5),
        (-2.0, -5.0, -5.0, 2.4),
        (1.4, -4.7, -5.6, 2.6),
        (4.8, -3.6, -5.0, 2.8),
        (8.0, -2.2, -5.6, 3.1),
        (10.6, -0.4, -6.0, 3.0),
        (6.0, -5.2, -4.0, 2.4),
        (-11.0, -3.6, -2.0, 2.6),
    ];
    let (cloud, shade) = (hex(w.cloud), hex(w.shade));
    let balls = PUFFS
        .iter()
        .enumerate()
        .map(|(i, &(x, y, z, r))| {
            let phase = noise(i);
            let at = V(
                x + 0.18 * wave(t + phase),
                y + 0.10 * wave(t + phase * 3.0),
                z,
            );
            Ball {
                at,
                r,
                base: shade,
                mat: Mat {
                    albedo: cloud,
                    glow: shade * 0.10,
                },
            }
        })
        .collect();
    let stars = (0..26)
        .map(|i| {
            let twinkle = 0.65 + 0.35 * wave(t * (1 + i % 2) as f32 + noise(i + 90));
            Star {
                x: noise(i) * 2.0 - 1.0,
                y: noise(i + 40) * 1.5 - 0.5,
                size: 0.007 + 0.010 * noise(i + 70).powi(3),
                light: w.stars * twinkle * (0.4 + noise(i + 20)),
                plus: i % 9 == 4,
            }
        })
        .collect();
    Scene {
        logo,
        cubes,
        balls,
        stars,
        sky: (hex(w.top), hex(w.horizon)),
        halo: (hex(w.halo) * w.halo_power, 0.1, 0.05, 0.85),
        sun_dir: V(-0.62, 0.78, 0.72).norm(),
        sun: hex(w.sun) * w.sun_power,
        ambient: w.ambient,
    }
}

/// Moonlight. The letters breathe.
fn idle(t: f32) -> Scene {
    let float = V(0.0, 0.14 * wave(t), 0.0);
    let logo = logo(|_| (float, DEPTH, V::default()));
    let w = Weather {
        top: 0x060720,
        horizon: 0x2a1f5c,
        halo: 0x3a3f9a,
        halo_power: 0.35,
        sun: 0xb9c8ff,
        sun_power: 1.0,
        cloud: 0x3d45a6,
        shade: 0x3a2a86,
        ambient: 1.3,
        stars: 1.7,
    };
    world(t, w, logo, Vec::new())
}

/// A slow violet thought rolling diagonally through the blocks.
fn thinking(t: f32) -> Scene {
    let logo = logo(|c| {
        let k = pulse(t - (c.x - c.y * 0.8 + 7.0) / 15.0, 0.2);
        (V(0.0, 0.0, 0.45 * k), DEPTH, hex(0xa855f7) * (2.4 * k))
    });
    let w = Weather {
        top: 0x0b0524,
        horizon: 0x43207e,
        halo: 0x8b3ff0,
        halo_power: 0.38,
        sun: 0xe4d4ff,
        sun_power: 1.25,
        cloud: 0x5f35b8,
        shade: 0x45208f,
        ambient: 1.3,
        stars: 1.3,
    };
    world(t, w, logo, Vec::new())
}

/// Sunrise. Blocks land one after another behind a glowing cursor.
fn writing(t: f32) -> Scene {
    // Open on the finished logo: that frame stands in wherever Discord shows a
    // still, such as an unfocused window.
    let t = (t + 0.76).fract();
    let mut logo = Vec::new();
    for c in pieces() {
        let landed = (t - c.order * 0.56) / 0.11;
        // Everything lifts off together at the end, ready to be built again.
        let leave = ((t - 0.90 - 0.03 * (c.x + 5.0) / 10.0) / 0.07).clamp(0.0, 1.0);
        if landed <= 0.0 || leave >= 1.0 {
            continue;
        }
        let drop = (1.0 - landed.min(1.0)).powi(2) * 5.5;
        let heat = (1.0 - (landed - 0.6) / 1.8).clamp(0.0, 1.0);
        let at = V(0.0, drop + leave * leave * 1.5, 0.0);
        let mat = Mat {
            albedo: PAPER,
            glow: LIT + hex(0xff8a3d) * (2.6 * heat),
        };
        let mut p = piece(c, at, DEPTH, mat);
        p.size = 1.0 - leave * leave * 0.98;
        logo.push(p);
    }
    let w = Weather {
        top: 0x24195e,
        horizon: 0xe0607a,
        halo: 0xff9a5c,
        halo_power: 0.5,
        sun: 0xffe2c4,
        sun_power: 1.7,
        cloud: 0xc9608f,
        shade: 0x8f3d86,
        ambient: 1.1,
        stars: 0.6,
    };
    world(t, w, logo, Vec::new())
}

/// The letters become an equaliser: every column rides its own beat.
fn running(t: f32) -> Scene {
    let logo = logo(|c| {
        let beat = 0.5 + 0.5 * wave(2.0 * t + c.x * 0.16);
        let off = 0.5 + 0.5 * wave(3.0 * t + c.x * 0.23 - c.y * 0.12);
        let k = (beat * 0.6 + off * 0.4).powi(2);
        let depth = DEPTH + 1.7 * k;
        (
            V(0.0, 0.0, (depth - DEPTH) * 0.5),
            depth,
            hex(0x18d8ff) * (1.7 * k * k),
        )
    });
    let w = Weather {
        top: 0x03122e,
        horizon: 0x0a5c9c,
        halo: 0x16b6f0,
        halo_power: 0.36,
        sun: 0xd8f6ff,
        sun_power: 1.35,
        cloud: 0x2478bd,
        shade: 0x1c4a9c,
        ambient: 1.25,
        stars: 1.0,
    };
    world(t, w, logo, Vec::new())
}

/// A lantern drifts across and only what it passes is readable.
fn searching(t: f32) -> Scene {
    let lamp = V(4.3 * wave(t), 0.7 + 1.3 * wave(2.0 * t), 2.6);
    let mut logo = logo(|c| {
        let d = V(c.x - lamp.0, c.y - lamp.1, 0.0);
        let k = smooth(1.0 - d.dot(d).sqrt() / 3.6);
        (V(0.0, 0.0, 0.25 * k), DEPTH, hex(0x2ee6b0) * (1.6 * k))
    });
    // Dimmer than elsewhere, so the lantern has something to reveal.
    for p in &mut logo {
        p.mat.albedo = PAPER * 0.75;
        p.mat.glow = p.mat.glow - LIT * 0.6;
    }
    let gem = cube(lamp, 0.8, 0.8, PAPER, hex(0xd6ffef) * 4.5);
    let cubes = vec![spin(gem, t * PI, 0.6)];
    let w = Weather {
        top: 0x02161c,
        horizon: 0x0c5a5c,
        halo: 0x1fae90,
        halo_power: 0.28,
        sun: 0xc8fff0,
        sun_power: 0.75,
        cloud: 0x1f7672,
        shade: 0x12505e,
        ambient: 1.15,
        stars: 1.2,
    };
    world(t, w, logo, cubes)
}

/// Subagents: six bright blocks in orbit around the one that sent them.
fn swarm(t: f32) -> Scene {
    const CREW: [u32; 6] = [0xff4fa3, 0xffc14f, 0x4fd8ff, 0x8cff6b, 0xb07bff, 0xff7a4f];
    let logo = logo(|_| (V(0.0, 0.10 * wave(t), 0.0), DEPTH, V::default()));
    let mut cubes = Vec::new();
    for (i, c) in CREW.iter().enumerate() {
        let base = i as f32 / 6.0;
        let tilt = if i % 2 == 0 { 0.42 } else { -0.30 };
        // A short tail of shrinking blocks follows each one.
        for tail in 0..5 {
            let a = (t + base - tail as f32 * 0.017) * TAU;
            let at = V(5.9 * a.cos(), 1.0 + 5.2 * a.sin() * tilt, 4.0 * a.sin());
            let k = 1.0 - tail as f32 * 0.19;
            let glow = hex(*c) * (2.4 * k * k);
            cubes.push(spin(cube(at, 0.95 * k, 0.95 * k, hex(*c), glow), a, 0.5));
        }
    }
    let w = Weather {
        top: 0x16052e,
        horizon: 0x8a2172,
        halo: 0xe0409a,
        halo_power: 0.32,
        sun: 0xffe0f2,
        sun_power: 1.35,
        cloud: 0x8e3389,
        shade: 0x5a2380,
        ambient: 1.2,
        stars: 1.2,
    };
    world(t, w, logo, cubes)
}

/// It needs you: the blocks knock twice under an amber lamp, then hold.
fn waiting(t: f32) -> Scene {
    let knock = |x: f32| {
        if (0.0..1.0).contains(&x) {
            (x * PI).sin()
        } else {
            0.0
        }
    };
    let logo = logo(|c| {
        let s = t - c.letter as f32 * 0.05;
        let k = knock((s - 0.08) / 0.15) + 0.6 * knock((s - 0.25) / 0.13);
        (V(0.0, 0.9 * k, 0.0), DEPTH, hex(0xffa51f) * (0.9 * k))
    });
    let lamp = pulse(t - 0.2, 0.32);
    let w = Weather {
        top: 0x1c0d05,
        horizon: 0x8a4a0c,
        halo: 0xffa51f,
        halo_power: 0.25 + 0.4 * lamp,
        sun: 0xfff0d0,
        sun_power: 1.45,
        cloud: 0xa8651f,
        shade: 0x7a3a1c,
        ambient: 1.1,
        stars: 0.8,
    };
    world(t, w, logo, Vec::new())
}

/// Done. A green dawn, a jump, and confetti.
fn shipped(t: f32) -> Scene {
    const PAPERS: [u32; 5] = [0xff5f8a, 0xffd23f, 0x3fd4ff, 0xa98bff, 0x6bff9c];
    let logo = logo(|c| {
        let k = pulse(t - 0.22 - c.letter as f32 * 0.14, 0.15);
        (V(0.0, 1.0 * k, 0.0), DEPTH, hex(0x4dff9a) * (0.6 * k))
    });
    let mut cubes = Vec::new();
    for i in 0..44 {
        let fall = (t + noise(i)).rem_euclid(1.0);
        let sway = 0.5 * wave(t + noise(i + 300));
        let z = if i % 3 == 0 { 2.5 } else { -3.0 } + noise(i + 400);
        let at = V(noise(i + 100) * 15.0 - 7.5 + sway, 8.5 - 15.0 * fall, z);
        let c = hex(PAPERS[i % 5]);
        let size = 0.34 + 0.22 * noise(i + 200);
        let turn = TAU * (t * (1 + i % 2) as f32 + noise(i));
        cubes.push(spin(cube(at, size, 0.1, c, c * 0.55), turn, turn + 1.0));
    }
    let w = Weather {
        top: 0x06303a,
        horizon: 0x2a9c70,
        halo: 0xd8ff9a,
        halo_power: 0.42,
        sun: 0xfffbe0,
        sun_power: 1.7,
        cloud: 0x52b58d,
        shade: 0x1f7a72,
        ambient: 1.1,
        stars: 0.4,
    };
    world(t, w, logo, cubes)
}
