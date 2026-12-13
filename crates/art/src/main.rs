//! `cargo run -rp t3-discord-art -- <out-dir> [--still <t>] [scene...]`

mod badges;
mod logo;
mod scenes;
mod trace;

use std::{error::Error, fs, path::Path};
use webp_animation::{AnimParams, Encoder, EncoderOptions, EncodingConfig, EncodingType};

const SIZE: usize = 512;
const SAMPLES: u32 = 56;
const FRAME_MS: i32 = 50;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return Err("usage: t3-discord-art <out-dir> [--still <t>] [scene...]".into());
    }
    let out = args.remove(0);
    let out = Path::new(&out);
    let still: Option<f32> = match args.iter().position(|a| a == "--still") {
        Some(i) => {
            let t = args
                .get(i + 1)
                .ok_or("--still needs a time from 0 to 1")?
                .parse()?;
            args.drain(i..i + 2);
            Some(t)
        }
        None => None,
    };
    let wanted = |name: &str| args.is_empty() || args.iter().any(|a| a == name);
    fs::create_dir_all(out)?;

    for s in scenes::SCENES.iter().filter(|s| wanted(s.name)) {
        if let Some(t) = still {
            let px = (s.build)(t).render(SIZE, 24);
            let path = out.join(format!("{}.png", s.name));
            image::save_buffer(path, &px, SIZE as u32, SIZE as u32, image::ColorType::Rgba8)?;
            continue;
        }
        let frames =
            (0..s.frames).map(|f| (s.build)(f as f32 / s.frames as f32).render(SIZE, SAMPLES));
        encode(&out.join(format!("{}.webp", s.name)), SIZE, 76.0, frames)?;
    }
    for b in badges::BADGES.iter().filter(|b| wanted(b.name)) {
        let frames = (0..badges::FRAMES).map(|f| b.render(f as f32 / badges::FRAMES as f32));
        encode(
            &out.join(format!("{}.webp", b.name)),
            badges::SIZE,
            90.0,
            frames,
        )?;
    }
    Ok(())
}

fn encode(
    path: &Path,
    size: usize,
    quality: f32,
    frames: impl Iterator<Item = Vec<u8>>,
) -> Result<(), Box<dyn Error>> {
    let mut config = EncodingConfig::new_lossy(quality);
    config.method = 6;
    if let EncodingType::Lossy(l) = &mut config.encoding_type {
        l.alpha_quality = 100;
    }
    let mut enc = Encoder::new_with_options(
        (size as u32, size as u32),
        EncoderOptions {
            anim_params: AnimParams { loop_count: 0 },
            // Whole frames only: partial updates leave blocky ghosts on soft skies.
            kmin: 0,
            kmax: 1,
            encoding_config: Some(config),
            ..Default::default()
        },
    )?;
    let mut ms = 0;
    for px in frames {
        enc.add_frame(&px, ms)?;
        ms += FRAME_MS;
    }
    let data = enc.finalize(ms)?;
    println!("{} {} KB", path.display(), data.len() / 1024);
    fs::write(path, &*data)?;
    Ok(())
}
