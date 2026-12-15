//! `cargo run -p xtask -- <tâche>`
//!
//! * `icons` : génère `assets/logo/kindle.ico` (16 → 256 px) et les PNG de
//!   l'installeur à partir de `assets/logo/kindle-app.svg`, rendu par resvg.

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::ExtendedColorType;
use resvg::{tiny_skia, usvg};
use std::path::{Path, PathBuf};

const ICO_SIZES: &[u32] = &[16, 20, 24, 32, 40, 48, 64, 96, 128, 256];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("racine du workspace").to_path_buf()
}

fn render(tree: &usvg::Tree, size: u32) -> Vec<u8> {
    let mut pixmap = tiny_skia::Pixmap::new(size, size).expect("taille valide");
    let scale = size as f32 / tree.size().width().max(tree.size().height());
    resvg::render(tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // tiny-skia est en alpha prémultiplié ; ICO/PNG attendent de l'alpha droit.
    let mut data = pixmap.take();
    for px in data.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    data
}

fn icons() -> Result<(), Box<dyn std::error::Error>> {
    let root = root();
    let svg = std::fs::read(root.join("assets/logo/kindle-app.svg"))?;
    let tree = usvg::Tree::from_data(&svg, &usvg::Options::default())?;

    let rendered: Vec<(u32, Vec<u8>)> = ICO_SIZES.iter().map(|&s| (s, render(&tree, s))).collect();
    let frames = rendered
        .iter()
        .map(|(s, data)| IcoFrame::as_png(data, *s, *s, ExtendedColorType::Rgba8))
        .collect::<Result<Vec<_>, _>>()?;
    let ico_path = root.join("assets/logo/kindle.ico");
    IcoEncoder::new(std::fs::File::create(&ico_path)?).encode_images(&frames)?;
    println!("écrit {}", ico_path.display());

    for size in [256u32, 512] {
        let data = render(&tree, size);
        let path = root.join(format!("assets/logo/kindle-{size}.png"));
        image::save_buffer(&path, &data, size, size, ExtendedColorType::Rgba8)?;
        println!("écrit {}", path.display());
    }
    Ok(())
}

fn main() {
    let task = std::env::args().nth(1).unwrap_or_default();
    let result = match task.as_str() {
        "icons" => icons(),
        _ => {
            eprintln!("usage : cargo run -p xtask -- icons");
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        eprintln!("erreur : {e}");
        std::process::exit(1);
    }
}
