//! The libmpv function table: every libmpv function this crate calls, resolved
//! once, plus the client-API version check that runs when it is resolved.
//!
//! # Why a table
//!
//! On Windows `chewvy.exe` used to import `libmpv-2.dll`, and `libmpv-2.dll`
//! imports `vulkan-1.dll`, which only a Vulkan-capable graphics driver
//! installs. On a PC without it (a VM, a Remote Desktop session, an old
//! integrated GPU) the Windows loader refused to start the exe and showed its
//! own terse "vulkan-1.dll was not found" box before any of our code ran. On
//! Windows the library is therefore loaded at run time ([`load`]), so a failure
//! is an ordinary [`LoadError`] that the app explains in its own dialog
//! (`crates/plex-app/src/main.rs`) before it opens a window.
//!
//! On Linux and macOS the build still links libmpv: the AppImage
//! (`linuxdeploy`) and the macOS bundle (`dylibbundler`) find what to ship by
//! walking the executable's link-time dependencies, and a distro libmpv is a
//! package dependency there, so its absence is not a support case. The table is
//! filled from those linked symbols instead. Either way every call in
//! [`crate::mpv_link`] and [`crate::render_link`] goes through the same
//! [`Api`], and the same version check runs on every platform.
//!
//! # Windows search order
//!
//! `LoadLibraryExW` with `LOAD_LIBRARY_SEARCH_APPLICATION_DIR |
//! LOAD_LIBRARY_SEARCH_SYSTEM32`: the exe's own directory, then System32, for
//! libmpv **and** for everything libmpv imports. The current directory and
//! `PATH` are never searched, so a `libmpv-2.dll` (or a dependency of it)
//! planted in a download folder or a writable `PATH` entry is never loaded.
//! [`LIBMPV_PATH_ENV`] names one absolute file instead (development and CI,
//! where test executables live in `target\<profile>\deps`); its dependencies
//! then come from its own directory and System32.
//!
//! # Signatures
//!
//! The function types are written once in the `mpv_api!` invocation below and
//! checked against the committed bindgen declarations ([`crate::ffi`]) at
//! compile time: on Linux/macOS by filling the table from those declarations,
//! on Windows by a generic function that coerces each declaration to its table
//! type but is never instantiated, so it type-checks without referencing (and
//! so without linking) any libmpv symbol.

#![allow(unsafe_code)]

use std::fmt;
use std::os::raw::{c_char, c_int, c_ulong, c_void};
use std::sync::OnceLock;

use crate::ffi as mpv;

/// Oldest libmpv client API [`load`] accepts.
///
/// Every function in the table exists in client API 2.0 with the signature the
/// table uses (`DOCS/client-api-changes.rst`: 2.0 removed the old `opengl_cb`
/// API and the deprecated functions; 2.1-2.5 only added functions this crate
/// does not call or changed behaviour it does not rely on). The major version
/// must match exactly: a new major is mpv's way of announcing an ABI break.
/// Anything between this floor and [`SUPPORTED_CLIENT_API`] still runs; a
/// property or option such a libmpv lacks is refused by mpv per call and shows
/// up as that call's error, so [`Api::below_supported`] is reported as a
/// warning rather than refused.
pub const MIN_CLIENT_API: ClientApi = ClientApi { major: 2, minor: 0 };

/// The client API this crate is built and tested against: the floor the build
/// script enforces on the headers (`build.rs` `MIN_MPV_VERSION`, mpv 0.40).
pub const SUPPORTED_CLIENT_API: ClientApi = ClientApi { major: 2, minor: 5 };

/// Environment variable naming an absolute path to the libmpv DLL to load
/// instead of searching the application directory (Windows only).
pub const LIBMPV_PATH_ENV: &str = "CHEWVY_LIBMPV";

/// File names tried in the application directory on Windows, in order:
/// the MinGW build mpv publishes (and the release packages bundle) first,
/// then the MSVC spelling of the same library.
pub const WINDOWS_LIBRARY_NAMES: &[&str] = &["libmpv-2.dll", "mpv-2.dll"];

/// The Vulkan loader `libmpv-2.dll` imports; installed by the graphics driver.
pub const VULKAN_LOADER: &str = "vulkan-1.dll";

/// A libmpv client API version (`MPV_MAKE_VERSION(major, minor)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClientApi {
    /// ABI generation; bumped only on breaking changes.
    pub major: u32,
    /// Additions within one major.
    pub minor: u32,
}

impl ClientApi {
    /// Unpack `mpv_client_api_version()`: `client.h` defines the packing as
    /// `((major) << 16) | (minor)`.
    #[must_use]
    pub fn from_packed(packed: u64) -> Self {
        Self {
            major: u32::try_from(packed >> 16).unwrap_or(u32::MAX),
            minor: u32::try_from(packed & 0xffff).unwrap_or(0),
        }
    }

    /// The packed form `mpv_client_api_version()` returns.
    #[must_use]
    pub fn packed(self) -> u64 {
        (u64::from(self.major) << 16) | u64::from(self.minor)
    }
}

impl fmt::Display for ClientApi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// Whether a loaded libmpv's client API is one this crate can call.
///
/// # Errors
///
/// [`MIN_CLIENT_API`] back when `found` has another major version or is older.
pub fn check_client_api(found: ClientApi) -> Result<(), ClientApi> {
    if found.major == MIN_CLIENT_API.major && found >= MIN_CLIENT_API {
        Ok(())
    } else {
        Err(MIN_CLIENT_API)
    }
}

/// Why libmpv could not be made ready.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LoadError {
    /// The library (or something it imports) could not be loaded.
    #[error("could not load {library}: {detail}")]
    Open {
        /// The library asked for (a file name, or the override path).
        library: String,
        /// The operating system's error, with its code.
        detail: String,
        /// Whether the library file itself exists where it was looked for
        /// (`None` where that was not checked).
        library_present: Option<bool>,
        /// Whether the Vulkan loader is installed in System32 (Windows only).
        vulkan_present: Option<bool>,
    },
    /// The library loaded but lacks a function this crate calls.
    #[error("{library} has no {symbol}: {detail}")]
    Symbol {
        /// The library that was loaded.
        library: String,
        /// The missing function.
        symbol: String,
        /// The operating system's error.
        detail: String,
    },
    /// The library's client API is not one this crate can call.
    #[error("{library} provides libmpv client API {found}, but {required} or a newer {}.x is required", required.major)]
    Version {
        /// The library that was loaded.
        library: String,
        /// What `mpv_client_api_version()` returned.
        found: ClientApi,
        /// [`MIN_CLIENT_API`].
        required: ClientApi,
    },
}

impl LoadError {
    /// The text for the dialog the app shows when it cannot start, worded for
    /// the platform this build runs on.
    #[must_use]
    pub fn user_message(&self) -> String {
        self.message_for(cfg!(windows))
    }

    /// [`Self::user_message`] for an explicit platform (pure, for tests).
    ///
    /// Names the likely cause first, then what to do, then the system's own
    /// error text so a support request carries it.
    #[must_use]
    pub fn message_for(&self, windows: bool) -> String {
        match self {
            Self::Open {
                library,
                detail,
                library_present,
                vulkan_present,
            } => {
                let (cause, fix) = if !windows {
                    (
                        format!("Chewvy could not load its video engine, libmpv ({library})."),
                        "Install libmpv (mpv 0.40 or newer) from your distribution, or use \
                         the Chewvy AppImage, which bundles it."
                            .to_owned(),
                    )
                } else if *library_present == Some(false) {
                    (
                        format!(
                            "Chewvy could not start because its video engine ({library}) is \
                             missing from its folder."
                        ),
                        "Reinstall Chewvy, or extract the whole zip rather than chewvy.exe \
                         alone."
                            .to_owned(),
                    )
                } else if *vulkan_present == Some(false) {
                    (
                        format!(
                            "Chewvy could not start because its video engine ({library}) needs \
                             the Vulkan runtime ({VULKAN_LOADER}), and it is not installed on \
                             this PC."
                        ),
                        format!(
                            "{VULKAN_LOADER} is installed by the graphics driver. Install or \
                             update the driver from your GPU maker (NVIDIA, AMD or Intel). In \
                             a virtual machine or a Remote Desktop session, turn on 3D \
                             acceleration or run Chewvy on the PC itself."
                        ),
                    )
                } else {
                    (
                        format!(
                            "Chewvy could not start because its video engine ({library}) could \
                             not be loaded. The usual cause is a missing or broken graphics \
                             driver: the engine needs the Vulkan runtime ({VULKAN_LOADER}) \
                             that the driver installs."
                        ),
                        "Install or update the graphics driver from your GPU maker, then \
                         reinstall Chewvy if this keeps happening."
                            .to_owned(),
                    )
                };
                let system = if windows { "Windows" } else { "The system" };
                format!("{cause}\n\n{fix}\n\n{system} reported: {detail}")
            }
            Self::Symbol {
                library,
                symbol,
                detail,
            } => format!(
                "Chewvy could not start because its video engine ({library}) is not a \
                 compatible libmpv build: it has no {symbol}.\n\nReinstall Chewvy to restore \
                 the libmpv it ships with.\n\nDetails: {detail}"
            ),
            Self::Version {
                library,
                found,
                required,
            } => format!(
                "Chewvy could not start because its video engine ({library}) is libmpv client \
                 API {found}, and Chewvy needs {required} or a newer {}.x (it is built for \
                 {SUPPORTED_CLIENT_API}).\n\nReinstall Chewvy to restore the libmpv it ships \
                 with.",
                required.major
            ),
        }
    }
}

/// Declares the table once: the struct, the symbol list, the compile-time
/// signature check against the bindgen declarations, and both ways of filling
/// it.
macro_rules! mpv_api {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        /// One function pointer per libmpv function this crate calls.
        #[allow(clippy::struct_field_names, reason = "the fields are the C names")]
        pub(crate) struct Fns {
            $(pub(crate) $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }

        /// Every symbol in [`Fns`], in declaration order.
        pub const SYMBOLS: &[&str] = &[$(stringify!($name)),*];

        /// Filled from the link-time declarations; the coercions are the
        /// signature check.
        #[cfg(not(windows))]
        fn linked() -> Fns {
            Fns { $($name: mpv::$name,)* }
        }

        /// The signature check where nothing is linked: type-checked by the
        /// compiler but, being generic and never instantiated, never compiled
        /// to code, so it never references (or links) a libmpv symbol.
        #[cfg(windows)]
        #[allow(dead_code, reason = "a compile-time check, never called")]
        fn signatures_match_the_bindings<T>(_never: T) {
            $(let _: unsafe extern "C" fn($($arg),*) $(-> $ret)? = mpv::$name;)*
        }

        /// Resolve every symbol from a loaded library.
        #[cfg(any(windows, all(test, target_os = "linux")))]
        fn resolve(lib: &libloading::Library, library: &str) -> Result<Fns, LoadError> {
            Ok(Fns {
                $($name: {
                    // SAFETY: the type is the C signature from `client.h` /
                    // `render.h`, checked against the bindgen declarations
                    // above; the pointer is copied out of the `Symbol` and used
                    // only while the library stays loaded, which is forever
                    // (the `Api` holding both lives in a `static`).
                    let symbol = unsafe {
                        lib.get::<unsafe extern "C" fn($($arg),*) $(-> $ret)?>(
                            concat!(stringify!($name), "\0").as_bytes(),
                        )
                    };
                    *symbol.map_err(|err| LoadError::Symbol {
                        library: library.to_owned(),
                        symbol: stringify!($name).to_owned(),
                        detail: error_chain(&err),
                    })?
                },)*
            })
        }
    };
}

mpv_api! {
    mpv_client_api_version: fn() -> c_ulong;
    mpv_event_name: fn(mpv::mpv_event_id) -> *const c_char;
    mpv_create: fn() -> *mut mpv::mpv_handle;
    mpv_initialize: fn(*mut mpv::mpv_handle) -> c_int;
    mpv_destroy: fn(*mut mpv::mpv_handle);
    mpv_set_wakeup_callback: fn(
        *mut mpv::mpv_handle,
        Option<unsafe extern "C" fn(*mut c_void)>,
        *mut c_void
    );
    mpv_set_option_string: fn(*mut mpv::mpv_handle, *const c_char, *const c_char) -> c_int;
    mpv_command: fn(*mut mpv::mpv_handle, *mut *const c_char) -> c_int;
    mpv_command_async: fn(*mut mpv::mpv_handle, u64, *mut *const c_char) -> c_int;
    mpv_set_property_async: fn(
        *mut mpv::mpv_handle,
        u64,
        *const c_char,
        mpv::mpv_format,
        *mut c_void
    ) -> c_int;
    mpv_observe_property: fn(*mut mpv::mpv_handle, u64, *const c_char, mpv::mpv_format) -> c_int;
    mpv_request_log_messages: fn(*mut mpv::mpv_handle, *const c_char) -> c_int;
    mpv_wait_event: fn(*mut mpv::mpv_handle, f64) -> *mut mpv::mpv_event;
    mpv_render_context_create: fn(
        *mut *mut mpv::mpv_render_context,
        *mut mpv::mpv_handle,
        *mut mpv::mpv_render_param
    ) -> c_int;
    mpv_render_context_set_update_callback: fn(
        *mut mpv::mpv_render_context,
        mpv::mpv_render_update_fn,
        *mut c_void
    );
    mpv_render_context_update: fn(*mut mpv::mpv_render_context) -> u64;
    mpv_render_context_render: fn(*mut mpv::mpv_render_context, *mut mpv::mpv_render_param) -> c_int;
    mpv_render_context_get_info: fn(*mut mpv::mpv_render_context, mpv::mpv_render_param) -> c_int;
    mpv_render_context_report_swap: fn(*mut mpv::mpv_render_context);
    mpv_render_context_free: fn(*mut mpv::mpv_render_context);
}

/// A ready libmpv: its resolved functions and the version it reported.
///
/// Only [`load`] makes one, and it lives for the rest of the process, so the
/// function pointers can never outlive the library they point into.
pub struct Api {
    pub(crate) fns: Fns,
    client_api: ClientApi,
    library: String,
    /// Keeps the runtime-loaded library mapped (never dropped: `Api` is only
    /// ever stored in a `static`).
    #[cfg(windows)]
    _library: libloading::Library,
}

impl Api {
    /// What `mpv_client_api_version()` reported when the library was loaded.
    #[must_use]
    pub fn client_api(&self) -> ClientApi {
        self.client_api
    }

    /// Where the functions came from: the file loaded on Windows, or a note
    /// that they were linked at build time.
    #[must_use]
    pub fn library(&self) -> &str {
        &self.library
    }

    /// `true` when the library is older than [`SUPPORTED_CLIENT_API`]: it
    /// runs, but options added since may be refused (worth a log warning).
    #[must_use]
    pub fn below_supported(&self) -> bool {
        self.client_api < SUPPORTED_CLIENT_API
    }
}

impl fmt::Debug for Api {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Api")
            .field("library", &self.library)
            .field("client_api", &self.client_api)
            .finish_non_exhaustive()
    }
}

static LOADED: OnceLock<Result<Api, LoadError>> = OnceLock::new();

/// Load libmpv (once per process) and check its client API.
///
/// The first call does the work; later calls return the same table or the same
/// error. The app calls this before it opens a window so a failure becomes a
/// clear dialog; [`crate::FfiPlayer::new`] calls it too.
///
/// # Errors
///
/// [`LoadError`] when the library cannot be loaded, lacks a function this crate
/// calls, or reports a client API outside [`check_client_api`].
pub fn load() -> Result<&'static Api, LoadError> {
    LOADED.get_or_init(open).as_ref().map_err(Clone::clone)
}

/// Read the version off a filled table and accept or refuse it.
fn finish(
    fns: Fns,
    library: String,
    #[cfg(windows)] handle: libloading::Library,
) -> Result<Api, LoadError> {
    // SAFETY: `mpv_client_api_version` takes no arguments, dereferences
    // nothing, and may be called before any handle exists (client.h).
    let packed = unsafe { (fns.mpv_client_api_version)() };
    #[allow(clippy::useless_conversion, reason = "c_ulong is 32 bits on Windows")]
    let found = ClientApi::from_packed(u64::from(packed));
    if let Err(required) = check_client_api(found) {
        return Err(LoadError::Version {
            library,
            found,
            required,
        });
    }
    Ok(Api {
        fns,
        client_api: found,
        library,
        #[cfg(windows)]
        _library: handle,
    })
}

#[cfg(not(windows))]
fn open() -> Result<Api, LoadError> {
    finish(linked(), "libmpv (linked at build time)".to_owned())
}

#[cfg(windows)]
fn open() -> Result<Api, LoadError> {
    use libloading::os::windows::{
        Library, LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    use std::path::{Path, PathBuf};

    let vulkan_present = || {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        Some(
            Path::new(&root)
                .join("System32")
                .join(VULKAN_LOADER)
                .is_file(),
        )
    };

    if let Some(path) = std::env::var_os(LIBMPV_PATH_ENV).filter(|v| !v.is_empty()) {
        let path = PathBuf::from(path);
        let library = path.display().to_string();
        if !path.is_absolute() {
            return Err(LoadError::Open {
                library,
                detail: format!("{LIBMPV_PATH_ENV} must be an absolute path"),
                library_present: None,
                vulkan_present: None,
            });
        }
        // SAFETY: loading runs the DLL's initialisers. This is the file the
        // user or the test harness named explicitly; its imports are searched
        // only in its own directory and System32.
        let loaded = unsafe {
            Library::load_with_flags(
                &path,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        return match loaded {
            Ok(lib) => from_library(lib.into(), library),
            Err(err) => Err(LoadError::Open {
                library,
                detail: error_chain(&err),
                library_present: Some(path.is_file()),
                vulkan_present: vulkan_present(),
            }),
        };
    }

    let mut first_error = None;
    for name in WINDOWS_LIBRARY_NAMES {
        // SAFETY: loading runs the DLL's initialisers. The search is limited to
        // the exe's directory and System32 (for the DLL and its imports), so
        // only the libmpv the app ships, or none, can be loaded.
        let loaded = unsafe {
            Library::load_with_flags(
                name,
                LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        match loaded {
            Ok(lib) => return from_library(lib.into(), (*name).to_owned()),
            Err(err) => {
                first_error.get_or_insert_with(|| error_chain(&err));
            }
        }
    }
    let library = WINDOWS_LIBRARY_NAMES
        .first()
        .copied()
        .unwrap_or("libmpv-2.dll");
    let library_present = std::env::current_exe().ok().and_then(|exe| {
        let dir = exe.parent()?;
        Some(
            WINDOWS_LIBRARY_NAMES
                .iter()
                .any(|name| dir.join(name).is_file()),
        )
    });
    Err(LoadError::Open {
        library: library.to_owned(),
        detail: first_error.unwrap_or_else(|| "no candidate file names".to_owned()),
        library_present,
        vulkan_present: vulkan_present(),
    })
}

#[cfg(windows)]
fn from_library(lib: libloading::Library, library: String) -> Result<Api, LoadError> {
    let fns = resolve(&lib, &library)?;
    finish(fns, library, lib)
}

/// An error and its sources on one line: libloading's own message is only
/// "LoadLibraryExW failed"; the OS text and code are in the source.
#[cfg(any(windows, test))]
fn error_chain(err: &dyn std::error::Error) -> String {
    let mut text = err.to_string();
    let mut source = err.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests may unwrap; product code keeps these lints on"
)]
mod tests {
    use super::*;

    fn open_error(library_present: Option<bool>, vulkan_present: Option<bool>) -> LoadError {
        LoadError::Open {
            library: "libmpv-2.dll".to_owned(),
            detail: "LoadLibraryExW failed: The specified module could not be found. \
                     (os error 126)"
                .to_owned(),
            library_present,
            vulkan_present,
        }
    }

    #[test]
    fn packed_versions_unpack_like_mpv_make_version() {
        let api = ClientApi::from_packed((2 << 16) | 5);
        assert_eq!(api, ClientApi { major: 2, minor: 5 });
        assert_eq!(api.packed(), 0x0002_0005);
        assert_eq!(api.to_string(), "2.5");
        assert_eq!(ClientApi::from_packed(0x0001_006d).to_string(), "1.109");
    }

    #[test]
    fn the_same_major_at_or_above_the_floor_is_accepted() {
        for minor in [0, 2, 5, 9] {
            assert_eq!(check_client_api(ClientApi { major: 2, minor }), Ok(()));
        }
        assert!(SUPPORTED_CLIENT_API >= MIN_CLIENT_API);
        assert_eq!(check_client_api(SUPPORTED_CLIENT_API), Ok(()));
    }

    #[test]
    fn an_older_or_another_major_is_refused() {
        assert_eq!(
            check_client_api(ClientApi::from_packed(0x0001_006d)),
            Err(MIN_CLIENT_API)
        );
        assert_eq!(
            check_client_api(ClientApi { major: 3, minor: 0 }),
            Err(MIN_CLIENT_API)
        );
    }

    #[test]
    fn a_missing_vulkan_runtime_is_named_with_the_windows_error() {
        let text = open_error(Some(true), Some(false)).message_for(true);
        assert!(text.contains("vulkan-1.dll"), "{text}");
        assert!(
            text.contains("graphics driver") || text.contains("driver"),
            "{text}"
        );
        assert!(text.contains("Remote Desktop"), "{text}");
        assert!(text.contains("(os error 126)"), "{text}");
        assert!(text.starts_with("Chewvy could not start"), "{text}");
    }

    #[test]
    fn a_missing_dll_asks_for_a_reinstall_not_a_driver() {
        let text = open_error(Some(false), Some(false)).message_for(true);
        assert!(text.contains("missing from its folder"), "{text}");
        assert!(text.contains("Reinstall Chewvy"), "{text}");
        assert!(!text.contains("GPU maker"), "{text}");
    }

    #[test]
    fn an_unexplained_load_failure_still_points_at_the_driver() {
        let text = open_error(Some(true), Some(true)).message_for(true);
        assert!(text.contains("graphics driver"), "{text}");
        assert!(text.contains("vulkan-1.dll"), "{text}");
        assert!(text.contains("Windows reported:"), "{text}");
        let unknown = open_error(None, None).message_for(true);
        assert!(unknown.contains("graphics driver"), "{unknown}");
    }

    #[test]
    fn other_platforms_ask_for_libmpv_not_vulkan() {
        let text = open_error(None, None).message_for(false);
        assert!(text.contains("Install libmpv"), "{text}");
        assert!(!text.contains("vulkan-1.dll"), "{text}");
        assert!(text.contains("The system reported:"), "{text}");
    }

    #[test]
    fn version_and_symbol_errors_name_what_was_found() {
        let version = LoadError::Version {
            library: "libmpv-2.dll".to_owned(),
            found: ClientApi {
                major: 1,
                minor: 109,
            },
            required: MIN_CLIENT_API,
        };
        assert_eq!(
            version.to_string(),
            "libmpv-2.dll provides libmpv client API 1.109, but 2.0 or a newer 2.x is required"
        );
        let text = version.message_for(true);
        assert!(text.contains("client API 1.109"), "{text}");
        assert!(text.contains("built for 2.5"), "{text}");
        let symbol = LoadError::Symbol {
            library: "libmpv-2.dll".to_owned(),
            symbol: "mpv_render_context_create".to_owned(),
            detail: "GetProcAddress failed".to_owned(),
        };
        assert!(symbol
            .message_for(true)
            .contains("it has no mpv_render_context_create"));
    }

    #[test]
    fn error_chain_keeps_the_os_text() {
        let err = std::io::Error::new(std::io::ErrorKind::NotFound, "inner");
        #[derive(Debug)]
        struct Outer(std::io::Error);
        impl fmt::Display for Outer {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("LoadLibraryExW failed")
            }
        }
        impl std::error::Error for Outer {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }
        assert_eq!(error_chain(&Outer(err)), "LoadLibraryExW failed: inner");
    }

    #[test]
    fn the_symbol_list_has_no_duplicates() {
        let mut names = SYMBOLS.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SYMBOLS.len());
        assert!(SYMBOLS.contains(&"mpv_client_api_version"));
    }

    /// The runtime path, exercised on Linux: resolve the whole table from a
    /// dlopen'd libmpv with the same code Windows uses, and check it agrees
    /// with the linked library.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_runtime_resolver_finds_every_symbol_in_a_real_libmpv() {
        // SAFETY: loading the system libmpv the test binary already links.
        let lib = unsafe { libloading::Library::new("libmpv.so.2") }.expect("dlopen libmpv.so.2");
        let fns = resolve(&lib, "libmpv.so.2").expect("every symbol resolves");
        // SAFETY: no arguments, no state.
        let runtime = unsafe { (fns.mpv_client_api_version)() };
        let linked = load().expect("linked libmpv loads");
        assert_eq!(runtime, linked.client_api().packed());
        let missing = {
            // SAFETY: a lookup only; the symbol is never called.
            let probe = unsafe { lib.get::<unsafe extern "C" fn()>(b"mpv_no_such_function\0") };
            probe.map(|_| ()).map_err(|e| error_chain(&e))
        };
        assert!(missing.is_err());
    }

    #[test]
    fn load_is_cached_and_reports_the_linked_library() {
        let first = load().expect("libmpv loads in the test environment");
        let second = load().expect("second call");
        assert!(std::ptr::eq(first, second));
        assert_eq!(check_client_api(first.client_api()), Ok(()));
        assert!(format!("{first:?}").contains("client_api"));
    }
}
