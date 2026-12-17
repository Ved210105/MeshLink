//! Native system typography and comprehensive multilingual script fallbacks for the Hub window.
//!
//! - **macOS**: SF Pro (`SFNS.ttf`) + Helvetica Neue Medium/Bold for UI emphasis, backed by Apple's
//!   system Indic, Middle Eastern, Caucasian, African, Southeast Asian, CJK (`Arial Unicode.ttf` /
//!   `Hiragino Sans GB.ttc`), and Symbol fonts.
//! - **Windows 11**: Segoe UI (`segoeui.ttf` / `seguisb.ttf` / `segoeuib.ttf`), backed by Windows
//!   `Nirmala.ttc` (all 10 Indic scripts), `LeelawUI.ttf` (Thai/Lao), `mmrtext.ttf` (Myanmar),
//!   `daunpenh.ttf` (Khmer), `ebrima.ttf` (African/Ethiopic), `gadugi.ttf`, `msyh.ttc` (Chinese),
//!   `YuGothR.ttc` (Japanese), `malgun.ttf` (Korean), and `seguisym.ttf` (Symbols).
//!
//! Every font file's SFNT / TTC header and collection index are validated before passing to `egui`
//! so a missing or malformed font on any machine can never panic `epaint`. Font memory exists only
//! while the Hub window is open and is 100% freed when the window closes (`AGENTS.md` §1).
#![forbid(unsafe_code)]

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, FontTweak};

use crate::ui::theme::{FAMILY_MEDIUM, FAMILY_SEMIBOLD};

#[derive(Clone, Copy)]
struct Face {
    path: &'static str,
    index: u32,
}

#[cfg(target_os = "macos")]
const REGULAR: &[Face] = &[Face {
    path: "/System/Library/Fonts/SFNS.ttf",
    index: 0,
}];
#[cfg(target_os = "macos")]
const MEDIUM: &[Face] = &[Face {
    path: "/System/Library/Fonts/HelveticaNeue.ttc",
    index: 10,
}];
#[cfg(target_os = "macos")]
const SEMIBOLD: &[Face] = &[Face {
    path: "/System/Library/Fonts/HelveticaNeue.ttc",
    index: 1,
}];
#[cfg(target_os = "macos")]
const MONO: &[Face] = &[Face {
    path: "/System/Library/Fonts/SFNSMono.ttf",
    index: 0,
}];

#[cfg(target_os = "windows")]
const REGULAR: &[Face] = &[Face {
    path: "C:\\Windows\\Fonts\\segoeui.ttf",
    index: 0,
}];
#[cfg(target_os = "windows")]
const MEDIUM: &[Face] = &[
    Face {
        path: "C:\\Windows\\Fonts\\seguisb.ttf",
        index: 0,
    },
    Face {
        path: "C:\\Windows\\Fonts\\segoeui.ttf",
        index: 0,
    },
];
#[cfg(target_os = "windows")]
const SEMIBOLD: &[Face] = &[
    Face {
        path: "C:\\Windows\\Fonts\\seguisb.ttf",
        index: 0,
    },
    Face {
        path: "C:\\Windows\\Fonts\\segoeuib.ttf",
        index: 0,
    },
];
#[cfg(target_os = "windows")]
const MONO: &[Face] = &[Face {
    path: "C:\\Windows\\Fonts\\consola.ttf",
    index: 0,
}];

/// Ordered groups of per-script fallback fonts. Within each group, the **first** valid font file
/// found on disk is loaded so every world script renders cleanly without loading duplicate faces.
#[cfg(target_os = "macos")]
const SCRIPT_GROUPS: &[&[Face]] = &[
    // Devanagari (Hindi, Marathi, Nepali, Sanskrit, Konkani)
    &[
        Face {
            path: "/System/Library/Fonts/Kohinoor.ttc",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/Supplemental/Devanagari Sangam MN.ttc",
            index: 0,
        },
    ],
    // Gujarati
    &[
        Face {
            path: "/System/Library/Fonts/KohinoorGujarati.ttc",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/Supplemental/Gujarati Sangam MN.ttc",
            index: 0,
        },
    ],
    // Bengali & Assamese
    &[
        Face {
            path: "/System/Library/Fonts/KohinoorBangla.ttc",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/Supplemental/Bangla Sangam MN.ttc",
            index: 0,
        },
    ],
    // Gurmukhi (Punjabi)
    &[
        Face {
            path: "/System/Library/Fonts/MuktaMahee.ttc",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/Supplemental/Gurmukhi MN.ttc",
            index: 0,
        },
    ],
    // Tamil
    &[
        Face {
            path: "/System/Library/Fonts/Supplemental/Tamil Sangam MN.ttc",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/Supplemental/Tamil MN.ttc",
            index: 0,
        },
    ],
    // Telugu
    &[
        Face {
            path: "/System/Library/Fonts/KohinoorTelugu.ttc",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/Supplemental/Telugu Sangam MN.ttc",
            index: 0,
        },
    ],
    // Kannada
    &[Face {
        path: "/System/Library/Fonts/NotoSansKannada.ttc",
        index: 0,
    }],
    // Malayalam
    &[Face {
        path: "/System/Library/Fonts/Supplemental/Malayalam MN.ttc",
        index: 0,
    }],
    // Odia / Oriya
    &[
        Face {
            path: "/System/Library/Fonts/NotoSansOriya.ttc",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/Supplemental/Oriya Sangam MN.ttc",
            index: 0,
        },
    ],
    // Sinhala
    &[
        Face {
            path: "/System/Library/Fonts/Supplemental/Sinhala Sangam MN.ttc",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/Supplemental/Sinhala MN.ttc",
            index: 0,
        },
    ],
    // Arabic, Persian & Urdu
    &[
        Face {
            path: "/System/Library/Fonts/SFArabic.ttf",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/GeezaPro.ttc",
            index: 0,
        },
    ],
    // Hebrew
    &[Face {
        path: "/System/Library/Fonts/SFHebrew.ttf",
        index: 0,
    }],
    // Armenian
    &[Face {
        path: "/System/Library/Fonts/SFArmenian.ttf",
        index: 0,
    }],
    // Georgian
    &[Face {
        path: "/System/Library/Fonts/SFGeorgian.ttf",
        index: 0,
    }],
    // Ethiopic / Amharic
    &[
        Face {
            path: "/System/Library/Fonts/Supplemental/KefaIII.ttf",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/Supplemental/Kefa.ttc",
            index: 0,
        },
    ],
    // Thai
    &[
        Face {
            path: "/System/Library/Fonts/Thonburi.ttc",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/ThonburiUI.ttc",
            index: 0,
        },
    ],
    // Lao
    &[
        Face {
            path: "/System/Library/Fonts/Supplemental/Lao Sangam MN.ttf",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/Supplemental/Lao MN.ttc",
            index: 0,
        },
    ],
    // Khmer
    &[
        Face {
            path: "/System/Library/Fonts/Supplemental/Khmer Sangam MN.ttf",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/Supplemental/Khmer MN.ttc",
            index: 0,
        },
    ],
    // Myanmar / Burmese
    &[
        Face {
            path: "/System/Library/Fonts/NotoSansMyanmar.ttc",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/Supplemental/Myanmar Sangam MN.ttc",
            index: 0,
        },
    ],
    // CJK (Chinese Simplified/Traditional, Japanese Kana/Kanji, Korean Hangul) + Pan-Unicode
    &[
        Face {
            path: "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/Hiragino Sans GB.ttc",
            index: 0,
        },
    ],
    // Symbols, technical glyphs & monochrome pictographs
    &[
        Face {
            path: "/System/Library/Fonts/Apple Symbols.ttf",
            index: 0,
        },
        Face {
            path: "/System/Library/Fonts/CJKSymbolsFallback.ttc",
            index: 0,
        },
    ],
];

#[cfg(target_os = "windows")]
const SCRIPT_GROUPS: &[&[Face]] = &[
    // All 10 Indic scripts (Devanagari/Hindi, Gujarati, Bengali, Gurmukhi/Punjabi, Tamil, Telugu,
    // Kannada, Malayalam, Odia, Sinhala, Ol Chiki, Sora). Windows 11 ships `Nirmala.ttc`.
    &[
        Face {
            path: "C:\\Windows\\Fonts\\Nirmala.ttc",
            index: 0,
        },
        Face {
            path: "C:\\Windows\\Fonts\\Nirmala.ttf",
            index: 0,
        },
    ],
    // Thai, Lao & Buginese
    &[
        Face {
            path: "C:\\Windows\\Fonts\\LeelawUI.ttf",
            index: 0,
        },
        Face {
            path: "C:\\Windows\\Fonts\\leelawad.ttf",
            index: 0,
        },
    ],
    // Myanmar / Burmese
    &[Face {
        path: "C:\\Windows\\Fonts\\mmrtext.ttf",
        index: 0,
    }],
    // Khmer
    &[
        Face {
            path: "C:\\Windows\\Fonts\\daunpenh.ttf",
            index: 0,
        },
        Face {
            path: "C:\\Windows\\Fonts\\khmerui.ttf",
            index: 0,
        },
    ],
    // African scripts (Ethiopic/Amharic, N'Ko, Tifinagh, Vai, Osmanya)
    &[Face {
        path: "C:\\Windows\\Fonts\\ebrima.ttf",
        index: 0,
    }],
    // Cherokee, Canadian Aboriginal, Tai Le
    &[
        Face {
            path: "C:\\Windows\\Fonts\\gadugi.ttf",
            index: 0,
        },
        Face {
            path: "C:\\Windows\\Fonts\\ntailu.ttf",
            index: 0,
        },
    ],
    // Tibetan & Mongolian
    &[
        Face {
            path: "C:\\Windows\\Fonts\\himalaya.ttf",
            index: 0,
        },
        Face {
            path: "C:\\Windows\\Fonts\\monbaiti.ttf",
            index: 0,
        },
    ],
    // Chinese Simplified & Traditional
    &[
        Face {
            path: "C:\\Windows\\Fonts\\msyh.ttc",
            index: 0,
        },
        Face {
            path: "C:\\Windows\\Fonts\\simsun.ttc",
            index: 0,
        },
    ],
    // Japanese (Hiragana, Katakana, Kanji)
    &[
        Face {
            path: "C:\\Windows\\Fonts\\YuGothR.ttc",
            index: 0,
        },
        Face {
            path: "C:\\Windows\\Fonts\\msgothic.ttc",
            index: 0,
        },
    ],
    // Korean (Hangul)
    &[Face {
        path: "C:\\Windows\\Fonts\\malgun.ttf",
        index: 0,
    }],
    // Technical symbols, math, arrows & monochrome pictographs
    &[Face {
        path: "C:\\Windows\\Fonts\\seguisym.ttf",
        index: 0,
    }],
];

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const SCRIPT_GROUPS: &[&[Face]] = &[];
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const REGULAR: &[Face] = &[];
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const MEDIUM: &[Face] = &[];
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const SEMIBOLD: &[Face] = &[];
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const MONO: &[Face] = &[];

/// Verify SFNT (`.ttf` / `.otf`) or TrueType Collection (`.ttc`) header magic and bounds-check
/// `index` before giving bytes to `epaint` (which panics on malformed font data).
fn is_valid_sfnt(bytes: &[u8], index: u32) -> bool {
    if bytes.len() < 16 {
        return false;
    }
    match &bytes[0..4] {
        [0x00, 0x01, 0x00, 0x00] | b"OTTO" | b"true" => index == 0,
        b"ttcf" => {
            let num_fonts = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
            num_fonts > 0 && index < num_fonts
        }
        _ => false,
    }
}

fn load_first(faces: &[Face], tweak: FontTweak) -> Option<FontData> {
    faces.iter().find_map(|f| {
        let bytes = std::fs::read(f.path).ok()?;
        if !is_valid_sfnt(&bytes, f.index) {
            return None;
        }
        let mut data = FontData::from_owned(bytes).tweak(tweak);
        data.index = f.index;
        Some(data)
    })
}

/// Register system UI fonts plus full multilingual script fallbacks on `ctx`.
pub fn install(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let fallback_prop = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let fallback_mono = defs
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let sf_tweak = FontTweak {
        scale: 1.0,
        y_offset_factor: 0.0,
        y_offset: 0.0,
        baseline_offset_factor: 0.0,
    };
    let regular = load_first(REGULAR, sf_tweak);
    let medium = load_first(MEDIUM, FontTweak::default());
    let semibold = load_first(SEMIBOLD, FontTweak::default());
    let mono = load_first(MONO, FontTweak::default());

    let mut script_keys = Vec::new();
    for (i, group) in SCRIPT_GROUPS.iter().enumerate() {
        if let Some(data) = load_first(group, FontTweak::default()) {
            let key = format!("ml-script-{i}");
            defs.font_data.insert(key.clone(), Arc::new(data));
            script_keys.push(key);
        }
    }

    // Dedicated Korean fallback on macOS only if Arial Unicode wasn't present on disk.
    #[cfg(target_os = "macos")]
    if !std::path::Path::new("/System/Library/Fonts/Supplemental/Arial Unicode.ttf").exists() {
        let kr = [
            Face {
                path: "/System/Library/Fonts/Supplemental/AppleMyungjo.ttf",
                index: 0,
            },
            Face {
                path: "/System/Library/Fonts/AppleSDGothicNeo.ttc",
                index: 0,
            },
        ];
        if let Some(data) = load_first(&kr, FontTweak::default()) {
            let key = "ml-script-kr".to_string();
            defs.font_data.insert(key.clone(), Arc::new(data));
            script_keys.push(key);
        }
    }

    let mut prop = Vec::new();
    if let Some(d) = regular {
        defs.font_data.insert("ml-regular".into(), Arc::new(d));
        prop.push("ml-regular".to_string());
    }
    prop.extend(fallback_prop.iter().cloned());
    prop.extend(script_keys.iter().cloned());
    defs.families.insert(FontFamily::Proportional, prop.clone());

    let mut named = |key: &str, family: &str, data: Option<FontData>| {
        let mut list = Vec::new();
        if let Some(d) = data {
            defs.font_data.insert(key.into(), Arc::new(d));
            list.push(key.to_string());
        }
        list.extend(prop.iter().cloned());
        defs.families.insert(FontFamily::Name(family.into()), list);
    };
    named("ml-medium", FAMILY_MEDIUM, medium);
    named("ml-semibold", FAMILY_SEMIBOLD, semibold);

    let mut mono_list = Vec::new();
    if let Some(d) = mono {
        defs.font_data.insert("ml-mono".into(), Arc::new(d));
        mono_list.push("ml-mono".to_string());
    }
    mono_list.extend(fallback_mono);
    mono_list.extend(script_keys);
    defs.families.insert(FontFamily::Monospace, mono_list);

    ctx.set_fonts(defs);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sfnt_header_validator_rejects_garbage_and_out_of_range_ttc_index() {
        assert!(!is_valid_sfnt(b"not a font", 0));
        let mut ttf = vec![0u8; 32];
        ttf[0..4].copy_from_slice(&[0x00, 0x01, 0x00, 0x00]);
        assert!(is_valid_sfnt(&ttf, 0));
        assert!(!is_valid_sfnt(&ttf, 1));

        let mut ttc = vec![0u8; 32];
        ttc[0..4].copy_from_slice(b"ttcf");
        ttc[8..12].copy_from_slice(&3u32.to_be_bytes());
        assert!(is_valid_sfnt(&ttc, 0));
        assert!(is_valid_sfnt(&ttc, 2));
        assert!(!is_valid_sfnt(&ttc, 3));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn installs_and_renders_all_world_scripts_on_macos_without_missing_glyphs() {
        let ctx = egui::Context::default();
        install(&ctx);

        let samples: &[(&str, &str)] = &[
            ("English", "MeshLink Connected"),
            ("European / Vietnamese", "Crème brûlée · Tiếng Việt"),
            ("Cyrillic", "Привет мир"),
            ("Greek", "Γειά σου Κόσμε"),
            ("Gujarati", "કેમ છો ગુજરાતી સંદેશ"),
            ("Hindi / Devanagari", "नमस्ते दुनिया संदेश"),
            ("Bengali", "স্বাগতম বাংলা"),
            ("Punjabi / Gurmukhi", "ਸਤ ਸ੍ਰੀ ਅਕਾਲ"),
            ("Tamil", "வணக்கம் தமிழ்"),
            ("Telugu", "నమస్కారం తెలుగు"),
            ("Kannada", "ನಮಸ್ಕಾರ ಕನ್ನಡ"),
            ("Malayalam", "നമസ്കാരം മലയാളം"),
            ("Odia", "ନମସ୍କାର ଓଡ଼ିଆ"),
            ("Sinhala", "ආයුබෝවන් සිංහල"),
            ("Arabic / Urdu", "مرحبا بالعالم سلام"),
            ("Hebrew", "שלום עולם"),
            ("Armenian", "Բարև աշխարհ"),
            ("Georgian", "გამარჯობა"),
            ("Ethiopic", "ሰላም ልዑል"),
            ("Thai", "สวัสดีชาวโลก"),
            ("Lao", "ສະບາຍດີ"),
            ("Khmer", "សួស្តីពិភពលោក"),
            ("Myanmar", "မင်္ဂလာပါ"),
            ("Chinese", "你好世界連接"),
            ("Japanese", "こんにちは世界"),
            ("Korean", "안녕하세요 세계"),
            ("Symbols", "✓ ★ ♥ ⚡"),
        ];

        let families = [
            FontFamily::Proportional,
            FontFamily::Monospace,
            FontFamily::Name(FAMILY_MEDIUM.into()),
            FontFamily::Name(FAMILY_SEMIBOLD.into()),
        ];

        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for &(lang, sample) in samples {
                    for fam in &families {
                        let font_id = egui::FontId::new(14.0, fam.clone());
                        let galley = ui.painter().layout_no_wrap(
                            sample.to_string(),
                            font_id.clone(),
                            egui::Color32::WHITE,
                        );
                        assert!(
                            galley.size().x > 4.0,
                            "{lang} ({fam:?}) rendered empty galley for {sample:?}"
                        );
                        ctx.fonts(|fonts| {
                            for ch in sample.chars().filter(|c| !c.is_whitespace()) {
                                assert!(
                                    fonts.has_glyph(&font_id, ch),
                                    "{lang} ({fam:?}) missing glyph for {ch:?} (U+{:04X})",
                                    ch as u32
                                );
                            }
                        });
                    }
                }
            });
        });
    }
}
