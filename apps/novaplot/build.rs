//! Embed the desktop application's icon in Windows MSVC binaries.

#[path = "build/winres.rs"]
mod winres;

use std::{env, fs, path::PathBuf};

fn main() {
    let source = "../../crates/novaplot-gui/assets/icon.png";
    println!("cargo:rerun-if-changed={source}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build/winres.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("novaplot.res");
    let images = winres::icon_images(&fs::read(source).expect("read Novaplot icon"));
    fs::write(&path, winres::res_file(&images)).expect("write Novaplot icon resource");
    println!("cargo:rustc-link-arg-bin=novaplot={}", path.display());
}
