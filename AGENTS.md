# AGENTS.md

Guidance for coding agents working in this repository.

Farscreen is a Windows client for macOS Screen Sharing, modelled on the Mac's own
Screen Sharing app: connect to a Mac, sign in with a macOS account, and see and control
its screen the way the Mac client does. Rust, one native executable.

Today it logs in with a macOS account (security type 30), shows the screen live in a
window scaled to fit, and passes the mouse and keyboard through, taking the Windows key
and the shortcuts under Command from Windows on the way. Still to come, roughly in the
order they matter: the Mac's own cursor shape, the shared clipboard, a connect window
instead of the console, sharper scaling, and Apple's newer logins (types 33 and 35,
which the Mac offers and no open client is known to speak).

## What a real Mac has shown

Reported by the owner from their own Mac; everything else in the code about a Mac is
from open implementations or still a guess, and says so where it is.

- 2026-12-02: the Mac announces RFB 3.889 and offers security types 30, 33 and 35, the
  same list whether the client answers 3.8 or 3.889. It does not offer type 2.
- 2026-12-02: the type 30 login works, 375 ms after connecting. ServerInit gave a
  1920 by 1080 screen whose own format is 32 bits, depth 24, little-endian, red at
  bit 16. The session, the picture and the controls were "all good".
- 2026-12-02: a key sent as Alt_L acted as Command. The key was pressed on a Mac
  keyboard through a remote desktop into Windows, and whether `--alt-is-command` was
  given was not recorded; the reading taken is that it was not. Option's keysym
  (Meta) and the keyboard hook have not been confirmed by anyone.

## Commands

```sh
cargo build --workspace
cargo test --workspace                       # includes sessions against a real Xvnc (Linux)
cargo test -p farscreen-rfb handshake        # one module's tests
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings
                                             # the same for the Windows-only code
cargo fmt --all
cargo run -p farscreen -- [USER@]HOST[:PORT]        # connect: the viewer (needs a display)
cargo run -p farscreen -- check [USER@]HOST[:PORT]  # log in, take one screen, report; no window
cargo run -p farscreen -- probe HOST[:PORT]         # what a server offers before login
cargo run -p farscreen -- --test-pattern            # the viewer with no session behind it
scripts/screenshot.sh out.png [farscreen args]      # run the viewer under Xvfb, save the screen
scripts/login-against-neatvnc.sh                    # the type 30 login against an independent server
cargo win                                    # Windows .exe, cross-compiled:
                                             #   target/x86_64-pc-windows-gnu/release/farscreen.exe
```

`FARSCREEN_USER` and `FARSCREEN_PASSWORD` stand in for the prompts, so a script can log
in. `--only zrle|hextile|raw` asks for one encoding alone, `--verbose` logs every
update and each modifier key as it is sent (never what is typed), `--alt-is-command`
trades Alt and the Windows key, and `--no-key-capture` leaves the Windows key to
Windows.

To watch a session here, start a server and point the viewer at it:

```sh
Xvnc :5 -rfbport 5905 -localhost -SecurityTypes None -geometry 1280x800 &
scripts/screenshot.sh out.png 127.0.0.1:5905
```

CI (`.github/workflows/ci.yml`) runs fmt, clippy, the tests and the neatvnc login on
Linux, and clippy, the tests and a release build on Windows, where it uploads
`farscreen.exe` as an artifact.

## Where things can be run

- **Linux (cloud sessions, CI).** Everything that is not Windows-only code builds, tests
  and runs. The viewer runs under Xvfb on Mesa's software Vulkan (lavapipe); wgpu's GL
  backend draws nothing there, so leave `WGPU_BACKEND` unset or `vulkan`. Look at what a
  change draws with `scripts/screenshot.sh`; drive the window with `xdotool`.
- **Windows.** Nothing here runs a Windows program. `cargo win` proves `cfg(windows)`
  code compiles and yields a quick `.exe`, and clippy with `--target
  x86_64-pc-windows-gnu` lints it; the CI's MSVC build on a Windows runner is the one
  to hand to a person. Behaviour that only exists on Windows (the keyboard hook, the
  clipboard, DPI, Direct3D) is confirmed by a person running that build. So keep the
  Windows-only code thin: put the deciding where Linux can test it, as `capture.rs`
  does for `winkeys.rs`.
- **A Mac.** There is none in the cloud. Two servers stand in for parts of one:
  - `Xvnc` (TigerVNC) for standard RFB: the session, the encodings, the pointer and
    the keys. `crates/rfb/tests/xvnc.rs` starts one per test.
  - neatvnc (through `wayvnc`) for the type 30 login. Its side was written to let
    Apple's own client in and shares no code with Farscreen.
    `scripts/login-against-neatvnc.sh` runs it; it needs `wayvnc` and `sway`, which the
    cloud environment does not install (the script says how). neatvnc 0.7.1 botches its
    own challenge about once in 256 logins, which the script allows for.

  Everything else about a Mac (what it does after the login, which encodings it sends,
  which keysyms it takes for Command and Option, its clipboard) can be checked only
  against a real one. Say plainly when something has not yet met a real Mac, and
  when a person reports what theirs did, write that down where the code relies on it.

## Architecture

- `crates/rfb` (`farscreen-rfb`): the wire protocol over any `Read + Write` stream. No
  platform code, no drawing, so all of it is testable on Linux. Unit tests script the
  server's bytes; `tests/` holds the ones that start a real `Xvnc`.
  - `handshake.rs` (versions, security types, `probe`), `session.rs` (`connect`: the
    handshake, the login, ClientInit and ServerInit) and `auth/apple_dh.rs` (type 30).
    `auth/apple_dh_vectors.rs` holds known answers made by
    `scripts/apple-dh-vectors.py` with Python and openssl, not with this code.
  - `messages.rs` (`Sender`: what the client says) and `receiver.rs` (`Receiver`: what
    the server says, decoded onto its `Framebuffer`). After `connect`, each takes one
    half of the stream and lives on its own thread.
  - `decode/`: Raw, CopyRect, Hextile and ZRLE. They assume `PixelFormat::RGBX`, which
    the client asks for before it asks for pixels, so the framebuffer's bytes are the
    texture's. A decoder returns an error for bad data and never panics on it.
- `crates/app` (`farscreen`): the executable.
  - `main.rs` is the command line. It probes first to learn what login the server
    wants, asks for the name and password, then connects.
  - `remote.rs` runs the session: a thread reads the server and copies what changed
    into a shared `Screen` with a list of dirty rectangles, then wakes the window.
  - `viewer.rs` is the winit window and the wgpu renderer: the screen is one texture,
    the dirty rectangles are uploaded on each redraw, and it is drawn scaled to fit
    (`fit`), shader in `screen.wgsl`. It also turns mouse and key events into pointer
    and key messages (`keys.rs` maps keys to X11 keysyms, and holds which keysyms a
    Mac takes for Command and Option).
  - `capture.rs` decides which keys the viewer takes from Windows before Windows acts
    on them (the Windows key always; Tab, Esc and Space under Alt when Alt is
    Command). `winkeys.rs`, Windows only, is the low-level keyboard hook that asks
    it, queues what was taken and wakes the window to send it on.

## Conventions

- A fact about Apple's extensions to RFB names its source (a capture from a Mac, a named
  open implementation) where it enters the code. Do not write one down from memory as
  settled.
- Pure-Rust dependencies only, so the Windows cross-compile needs no C toolchain
  beyond the linker.
- The project is GPL-3.0-only. New source files get the copyright line and the
  `SPDX-License-Identifier: GPL-3.0-only` header; a new dependency's licence must be
  one GPLv3 can take in (MIT, Apache-2.0, BSD, Zlib and the like are).
- `rust-toolchain.toml` pins one Rust for cloud sessions and CI, so a lint cannot pass
  here and fail there. rustup installs it the first time cargo runs in the repo
  (`rustup toolchain install` does it by hand). Move it forward deliberately.
- wgpu's API changes between major versions: read the version in `Cargo.lock`'s source
  under `~/.cargo/registry` rather than trusting memory.
