// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! How a pixel is laid out on the wire.

use std::io::{self, Read};

/// The sixteen-byte PIXEL_FORMAT of the RFB specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelFormat {
    pub bits_per_pixel: u8,
    pub depth: u8,
    pub big_endian: bool,
    pub true_colour: bool,
    pub red_max: u16,
    pub green_max: u16,
    pub blue_max: u16,
    pub red_shift: u8,
    pub green_shift: u8,
    pub blue_shift: u8,
}

impl PixelFormat {
    /// The one format this client asks for and decodes: four bytes a pixel, in
    /// memory as red, green, blue and a spare byte. noVNC asks every server,
    /// Macs included, for the same layout.
    pub const RGBX: Self = Self {
        bits_per_pixel: 32,
        depth: 24,
        big_endian: false,
        true_colour: true,
        red_max: 255,
        green_max: 255,
        blue_max: 255,
        red_shift: 0,
        green_shift: 8,
        blue_shift: 16,
    };

    pub fn read(reader: &mut impl Read) -> io::Result<Self> {
        let mut b = [0u8; 16];
        reader.read_exact(&mut b)?;
        Ok(Self {
            bits_per_pixel: b[0],
            depth: b[1],
            big_endian: b[2] != 0,
            true_colour: b[3] != 0,
            red_max: u16::from_be_bytes([b[4], b[5]]),
            green_max: u16::from_be_bytes([b[6], b[7]]),
            blue_max: u16::from_be_bytes([b[8], b[9]]),
            red_shift: b[10],
            green_shift: b[11],
            blue_shift: b[12],
        })
    }

    pub fn to_bytes(self) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[0] = self.bits_per_pixel;
        b[1] = self.depth;
        b[2] = u8::from(self.big_endian);
        b[3] = u8::from(self.true_colour);
        b[4..6].copy_from_slice(&self.red_max.to_be_bytes());
        b[6..8].copy_from_slice(&self.green_max.to_be_bytes());
        b[8..10].copy_from_slice(&self.blue_max.to_be_bytes());
        b[10] = self.red_shift;
        b[11] = self.green_shift;
        b[12] = self.blue_shift;
        b
    }
}

impl std::fmt::Display for PixelFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} bits, depth {}, {}-endian, ",
            self.bits_per_pixel,
            self.depth,
            if self.big_endian { "big" } else { "little" }
        )?;
        if self.true_colour {
            write!(
                f,
                "red {}<<{} green {}<<{} blue {}<<{}",
                self.red_max,
                self.red_shift,
                self.green_max,
                self.green_shift,
                self.blue_max,
                self.blue_shift
            )
        } else {
            write!(f, "colour map")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_format_round_trips() {
        let bytes = PixelFormat::RGBX.to_bytes();
        assert_eq!(
            bytes,
            [32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0]
        );
        assert_eq!(
            PixelFormat::read(&mut &bytes[..]).unwrap(),
            PixelFormat::RGBX
        );
    }
}
