//! The experimental ANGLE window context on Windows (`CHEWVY_GL=angle`).
//!
//! Why it exists: the libmpv OpenGL render API can only hand decoded frames
//! straight to the picture on Windows when the GL context is ANGLE's EGL.
//! mpv's `d3d11-egl` interop gives up unless the current context is an EGL
//! one with ANGLE's D3D share-handle extensions (mpv v0.42.0
//! `video/out/opengl/hwdec_d3d11egl.c:90-111`), and the `dxva2-dxinterop`
//! interop needs a handle only mpv's own `dxinterop` window provides
//! (`hwdec_dxva2gldx.c:71`, `context_dxinterop.c:558`), which the render API
//! cannot pass in (`video/out/gpu/libmpv_gpu.c:29-45`). Under the default WGL
//! context AMD and Intel therefore decode with `d3d11va-copy`, NVIDIA
//! zero-copy through CUDA-GL; docs/HARDWARE_DECODE.md section g has the
//! whole derivation.
//!
//! WGL stays the default. ANGLE is only tried when asked for and when both of
//! its DLLs sit next to `chewvy.exe`: glutin loads `libEGL.dll` with
//! `LOAD_LIBRARY_SEARCH_DEFAULT_DIRS` (app directory, then System32;
//! `glutin-0.32.3/src/lib_loading.rs:28-30`) and, without one there, would
//! fall through to `atioglxx.dll` - AMD's driver, an EGL that is not ANGLE
//! (`glutin-0.32.3/src/api/egl/mod.rs:36`). mpv then finds the same module by
//! name (`LoadLibraryW(L"LIBEGL.DLL")`, `angle_dynamic.c:24`): Windows hands
//! back a DLL already loaded under that name instead of searching again.
//!
//! The decisions are plain functions so they are tested on every platform;
//! only the window host on Windows calls them.

use std::path::Path;

/// The environment variable that picks the window's GL API.
pub(crate) const ENV: &str = "CHEWVY_GL";

/// The two DLLs ANGLE consists of, looked for in the app directory.
///
/// ANGLE's D3D11 back end also compiles shaders with `d3dcompiler_47.dll`,
/// which Windows 10 and 11 ship in System32, so it is not looked for here.
pub(crate) const DLLS: [&str; 2] = ["libEGL.dll", "libGLESv2.dll"];

/// The EGL display extensions mpv's `d3d11-egl` interop needs before it will
/// hand D3D11 frames to GL (`hwdec_d3d11egl.c:106-107`). Missing ones are
/// logged: playback still works, through `d3d11va-copy`.
pub(crate) const INTEROP_EXTENSIONS: [&str; 2] = [
    "EGL_ANGLE_d3d_share_handle_client_buffer",
    "EGL_ANGLE_stream_producer_d3d_texture",
];

/// The window GL API someone asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Request {
    /// The platform's own GL (WGL on Windows).
    #[default]
    Native,
    /// ANGLE's EGL over Direct3D 11.
    Angle,
}

/// Read [`ENV`]. Returns the request and, for a value it does not know, a
/// line to log, so a typo is visible instead of silently ignored.
#[must_use]
pub(crate) fn parse(value: Option<&str>) -> (Request, Option<String>) {
    let Some(raw) = value else {
        return (Request::Native, None);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "angle" => (Request::Angle, None),
        "" | "native" | "wgl" => (Request::Native, None),
        _ => (
            Request::Native,
            Some(format!(
                "{ENV}={raw:?} is not a known value (use \"angle\"); using the native OpenGL context"
            )),
        ),
    }
}

/// The ANGLE DLLs that are not in `dir`, by name.
#[must_use]
pub(crate) fn missing_dlls(dir: &Path, exists: impl Fn(&Path) -> bool) -> Vec<&'static str> {
    DLLS.into_iter()
        .filter(|name| !exists(&dir.join(name)))
        .collect()
}

/// What the window host does with a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// Create the native context; nothing to say.
    Native,
    /// Try ANGLE first, the native context if that fails.
    Angle,
    /// ANGLE was asked for but cannot be used; the text says why.
    NativeBecause(String),
}

/// Decide from the request and the app directory's contents. `dir` is `None`
/// when the executable's own path could not be read.
#[must_use]
pub(crate) fn plan(request: Request, dir: Option<&Path>, exists: impl Fn(&Path) -> bool) -> Plan {
    if request == Request::Native {
        return Plan::Native;
    }
    let Some(dir) = dir else {
        return Plan::NativeBecause(
            "ANGLE was asked for, but the app directory is unknown; using the native OpenGL context"
                .to_owned(),
        );
    };
    let missing = missing_dlls(dir, exists);
    if missing.is_empty() {
        Plan::Angle
    } else {
        Plan::NativeBecause(format!(
            "ANGLE was asked for, but {} not in {}; using the native OpenGL context",
            describe_missing(&missing),
            dir.display(),
        ))
    }
}

fn describe_missing(missing: &[&str]) -> String {
    match missing {
        [one] => format!("{one} is"),
        many => format!("{} are", many.join(" and ")),
    }
}

/// The interop extensions `has` does not report, for the log.
#[must_use]
pub(crate) fn missing_interop(has: impl Fn(&str) -> bool) -> Vec<&'static str> {
    INTEROP_EXTENSIONS
        .into_iter()
        .filter(|name| !has(name))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn only_angle_asks_for_angle_and_typos_are_reported() {
        assert_eq!(parse(None), (Request::Native, None));
        assert_eq!(parse(Some("")), (Request::Native, None));
        assert_eq!(parse(Some("angle")).0, Request::Angle);
        assert_eq!(parse(Some(" ANGLE ")).0, Request::Angle);
        assert_eq!(parse(Some("wgl")), (Request::Native, None));
        let (request, note) = parse(Some("angel"));
        assert_eq!(request, Request::Native);
        assert!(note.is_some_and(|text| text.contains("\"angel\"")));
    }

    #[test]
    fn angle_is_used_only_when_both_dlls_are_next_to_the_exe() {
        let dir = PathBuf::from("C:/Program Files/Chewvy");
        let all = |_: &Path| true;
        assert_eq!(plan(Request::Native, Some(&dir), all), Plan::Native);
        assert_eq!(plan(Request::Angle, Some(&dir), all), Plan::Angle);

        let only_egl = |path: &Path| path.ends_with("libEGL.dll");
        match plan(Request::Angle, Some(&dir), only_egl) {
            Plan::NativeBecause(text) => {
                assert!(text.contains("libGLESv2.dll is not in"), "{text}");
            }
            other => panic!("expected the native fallback, got {other:?}"),
        }
        match plan(Request::Angle, Some(&dir), |_: &Path| false) {
            Plan::NativeBecause(text) => {
                assert!(text.contains("libEGL.dll and libGLESv2.dll are"), "{text}");
            }
            other => panic!("expected the native fallback, got {other:?}"),
        }
        assert!(matches!(
            plan(Request::Angle, None, all),
            Plan::NativeBecause(_)
        ));
    }

    #[test]
    fn the_dlls_are_looked_for_in_the_app_directory() {
        let dir = PathBuf::from("app");
        let seen = std::cell::RefCell::new(Vec::new());
        let _ = missing_dlls(&dir, |path| {
            seen.borrow_mut().push(path.to_path_buf());
            true
        });
        assert_eq!(
            seen.into_inner(),
            vec![dir.join("libEGL.dll"), dir.join("libGLESv2.dll")]
        );
    }

    #[test]
    fn missing_interop_extensions_are_named() {
        assert!(missing_interop(|_| true).is_empty());
        assert_eq!(
            missing_interop(|name| name == "EGL_ANGLE_d3d_share_handle_client_buffer"),
            vec!["EGL_ANGLE_stream_producer_d3d_texture"]
        );
    }
}
