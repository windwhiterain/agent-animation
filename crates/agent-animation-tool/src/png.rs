//! The smallest PNG that holds a plot: an RGB canvas written with stored
//! deflate blocks, so drawing a picture needs no compressor and no dependency.

use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};

/// A picture of `width` by `height` pixels, one colour each.
pub struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 3]>,
}

impl Canvas {
    pub fn new(width: usize, height: usize, background: [u8; 3]) -> Self {
        Self {
            width,
            height,
            pixels: vec![background; width * height],
        }
    }

    fn set(&mut self, x: isize, y: isize, color: [u8; 3]) {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return;
        };
        if x < self.width && y < self.height {
            self.pixels[y * self.width + x] = color;
        }
    }

    /// A square of `side` pixels centred on a point.
    pub fn square(&mut self, at: (f32, f32), side: usize, color: [u8; 3]) {
        let half = (side / 2) as isize;
        let (x, y) = (at.0.round() as isize, at.1.round() as isize);
        for dy in -half..=half {
            for dx in -half..=half {
                self.set(x + dx, y + dy, color);
            }
        }
    }

    /// A line between two points, `side` pixels thick.
    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), side: usize, color: [u8; 3]) {
        let steps = (to.0 - from.0)
            .abs()
            .max((to.1 - from.1).abs())
            .ceil()
            .max(1.0) as usize;
        for step in 0..=steps {
            let amount = step as f32 / steps as f32;
            self.square(
                (
                    from.0 + (to.0 - from.0) * amount,
                    from.1 + (to.1 - from.1) * amount,
                ),
                side,
                color,
            );
        }
    }

    /// A filled dot.
    pub fn dot(&mut self, at: (f32, f32), radius: f32, color: [u8; 3]) {
        let reach = radius.ceil() as isize;
        let (x, y) = (at.0.round() as isize, at.1.round() as isize);
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                if (dx * dx + dy * dy) as f32 <= radius * radius {
                    self.set(x + dx, y + dy, color);
                }
            }
        }
    }

    /// Write the picture to `path`.
    pub fn write(&self, path: &str) -> Result<(), Box<dyn Error>> {
        let mut raw = Vec::with_capacity((self.width * 3 + 1) * self.height);
        for row in self.pixels.chunks_exact(self.width) {
            raw.push(0);
            for pixel in row {
                raw.extend_from_slice(pixel);
            }
        }
        let mut file = BufWriter::new(File::create(path)?);
        file.write_all(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a])?;
        let mut header = Vec::new();
        header.extend_from_slice(&(self.width as u32).to_be_bytes());
        header.extend_from_slice(&(self.height as u32).to_be_bytes());
        header.extend_from_slice(&[8, 2, 0, 0, 0]);
        chunk(&mut file, b"IHDR", &header)?;
        chunk(&mut file, b"IDAT", &zlib(&raw))?;
        chunk(&mut file, b"IEND", &[])?;
        file.flush()?;
        Ok(())
    }
}

fn chunk(file: &mut impl Write, kind: &[u8; 4], data: &[u8]) -> Result<(), Box<dyn Error>> {
    file.write_all(&(data.len() as u32).to_be_bytes())?;
    file.write_all(kind)?;
    file.write_all(data)?;
    let mut checked = Vec::with_capacity(4 + data.len());
    checked.extend_from_slice(kind);
    checked.extend_from_slice(data);
    file.write_all(&crc(&checked).to_be_bytes())?;
    Ok(())
}

/// A zlib stream of stored deflate blocks: the bytes as they are.
fn zlib(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    if raw.is_empty() {
        out.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
    }
    let mut offset = 0;
    while offset < raw.len() {
        let end = (offset + 0xffff).min(raw.len());
        let block = &raw[offset..end];
        out.push(u8::from(end == raw.len()));
        out.extend_from_slice(&(block.len() as u16).to_le_bytes());
        out.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        out.extend_from_slice(block);
        offset = end;
    }
    out.extend_from_slice(&adler(raw).to_be_bytes());
    out
}

fn adler(data: &[u8]) -> u32 {
    let (mut low, mut high) = (1u32, 0u32);
    for byte in data {
        low = (low + u32::from(*byte)) % 65521;
        high = (high + low) % 65521;
    }
    (high << 16) | low
}

fn crc(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
