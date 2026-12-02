# AGENTS.md

Guidance for coding agents working in this repository.

Farscreen is a Windows client for macOS Screen Sharing, modelled on the Mac's own
Screen Sharing app: connect to a Mac, sign in with a macOS account, and see and control
its screen the way the Mac client does. Rust, one native executable.

Today it is a skeleton. `farscreen probe` runs the handshake as far as the server's
security types, and the viewer window draws a test pattern through the GPU path the
remote screen will take. Nothing logs in or decodes a screen yet.

## Commands

```sh
cargo build --workspace
cargo test --workspace                       # includes a handshake against a real Xvnc (Linux)
cargo test -p farscreen-rfb handshake        # one module's tests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
cargo run -p farscreen                       # the viewer (needs a display)
cargo run -p farscreen -- probe HOST[:PORT]  # what a server offers before login
scripts/screenshot.sh out.png                # run the viewer under Xvfb, save the screen
cargo win                                    # Windows .exe, cross-compiled:
                                             #   target/x86_64-pc-windows-gnu/release/farscreen.exe
```

CI (`.github/workflows/ci.yml`) runs fmt, clippy and the tests on Linux, and the tests
and a release build on Windows, where it uploads `farscreen.exe` as an artifact.

## Where things can be run

- **Linux (cloud sessions, CI).** Everything that is not Windows-only code builds, tests
  and runs. The viewer runs under Xvfb on Mesa's software Vulkan (lavapipe); wgpu's GL
  backend draws nothing there, so leave `WGPU_BACKEND` unset or `vulkan`. Look at what a
  change draws with `scripts/screenshot.sh`; drive the window with `xdotool`.
- **Windows.** Nothing here runs a Windows program. `cargo win` proves `cfg(windows)`
  code compiles and yields a quick `.exe`; the CI's MSVC build on a Windows runner is
  the one to hand to a person. Behaviour that only exists on Windows (keyboard hooks,
  the clipboard, DPI, Direct3D) is confirmed by a person running that build.
- **A Mac.** There is none in the cloud, and `Xvnc` speaks only standard RFB. Apple's
  side of the protocol (its login types, its encodings, the clipboard and the rest of
  what the Mac client does) can be checked only against a real Mac. Test that code
  against scripted servers replaying bytes captured from one, and say plainly when
  something has not yet met a real Mac.

## Architecture

- `crates/rfb` (`farscreen-rfb`): the wire protocol over any `Read + Write` stream. No
  platform code, no drawing, so all of it is testable on Linux. Unit tests script the
  server's bytes; `tests/` holds the ones that start a real `Xvnc`.
- `crates/app` (`farscreen`): the executable. `main.rs` is the command line;
  `viewer.rs` is the winit window and the wgpu renderer, which holds the remote screen
  as one texture and draws it scaled to fit (`fit`), shader in `screen.wgsl`.

## Conventions

- A fact about Apple's extensions to RFB names its source (a capture from a Mac, a named
  open implementation) where it enters the code. Do not write one down from memory as
  settled.
- Pure-Rust dependencies only, so the Windows cross-compile needs no C toolchain
  beyond the linker.
- The project is GPL-3.0-only. New source files get the copyright line and the
  `SPDX-License-Identifier: GPL-3.0-only` header; a new dependency's licence must be
  one GPLv3 can take in (MIT, Apache-2.0, BSD, Zlib and the like are).
- wgpu's API changes between major versions: read the version in `Cargo.lock`'s source
  under `~/.cargo/registry` rather than trusting memory.
