//! QR code rendering for terminal output and the native tray popup window.

use meshlink_proto::pairing::PairingUri;
use qrcode::{Color, EcLevel, QrCode};

/// Render a [`PairingUri`] as a compact Unicode half-block string for terminal output.
pub fn render_terminal_qr(uri: &PairingUri) -> Result<String, String> {
    let code = QrCode::with_error_correction_level(uri.to_uri().as_bytes(), EcLevel::M)
        .map_err(|e| format!("qr encode: {e}"))?;
    let w = code.width();
    let dark = |x: isize, y: isize| -> bool {
        if x < 0 || y < 0 || x >= w as isize || y >= w as isize {
            false
        } else {
            code[(x as usize, y as usize)] == Color::Dark
        }
    };

    let mut out = String::new();
    let mut y = -1isize;
    while y <= w as isize {
        for x in -1..=(w as isize) {
            let top = dark(x, y);
            let bot = dark(x, y + 1);
            let ch = match (top, bot) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            };
            out.push(ch);
        }
        out.push('\n');
        y += 2;
    }
    Ok(out)
}

/// Render a [`PairingUri`] as an RGBA8 image buffer (`scale` pixels per module, 2-module quiet zone)
/// for display in the `egui` popup window.
pub fn render_qr_rgba(uri: &PairingUri, scale: usize) -> Result<(usize, usize, Vec<u8>), String> {
    let code = QrCode::with_error_correction_level(uri.to_uri().as_bytes(), EcLevel::M)
        .map_err(|e| format!("qr encode: {e}"))?;
    let quiet = 2usize;
    let modules = code.width() + quiet * 2;
    let dim = modules * scale;
    let mut rgba = vec![255u8; dim * dim * 4];

    for my in 0..code.width() {
        for mx in 0..code.width() {
            if code[(mx, my)] == Color::Dark {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = (mx + quiet) * scale + dx;
                        let py = (my + quiet) * scale + dy;
                        let idx = (py * dim + px) * 4;
                        rgba[idx] = 16;
                        rgba[idx + 1] = 16;
                        rgba[idx + 2] = 20;
                        rgba[idx + 3] = 255;
                    }
                }
            }
        }
    }
    Ok((dim, dim, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;
    use meshlink_proto::DeviceId;

    #[test]
    fn renders_terminal_and_rgba_qr() {
        let pk = [5u8; 32];
        let uri = PairingUri {
            device_id: DeviceId::from_public_key(&pk),
            public_key: pk,
            psk: [8u8; 32],
            addrs: vec!["192.168.1.42:47820".parse().unwrap()],
            expires_unix: 1_800_000_000,
        };
        let term = render_terminal_qr(&uri).unwrap();
        assert!(term.contains('█'));
        let (w, h, rgba) = render_qr_rgba(&uri, 4).unwrap();
        assert_eq!(w, h);
        assert_eq!(rgba.len(), w * h * 4);
    }
}
