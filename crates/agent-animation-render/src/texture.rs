//! Decoding the base-colour images a `UsdUVTexture` points at.
//!
//! PNG and JPEG are read into tightly packed RGBA8. The shader samples the
//! bytes from a storage buffer, converts sRGB to linear when the USD material
//! says the file is sRGB, and applies the texture's scale and bias.

use std::io::Cursor;
use std::path::Path;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum TextureError {
    #[error("cannot read {path}: {message}")]
    Io { path: String, message: String },
    #[error("{format} texture {path} is malformed: {message}")]
    Decode {
        format: &'static str,
        path: String,
        message: String,
    },
    #[error("unsupported image format for {path}")]
    Unsupported { path: String },
}

/// One decoded image: tightly packed row-major RGBA8, top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl DecodedTexture {
    /// The pixels as `u32` words for the shader's little-endian byte view.
    pub fn packed(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.rgba.len());
        for pixel in self.rgba.chunks_exact(4) {
            let word = u32::from_le_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]);
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        bytes
    }
}

pub fn load(path: &Path) -> Result<DecodedTexture, TextureError> {
    let bytes = std::fs::read(path).map_err(|error| TextureError::Io {
        path: path.display().to_string(),
        message: error.to_string(),
    })?;
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let is_png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
    let is_jpeg = bytes.starts_with(&[0xff, 0xd8, 0xff]);
    if is_png || extension == "png" {
        decode_png(&bytes, path)
    } else if is_jpeg || matches!(extension.as_str(), "jpg" | "jpeg") {
        decode_jpeg(&bytes, path)
    } else {
        Err(TextureError::Unsupported {
            path: path.display().to_string(),
        })
    }
}

fn decode_png(bytes: &[u8], path: &Path) -> Result<DecodedTexture, TextureError> {
    let fail = |message: String| TextureError::Decode {
        format: "PNG",
        path: path.display().to_string(),
        message,
    };
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|error| fail(error.to_string()))?;
    let size = reader.output_buffer_size();
    let mut buffer = vec![0u8; size];
    let frame = reader
        .next_frame(&mut buffer)
        .map_err(|error| fail(error.to_string()))?;
    let pixels = &buffer[..frame.buffer_size()];
    let width = frame.width;
    let height = frame.height;
    let rgba = match frame.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(width as usize * height as usize * 4);
            for pixel in pixels.chunks_exact(3) {
                out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(width as usize * height as usize * 4);
            for pixel in pixels.chunks_exact(2) {
                out.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(width as usize * height as usize * 4);
            for pixel in pixels {
                out.extend_from_slice(&[*pixel, *pixel, *pixel, 255]);
            }
            out
        }
        png::ColorType::Indexed => {
            return Err(fail("indexed PNG was not expanded".into()));
        }
    };
    Ok(DecodedTexture {
        width,
        height,
        rgba,
    })
}

fn decode_jpeg(bytes: &[u8], path: &Path) -> Result<DecodedTexture, TextureError> {
    let fail = |message: String| TextureError::Decode {
        format: "JPEG",
        path: path.display().to_string(),
        message,
    };
    let mut decoder = zune_jpeg::JpegDecoder::new(Cursor::new(bytes));
    let pixels = decoder.decode().map_err(|error| fail(error.to_string()))?;
    let (width, height) = decoder
        .output_dimensions()
        .ok_or_else(|| fail("the image has no dimensions".into()))?;
    let color_space = decoder
        .output_colorspace()
        .ok_or_else(|| fail("the image has no output colour space".into()))?;
    let width = u32::try_from(width).map_err(|_| fail("width overflows".into()))?;
    let height = u32::try_from(height).map_err(|_| fail("height overflows".into()))?;
    let rgba = match color_space {
        zune_jpeg::zune_core::colorspace::ColorSpace::RGB => {
            let mut out = Vec::with_capacity(pixels.len() / 3 * 4);
            for pixel in pixels.chunks_exact(3) {
                out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
            out
        }
        zune_jpeg::zune_core::colorspace::ColorSpace::RGBA => pixels,
        zune_jpeg::zune_core::colorspace::ColorSpace::BGR => {
            let mut out = Vec::with_capacity(pixels.len() / 3 * 4);
            for pixel in pixels.chunks_exact(3) {
                out.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
            }
            out
        }
        zune_jpeg::zune_core::colorspace::ColorSpace::BGRA => {
            let mut out = Vec::with_capacity(pixels.len());
            for pixel in pixels.chunks_exact(4) {
                out.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
            }
            out
        }
        zune_jpeg::zune_core::colorspace::ColorSpace::Luma => {
            let mut out = Vec::with_capacity(pixels.len() * 4);
            for pixel in pixels {
                out.extend_from_slice(&[pixel, pixel, pixel, 255]);
            }
            out
        }
        zune_jpeg::zune_core::colorspace::ColorSpace::LumaA => {
            let mut out = Vec::with_capacity(pixels.len() / 2 * 4);
            for pixel in pixels.chunks_exact(2) {
                out.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
            out
        }
        other => {
            return Err(fail(format!("unsupported JPEG output colour space {other:?}")));
        }
    };
    if rgba.len() != width as usize * height as usize * 4 {
        return Err(fail(format!(
            "decoded {} bytes for a {width}x{height} RGBA image",
            rgba.len()
        )));
    }
    Ok(DecodedTexture {
        width,
        height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_bytes(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
        let mut data = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut data, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(pixels).unwrap();
        }
        data
    }

    #[test]
    fn a_png_decodes_to_row_major_rgba() {
        let pixels = [255u8, 0, 0, 255, 0, 128, 255, 128];
        let bytes = png_bytes(2, 1, &pixels);
        let decoded = decode_png(&bytes, Path::new("memory.png")).unwrap();
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 1);
        assert_eq!(decoded.rgba, pixels);
    }

    #[test]
    fn the_cesiumman_jpeg_decodes_to_rgba() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/khronos/CesiumMan/textures/Image_0.jpg");
        if !path.is_file() {
            return;
        }
        let decoded = load(&path).unwrap();
        assert!(decoded.width > 0 && decoded.height > 0);
        assert_eq!(
            decoded.rgba.len(),
            decoded.width as usize * decoded.height as usize * 4
        );
    }

    #[test]
    fn packed_keeps_each_pixel_in_little_endian_order() {
        let decoded = DecodedTexture {
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 4],
        };
        assert_eq!(decoded.packed(), vec![1, 2, 3, 4]);
    }
}
