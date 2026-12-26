# Lumi-Term — GPU Terminal Emulator

A terminal emulator in Rust. Real PTY shell, VT parsing via the `vt100` crate, egui for rendering. Ongoing work.

## Quick Start

- Build: `cargo build`
- Run: `cargo run`
- Test: `cargo test`
- Check: `cargo check`
- Clippy: `cargo clippy`
- Fmt: `cargo fmt`

## Where It Stands

It works. `cargo run` opens a window with a real shell in it, and keystrokes come back as characters on screen through the GPU. It handles most of the common escape sequences, but it is not xterm-complete — there is no full feature parity, and it isn't trying to be a drop-in `xterm` replacement.

Treat it as a real project with real users (mostly me), not a finished product. Bugs get fixed, features get added, things get refactored. There's no archive notice.

## Architecture Overview

```
src/
├── main.rs           # eframe entry point, config load, viewport setup
├── app.rs            # App state, tabs, key encoding, window chrome
├── render.rs         # Cell metrics, xterm palette resolution, styled-span formatting
├── pty.rs            # PTY spawn, VT parsing, screen snapshots, scrollback search
├── config.rs         # TOML load-or-create, defaults, hot-reload watcher
├── agent_status.rs   # process-table scan, agent matching, per-tab state
├── chrome.rs         # Active tab, window maximize, chrome alpha values
└── wake.rs           # UI wake callback shared by background threads
```

The data path: PTY output → `vt100` parser (in `pty.rs`) → screen snapshot (owned by the session) → `app.rs` draws it with egui. Keyboard input goes the other way: egui key event → byte sequence in `app.rs` → written to the PTY.

Line counts for reference: `app.rs` ~1.7k, `pty.rs` ~1k, `render.rs` ~270, `agent_status.rs` ~790, `config.rs` ~570, `chrome.rs` ~150, `main.rs` ~40.

Tests sit in each module under `#[cfg(test)]`, 78 in total: agent detection and state transitions in `agent_status.rs`; key encoding and config hot-reload in `app.rs`; palette resolution and grid sizing in `render.rs`; parser and snapshot behaviour in `pty.rs`; chrome state and palette alpha in `chrome.rs`; config loading in `config.rs`.

## Background I Already Have

Coming out of the earlier work on this, I know:

- VT100/ANSI escape sequence parsing
- PTY management (portable-pty)
- GPU rendering with egui
- Cross-platform terminal concerns

This is prior knowledge, not a finished curriculum. It's here so you don't have to re-derive the basics — go straight to the part you're changing. The PTY boundary in particular is worth understanding before touching it, since a session owns a child process and a reader thread that outlive the call that made them.

## Conventions

- Keep the split: parsing and screen state in `pty.rs`, cell measurement and color resolution in `render.rs`, drawing in `app.rs`, window chrome state in `chrome.rs`. If something straddles two, it probably wants to be one.
- Run `cargo clippy` and `cargo test` before calling anything done.
- `src/app.rs` is the largest file and the one that grows fastest. If a change makes it meaningfully worse, split it.
