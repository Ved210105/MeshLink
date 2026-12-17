//! Windows 11 Win32 GDI screen capture for live screen sharing.
//!
//! Captures the primary display into a 32-bit top-down BGRA DIB, downscales by an integer factor
//! so `width <= 1280`, converts BGRA → RGB, and encodes as fast PNG. All GDI handles are released
//! via RAII guards before encoding begins.

use meshlink_proto::msg::{ImageFormat, MAX_SCREEN_FRAME_BYTES};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

struct ScreenDcGuard(HDC);
impl Drop for ScreenDcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was returned by `GetDC(None)` and has not been released yet.
            unsafe {
                let _ = ReleaseDC(None, self.0);
            }
        }
    }
}

struct MemDcGuard(HDC);
impl Drop for MemDcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was created by `CreateCompatibleDC` and has not been deleted yet.
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

struct BitmapGuard(HBITMAP);
impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was created by `CreateCompatibleBitmap` and is no longer selected
            // into any DC when dropped (declared before `SelectGuard`).
            unsafe {
                let _ = DeleteObject(self.0.into());
            }
        }
    }
}

struct SelectGuard {
    dc: HDC,
    old: HGDIOBJ,
}
impl Drop for SelectGuard {
    fn drop(&mut self) {
        if !self.dc.is_invalid() && !self.old.is_invalid() {
            // SAFETY: restores the original object into `self.dc` before the bitmap is deleted.
            unsafe {
                let _ = SelectObject(self.dc, self.old);
            }
        }
    }
}

/// Capture the primary Windows display, downscale to width ≤ 1280, and encode as fast PNG.
pub fn capture_screen_frame() -> Result<(u16, u16, ImageFormat, Vec<u8>), String> {
    // SAFETY: `GetSystemMetrics` reads primary display dimensions without pointer arguments.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    if width <= 0 || height <= 0 {
        return Err("invalid Windows screen dimensions".into());
    }

    let (w, h) = (width as usize, height as usize);
    let buf_len = w
        .checked_mul(h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "screen buffer size overflow".to_string())?;
    let mut bgra = vec![0u8; buf_len];

    {
        // SAFETY: `GetDC(None)` returns the DC for the entire primary screen; released by `ScreenDcGuard`.
        let screen_dc = ScreenDcGuard(unsafe { GetDC(None) });
        if screen_dc.0.is_invalid() {
            return Err("GetDC(None) failed".into());
        }

        // SAFETY: `screen_dc.0` is a valid screen DC; deleted by `MemDcGuard`.
        let mem_dc = MemDcGuard(unsafe { CreateCompatibleDC(Some(screen_dc.0)) });
        if mem_dc.0.is_invalid() {
            return Err("CreateCompatibleDC failed".into());
        }

        // SAFETY: `screen_dc.0` is valid and `width`/`height` are positive; deleted by `BitmapGuard`.
        let hbm = BitmapGuard(unsafe { CreateCompatibleBitmap(screen_dc.0, width, height) });
        if hbm.0.is_invalid() {
            return Err("CreateCompatibleBitmap failed".into());
        }

        // SAFETY: `mem_dc.0` and `hbm.0` are valid; `SelectGuard` restores `old` before `hbm` drops.
        let old = unsafe { SelectObject(mem_dc.0, hbm.0.into()) };
        if old.is_invalid() {
            return Err("SelectObject failed".into());
        }
        let _select_guard = SelectGuard { dc: mem_dc.0, old };

        // SAFETY: `mem_dc.0` has a compatible bitmap of `(width, height)` selected and `screen_dc.0`
        // is the live primary display DC.
        unsafe {
            BitBlt(
                mem_dc.0,
                0,
                0,
                width,
                height,
                Some(screen_dc.0),
                0,
                0,
                SRCCOPY,
            )
        }
        .map_err(|e| format!("BitBlt failed: {e}"))?;

        // MSDN requires `hbm` NOT be selected into any DC when calling `GetDIBits`.
        drop(_select_guard);

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative height requests a top-down 32-bit BGRA DIB.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        // SAFETY: `bgra` has exact byte capacity `w * h * 4` matching the 32-bpp top-down DIB
        // header in `bmi`, and `mem_dc.0` / `hbm.0` are valid handles.
        let lines = unsafe {
            GetDIBits(
                mem_dc.0,
                hbm.0,
                0,
                height as u32,
                Some(bgra.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        if lines == 0 {
            return Err("GetDIBits failed".into());
        }
    }

    // Integer downscale factor so output width <= 1280 and PNG stays <= MAX_SCREEN_FRAME_BYTES.
    let start_scale = (w.saturating_add(1279) / 1280).max(1);
    for scale in (start_scale..).take(5) {
        let out_w = (w / scale).max(1);
        let out_h = (h / scale).max(1);
        let bytes = encode_bgra_downscaled_png(&bgra, w, out_w, out_h, scale)?;
        if bytes.len() <= MAX_SCREEN_FRAME_BYTES {
            return Ok((
                out_w.min(u16::MAX as usize) as u16,
                out_h.min(u16::MAX as usize) as u16,
                ImageFormat::Png,
                bytes,
            ));
        }
    }

    Err("captured frame exceeded maximum wire size".into())
}

fn encode_bgra_downscaled_png(
    bgra: &[u8],
    src_w: usize,
    out_w: usize,
    out_h: usize,
    scale: usize,
) -> Result<Vec<u8>, String> {
    let mut rgb = Vec::with_capacity(out_w * out_h * 3);
    for oy in 0..out_h {
        let sy = oy * scale;
        let row_off = sy * src_w * 4;
        for ox in 0..out_w {
            let sx = ox * scale;
            let px = row_off + sx * 4;
            // BGRA -> RGB
            rgb.push(bgra[px + 2]);
            rgb.push(bgra[px + 1]);
            rgb.push(bgra[px]);
        }
    }

    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, out_w as u32, out_h as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("png header: {e}"))?;
        writer
            .write_image_data(&rgb)
            .map_err(|e| format!("png write: {e}"))?;
    }
    Ok(png_bytes)
}
