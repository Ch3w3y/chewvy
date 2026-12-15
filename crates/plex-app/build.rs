//! Export the hybrid-graphics GPU preference from `chewvy.exe`.
//!
//! The two statics in `src/gl/gpu_preference.rs` only work when they are in
//! the executable's export table, and rustc exports nothing from a binary. A
//! module-definition file handed to the linker exports them (and keeps them
//! from being discarded as unreferenced). Applies to the binaries only, on
//! Windows only: GNU ld (the `x86_64-pc-windows-gnu` release target) takes the
//! `.def` as an input file, MSVC's `link.exe` takes `/DEF:`.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/gl/gpu_preference.def");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") else {
        println!("cargo:warning=CARGO_MANIFEST_DIR unset: GPU preference not exported");
        return;
    };
    let def = std::path::Path::new(&manifest_dir).join("src/gl/gpu_preference.def");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEF:{}", def.display());
    } else {
        println!("cargo:rustc-link-arg-bins={}", def.display());
    }
}
