//! Activity — local, non-PII event history with category filter.
#![forbid(unsafe_code)]

use egui::{Align, Color32, Id, Layout};

use crate::state::{now_unix_ms, relative_time, ActivityCategory, AppState};
use crate::ui::icons::Icon;
use crate::ui::theme::{space, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

pub(crate) fn category_color(pal: &Palette, c: ActivityCategory) -> Color32 {
    match c {
        ActivityCategory::Mesh => pal.accent,
        ActivityCategory::Device => pal.indigo,
        ActivityCategory::Clipboard => pal.orange,
        ActivityCategory::Notification => pal.red,
        ActivityCategory::Call | ActivityCategory::Sms => pal.green,
        ActivityCategory::File => pal.accent,
        ActivityCategory::Screen => pal.teal,
        ActivityCategory::Hotspot => pal.green,
        ActivityCategory::Settings => pal.gray,
    }
}

fn category_icon(c: ActivityCategory) -> Icon {
    match c {
        ActivityCategory::Mesh => Icon::Network,
        ActivityCategory::Device => Icon::Devices,
        ActivityCategory::Clipboard => Icon::Clipboard,
        ActivityCategory::Notification => Icon::Bell,
        ActivityCategory::Call => Icon::Phone,
        ActivityCategory::Sms => Icon::Message,
        ActivityCategory::File => Icon::Files,
        ActivityCategory::Screen => Icon::Screen,
        ActivityCategory::Hotspot => Icon::Hotspot,
        ActivityCategory::Settings => Icon::Settings,
    }
}

pub fn render(ui: &mut egui::Ui, pal: &Palette, state: &AppState, actions: &mut Vec<UiAction>) {
    let now = now_unix_ms();
    w::page_header(
        ui,
        pal,
        "Activity",
        "Kept on this computer only. Phone numbers, codes and message text are never logged.",
        |ui| {
            if !state.activity.is_empty() && w::Btn::new("Clear").show(ui, pal).clicked() {
                actions.push(UiAction::ClearActivity);
            }
        },
    );

    if state.activity.is_empty() {
        w::card(ui, pal, |ui| {
            w::empty_state(
                ui,
                pal,
                Icon::Activity,
                "No activity yet",
                "Connections, clipboard syncs, transfers and calls will be listed here.",
                |_| {},
            );
        });
        return;
    }

    // Category filter (presentation state only).
    let mut cats: Vec<ActivityCategory> = Vec::new();
    for item in &state.activity {
        if !cats.contains(&item.category) {
            cats.push(item.category);
        }
    }
    let filter_key = Id::new("activity_filter");
    let mut sel: usize = ui.ctx().data(|d| d.get_temp(filter_key)).unwrap_or(0);
    if sel > cats.len() {
        sel = 0;
    }
    if cats.len() > 1 {
        let mut labels: Vec<&str> = vec!["All"];
        labels.extend(cats.iter().map(|c| c.label()));
        if let Some(i) = w::segmented(ui, pal, filter_key, &labels, sel) {
            sel = i;
            ui.ctx().data_mut(|d| d.insert_temp(filter_key, i));
        }
        ui.add_space(space::MD);
    }
    let filter = if sel == 0 {
        None
    } else {
        cats.get(sel - 1).copied()
    };

    w::group(ui, pal, |ui| {
        let mut first = true;
        for item in &state.activity {
            if filter.is_some_and(|f| f != item.category) {
                continue;
            }
            if !first {
                w::row_separator(ui, pal, 34.0);
            }
            first = false;
            w::appear(
                ui,
                Id::new(("act", item.timestamp_unix_ms, &item.summary)),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.set_min_height(40.0);
                        ui.spacing_mut().item_spacing.x = 10.0;
                        w::icon_well(
                            ui,
                            category_icon(item.category),
                            category_color(pal, item.category),
                            24.0,
                        );
                        w::label_trunc(ui, w::body(&item.summary, pal));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(w::caption(relative_time(item.timestamp_unix_ms, now), pal));
                        });
                    });
                },
            );
        }
    });
}
