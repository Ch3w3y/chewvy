# Packaging and releases

| Platform | File | Built by | Status |
|---|---|---|---|
| Linux x86_64 | `Chewvy-<version>-x86_64.AppImage` | `packaging/linux/build-appimage.sh` | built in a Debian 13 container; started and played its test clip headless on the development machine |
| Linux x86_64 | `install.sh` (installs the AppImage per user) | repository root | tested in Debian 13, Ubuntu 24.04, Arch and Alpine containers; see below |
| Windows x86_64 | `Chewvy-<version>-windows-x86_64-setup.exe` | `packaging/windows/build-installer.sh` | built; installed and uninstalled silently under Wine; installed and updated in a Windows 11 virtual machine; **not run on a real GPU** |
| Windows x86_64 | `Chewvy-<version>-windows-x86_64.zip` | `packaging/windows/build-zip.sh` | built; started and updated in a Windows 11 virtual machine with software OpenGL |
| macOS arm64 | `Chewvy-<version>-macos-arm64.dmg` | `packaging/macos/build-app.sh` | built on a GitHub-hosted runner, where the app started and drew its window; **not run on a physical Mac** |

Every release also carries `SHA256SUMS`. None of the packages is code-signed.
A Flatpak is planned and not started.

All of the scripts download nothing themselves: they are handed the tools and
libraries they need, and the release workflow fetches those at pinned versions
and checks their SHA-256 first.

## Linux AppImage

```sh
cargo build --release --locked -p plex-app
export LINUXDEPLOY=$HOME/bin/linuxdeploy-x86_64.AppImage
export APPIMAGE_EXTRACT_AND_RUN=1      # when FUSE is unavailable, as in a container
packaging/linux/build-appimage.sh      # prints the AppImage path
packaging/linux/build-appimage.sh --appdir-only   # only assemble target/appimage/AppDir
```

The script assembles an AppDir (the binary, the desktop entry, the icon, the
licence texts) and runs [linuxdeploy](https://github.com/linuxdeploy/linuxdeploy),
which copies in libmpv and everything it links: FFmpeg, libass, libplacebo and
their dependencies. It needs `python3` for the crate licence collection.

`packaging/linux/bundled-sources.sh target/appimage/AppDir` then lists the
Debian source package and version of every library that was copied in. A
release publishes that list beside the AppImage, because the bundled libraries
are GPL and LGPL code and the list is how a user finds their exact source.

**Bundled against the excludelist: `libjack`.** libmpv links it directly and
a default Ubuntu desktop does not install it, so the script passes it to
linuxdeploy with `--library`. The copy only matters for JACK output; mpv
picks PipeWire, PulseAudio or ALSA first.

**Bundled although nothing links it: `libxkbcommon-x11`.** In an X11 session
the window library opens it at run time, so linuxdeploy does not see it. With
libxkbcommon bundled and its X11 companion taken from the host, two different
versions met and the app crashed at start, so the script ships the matching
pair. It needs the `libxkbcommon-x11-0` package at build time.

**Not bundled, on purpose: the graphics stack.** The AppImage
[excludelist](https://github.com/AppImageCommunity/pkg2appimage/blob/master/excludelist),
which linuxdeploy applies by default, already leaves out `libEGL`, `libGL`,
`libGLX`, `libGLdispatch`, `libgbm`, `libdrm`, `libX11` and `libxcb`. The
Vulkan loader and the remaining `libwayland-*` libraries are not on that list,
so the script passes `--exclude-library` for them, and then fails the build if
any of those names, or any `libEGL*`, `libGL*`, `libgbm*` or `libdrm*`, ended
up in `AppDir/usr/lib`. These libraries belong to the driver installed on the
user's machine; a mismatched private copy is a classic cause of a window that
will not open. `libvulkan` is excluded so that a machine without Vulkan loses
only mpv's Vulkan paths rather than failing to start.

Release builds run in a `debian:trixie` container: Debian 13 is the oldest
Debian whose libmpv is new enough, and building on an older distribution keeps
the glibc version the AppImage requires as low as it can be (2.39 at
present). `NO_STRIP=1` is set because
linuxdeploy's bundled `strip` cannot read the `.relr.dyn` sections current
toolchains emit.

## Linux installer script

```sh
curl -fsSL https://raw.githubusercontent.com/Ch3w3y/chewvy/main/install.sh | sh
```

`install.sh` is POSIX `sh`. What it does, in order:

1. Refuses anything that is not Linux on x86_64 with glibc 2.39 or newer,
   saying which it found. (The release workflow fails if that number stops
   matching what the built AppImage actually requires.)
2. Downloads `SHA256SUMS` from the latest published release (or from
   `--version X.Y.Z`), and reads the AppImage's file name from it.
3. Downloads that AppImage to a temporary directory and compares its SHA-256
   with the listed one. On a mismatch it stops and installs nothing.
4. Moves the AppImage to `~/.local/bin/chewvy`, writes
   `~/.local/share/applications/io.github.ch3w3y.chewvy.desktop`, and copies
   the icon out of the verified AppImage to
   `~/.local/share/icons/hicolor/scalable/apps/`.

It never calls `sudo`, never writes outside the user's home, and its whole
body is one function called on the last line, so a truncated download cannot
run half of it. `--uninstall` removes those three files and leaves settings
and sign-ins alone, telling the user where they are.

`CHEWVY_BASE_URL` points it at another directory holding `SHA256SUMS` and the
AppImage, which is how it is tested: serve a locally built AppImage with
`python3 -m http.server` and run the script in a container.

What was run (2026-11-11, as an unprivileged user, against a locally built
0.1.0 AppImage):

| Check | Debian 13 (dash) | Ubuntu 24.04 (dash) | Arch (bash) | Alpine (busybox, musl) |
|---|---|---|---|---|
| piped install; launcher, menu entry and icon in place; checksum matches | pass | pass | pass | refused: no glibc |
| `--version` for an existing and a missing release | pass | pass | pass | |
| corrupted download is rejected and nothing installed | pass | pass | pass | |
| truncated script runs nothing | pass | pass | pass | |
| unsupported architecture is refused by name | pass | pass | pass | |
| `--uninstall` removes everything it installed | pass | pass | pass | |
| `wget` when `curl` is absent | pass | not run | not run | |
| installed AppImage executes (`chewvy --help`) once the desktop's graphics and audio libraries are present | pass | pass | not run | |

A bare container has no `libEGL`, so the AppImage cannot load there until
those libraries are installed; that is a property of the container, and the
script says nothing about it. No container had a display, so no window was
opened in any of them.

## Windows zip

```sh
# once, anywhere outside the repository
curl -fLO https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261110/mpv-dev-x86_64-20261110-git-a61f6c3abd.7z
7z x -ompv-dev mpv-dev-x86_64-20261110-git-a61f6c3abd.7z
export MPV_DIR=$PWD/mpv-dev

packaging/windows/build-zip.sh                # cross-builds, prints the zip path
packaging/windows/build-zip.sh --skip-build   # re-assemble and re-verify only
```

It cross-builds `chewvy.exe` and `chewvy-cli.exe` for
`x86_64-pc-windows-gnu` and stages a flat directory: the two executables,
`libmpv-2.dll` from the development package, any MinGW runtime DLL the import
tables actually ask for, the icon, `README.txt` (requirements, the
`vulkan-1.dll` note and where settings and logs live, from
`packaging/windows/README.txt`) and the licence texts. Host requirements:
the MinGW cross compiler and binutils (`gcc-mingw-w64-x86-64`,
`binutils-mingw-w64-x86-64`), the Rust target, `zip`, `unzip` and `python3`.

**The completeness rule.** After zipping, the script unzips the result and
reads the import table of every `.exe` and `.dll` in it. Each imported DLL
must be an in-box Windows 10/11 system DLL (an explicit list plus the
`api-ms-win-*` API sets), driver-provided, or present in the zip. Anything
else fails the build and names the file. A file whose imports cannot be read
is an error too, so the check cannot pass by accident.

**Not bundled: `vulkan-1.dll`.** The pinned `libmpv-2.dll` imports the Vulkan
loader eagerly. The loader is installed into `System32` by the graphics
driver
([Khronos](https://khronos.org/blog/vulkan-runtime-and-loader-security-on-windows-os),
accessed 2026-11-10); a private copy next to the executable could shadow the
driver's own. So a Windows machine with no Vulkan-capable driver cannot use
mpv. Who tells the user:

- Chewvy itself, at start: it loads libmpv before opening its window and,
  when that fails, shows a message naming the missing file (typically
  `vulkan-1.dll`) and the likely cause, logs it and exits. This is the one
  report that reaches every user, including those who unpacked the zip or
  were updated silently. Before libmpv was loaded at run time, Windows'
  loader refused to start `chewvy.exe` with only its own "was not found"
  dialog.
- The installer, when run interactively, warns before it finishes.
- A silent install (`/S`, which is how the in-app updater runs the installer)
  never stops on a dialog. It appends a line to
  `%LOCALAPPDATA%\chewvy\logs\installer.log`, beside the app's own log, that
  says whether `vulkan-1.dll` was found. Every install, silent or not, writes
  that line.
- The zip's `README.txt` states the requirement.

`packaging/windows/smoke.ps1` is the check to run on a real Windows machine
from the unpacked directory (`-RunAs` names the account logged on at the
console). Exit codes: 0 passed, 1 a CLI check, 2 start-up, 3 the console or
log check, 4 the window check failed. It:

1. confirms `chewvy-cli` runs offline and reports (which proves every DLL
   resolved);
2. reads `chewvy.exe`'s PE header and requires the GUI subsystem, so no
   console window can open;
3. starts `chewvy.exe` in the interactive session through a scheduled task
   and requires it to still be running a few seconds later, with no
   `conhost.exe` attached to it;
4. requires a fresh `chewvy.log` in `%LOCALAPPDATA%\chewvy\logs` of that
   account (`-LogDir` overrides the location);
5. minimises the window, restores it, and closes it, and requires the window
   to come back responsive and the process to exit with code 0 without a
   crash report. Window handles do not cross sessions, so a second
   interactive task runs these steps and reports back through a file. The
   CPU chewvy uses while minimised is printed for comparison, not judged.
   `-SkipWindowChecks` leaves this out.

Still manual: that the window draws its content and repaints after the
restore, that nothing flashes up at start, signing in, browsing, playback,
the HDR window and the in-app update. The script proves start-up, logging
and the window life cycle, not rendering or playback.

## Windows installer

```sh
packaging/windows/build-zip.sh
packaging/windows/build-installer.sh    # needs makensis (Debian package: nsis)
```

`build-installer.sh` packs the staged directory with
[NSIS](https://nsis.sourceforge.io/) using `packaging/windows/installer.nsi`.
The installer:

- installs for the current user under `%LOCALAPPDATA%\Programs\Chewvy`, with
  no administrator prompt;
- adds a Start Menu shortcut and an entry in *Installed apps* with an
  uninstaller;
- warns if no Vulkan loader is present when run interactively, and in every
  mode records what it found in `%LOCALAPPDATA%\chewvy\logs\installer.log`
  (see above);
- on uninstall removes exactly the files it installed, the shortcut and its
  registry keys, and keeps `%APPDATA%\chewvy` (settings and sign-ins).

Silent install and uninstall work with `/S`; a silent install shows no
dialog at all. The installer is unsigned, so
Windows SmartScreen shows an "unrecognised app" warning.

The installer has been exercised under Wine only: `/S` installed the seven
files, the Start Menu shortcut and the registry entries; `chewvy-cli.exe`
ran from the installed directory; the uninstaller removed all of it. That is
evidence the script is sound, not a test on Windows. The in-app update test
later ran the installer in a Windows 11 virtual machine
([ARCHITECTURE.md](ARCHITECTURE.md), "Updates"). Nobody has run it on a
Windows machine with a real GPU yet.

## macOS

```sh
brew install mpv pkgconf dylibbundler librsvg
cargo build --release --locked -p plex-app
packaging/macos/build-app.sh            # -> target/macos/Chewvy-<version>-macos-arm64.dmg
```

`build-app.sh` creates `Chewvy.app`, copies libmpv and its dependencies into
`Contents/Frameworks` with
[dylibbundler](https://github.com/auriamg/macdylibbundler), ad-hoc signs the
bundle (mandatory on Apple Silicon after the load commands are rewritten),
checks that no Homebrew path is left in the binary, and builds a compressed
DMG. The result has no Developer ID signature and is not notarised: a first
launch needs *System Settings > Privacy & Security > Open Anyway*, or
`xattr -dr com.apple.quarantine /Applications/Chewvy.app`.

The libraries are Homebrew bottles built for the runner's macOS, which is why
the bundle asks for macOS 15 or newer. `packaging/macos/bundled-sources.sh`
lists the Homebrew formula and version of each one, and a release publishes
that list beside the disk image.

The project has no Mac hardware. `.github/workflows/macos.yml` builds the
disk image on a GitHub-hosted Apple Silicon runner, checks that the bundle
starts without Homebrew present in its load paths, opens a window, and adds
the image to an existing release. It is started by hand for a tag and does
nothing unless the repository variable `CHEWVY_MACOS_BUILD` is `true`.
Playback has never been exercised on macOS.

## Windows tests in CI

`.github/workflows/windows.yml` runs on every push to `main` (and by hand) on
a GitHub-hosted `windows-latest` runner, because the project has no Windows
machine of its own. ci.yml's Windows step only type-checks the
`x86_64-pc-windows-gnu` build; this job executes the Windows-only code:
Credential Manager, the log and crash folders, the updater's install steps,
the system theme reader. It uses the runner's MSVC toolchain at the version
in `rust-toolchain.toml`, so it checks the Windows code paths rather than the
MinGW-built release binaries. It:

1. fetches the libmpv development package `release.yml` bundles, at the same
   pin and SHA-256, and copies its `libmpv.dll.a` to `mpv.lib` (the archive
   already holds COFF short import objects, the format MSVC's `lib.exe`
   writes);
2. puts `libmpv-2.dll`, and `vulkan-1.dll` when the runner has none in
   `System32` (the loader from MSYS2's `mingw-w64-ucrt-x86_64-vulkan-loader`,
   which pacman verifies), next to the test executables in
   `target/debug/deps`. That works whether libmpv is import-linked or loaded
   at run time from the application directory, and nothing is put on `PATH`;
3. runs clippy over the workspace with `-D warnings`;
4. runs the unit tests of `plex-core`, `jellyfin-core` and `plex-app`, which
   decide the run;
5. runs the same crates' integration tests, reported but not yet deciding the
   run (`continue-on-error`) until they have been seen passing on Windows.

The job has not run yet at the time of writing: the workflow was written and
linted (actionlint with shellcheck) on Linux.

## Releases

`.github/workflows/release.yml` runs when a `v*` tag is pushed (or by hand for
an existing tag). In one `debian:trixie` container on a self-hosted runner it:

1. checks that the tag equals the workspace version in `Cargo.toml`;
2. builds the AppImage, the Windows zip and the Windows installer;
3. writes the bundled-source list and `SHA256SUMS` over the files;
4. creates a **draft** GitHub Release with the four files attached.

A maintainer reads the draft, edits the notes from `CHANGELOG.md` and
publishes it. Until then `install.sh` does not see it. Running the `macos`
workflow for the same tag then adds the disk image and its checksum.

To cut a release: update `version` in `Cargo.toml` and `CHANGELOG.md`, run
the gates, commit, tag `vX.Y.Z`, push the tag.

At present the `release` and `ci` workflows are disabled on GitHub and the
project has no self-hosted runner, so a pushed tag builds nothing. The 0.3.0
packages were built by running the workflow's steps by hand in a
`debian:trixie` container and uploading the result as a draft with
`gh release create`. The `macos` workflow is active and runs on a
GitHub-hosted runner.

The website in `site/` is published separately: see
[`site/DEPLOY.md`](../site/DEPLOY.md).

### Runners and pull requests

The workflows run on self-hosted runners labelled `chewvy` and have no
`pull_request` trigger. That is deliberate: a self-hosted runner executes
whatever the workflow in the triggering ref says, so a pull request from a
fork must never be able to start one. Keep it that way, and keep "Require
approval for all outside collaborators" switched on in the repository's
Actions settings.

### Licences in the packages

Each package contains `LICENSE`, `THIRD-PARTY-NOTICES.md` and
`THIRD-PARTY-LICENSES.txt`. The last is generated at package time by
`scripts/gen_third_party_licenses.py` from the licence files of exactly the
crates that target links.

### Icons

The app icon is the Chewvy mark (a film reel whose fifth hole opens into a
lower-case c) in white on a tile of neutral smoked glass. Its sources:

- `packaging/linux/io.github.ch3w3y.chewvy.svg`: the 512-unit tile. It is the
  scalable icon in the AppImage and the menu entry, the README image, and the
  source of every raster 48 px and up.
- `packaging/linux/io.github.ch3w3y.chewvy-{16,24,32}.svg`: the tile redrawn
  for those pixel sizes, with every straight edge on a pixel boundary. 16 and
  24 drop the reel's holes. Their PNGs sit beside them;
  `build-appimage.sh` installs each as
  `usr/share/icons/hicolor/NxN/apps/io.github.ch3w3y.chewvy.png`, and
  `install.sh` copies them out of the AppImage, so panels and task bars do not
  scale the large design down.
- `packaging/macos/chewvy.svg`: the same tile on Apple's 824/1024 grid, so the
  Dock icon matches its neighbours. `packaging/macos/build-app.sh` renders the
  `.icns` from it.

Every icon SVG uses only paths, rects and linear or radial gradients, so
librsvg and resvg (the app's renderer) draw the same picture, and Qt's
renderer supports everything they use. The in-app mark is
`crates/plex-app/assets/brand/reel.svg`, the glyph alone in black, tinted
where it is drawn.

To regenerate the PNGs and the Windows icon after changing a source (the
small sizes come from their own SVGs, so the pixel fitting survives):

```sh
d=packaging/linux; t=$(mktemp -d)
for n in 16 24 32; do rsvg-convert -w $n -h $n $d/io.github.ch3w3y.chewvy-$n.svg -o $d/io.github.ch3w3y.chewvy-$n.png; cp $d/io.github.ch3w3y.chewvy-$n.png $t/$n.png; done
for n in 48 64 128 256; do rsvg-convert -w $n -h $n $d/io.github.ch3w3y.chewvy.svg -o $t/$n.png; done
python3 -c "import sys; from PIL import Image; d=sys.argv[1]; ims=[Image.open(f'{d}/{n}.png') for n in (16,24,32,48,64,128,256)]; ims[-1].save('packaging/windows/chewvy.ico', sizes=[i.size for i in ims], append_images=ims[:-1])" $t
```
