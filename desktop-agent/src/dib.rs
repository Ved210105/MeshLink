//! Pure-Rust Windows `CF_DIB` / `CF_DIBV5` ↔ PNG conversion (ARCHITECTURE_PLAN.md §3.4).
//!
//! Compiled on all targets so Windows DIB handling is covered by `cargo test` on macOS/Linux too.
//! Handles:
//! - 24-bpp and 32-bpp uncompressed (`BI_RGB`) and `BI_BITFIELDS` (e.g. `CF_DIBV5`)
//! - Bottom-up (`biHeight > 0`) and top-down (`biHeight < 0`) scanlines
//! - The Windows 32-bpp all-zero alpha quirk (when every alpha byte is 0, treat image as opaque)

#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

use std::io::Cursor;

const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;
const BITMAPINFOHEADER_SIZE: usize = 40;
const BITMAPV5HEADER_SIZE: usize = 124;

/// Convert a Windows `CF_DIB` or `CF_DIBV5` memory block into PNG bytes.
pub fn dib_to_png(dib: &[u8]) -> Result<Vec<u8>, String> {
    if dib.len() < BITMAPINFOHEADER_SIZE {
        return Err("DIB buffer smaller than BITMAPINFOHEADER".into());
    }
    let header_size = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]) as usize;
    if header_size < BITMAPINFOHEADER_SIZE || header_size > dib.len() {
        return Err(format!("invalid DIB header size {header_size}"));
    }
    let width_i = i32::from_le_bytes([dib[4], dib[5], dib[6], dib[7]]);
    let height_i = i32::from_le_bytes([dib[8], dib[9], dib[10], dib[11]]);
    let bpp = u16::from_le_bytes([dib[14], dib[15]]);
    let compression = u32::from_le_bytes([dib[16], dib[17], dib[18], dib[19]]);

    if width_i <= 0 || height_i == 0 {
        return Err("invalid DIB dimensions".into());
    }
    let width = width_i as usize;
    let height = height_i.unsigned_abs() as usize;
    let top_down = height_i < 0;

    if width > 16384 || height > 16384 {
        return Err("DIB dimensions exceed 16384".into());
    }
    if bpp != 24 && bpp != 32 {
        return Err(format!("unsupported DIB bpp {bpp}"));
    }
    if compression != BI_RGB && compression != BI_BITFIELDS {
        return Err(format!("unsupported DIB compression {compression}"));
    }

    // BI_BITFIELDS masks live inside BITMAPV4/V5 headers (>= 52 bytes) or right after a 40-byte header.
    let (r_mask, g_mask, b_mask, a_mask, pixel_offset) = if compression == BI_BITFIELDS {
        let mask_off = if header_size == BITMAPINFOHEADER_SIZE {
            BITMAPINFOHEADER_SIZE
        } else {
            40
        };
        if dib.len() < mask_off + 12 {
            return Err("truncated BI_BITFIELDS masks".into());
        }
        let r = u32::from_le_bytes(dib[mask_off..mask_off + 4].try_into().map_err(|_| "mask")?);
        let g = u32::from_le_bytes(
            dib[mask_off + 4..mask_off + 8]
                .try_into()
                .map_err(|_| "mask")?,
        );
        let b = u32::from_le_bytes(
            dib[mask_off + 8..mask_off + 12]
                .try_into()
                .map_err(|_| "mask")?,
        );
        let a = if header_size >= 56 {
            u32::from_le_bytes(dib[52..56].try_into().map_err(|_| "mask")?)
        } else {
            0
        };
        let off = if header_size == BITMAPINFOHEADER_SIZE {
            header_size + 12
        } else {
            header_size
        };
        (r, g, b, a, off)
    } else {
        (
            0x00ff_0000u32,
            0x0000_ff00u32,
            0x0000_00ffu32,
            0xff00_0000u32,
            header_size,
        )
    };

    let bytes_per_pixel = (bpp / 8) as usize;
    let stride = (width * bytes_per_pixel + 3) & !3;
    let needed = pixel_offset
        .checked_add(stride.checked_mul(height).ok_or("stride overflow")?)
        .ok_or("offset overflow")?;
    if dib.len() < needed {
        return Err("truncated DIB pixel data".into());
    }
    let pixels = &dib[pixel_offset..needed];

    let mut rgba = vec![0u8; width * height * 4];
    let mut any_nonzero_alpha = false;

    for y in 0..height {
        let src_y = if top_down { y } else { height - 1 - y };
        let row = &pixels[src_y * stride..src_y * stride + width * bytes_per_pixel];
        let dst_row = &mut rgba[y * width * 4..(y + 1) * width * 4];
        for x in 0..width {
            let dst = &mut dst_row[x * 4..x * 4 + 4];
            if bpp == 24 {
                let s = &row[x * 3..x * 3 + 3];
                dst[0] = s[2];
                dst[1] = s[1];
                dst[2] = s[0];
                dst[3] = 255;
                any_nonzero_alpha = true;
            } else {
                let px = u32::from_le_bytes([
                    row[x * 4],
                    row[x * 4 + 1],
                    row[x * 4 + 2],
                    row[x * 4 + 3],
                ]);
                dst[0] = extract_channel(px, r_mask);
                dst[1] = extract_channel(px, g_mask);
                dst[2] = extract_channel(px, b_mask);
                let a = if a_mask != 0 {
                    extract_channel(px, a_mask)
                } else {
                    255
                };
                if a != 0 {
                    any_nonzero_alpha = true;
                }
                dst[3] = a;
            }
        }
    }

    // Common Win32 bug: 32-bpp DIBs from GDI often leave every alpha byte as 0.
    if !any_nonzero_alpha {
        for px in rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }

    let mut png_out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_out, width as u32, height as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().map_err(|e| format!("png header: {e}"))?;
        writer
            .write_image_data(&rgba)
            .map_err(|e| format!("png write: {e}"))?;
    }
    Ok(png_out)
}

/// Convert PNG bytes into a 32-bpp `CF_DIBV5` block for writing to the Windows clipboard.
pub fn png_to_dibv5(png_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| format!("png info: {e}"))?;
    let buf_size = reader.output_buffer_size().ok_or("png size overflow")?;
    let mut buf = vec![0u8; buf_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("png frame: {e}"))?;
    let src = &buf[..info.buffer_size()];
    let (w, h) = (info.width as usize, info.height as usize);

    let pixel_bytes = w * h * 4;
    let mut out = vec![0u8; BITMAPV5HEADER_SIZE + pixel_bytes];
    // BITMAPV5HEADER
    out[0..4].copy_from_slice(&(BITMAPV5HEADER_SIZE as u32).to_le_bytes());
    out[4..8].copy_from_slice(&(w as i32).to_le_bytes());
    // Negative height = top-down DIB.
    out[8..12].copy_from_slice(&(-(h as i32)).to_le_bytes());
    out[12..14].copy_from_slice(&1u16.to_le_bytes()); // planes
    out[14..16].copy_from_slice(&32u16.to_le_bytes()); // bpp
    out[16..20].copy_from_slice(&BI_BITFIELDS.to_le_bytes());
    out[20..24].copy_from_slice(&(pixel_bytes as u32).to_le_bytes());
    // RGBA channel masks (BGRA in memory, standard Windows)
    out[40..44].copy_from_slice(&0x00ff_0000u32.to_le_bytes()); // R
    out[44..48].copy_from_slice(&0x0000_ff00u32.to_le_bytes()); // G
    out[48..52].copy_from_slice(&0x0000_00ffu32.to_le_bytes()); // B
    out[52..56].copy_from_slice(&0xff00_0000u32.to_le_bytes()); // A
    out[56..60].copy_from_slice(&0x7352_4742u32.to_le_bytes()); // LCS_sRGB ('sRGB')

    let dst = &mut out[BITMAPV5HEADER_SIZE..];
    match info.color_type {
        png::ColorType::Rgba => {
            for (s, d) in src
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<4>().0)
            {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = s[3];
            }
        }
        png::ColorType::Rgb => {
            for (s, d) in src
                .as_chunks::<3>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<4>().0)
            {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = 255;
            }
        }
        png::ColorType::Grayscale => {
            for (&g, d) in src.iter().zip(dst.as_chunks_mut::<4>().0) {
                d[0] = g;
                d[1] = g;
                d[2] = g;
                d[3] = 255;
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for (s, d) in src
                .as_chunks::<2>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<4>().0)
            {
                d[0] = s[0];
                d[1] = s[0];
                d[2] = s[0];
                d[3] = s[1];
            }
        }
        other => return Err(format!("unsupported png color type {other:?}")),
    }

    Ok(out)
}

fn extract_channel(px: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max = mask >> shift;
    let val = (px & mask) >> shift;
    if max == 255 {
        val as u8
    } else {
        (val * 255).checked_div(max).unwrap_or(0) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_dibv5_roundtrip() {
        let mut png_in = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_in, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            // 2x2: red, green, blue, semi-transparent white
            w.write_image_data(&[
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 128,
            ])
            .unwrap();
        }
        let dib = png_to_dibv5(&png_in).unwrap();
        let png_back = dib_to_png(&dib).unwrap();

        let dec = png::Decoder::new(Cursor::new(&png_back));
        let mut r = dec.read_info().unwrap();
        let mut buf = vec![0u8; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        assert_eq!(
            &buf[..info.buffer_size()],
            &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 128]
        );
    }

    #[test]
    fn dib_all_zero_alpha_becomes_opaque() {
        // 1x1 32-bpp BI_RGB DIB with alpha=0
        let mut dib = vec![0u8; BITMAPINFOHEADER_SIZE + 4];
        dib[0..4].copy_from_slice(&(BITMAPINFOHEADER_SIZE as u32).to_le_bytes());
        dib[4..8].copy_from_slice(&1i32.to_le_bytes());
        dib[8..12].copy_from_slice(&1i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&32u16.to_le_bytes());
        dib[40..44].copy_from_slice(&[10, 20, 30, 0]); // B=10, G=20, R=30, A=0

        let png = dib_to_png(&dib).unwrap();
        let dec = png::Decoder::new(Cursor::new(&png));
        let mut r = dec.read_info().unwrap();
        let mut buf = vec![0u8; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        assert_eq!(&buf[..info.buffer_size()], &[30, 20, 10, 255]);
    }
}
