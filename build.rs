// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! Renders the logo to an icon and embeds it, with the version details, in the executable.

use std::{env, error::Error, fs::File, io::Cursor, path::PathBuf};

use ico::{IconDir, IconDirEntry, IconImage, ResourceType};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{Options, Resolvers, Tree},
};

const LOGO: &str = "assets/logo.svg";
/// The sizes Windows asks for at display scales from 100% to 250%, plus the large Explorer view.
const SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 80, 256];

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={LOGO}");

    let logo =
        Tree::from_data(&std::fs::read(LOGO)?, &Options::default(), &Resolvers::default())?;
    let mut icon = IconDir::new(ResourceType::Icon);
    for size in SIZES {
        let mut pixels = Pixmap::new(size, size).ok_or("invalid icon size")?;
        let scale = size as f32 / logo.size().width();
        resvg::render(&logo, Transform::from_scale(scale, scale), &mut pixels.as_mut());
        let image = IconImage::read_png(Cursor::new(pixels.encode_png()?))?;
        icon.add_entry(IconDirEntry::encode(&image)?);
    }
    // `installer/build.ps1` also uses this file.
    let path = PathBuf::from(env::var("OUT_DIR")?).join("ferrium.ico");
    icon.write(File::create(&path)?)?;

    winresource::WindowsResource::new()
        .set_icon(path.to_str().ok_or("build path is not valid Unicode")?)
        .set("ProductName", "Ferrium")
        .set("FileDescription", "Ferrium")
        .set("LegalCopyright", "Copyright (C) 2026 PierrunoYT")
        .compile()?;
    Ok(())
}
