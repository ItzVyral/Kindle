//! `cargo run -p xtask -- <tâche>`
//!
//! * `icons` : génère `assets/logo/kindle.ico` (16 → 256 px) et les PNG de
//!   l'installeur à partir de `assets/logo/kindle-app.svg`, rendu par resvg.
//! * `license` : régénère `crates/kindle-app/wix/license.rtf` depuis LICENSE.md.
//! * `dist` : build release, dossier portable et MSI (WiX Toolset 3).

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::ExtendedColorType;
use resvg::{tiny_skia, usvg};
use std::path::{Path, PathBuf};
use std::process::Command;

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

/// Convertit LICENSE.md en RTF minimal pour la page de licence de l'installeur.
fn license_rtf() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let root = root();
    let md = std::fs::read_to_string(root.join("LICENSE.md"))?;
    let mut rtf = String::from("{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0 Segoe UI;}}\\fs18\n");
    for line in md.lines() {
        let (text, bold) = match line.trim_start_matches('#').trim() {
            t if line.starts_with('#') => (t, true),
            t => (t, false),
        };
        if bold {
            rtf.push_str("\\b ");
        }
        for ch in text.chars() {
            match ch {
                '\\' | '{' | '}' => {
                    rtf.push('\\');
                    rtf.push(ch);
                }
                c if c.is_ascii() => rtf.push(c),
                c => rtf.push_str(&format!("\\u{}?", c as u32 as i16)),
            }
        }
        if bold {
            rtf.push_str("\\b0");
        }
        rtf.push_str("\\par\n");
    }
    rtf.push('}');
    let path = root.join("crates/kindle-app/wix/license.rtf");
    std::fs::write(&path, rtf)?;
    println!("écrit {}", path.display());
    Ok(path)
}

fn run(cmd: &mut Command) -> Result<(), Box<dyn std::error::Error>> {
    println!("> {cmd:?}");
    let status = cmd.status().map_err(|e| format!("{:?} : {e}", cmd.get_program()))?;
    if !status.success() {
        return Err(format!("{:?} a échoué ({status})", cmd.get_program()).into());
    }
    Ok(())
}

/// Cherche libmpv-2.dll : KINDLE_LIBMPV, puis vendor/mpv/.
fn find_libmpv(root: &Path) -> Option<PathBuf> {
    std::env::var_os("KINDLE_LIBMPV")
        .map(PathBuf::from)
        .into_iter()
        .chain([root.join("vendor/mpv/libmpv-2.dll")])
        .find(|p| p.is_file())
}

/// Compile en release, prépare `target/dist/Kindle/` (version portable) puis,
/// si WiX Toolset 3 est installé, produit `target/dist/Kindle-<version>-x64.msi`.
fn dist() -> Result<(), Box<dyn std::error::Error>> {
    let root = root();
    run(Command::new(env!("CARGO")).current_dir(&root).args(["build", "--release", "-p", "kindle-app"]))?;
    license_rtf()?;

    let bin_dir = root.join("target/release");
    let dist = root.join("target/dist");
    let portable = dist.join("Kindle");
    std::fs::create_dir_all(&portable)?;
    std::fs::copy(bin_dir.join("kindle.exe"), portable.join("kindle.exe"))?;
    std::fs::copy(root.join("LICENSE.md"), portable.join("LICENSE.md"))?;
    let mpv = find_libmpv(&root);
    match &mpv {
        Some(dll) => {
            std::fs::copy(dll, portable.join("libmpv-2.dll"))?;
        }
        None => println!("remarque : libmpv-2.dll introuvable (vendor/mpv/ ou KINDLE_LIBMPV) — la vidéo ne sera pas embarquée"),
    }
    println!("version portable : {}", portable.display());

    let wix = std::env::var_os("WIX").map(|w| PathBuf::from(w).join("bin"));
    let tool = |name: &str| wix.as_ref().map(|b| b.join(format!("{name}.exe"))).unwrap_or_else(|| PathBuf::from(name));
    if Command::new(tool("candle")).arg("-?").output().is_err() {
        println!("WiX Toolset 3 introuvable : MSI non généré (installez-le puis relancez, ou utilisez `cargo wix`).");
        return Ok(());
    }
    let version = env!("CARGO_PKG_VERSION");
    let obj = dist.join("main.wixobj");
    let mut candle = Command::new(tool("candle"));
    candle
        .arg("-nologo")
        .arg("-arch")
        .arg("x64")
        .arg("-ext")
        .arg("WixUtilExtension")
        .arg(format!("-dCargoTargetBinDir={}", bin_dir.display()))
        .arg(format!("-dVersion={version}"))
        .arg("-out")
        .arg(&obj)
        .arg(root.join("crates/kindle-app/wix/main.wxs"));
    if let Some(dll) = &mpv {
        candle.arg(format!("-dMpvDll={}", dll.display()));
    }
    run(&mut candle)?;
    let msi = dist.join(format!("Kindle-{version}-x64.msi"));
    run(Command::new(tool("light"))
        .arg("-nologo")
        .arg("-ext")
        .arg("WixUIExtension")
        .arg("-ext")
        .arg("WixUtilExtension")
        .arg("-cultures:fr-FR")
        .arg("-spdb")
        .arg("-out")
        .arg(&msi)
        .arg(&obj))?;
    println!("installeur : {}", msi.display());
    Ok(())
}

fn main() {
    let task = std::env::args().nth(1).unwrap_or_default();
    let result = match task.as_str() {
        "icons" => icons(),
        "license" => license_rtf().map(|_| ()),
        "dist" => dist(),
        _ => {
            eprintln!("usage : cargo run -p xtask -- <icons | license | dist>");
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        eprintln!("erreur : {e}");
        std::process::exit(1);
    }
}
