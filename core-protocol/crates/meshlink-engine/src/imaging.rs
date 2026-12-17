//! Smart image pipeline (ARCHITECTURE_PLAN.md §3.2):
//! - PNG/JPEG passthrough when `size <= 5 MiB` or estimated transfer time `< 300 ms`.
//! - Lossless WebP (`image-webp`) when larger on a slower link.
//! - WebP → PNG transcode helper for receivers whose OS clipboard requires PNG / DIBV5.
//! - Zero-decode PNG dimension probe (reads IHDR only).

use std::io::Cursor;

use image_webp::{ColorType, WebPDecoder, WebPEncoder};
use meshlink_proto::chunk::sha256;
use meshlink_proto::msg::ImageFormat;

use crate::EngineError;

/// Passthrough threshold: images at or below 5 MiB are sent as-is.
pub const PASSTHROUGH_MAX_BYTES: usize = 5 * 1024 * 1024;
/// Fast-link threshold: if estimated transfer time is under 300 ms, send as-is.
pub const FAST_LINK_THRESHOLD_MS: u64 = 300;
/// Default assumed LAN throughput before any measurement (40 MB/s ≈ 320 Mbps).
const DEFAULT_BYTES_PER_SEC: f64 = 40.0 * 1024.0 * 1024.0;

/// Per-peer EWMA throughput estimator in bytes/sec.
#[derive(Debug, Clone, Copy)]
pub struct ThroughputEwma {
    bytes_per_sec: f64,
}

impl Default for ThroughputEwma {
    fn default() -> Self {
        Self {
            bytes_per_sec: DEFAULT_BYTES_PER_SEC,
        }
    }
}

impl ThroughputEwma {
    pub fn with_bytes_per_sec(bytes_per_sec: f64) -> Self {
        Self {
            bytes_per_sec: bytes_per_sec.max(1024.0),
        }
    }

    /// Update EWMA with a completed transfer observation.
    pub fn record(&mut self, bytes: usize, elapsed_secs: f64) {
        if bytes < 4096 || elapsed_secs <= 0.0001 {
            return;
        }
        let sample = (bytes as f64) / elapsed_secs;
        self.bytes_per_sec = 0.7 * self.bytes_per_sec + 0.3 * sample;
    }

    pub fn bytes_per_sec(&self) -> f64 {
        self.bytes_per_sec
    }

    /// Estimated transfer time in milliseconds for `size` bytes.
    pub fn est_transfer_ms(&self, size: usize) -> u64 {
        ((size as f64 / self.bytes_per_sec) * 1000.0).ceil() as u64
    }
}

/// Result of preparing an image for transmission.
#[derive(Debug, Clone)]
pub struct PreparedImage {
    pub bytes: Vec<u8>,
    pub format: ImageFormat,
    pub original_format: ImageFormat,
    pub width: u32,
    pub height: u32,
    pub sha256: [u8; 32],
    pub original_sha256: [u8; 32],
}

/// Read `(width, height)` from a PNG IHDR chunk without decoding pixels.
pub fn png_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if data.len() < 24 || &data[..8] != PNG_SIG || &data[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
    let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
    Some((w, h))
}

/// Read `(width, height)` from a JPEG SOF marker without decoding pixels.
pub fn jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 9 < data.len() {
        if data[i] != 0xFF {
            i += 1;
            continue;
        }
        let marker = data[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        if (0xD0..=0xD9).contains(&marker) || marker == 0x01 {
            i += 2;
            continue;
        }
        let len = usize::from(u16::from_be_bytes([data[i + 2], data[i + 3]]));
        let is_sof = matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if is_sof {
            let h = u16::from_be_bytes([data[i + 5], data[i + 6]]);
            let w = u16::from_be_bytes([data[i + 7], data[i + 8]]);
            return Some((u32::from(w), u32::from(h)));
        }
        i = i.checked_add(2 + len)?;
    }
    None
}

/// Decode PNG bytes and encode as lossless WebP. Drops the intermediate raster immediately.
pub fn png_to_webp_lossless(png_bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), EngineError> {
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| EngineError::Image(format!("png header: {e}")))?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| EngineError::Image("png output size overflow".into()))?;
    let mut buf = vec![0u8; buf_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| EngineError::Image(format!("png decode: {e}")))?;
    let pixels = &buf[..info.buffer_size()];
    let (w, h) = (info.width, info.height);

    let (rgb_or_rgba, color) = match info.color_type {
        png::ColorType::Rgb => (pixels.to_vec(), ColorType::Rgb8),
        png::ColorType::Rgba => (pixels.to_vec(), ColorType::Rgba8),
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(pixels.len() * 3);
            for &g in pixels {
                out.extend_from_slice(&[g, g, g]);
            }
            (out, ColorType::Rgb8)
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(pixels.len() * 2);
            for &[g, a] in pixels.as_chunks::<2>().0 {
                out.extend_from_slice(&[g, g, g, a]);
            }
            (out, ColorType::Rgba8)
        }
        other => {
            return Err(EngineError::Image(format!(
                "unsupported png color type: {other:?}"
            )));
        }
    };
    drop(buf);

    let mut out = Vec::new();
    let encoder = WebPEncoder::new(&mut out);
    encoder
        .encode(&rgb_or_rgba, w, h, color)
        .map_err(|e| EngineError::Image(format!("webp encode: {e:?}")))?;
    Ok((out, w, h))
}

/// Decode WebP bytes and encode as PNG. Drops the intermediate raster immediately.
pub fn webp_to_png(webp_bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), EngineError> {
    const MAX_DIM: u32 = 8192;
    const MAX_PIXELS: u64 = 36_000_000;
    let mut decoder = WebPDecoder::new(Cursor::new(webp_bytes))
        .map_err(|e| EngineError::Image(format!("webp header: {e:?}")))?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(EngineError::Image("webp dimensions out of bounds".into()));
    }
    let has_alpha = decoder.has_alpha();
    let bpp = if has_alpha { 4 } else { 3 };
    let total = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(bpp))
        .ok_or_else(|| EngineError::Image("webp dimensions overflow".into()))?;
    let mut pixels = vec![0u8; total];
    decoder
        .read_image(&mut pixels)
        .map_err(|e| EngineError::Image(format!("webp decode: {e:?}")))?;

    let mut png_out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_out, w, h);
        encoder.set_color(if has_alpha {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|e| EngineError::Image(format!("png encode header: {e}")))?;
        writer
            .write_image_data(&pixels)
            .map_err(|e| EngineError::Image(format!("png encode data: {e}")))?;
    }
    Ok((png_out, w, h))
}

/// Decode JPEG bytes (`zune-jpeg`) and re-encode as PNG for clipboards that only accept
/// PNG / DIB (Windows) or need TIFF alongside (macOS). Drops the raster immediately.
pub fn jpeg_to_png(jpeg_bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), EngineError> {
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;

    let opts = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_max_width(8_192)
        .set_max_height(8_192);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(Cursor::new(jpeg_bytes), opts);
    let pixels = decoder
        .decode()
        .map_err(|e| EngineError::Image(format!("jpeg decode: {e:?}")))?;
    let (w, h) = decoder
        .dimensions()
        .ok_or_else(|| EngineError::Image("jpeg dimensions missing".into()))?;
    let (w, h) = (w as u32, h as u32);

    let mut png_out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_out, w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|e| EngineError::Image(format!("png encode header: {e}")))?;
        writer
            .write_image_data(&pixels)
            .map_err(|e| EngineError::Image(format!("png encode data: {e}")))?;
    }
    Ok((png_out, w, h))
}

/// Decode PNG, JPEG, or WebP bytes directly to tightly packed RGBA8 pixels `(rgba, width, height)`.
/// Rejects images larger than 4096×4096 before allocating. Used for live screen frames and app icons.
pub fn decode_image_rgba(
    format: ImageFormat,
    bytes: &[u8],
) -> Result<(Vec<u8>, u32, u32), EngineError> {
    const MAX_DIM: u32 = 4096;
    match format {
        ImageFormat::Jpeg => {
            use zune_jpeg::zune_core::colorspace::ColorSpace;
            use zune_jpeg::zune_core::options::DecoderOptions;

            let opts = DecoderOptions::default()
                .jpeg_set_out_colorspace(ColorSpace::RGBA)
                .set_max_width(MAX_DIM as usize)
                .set_max_height(MAX_DIM as usize);
            let mut dec = zune_jpeg::JpegDecoder::new_with_options(Cursor::new(bytes), opts);
            let rgba = dec
                .decode()
                .map_err(|e| EngineError::Image(format!("jpeg decode: {e:?}")))?;
            let (w, h) = dec
                .dimensions()
                .ok_or_else(|| EngineError::Image("jpeg dimensions missing".into()))?;
            let (w, h) = (w as u32, h as u32);
            if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM {
                return Err(EngineError::Image("jpeg dimensions out of bounds".into()));
            }
            Ok((rgba, w, h))
        }
        ImageFormat::Png => {
            let mut dec = png::Decoder::new(Cursor::new(bytes));
            dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
            let mut reader = dec
                .read_info()
                .map_err(|e| EngineError::Image(format!("png header: {e}")))?;
            let (w, h) = (reader.info().width, reader.info().height);
            if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM {
                return Err(EngineError::Image("png dimensions out of bounds".into()));
            }
            let buf_len = reader
                .output_buffer_size()
                .ok_or_else(|| EngineError::Image("png buffer size overflow".into()))?;
            let mut raw = vec![0u8; buf_len];
            let info = reader
                .next_frame(&mut raw)
                .map_err(|e| EngineError::Image(format!("png decode: {e}")))?;
            let src = &raw[..info.buffer_size()];
            let rgba = match info.color_type {
                png::ColorType::Rgba => src.to_vec(),
                png::ColorType::Rgb => {
                    let mut out = Vec::with_capacity((w * h * 4) as usize);
                    for &[r, g, b] in src.as_chunks::<3>().0 {
                        out.extend_from_slice(&[r, g, b, 255]);
                    }
                    out
                }
                png::ColorType::GrayscaleAlpha => {
                    let mut out = Vec::with_capacity((w * h * 4) as usize);
                    for &[g, a] in src.as_chunks::<2>().0 {
                        out.extend_from_slice(&[g, g, g, a]);
                    }
                    out
                }
                png::ColorType::Grayscale => {
                    let mut out = Vec::with_capacity((w * h * 4) as usize);
                    for &g in src {
                        out.extend_from_slice(&[g, g, g, 255]);
                    }
                    out
                }
                other => {
                    return Err(EngineError::Image(format!(
                        "unsupported png color type: {other:?}"
                    )));
                }
            };
            Ok((rgba, w, h))
        }
        ImageFormat::WebpLossless | ImageFormat::WebpLossy => {
            let mut dec = WebPDecoder::new(Cursor::new(bytes))
                .map_err(|e| EngineError::Image(format!("webp header: {e:?}")))?;
            let (w, h) = dec.dimensions();
            if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM {
                return Err(EngineError::Image("webp dimensions out of bounds".into()));
            }
            let has_alpha = dec.has_alpha();
            let bpp = if has_alpha { 4usize } else { 3usize };
            let mut raw = vec![0u8; (w as usize) * (h as usize) * bpp];
            dec.read_image(&mut raw)
                .map_err(|e| EngineError::Image(format!("webp decode: {e:?}")))?;
            let rgba = if has_alpha {
                raw
            } else {
                let mut out = Vec::with_capacity((w * h * 4) as usize);
                for &[r, g, b] in raw.as_chunks::<3>().0 {
                    out.extend_from_slice(&[r, g, b, 255]);
                }
                out
            };
            Ok((rgba, w, h))
        }
        other => Err(EngineError::Image(format!(
            "unsupported image format: {other:?}"
        ))),
    }
}

/// Convert any received clipboard image to PNG bytes (passthrough when already PNG).
pub fn image_to_png(
    format: ImageFormat,
    bytes: Vec<u8>,
) -> Result<(Vec<u8>, u32, u32), EngineError> {
    match format {
        ImageFormat::WebpLossless | ImageFormat::WebpLossy => webp_to_png(&bytes),
        ImageFormat::Jpeg => jpeg_to_png(&bytes),
        _ => {
            let (w, h) = png_dimensions(&bytes).unwrap_or((0, 0));
            Ok((bytes, w, h))
        }
    }
}

/// Apply the smart compression policy (ARCHITECTURE_PLAN.md §3.2).
pub fn prepare_image_for_wire(
    bytes: Vec<u8>,
    original_format: ImageFormat,
    ewma: &ThroughputEwma,
) -> Result<PreparedImage, EngineError> {
    let original_sha256 = sha256(&bytes);
    let (mut width, mut height) = match original_format {
        ImageFormat::Png => png_dimensions(&bytes).unwrap_or((0, 0)),
        ImageFormat::Jpeg => jpeg_dimensions(&bytes).unwrap_or((0, 0)),
        _ => (0, 0),
    };

    let should_passthrough = bytes.len() <= PASSTHROUGH_MAX_BYTES
        || ewma.est_transfer_ms(bytes.len()) < FAST_LINK_THRESHOLD_MS
        || original_format != ImageFormat::Png;

    if should_passthrough {
        return Ok(PreparedImage {
            bytes,
            format: original_format,
            original_format,
            width,
            height,
            sha256: original_sha256,
            original_sha256,
        });
    }

    // Large PNG on a slower link: try lossless WebP and keep it if smaller.
    match png_to_webp_lossless(&bytes) {
        Ok((webp, w, h)) if webp.len() < bytes.len() => {
            width = w;
            height = h;
            let webp_hash = sha256(&webp);
            Ok(PreparedImage {
                bytes: webp,
                format: ImageFormat::WebpLossless,
                original_format,
                width,
                height,
                sha256: webp_hash,
                original_sha256,
            })
        }
        _ => Ok(PreparedImage {
            bytes,
            format: original_format,
            original_format,
            width,
            height,
            sha256: original_sha256,
            original_sha256,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_png(w: u32, h: u32) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                rgba.push(((x * 7) % 256) as u8);
                rgba.push(((y * 13) % 256) as u8);
                rgba.push((((x + y) * 3) % 256) as u8);
                rgba.push(255);
            }
        }
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&rgba).unwrap();
        }
        out
    }

    #[test]
    fn png_webp_lossless_roundtrip_preserves_pixels() {
        let png = make_test_png(64, 48);
        assert_eq!(png_dimensions(&png), Some((64, 48)));

        let (webp, w, h) = png_to_webp_lossless(&png).unwrap();
        assert_eq!((w, h), (64, 48));
        assert_eq!(&webp[..4], b"RIFF");
        assert_eq!(&webp[8..12], b"WEBP");

        let (png2, w2, h2) = webp_to_png(&webp).unwrap();
        assert_eq!((w2, h2), (64, 48));

        // Verify decoded RGBA pixels are bit-identical (lossless).
        let decode_rgba = |bytes: &[u8]| -> Vec<u8> {
            let dec = png::Decoder::new(Cursor::new(bytes));
            let mut r = dec.read_info().unwrap();
            let mut buf = vec![0u8; r.output_buffer_size().unwrap()];
            let info = r.next_frame(&mut buf).unwrap();
            buf.truncate(info.buffer_size());
            buf
        };
        assert_eq!(decode_rgba(&png), decode_rgba(&png2));
    }

    #[test]
    fn smart_policy_passthrough_for_small_png() {
        let png = make_test_png(32, 32);
        let slow = ThroughputEwma::with_bytes_per_sec(100_000.0);
        let prep = prepare_image_for_wire(png.clone(), ImageFormat::Png, &slow).unwrap();
        assert_eq!(prep.format, ImageFormat::Png);
        assert_eq!(prep.bytes, png);
        assert_eq!((prep.width, prep.height), (32, 32));
    }
}
