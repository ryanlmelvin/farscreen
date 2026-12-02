// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! The RFB (VNC) protocol as macOS Screen Sharing speaks it.
//!
//! This crate has no platform code and does no drawing: it reads and writes the
//! wire protocol over any `Read + Write` stream, so every part of it can be
//! tested on Linux against a real VNC server or a scripted one.

pub mod handshake;

pub use handshake::{Offer, ProtocolVersion, SecurityType, probe};

/// The port macOS Screen Sharing (and VNC display 0) listens on.
pub const DEFAULT_PORT: u16 = 5900;
