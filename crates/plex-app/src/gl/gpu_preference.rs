//! Ask hybrid-graphics laptops for the discrete GPU.
//!
//! On a laptop with an integrated and a discrete GPU, the NVIDIA Optimus and
//! AMD PowerXpress drivers put an OpenGL program on the integrated GPU unless
//! the program says otherwise or the user set a per-app preference. The
//! documented way to say otherwise is to export these two symbols from the
//! **executable** (NVIDIA: "Optimus Rendering Policies", AMD: "Device
//! Selection for Hybrid Graphics"); the driver reads them with `GetProcAddress`
//! on the process image when the first GL context is created.
//!
//! A `#[no_mangle]` static is not enough on its own: rustc does not put symbols
//! of a binary in its export table. `crates/plex-app/build.rs` therefore passes
//! `gpu_preference.def` (beside this file) to the linker of the `chewvy`
//! binary; that also keeps the linker from discarding the statics, which
//! nothing else references. Verified with `llvm-objdump -p` on an
//! `x86_64-pc-windows-gnu` build (thin and fat LTO): the export table lists
//! both names. Windows' own per-app "Graphics settings" still override this.

/// NVIDIA Optimus: `1` = prefer the high-performance GPU.
#[cfg(target_os = "windows")]
#[allow(
    unsafe_code,
    non_upper_case_globals,
    reason = "the driver looks this exact, unmangled name up in the exe"
)]
#[no_mangle]
pub static NvOptimusEnablement: u32 = 1;

/// AMD PowerXpress / Switchable Graphics: `1` = prefer the high-performance GPU.
#[cfg(target_os = "windows")]
#[allow(
    unsafe_code,
    non_upper_case_globals,
    reason = "the driver looks this exact, unmangled name up in the exe"
)]
#[no_mangle]
pub static AmdPowerXpressRequestHighPerformance: i32 = 1;
