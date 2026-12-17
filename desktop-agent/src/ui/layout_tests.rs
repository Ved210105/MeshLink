//! Window-size layout tests for the Hub.
//!
//! Every page is drawn headlessly (no GL) at window sizes from the minimum up to a 4K-class
//! display, and the tessellated output is checked for content escaping the window. Set
//! `MESHLINK_SNAPSHOT_DIR=/some/dir` to also rasterize each frame to a PNG for visual review.
#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::path::PathBuf;

use egui::epaint::{ClippedPrimitive, Primitive};
use egui::{Color32, Context, Pos2, RawInput, Rect, TextureId, Vec2};
use meshlink_engine::{ConnectedPeerInfo, PeerTable};
use meshlink_proto::msg::{CallLogEntry, CallLogKind, ContactEntry, NotifPost, Platform};
use meshlink_proto::msg::{SmsMessage, SmsThread};
use meshlink_proto::{BStr, BVec, DeviceId};

use crate::settings::{AppSettings, ThemeMode};
use crate::state::{now_unix_ms, ActiveCall, ActivityCategory, AppState, CallUiPhase, PopupTab};
use crate::ui::screens::UiTextures;
use crate::ui::theme::Palette;
use crate::ui::{draw_hub, fonts, motion, Chrome};

/// Window sizes in points: minimum, icon-rail sidebar, old minimum, default, laptop full screen,
/// desktop, ultrawide/4K.
const SIZES: [(f32, f32); 9] = [
    (640.0, 480.0),
    (899.0, 600.0),
    (900.0, 480.0),
    (820.0, 560.0),
    (1040.0, 720.0),
    (1280.0, 800.0),
    (1728.0, 1080.0),
    (2560.0, 1440.0),
    (3440.0, 1440.0),
];

fn sample_state() -> AppState {
    let mut st = AppState::new(
        DeviceId([1u8; 16]),
        "Ved's MacBook Pro".into(),
        47820,
        AppSettings::default(),
        &PeerTable::new(),
    );
    let phone = DeviceId([9u8; 16]);
    let tablet = DeviceId([7u8; 16]);
    let pc = DeviceId([5u8; 16]);
    for (id, name, platform, bat) in [
        (phone, "Galaxy S24 Ultra", Platform::AndroidPhone, Some(84)),
        (tablet, "Galaxy Tab S9", Platform::AndroidTablet, Some(61)),
        (pc, "Studio PC", Platform::Windows, None),
    ] {
        st.record_peer_connected(ConnectedPeerInfo {
            device_id: id,
            name: name.into(),
            platform,
            addr: "192.168.1.50:47820".parse().expect("addr"),
            battery_percent: bat,
        });
    }
    let now = now_unix_ms();
    st.file_browser.device = Some(phone);
    st.file_browser.stack = vec![("f".into(), "A folder with quite a long name in it".into())];
    for i in 0..9u64 {
        st.file_browser.entries.push(meshlink_proto::msg::FsEntry {
            path: BStr::truncated(&format!("f/{i}")),
            name: BStr::truncated(&format!(
                "A long file name that should be cut off neatly when the window is narrow {i}.pdf"
            )),
            is_dir: i < 2,
            size: 1 << (i * 3),
            modified_unix_ms: now - 3_600_000 * i,
            has_thumb: false,
        });
    }
    for i in 0..6 {
        st.upsert_notif(
            phone,
            NotifPost {
                key: BStr::truncated(&format!("k{i}")),
                app_package: BStr::truncated(&format!("com.app{i}")),
                app_name: BStr::truncated(["WhatsApp", "Gmail", "Bank", "Slack"][i % 4]),
                title: BStr::truncated(&format!("Notification title number {i}")),
                text: BStr::truncated(if i == 2 {
                    "Your verification code is 482910. It expires in 10 minutes."
                } else {
                    "A reasonably long notification body that should truncate or wrap nicely at any window width."
                }),
                when_unix_ms: now - 60_000 * i as u64,
                actions: BVec::default(),
                icon_sha256: None,
            },
        );
    }
    for i in 0..8u64 {
        st.call_log.push(CallLogEntry {
            number: BStr::truncated(&format!("+1 555 010 {i:04}")),
            contact_name: (i % 2 == 0).then(|| BStr::truncated(&format!("Contact Person {i}"))),
            kind: [
                CallLogKind::Incoming,
                CallLogKind::Outgoing,
                CallLogKind::Missed,
            ][(i % 3) as usize],
            when_unix_ms: now - 3_600_000 * i,
            duration_s: 125,
        });
        st.contacts.push(ContactEntry {
            name: BStr::truncated(&format!("Contact Person {i}")),
            number: BStr::truncated(&format!("+1 555 010 {i:04}")),
            label: Some(BStr::truncated("Mobile")),
        });
    }
    for i in 0..10 {
        st.push_activity(
            ActivityCategory::Clipboard,
            format!("Clipboard text synced to Galaxy S24 Ultra ({i})"),
        );
    }
    st.sms_inbox.phone = Some(phone);
    st.sms_inbox.requested = true;
    for t in 0..6u64 {
        st.sms_inbox.threads.push(SmsThread {
            thread_id: t + 1,
            addresses: BVec::truncated(vec![BStr::truncated(&format!("+1 555 020 {t:04}"))]),
            contact_name: Some(BStr::truncated(&format!("Friend {t}"))),
            snippet: BStr::truncated("See you at seven — don't forget the tickets!"),
            last_unix_ms: now - 600_000 * t,
            unread: (t == 0) as u32 * 2,
        });
    }
    st.sms_inbox.selected = Some(1);
    for m in 0..10u64 {
        st.sms_inbox.messages.push(SmsMessage {
            id: m + 1,
            thread_id: 1,
            address: BStr::truncated("+1 555 020 0000"),
            body: BStr::truncated(if m % 3 == 0 {
                "This is a longer message that should wrap inside the bubble instead of running off the side of the conversation pane."
            } else {
                "Short reply"
            }),
            when_unix_ms: now - 60_000 * (10 - m),
            outgoing: m % 2 == 1,
            read: true,
        });
    }
    st
}

struct Frame {
    primitives: Vec<ClippedPrimitive>,
    textures: HashMap<TextureId, (usize, usize, Vec<Color32>)>,
    pal: Palette,
}

/// Draw `tab` at `size` (points) and return the tessellated output of the settled frame.
fn render(tab: PopupTab, size: Vec2, ppp: f32, theme: ThemeMode) -> Frame {
    render_with(tab, size, ppp, theme, &|_| {})
}

/// Like [`render`], running `setup` on the fresh context first (e.g. to open an editor).
fn render_with(
    tab: PopupTab,
    size: Vec2,
    ppp: f32,
    theme: ThemeMode,
    setup: &dyn Fn(&Context),
) -> Frame {
    motion::force_reduced(true);
    let ctx = Context::default();
    setup(&ctx);
    fonts::install(&ctx);
    let pal = Palette::resolve(theme);
    pal.apply(&ctx);
    let mut state = sample_state();
    state.active_tab = tab;
    if tab == PopupTab::CallsMessages {
        state.active_call = Some(ActiveCall {
            from: DeviceId([9; 16]),
            from_name: "Galaxy S24 Ultra".into(),
            call_id: 1,
            phase: CallUiPhase::Ringing,
            number: Some("+15550101000".into()),
            contact_name: Some("An incoming caller with a longer contact name".into()),
            answered_here: false,
            phone_speaker: false,
            phone_muted: false,
            started_at: std::time::Instant::now(),
        });
    }
    let mut search = String::new();
    let mut next_req = 1;
    let thumbs = HashMap::new();
    let icons_scoped = HashMap::new();
    let icons_pkg = HashMap::new();
    let browse_thumbs = HashMap::new();
    let tex = UiTextures {
        qr: None,
        clip_thumbs: &thumbs,
        browse_thumbs: &browse_thumbs,
        notif_icons_scoped: &icons_scoped,
        notif_icons_pkg: &icons_pkg,
        remote_screen: None,
    };
    let mut textures = HashMap::new();
    let mut last = None;
    // A few passes: egui sizes some widgets from the previous pass (columns, scroll areas).
    for i in 0..4 {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(i as f64 / 60.0),
            ..Default::default()
        };
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(ppp);
        let mut actions = Vec::new();
        let out = ctx.run(input, |ctx| {
            draw_hub(
                ctx,
                &pal,
                &mut state,
                &tex,
                &mut next_req,
                Chrome {
                    unified: true,
                    fullscreen: false,
                },
                &mut search,
                &mut actions,
            );
        });
        for (id, delta) in &out.textures_delta.set {
            let [w, h] = delta.image.size();
            let pixels: Vec<Color32> = match &delta.image {
                egui::ImageData::Color(img) => img.pixels.clone(),
                egui::ImageData::Font(img) => img.srgba_pixels(None).collect(),
            };
            match delta.pos {
                None => {
                    textures.insert(*id, (w, h, pixels));
                }
                Some([x0, y0]) => {
                    if let Some((tw, _, buf)) = textures.get_mut(id) {
                        for y in 0..h {
                            for x in 0..w {
                                buf[(y0 + y) * *tw + x0 + x] = pixels[y * w + x];
                            }
                        }
                    }
                }
            }
        }
        last = Some(ctx.tessellate(out.shapes, out.pixels_per_point));
    }
    Frame {
        primitives: last.unwrap_or_default(),
        textures,
        pal,
    }
}

/// Primitives (by clip rect) whose geometry lies wider than the window: content that would be
/// cut off at the right edge or force horizontal overflow.
fn overflow_report(frame: &Frame, size: Vec2) -> Vec<String> {
    let mut out = Vec::new();
    for p in &frame.primitives {
        let Primitive::Mesh(mesh) = &p.primitive else {
            continue;
        };
        let visible = p.clip_rect.intersect(Rect::from_min_size(Pos2::ZERO, size));
        if !visible.is_positive() {
            continue;
        }
        let mut max_x = f32::MIN;
        for v in &mesh.vertices {
            // Ignore fully transparent geometry (shadows' outer feather, hidden layers).
            if v.color.a() > 8 {
                max_x = max_x.max(v.pos.x);
            }
        }
        if max_x > size.x + 1.0 {
            out.push(format!("mesh reaches x={max_x:.0} > window {:.0}", size.x));
        }
    }
    out
}

/// Minimal CPU rasterizer: enough to eyeball egui layouts (no MSAA, nearest sampling).
fn rasterize(frame: &Frame, size: Vec2, ppp: f32) -> (usize, usize, Vec<u8>) {
    let w = (size.x * ppp) as usize;
    let h = (size.y * ppp) as usize;
    let [r, g, b, _] = frame.pal.clear_rgba();
    let bg = [r, g, b, 1.0];
    let mut buf = vec![[0f32; 4]; w * h];
    for px in buf.iter_mut() {
        *px = bg;
    }
    for p in &frame.primitives {
        let Primitive::Mesh(mesh) = &p.primitive else {
            continue;
        };
        let Some((tw, th, tex)) = frame.textures.get(&mesh.texture_id) else {
            continue;
        };
        let clip = p.clip_rect;
        let cx0 = (clip.min.x * ppp).max(0.0) as usize;
        let cy0 = (clip.min.y * ppp).max(0.0) as usize;
        let cx1 = ((clip.max.x * ppp).min(w as f32)).max(0.0) as usize;
        let cy1 = ((clip.max.y * ppp).min(h as f32)).max(0.0) as usize;
        for tri in mesh.indices.as_chunks::<3>().0 {
            let v = [
                &mesh.vertices[tri[0] as usize],
                &mesh.vertices[tri[1] as usize],
                &mesh.vertices[tri[2] as usize],
            ];
            let p0 = v[0].pos.to_vec2() * ppp;
            let p1 = v[1].pos.to_vec2() * ppp;
            let p2 = v[2].pos.to_vec2() * ppp;
            let area = (p1 - p0).x * (p2 - p0).y - (p1 - p0).y * (p2 - p0).x;
            if area.abs() < 1e-6 {
                continue;
            }
            let x0 = (p0.x.min(p1.x).min(p2.x).floor().max(0.0) as usize).max(cx0);
            let y0 = (p0.y.min(p1.y).min(p2.y).floor().max(0.0) as usize).max(cy0);
            let x1 = (p0.x.max(p1.x).max(p2.x).ceil().max(0.0) as usize).min(cx1);
            let y1 = (p0.y.max(p1.y).max(p2.y).ceil().max(0.0) as usize).min(cy1);
            for y in y0..y1 {
                for x in x0..x1 {
                    let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = ((p1 - q).x * (p2 - q).y - (p1 - q).y * (p2 - q).x) / area;
                    let w1 = ((p2 - q).x * (p0 - q).y - (p2 - q).y * (p0 - q).x) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let uv =
                        v[0].uv.to_vec2() * w0 + v[1].uv.to_vec2() * w1 + v[2].uv.to_vec2() * w2;
                    let tx = ((uv.x * *tw as f32) as usize).min(tw - 1);
                    let ty = ((uv.y * *th as f32) as usize).min(th - 1);
                    let t = tex[ty * tw + tx].to_array();
                    let mut src = [0f32; 4];
                    for c in 0..4 {
                        let vc = f32::from(v[0].color[c]) * w0
                            + f32::from(v[1].color[c]) * w1
                            + f32::from(v[2].color[c]) * w2;
                        src[c] = (vc / 255.0) * (f32::from(t[c]) / 255.0);
                    }
                    let dst = &mut buf[y * w + x];
                    for c in 0..4 {
                        dst[c] = src[c] + dst[c] * (1.0 - src[3]);
                    }
                }
            }
        }
    }
    let bytes = buf
        .iter()
        .flat_map(|p| {
            [
                (p[0].clamp(0.0, 1.0) * 255.0) as u8,
                (p[1].clamp(0.0, 1.0) * 255.0) as u8,
                (p[2].clamp(0.0, 1.0) * 255.0) as u8,
                255,
            ]
        })
        .collect();
    (w, h, bytes)
}

fn write_png(path: &PathBuf, w: usize, h: usize, rgba: &[u8]) {
    let file = std::fs::File::create(path).expect("create png");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .expect("png header")
        .write_image_data(rgba)
        .expect("png data");
}

#[test]
fn every_page_fits_every_window_size() {
    let snapshot_dir = std::env::var_os("MESHLINK_SNAPSHOT_DIR").map(PathBuf::from);
    let only = std::env::var("MESHLINK_SNAPSHOT_TABS").ok();
    let mut failures = Vec::new();
    for tab in PopupTab::ALL {
        if let Some(only) = &only {
            if !only
                .split(',')
                .any(|t| t.eq_ignore_ascii_case(&format!("{tab:?}")))
            {
                continue;
            }
        }
        for (w, h) in SIZES {
            let size = Vec2::new(w, h);
            let frame = render(tab, size, 1.0, ThemeMode::Light);
            for problem in overflow_report(&frame, size) {
                failures.push(format!("{tab:?} @ {w}x{h}: {problem}"));
            }
            if let Some(dir) = &snapshot_dir {
                let (pw, ph, rgba) = rasterize(&frame, size, 1.0);
                let path = dir.join(format!("{tab:?}_{w}x{h}.png"));
                write_png(&path, pw, ph, &rgba);
            }
        }
    }
    failures.dedup();
    assert!(
        failures.is_empty(),
        "layout overflow:\n{}",
        failures.join("\n")
    );
}

#[test]
fn widget_editor_fits_every_window_size() {
    let snapshot_dir = std::env::var_os("MESHLINK_SNAPSHOT_DIR").map(PathBuf::from);
    let mut failures = Vec::new();
    for (i, (w, h)) in SIZES.into_iter().enumerate() {
        let size = Vec2::new(w, h);
        // Alternate themes so both palettes are exercised.
        let theme = if i % 2 == 0 {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        let frame = render_with(PopupTab::Widgets, size, 1.0, theme, &|ctx| {
            crate::ui::screens::open_editor_for_tests(ctx, 4);
        });
        for problem in overflow_report(&frame, size) {
            failures.push(format!("Widgets editor @ {w}x{h}: {problem}"));
        }
        if let Some(dir) = &snapshot_dir {
            let (pw, ph, rgba) = rasterize(&frame, size, 1.0);
            write_png(&dir.join(format!("WidgetsEdit_{w}x{h}.png")), pw, ph, &rgba);
        }
    }
    failures.dedup();
    assert!(
        failures.is_empty(),
        "layout overflow:\n{}",
        failures.join("\n")
    );
}
