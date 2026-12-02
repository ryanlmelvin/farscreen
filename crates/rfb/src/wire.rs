// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! Reading the wire's big-endian integers and byte strings.

use std::io::{self, Read};

pub(crate) fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

pub(crate) fn read_u8(reader: &mut impl Read) -> io::Result<u8> {
    let mut b = [0u8; 1];
    reader.read_exact(&mut b)?;
    Ok(b[0])
}

pub(crate) fn read_u16(reader: &mut impl Read) -> io::Result<u16> {
    let mut b = [0u8; 2];
    reader.read_exact(&mut b)?;
    Ok(u16::from_be_bytes(b))
}

pub(crate) fn read_u32(reader: &mut impl Read) -> io::Result<u32> {
    let mut b = [0u8; 4];
    reader.read_exact(&mut b)?;
    Ok(u32::from_be_bytes(b))
}

pub(crate) fn read_i32(reader: &mut impl Read) -> io::Result<i32> {
    read_u32(reader).map(|n| n as i32)
}

pub(crate) fn read_bytes(reader: &mut impl Read, len: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0u8; len];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// A length-prefixed text. `limit` bounds what a hostile server can make us
/// allocate; anything past it is read and dropped.
pub(crate) fn read_text(reader: &mut impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let len = read_u32(reader)? as usize;
    let text = read_bytes(reader, len.min(limit))?;
    io::copy(&mut reader.take((len - text.len()) as u64), &mut io::sink())?;
    Ok(text)
}
