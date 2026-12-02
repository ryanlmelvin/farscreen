// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! The RFB (VNC) protocol as macOS Screen Sharing speaks it.
//!
//! This crate has no platform code and does no drawing: it reads and writes the
//! wire protocol over any `Read + Write` stream, so every part of it can be
//! tested on Linux against a real VNC server or a scripted one.
//!
//! A session is [`connect`], then a [`Sender`] for what the client says and a
//! [`Receiver`] for what the server says, each on its own half of the stream.

pub mod auth;
mod decode;
pub mod framebuffer;
pub mod handshake;
pub mod keysym;
pub mod messages;
pub mod pixel;
pub mod receiver;
pub mod session;
mod wire;

pub use framebuffer::{Framebuffer, Rect};
pub use handshake::{Offer, ProtocolVersion, SecurityType, probe};
pub use messages::{Sender, button, encoding};
pub use pixel::PixelFormat;
pub use receiver::{Event, Painted, Receiver, Update};
pub use session::{ConnectError, Connected, Login, ServerInit, connect};

/// The port macOS Screen Sharing (and VNC display 0) listens on.
pub const DEFAULT_PORT: u16 = 5900;
