//! Contacts — synced from the phone, searchable, grouped alphabetically.
#![forbid(unsafe_code)]

use egui::{Align, Id, Layout};

use crate::state::{AppState, PopupTab};
use crate::ui::dialer::format_phone_display;
use crate::ui::icons::Icon;
use crate::ui::theme::{font_semibold, space, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

type ContactRow = (String, String, String);

pub fn render(ui: &mut egui::Ui, pal: &Palette, state: &mut AppState, actions: &mut Vec<UiAction>) {
    let phone_online = state.preferred_phone().is_some();
    let subtitle = if state.contacts.is_empty() {
        "Synced from your Android phone".to_string()
    } else {
        format!("{} contacts from your phone", state.contacts.len())
    };
    w::page_header(ui, pal, "Contacts", &subtitle, |ui| {
        if phone_online
            && w::Btn::new("Sync")
                .icon(Icon::Refresh)
                .show(ui, pal)
                .clicked()
        {
            actions.push(UiAction::SyncPhoneData);
        }
    });

    if state.contacts.is_empty() {
        w::card(ui, pal, |ui| {
            w::empty_state(
                ui,
                pal,
                Icon::Contacts,
                "No contacts yet",
                if phone_online {
                    "Sync to load your address book. MeshLink on your phone needs the Contacts permission."
                } else {
                    "Connect your Android phone on the same Wi-Fi to browse and call your contacts."
                },
                |ui| {
                    if phone_online && w::Btn::primary("Sync Contacts").show(ui, pal).clicked() {
                        actions.push(UiAction::SyncPhoneData);
                    }
                },
            );
        });
        return;
    }

    let fw = ui.available_width();
    w::search_field(
        ui,
        pal,
        &mut state.contact_search,
        "Search name, number or label",
        fw,
    );
    ui.add_space(space::MD);

    let q = state.contact_search.trim().to_lowercase();
    let mut rows: Vec<ContactRow> = state
        .contacts
        .iter()
        .filter(|c| {
            q.is_empty()
                || c.name.as_str().to_lowercase().contains(&q)
                || c.number.as_str().to_lowercase().contains(&q)
                || c.label
                    .as_ref()
                    .is_some_and(|l| l.as_str().to_lowercase().contains(&q))
        })
        .map(|c| {
            (
                c.name.as_str().to_owned(),
                c.number.as_str().to_owned(),
                c.label
                    .as_ref()
                    .map(|l| l.as_str().to_owned())
                    .unwrap_or_default(),
            )
        })
        .collect();
    rows.sort_by_key(|r| r.0.to_lowercase());

    if rows.is_empty() {
        w::card(ui, pal, |ui| {
            w::empty_state(
                ui,
                pal,
                Icon::Search,
                "No results",
                "Try a different name or number.",
                |_| {},
            );
        });
        return;
    }

    let mut letter: Option<char> = None;
    let mut open_group = false;
    let mut pending: Option<(String, bool)> = None;
    let mut group_rows: Vec<&ContactRow> = Vec::new();
    let mut groups: Vec<(char, Vec<&ContactRow>)> = Vec::new();
    for r in &rows {
        let l =
            r.0.chars()
                .next()
                .map(|c| c.to_ascii_uppercase())
                .filter(|c| c.is_ascii_alphabetic())
                .unwrap_or('#');
        if letter != Some(l) {
            if open_group {
                groups.push((letter.unwrap_or('#'), std::mem::take(&mut group_rows)));
            }
            letter = Some(l);
            open_group = true;
        }
        group_rows.push(r);
    }
    if open_group {
        groups.push((letter.unwrap_or('#'), group_rows));
    }

    for (l, items) in groups {
        ui.add_space(space::SM);
        ui.label(
            egui::RichText::new(l.to_string())
                .font(font_semibold(13.0))
                .color(pal.text_secondary),
        );
        ui.add_space(space::XS);
        w::group(ui, pal, |ui| {
            for (i, (name, num, label)) in items.iter().map(|r| (&r.0, &r.1, &r.2)).enumerate() {
                if i > 0 {
                    w::row_separator(ui, pal, 46.0);
                }
                ui.horizontal(|ui| {
                    ui.set_min_height(48.0);
                    ui.spacing_mut().item_spacing.x = 10.0;
                    w::monogram(ui, pal, name, 32.0, false);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        w::label_trunc(ui, w::body(name.as_str(), pal));
                        let sub = if label.is_empty() {
                            format_phone_display(num)
                        } else {
                            format!("{} · {label}", format_phone_display(num))
                        };
                        ui.label(w::caption(sub, pal));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if phone_online
                            && w::icon_button_sized(ui, pal, Icon::Phone, "Call", 28.0, pal.green)
                                .clicked()
                        {
                            pending = Some((num.clone(), true));
                        }
                        if w::icon_button(ui, pal, Icon::Message, "Text").clicked() {
                            pending = Some((num.clone(), false));
                        }
                    });
                });
            }
        });
    }
    let _ = Id::new("contacts");

    if let Some((num, call)) = pending {
        if call {
            state.dial_input = num.clone();
            actions.push(UiAction::DialNumber(num));
            actions.push(UiAction::Navigate(PopupTab::CallsMessages));
        } else {
            crate::ui::screens::messages::text_number(state, &num, actions);
        }
    }
}
