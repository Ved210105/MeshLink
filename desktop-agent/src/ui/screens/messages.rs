//! Messages — the phone's SMS conversations, readable and answerable from the computer.
#![forbid(unsafe_code)]

use egui::{
    Align, Color32, CornerRadius, Frame, Id, Layout, Margin, Pos2, Rect, Sense, Stroke, Vec2,
};
use meshlink_proto::msg::{SmsSendCommand, SmsThread};
use meshlink_proto::BStr;

use crate::state::{now_unix_ms, relative_time, AppState, PopupTab};
use crate::ui::dialer::format_phone_display;
use crate::ui::icons::{self, Icon};
use crate::ui::motion;
use crate::ui::theme::{font_regular, mix, radius, space, type_size, with_alpha, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

/// Conversation list width range; it takes ~30% of the page between these.
const LIST_MIN_W: f32 = 230.0;
const LIST_MAX_W: f32 = 380.0;
/// Below this height the page scrolls instead of squeezing the panes.
const PANE_MIN_H: f32 = 320.0;
/// Message bubbles never get wider than this, so long texts stay readable on wide windows.
const BUBBLE_MAX_W: f32 = 620.0;

pub fn render(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &mut AppState,
    next_req: &mut u32,
    actions: &mut Vec<UiAction>,
) {
    let phone = state
        .preferred_phone()
        .map(|p| (p.device_id, p.name.clone()));
    let inbox_count = state.sms_inbox.threads.len();
    let subtitle = match &phone {
        Some((_, name)) if inbox_count > 0 => format!(
            "{inbox_count}{} conversations from {name}",
            if state.sms_inbox.threads_more {
                "+"
            } else {
                ""
            }
        ),
        Some((_, name)) => format!("Text messages on {name}"),
        None => "Connect your Android phone to read and send texts".to_string(),
    };
    w::page_header(ui, pal, "Messages", &subtitle, |ui| {
        if phone.is_some() {
            if w::Btn::primary("New Message")
                .icon(Icon::Plus)
                .show(ui, pal)
                .clicked()
            {
                state.sms_inbox.compose_to = Some(String::new());
                state.sms_inbox.selected = None;
            }
            if w::icon_button(ui, pal, Icon::Refresh, "Reload conversations").clicked() {
                actions.push(UiAction::LoadSmsThreads { refresh: true });
            }
        }
    });

    sms_alert(ui, pal, state, next_req, actions);

    let Some((phone_id, phone_name)) = phone else {
        w::card(ui, pal, |ui| {
            w::empty_state(
                ui,
                pal,
                Icon::Message,
                "No phone connected",
                "Your messages stay on your phone. Connect it on the same Wi-Fi and they appear here, end-to-end encrypted.",
                |ui| {
                    if w::Btn::new("Open Devices").show(ui, pal).clicked() {
                        actions.push(UiAction::Navigate(PopupTab::Devices));
                    }
                },
            );
        });
        return;
    };

    // First visit while the window is open: fetch the conversation list.
    if !state.sms_inbox.requested {
        actions.push(UiAction::LoadSmsThreads { refresh: false });
    }

    let inbox = &state.sms_inbox;
    let nothing_loaded = inbox.requested && !inbox.loading_threads && inbox.threads.is_empty();
    if nothing_loaded && inbox.compose_to.is_none() {
        w::card(ui, pal, |ui| {
            w::empty_state(
                ui,
                pal,
                Icon::Message,
                "No conversations to show",
                &format!(
                    "{phone_name} didn't share any messages. Install the MeshLink Full build on your phone and allow SMS access in MeshLink › Settings › Permissions, then reload."
                ),
                |ui| {
                    if w::Btn::new("Reload").icon(Icon::Refresh).show(ui, pal).clicked() {
                        actions.push(UiAction::LoadSmsThreads { refresh: true });
                    }
                },
            );
        });
        session_history(ui, pal, state);
        return;
    }

    // Fill the window: both panes run down to the bottom margin at any window height (the page
    // only scrolls when the window is shorter than the minimum), and the list grows with width.
    let pane_h = ui.available_height().max(PANE_MIN_H);
    let total_w = ui.available_width();
    let list_w = (total_w * 0.3).clamp(LIST_MIN_W, LIST_MAX_W);
    // Fixed, clipped rectangles: pane content can never push the other pane around.
    let (row, _) = ui.allocate_exact_size(Vec2::new(total_w, pane_h), Sense::hover());
    let list_rect = Rect::from_min_size(row.min, Vec2::new(list_w, pane_h));
    let conv_rect =
        Rect::from_min_max(Pos2::new(list_rect.right() + space::MD, row.top()), row.max);
    let mut list_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(list_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    list_ui.set_clip_rect(list_rect.expand(8.0).intersect(ui.clip_rect()));
    thread_list(&mut list_ui, pal, state, pane_h, actions);
    let mut conv_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(conv_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    conv_ui.set_clip_rect(conv_rect.expand(8.0).intersect(ui.clip_rect()));
    conversation(
        &mut conv_ui,
        pal,
        state,
        phone_id,
        &phone_name,
        pane_h,
        next_req,
        actions,
    );
}

fn pane_frame(pal: &Palette) -> Frame {
    Frame::new()
        .fill(pal.surface)
        .corner_radius(CornerRadius::same(radius::MD))
        .stroke(Stroke::new(
            1.0_f32,
            if pal.is_dark {
                with_alpha(Color32::WHITE, 14)
            } else {
                with_alpha(Color32::BLACK, 12)
            },
        ))
        .shadow(pal.shadow_sm())
}

fn thread_title(t: &SmsThread) -> String {
    if let Some(n) = t.contact_name.as_ref().filter(|n| !n.as_str().is_empty()) {
        return n.as_str().to_owned();
    }
    let addrs: Vec<String> = t
        .addresses
        .iter()
        .map(|a| format_phone_display(a.as_str()))
        .collect();
    if addrs.is_empty() {
        "Unknown".to_string()
    } else {
        addrs.join(", ")
    }
}

fn thread_list(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &mut AppState,
    pane_h: f32,
    actions: &mut Vec<UiAction>,
) {
    let now = now_unix_ms();
    pane_frame(pal)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(pane_h - 16.0);
            let fw = ui.available_width();
            w::search_field(ui, pal, &mut state.sms_inbox.search, "Search messages", fw);
            ui.add_space(space::SM);
            let q = state.sms_inbox.search.trim().to_lowercase();
            let inbox = &state.sms_inbox;
            let mut open: Option<u64> = None;
            egui::ScrollArea::vertical()
                .id_salt("sms_threads")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if inbox.threads.is_empty() && inbox.loading_threads {
                        ui.add_space(space::XL);
                        ui.vertical_centered(|ui| {
                            ui.add(egui::Spinner::new().size(18.0).color(pal.text_secondary));
                            ui.label(w::secondary("Loading conversations…", pal));
                        });
                    }
                    let mut shown = 0;
                    for t in &inbox.threads {
                        let title = thread_title(t);
                        if !q.is_empty()
                            && !title.to_lowercase().contains(&q)
                            && !t.snippet.as_str().to_lowercase().contains(&q)
                            && !t.addresses.iter().any(|a| a.as_str().contains(&q))
                        {
                            continue;
                        }
                        shown += 1;
                        let selected = inbox.selected == Some(t.thread_id);
                        let id = Id::new(("sms_thread", t.thread_id));
                        let resp = thread_row(ui, pal, id, t, &title, selected, now);
                        if resp.clicked() {
                            open = Some(t.thread_id);
                        }
                    }
                    if shown == 0 && !inbox.threads.is_empty() {
                        ui.add_space(space::LG);
                        ui.vertical_centered(|ui| ui.label(w::secondary("No matches", pal)));
                    }
                    if inbox.loading_threads && !inbox.threads.is_empty() {
                        ui.add_space(space::SM);
                        ui.vertical_centered(|ui| {
                            ui.add(egui::Spinner::new().size(14.0).color(pal.text_tertiary));
                        });
                    }
                });
            if let Some(id) = open {
                actions.push(UiAction::OpenSmsThread(id));
            }
        });
}

fn thread_row(
    ui: &mut egui::Ui,
    pal: &Palette,
    id: Id,
    t: &SmsThread,
    title: &str,
    selected: bool,
    now: u64,
) -> egui::Response {
    let h = 58.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    let hov = motion::spring_bool(ui.ctx(), id.with("h"), resp.hovered(), motion::SNAPPY);
    let sel = motion::spring_bool(ui.ctx(), id.with("s"), selected, motion::SMOOTH);
    let p = ui.painter();
    let bg = mix(
        with_alpha(pal.fill_hover, (f32::from(pal.fill_hover.a()) * hov) as u8),
        pal.accent,
        sel,
    );
    if hov > 0.01 || sel > 0.01 {
        p.rect_filled(rect, CornerRadius::same(radius::SM), bg);
    }
    let on_sel = |c: Color32| mix(c, Color32::WHITE, sel);
    // Avatar.
    let av = Rect::from_center_size(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        Vec2::splat(38.0),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(av));
    w::monogram(&mut child, pal, title, 38.0, false);
    let x = av.right() + 10.0;
    let right = rect.right() - 10.0;
    let p = ui.painter();
    let time = relative_time(t.last_unix_ms, now);
    let time_g = p.layout_no_wrap(
        time,
        font_regular(type_size::CAPTION),
        on_sel(pal.text_tertiary),
    );
    let time_w = time_g.size().x;
    p.galley(
        Pos2::new(right - time_w, rect.top() + 11.0),
        time_g,
        Color32::PLACEHOLDER,
    );
    let unread = t.unread > 0 && !selected;
    let name_font = if unread {
        crate::ui::theme::font_semibold(type_size::BODY)
    } else {
        crate::ui::theme::font_medium(type_size::BODY)
    };
    let name_w = (right - time_w - 8.0 - x).max(40.0);
    let name_g = p.layout(title.to_owned(), name_font, on_sel(pal.text), f32::INFINITY);
    let name_g = truncate_galley(p, title, name_g, name_w, unread, on_sel(pal.text));
    p.galley(Pos2::new(x, rect.top() + 9.0), name_g, Color32::PLACEHOLDER);
    let snippet: String = t
        .snippet
        .as_str()
        .chars()
        .take(120)
        .collect::<String>()
        .replace('\n', " ");
    let snip_w = (right - x - if unread { 16.0 } else { 0.0 }).max(40.0);
    let mut job = egui::text::LayoutJob::single_section(
        snippet,
        egui::TextFormat::simple(
            font_regular(type_size::CALLOUT),
            on_sel(if unread { pal.text } else { pal.text_secondary }),
        ),
    );
    job.wrap.max_width = snip_w;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let snip_g = p.layout_job(job);
    p.galley(
        Pos2::new(x, rect.top() + 31.0),
        snip_g,
        Color32::PLACEHOLDER,
    );
    if unread {
        p.circle_filled(Pos2::new(right - 4.0, rect.top() + 38.0), 4.5, pal.accent);
    }
    resp
}

fn truncate_galley(
    p: &egui::Painter,
    text: &str,
    g: std::sync::Arc<egui::Galley>,
    max_w: f32,
    bold: bool,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    if g.size().x <= max_w {
        return g;
    }
    let font = if bold {
        crate::ui::theme::font_semibold(type_size::BODY)
    } else {
        crate::ui::theme::font_medium(type_size::BODY)
    };
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat::simple(font, color),
    );
    job.wrap.max_width = max_w;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    p.layout_job(job)
}

#[allow(clippy::too_many_arguments)]
fn conversation(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &mut AppState,
    phone_id: meshlink_proto::DeviceId,
    phone_name: &str,
    pane_h: f32,
    next_req: &mut u32,
    actions: &mut Vec<UiAction>,
) {
    let now = now_unix_ms();
    pane_frame(pal).inner_margin(Margin::ZERO).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_height(pane_h);

        // ---- New conversation ----------------------------------------------------------
        if state.sms_inbox.compose_to.is_some() {
            new_message(ui, pal, state, phone_id, phone_name, next_req, actions);
            return;
        }

        let Some(thread_id) = state.sms_inbox.selected else {
            ui.add_space(pane_h * 0.28);
            w::empty_state(
                ui,
                pal,
                Icon::Message,
                "Select a conversation",
                "Pick a conversation on the left to read it and reply from this computer.",
                |_| {},
            );
            return;
        };
        let Some(thread) = state
            .sms_inbox
            .threads
            .iter()
            .find(|t| t.thread_id == thread_id)
            .cloned()
        else {
            return;
        };
        let title = thread_title(&thread);
        let group = thread.addresses.len() > 1;

        // Header.
        Frame::new()
            .inner_margin(Margin::symmetric(16, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    w::monogram(ui, pal, &title, 34.0, false);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        w::label_trunc(ui, w::headline(&title, pal));
                        let sub = if thread.contact_name.is_some() {
                            thread
                                .addresses
                                .iter()
                                .map(|a| format_phone_display(a.as_str()))
                                .collect::<Vec<_>>()
                                .join(", ")
                        } else if group {
                            format!("{} people", thread.addresses.len())
                        } else {
                            "Text message".to_string()
                        };
                        w::label_trunc(ui, w::caption(sub, pal));
                    });
                    if !group {
                        if let Some(addr) = thread.addresses.first() {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if w::icon_button_sized(
                                    ui,
                                    pal,
                                    Icon::Phone,
                                    "Call",
                                    30.0,
                                    pal.green,
                                )
                                .clicked()
                                {
                                    state.dial_input = addr.as_str().to_owned();
                                    actions.push(UiAction::DialNumber(addr.as_str().to_owned()));
                                }
                            });
                        }
                    }
                });
            });
        w::row_separator(ui, pal, 0.0);

        // Bubbles.
        let composer_h = if group { 44.0 } else { 58.0 };
        let list_h = (ui.available_height() - composer_h).max(120.0);
        let inbox = &state.sms_inbox;
        let mut load_older = false;
        egui::ScrollArea::vertical()
            .id_salt(("sms_msgs", thread_id))
            .max_height(list_h)
            .min_scrolled_height(list_h)
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 3.0;
                        if inbox.messages_more {
                            ui.vertical_centered(|ui| {
                                if inbox.loading_older {
                                    ui.add(
                                        egui::Spinner::new().size(14.0).color(pal.text_tertiary),
                                    );
                                } else if w::Btn::new("Load Earlier Messages")
                                    .kind(w::Kind::Plain)
                                    .show(ui, pal)
                                    .clicked()
                                {
                                    load_older = true;
                                }
                            });
                            ui.add_space(space::SM);
                        }
                        if inbox.messages.is_empty() && inbox.loading_messages {
                            ui.add_space(space::XXL);
                            ui.vertical_centered(|ui| {
                                ui.add(egui::Spinner::new().size(18.0).color(pal.text_secondary));
                            });
                        }
                        let mut last_ts: u64 = 0;
                        let mut last_out: Option<bool> = None;
                        for m in &inbox.messages {
                            if last_ts == 0
                                || m.when_unix_ms.saturating_sub(last_ts) > 60 * 60 * 1000
                            {
                                ui.add_space(space::SM);
                                ui.vertical_centered(|ui| {
                                    ui.label(w::caption(relative_time(m.when_unix_ms, now), pal));
                                });
                                ui.add_space(2.0);
                                last_out = None;
                            }
                            if last_out.is_some_and(|o| o != m.outgoing) {
                                ui.add_space(6.0);
                            }
                            bubble(ui, pal, m.body.as_str(), m.outgoing, m.id == 0);
                            last_ts = m.when_unix_ms;
                            last_out = Some(m.outgoing);
                        }
                    });
            });
        if load_older {
            actions.push(UiAction::LoadOlderSms);
        }

        // Composer.
        w::row_separator(ui, pal, 0.0);
        Frame::new()
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if group {
                    ui.label(w::caption(
                        "Group conversation — read it here and reply from your phone.",
                        pal,
                    ));
                    return;
                }
                let Some(addr) = thread.addresses.first().cloned() else {
                    return;
                };
                ui.horizontal(|ui| {
                    let fw = (ui.available_width() - 40.0).max(120.0);
                    let resp = w::text_field(
                        ui,
                        pal,
                        &mut state.sms_inbox.draft,
                        &format!("Text via {phone_name}"),
                        fw,
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let can = !state.sms_inbox.draft.trim().is_empty();
                    if (w::Btn::primary("")
                        .icon(Icon::Send)
                        .enabled(can)
                        .tooltip("Send")
                        .show(ui, pal)
                        .clicked()
                        || enter)
                        && can
                    {
                        let req_id = *next_req;
                        *next_req = next_req.wrapping_add(1);
                        actions.push(UiAction::SendSms {
                            to: phone_id,
                            cmd: SmsSendCommand {
                                request_id: req_id,
                                thread_id: Some(thread_id),
                                address: addr,
                                body: BStr::truncated(state.sms_inbox.draft.trim()),
                                sim_slot: None,
                            },
                        });
                        state.sms_inbox.draft.clear();
                        resp.request_focus();
                    }
                });
            });
    });
}

/// iMessage-style bubble: outgoing on the right in accent, incoming on the left in fill.
fn bubble(ui: &mut egui::Ui, pal: &Palette, text: &str, outgoing: bool, pending: bool) {
    let max_w = (ui.available_width() * 0.72).clamp(160.0, BUBBLE_MAX_W);
    let (fill, fg) = if outgoing {
        (pal.accent, Color32::WHITE)
    } else if pal.is_dark {
        (crate::ui::theme::rgba(255, 255, 255, 34), pal.text)
    } else {
        (Color32::from_rgb(233, 233, 235), pal.text)
    };
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat::simple(font_regular(type_size::BODY + 0.5), fg),
    );
    job.wrap.max_width = max_w - 24.0;
    let galley = ui.painter().layout_job(job);
    let size = galley.size() + Vec2::new(24.0, 14.0);
    let layout = if outgoing {
        Layout::right_to_left(Align::Min)
    } else {
        Layout::left_to_right(Align::Min)
    };
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), size.y), layout, |ui| {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let p = ui.painter();
        p.rect_filled(
            rect,
            CornerRadius::same(16),
            if pending {
                fill.gamma_multiply(0.7)
            } else {
                fill
            },
        );
        p.galley(rect.min + Vec2::new(12.0, 7.0), galley, fg);
        resp.context_menu(|ui| {
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(text.to_owned());
                ui.close_menu();
            }
        });
    });
}

fn new_message(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &mut AppState,
    phone_id: meshlink_proto::DeviceId,
    phone_name: &str,
    next_req: &mut u32,
    actions: &mut Vec<UiAction>,
) {
    Frame::new().inner_margin(Margin::same(18)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(w::headline("New Message", pal));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::icon_button(ui, pal, Icon::Close, "Cancel").clicked() {
                    state.sms_inbox.compose_to = None;
                }
            });
        });
        ui.add_space(space::MD);
        let fw = ui.available_width();
        let to = state.sms_inbox.compose_to.get_or_insert_with(String::new);
        ui.label(w::caption("To", pal));
        w::text_field(ui, pal, to, "Phone number or contact", fw);
        // Contact suggestions.
        let q = to.trim().to_lowercase();
        let mut pick: Option<String> = None;
        if q.len() >= 2 {
            let digits: String = q.chars().filter(|c| c.is_ascii_digit()).collect();
            let matches: Vec<(String, String)> = state
                .contacts
                .iter()
                .filter(|c| {
                    c.name.as_str().to_lowercase().contains(&q)
                        || (!digits.is_empty()
                            && c.number
                                .as_str()
                                .chars()
                                .filter(|x| x.is_ascii_digit())
                                .collect::<String>()
                                .contains(&digits))
                })
                .take(5)
                .map(|c| (c.name.as_str().to_owned(), c.number.as_str().to_owned()))
                .collect();
            for (name, num) in matches {
                let resp = w::list_row(ui, pal, Id::new(("sms_pick", &num)), |ui| {
                    ui.horizontal(|ui| {
                        w::monogram(ui, pal, &name, 26.0, false);
                        ui.label(w::body(&name, pal));
                        ui.label(w::caption(format_phone_display(&num), pal));
                    });
                });
                if resp.clicked() {
                    pick = Some(num);
                }
            }
        }
        if let Some(num) = pick {
            if let Some(tid) = state.sms_inbox.thread_for_number(&num) {
                actions.push(UiAction::OpenSmsThread(tid));
                return;
            }
            state.sms_inbox.compose_to = Some(num);
        }
        ui.add_space(space::MD);
        ui.label(w::caption("Message", pal));
        let to_now = state.sms_inbox.compose_to.clone().unwrap_or_default();
        ui.horizontal(|ui| {
            let fw = (ui.available_width() - 40.0).max(120.0);
            let resp = w::text_field(
                ui,
                pal,
                &mut state.sms_inbox.draft,
                &format!("Text via {phone_name}"),
                fw,
            );
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let can = to_now.chars().any(|c| c.is_ascii_digit())
                && !state.sms_inbox.draft.trim().is_empty();
            if (w::Btn::primary("")
                .icon(Icon::Send)
                .enabled(can)
                .tooltip("Send")
                .show(ui, pal)
                .clicked()
                || enter)
                && can
            {
                let req_id = *next_req;
                *next_req = next_req.wrapping_add(1);
                actions.push(UiAction::SendSms {
                    to: phone_id,
                    cmd: SmsSendCommand {
                        request_id: req_id,
                        thread_id: state.sms_inbox.thread_for_number(&to_now),
                        address: BStr::truncated(to_now.trim()),
                        body: BStr::truncated(state.sms_inbox.draft.trim()),
                        sim_slot: None,
                    },
                });
                state.sms_inbox.draft.clear();
                state.sms_inbox.compose_to = None;
                actions.push(UiAction::LoadSmsThreads { refresh: true });
            }
        });
        ui.add_space(space::SM);
        ui.horizontal(|ui| {
            icons::show(ui, Icon::Info, 12.0, pal.text_tertiary);
            ui.label(w::caption(
                "Sent as a regular text from your phone's SIM.",
                pal,
            ));
        });
    });
}

/// Jump to Messages for `number`: open its conversation if loaded, else start a new one.
pub(crate) fn text_number(state: &mut AppState, number: &str, actions: &mut Vec<UiAction>) {
    actions.push(UiAction::Navigate(PopupTab::Messages));
    if let Some(tid) = state.sms_inbox.thread_for_number(number) {
        actions.push(UiAction::OpenSmsThread(tid));
    } else {
        state.sms_inbox.selected = None;
        state.sms_inbox.compose_to = Some(number.to_owned());
    }
}

/// Incoming SMS alert with inline reply (shared with the Calls page).
pub(crate) fn sms_alert(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &mut AppState,
    next_req: &mut u32,
    actions: &mut Vec<UiAction>,
) {
    let Some(sms) = &mut state.active_sms else {
        return;
    };
    let who = sms
        .event
        .contact_name
        .as_ref()
        .map(|s| s.as_str().to_owned())
        .unwrap_or_else(|| sms.event.message.address.as_str().to_owned());
    let thread_id = sms.event.message.thread_id;
    w::appear(
        ui,
        Id::new(("sms_alert", thread_id, sms.event.message.id)),
        |ui| {
            w::card(ui, pal, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    w::monogram(ui, pal, &who, 36.0, false);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.horizontal(|ui| {
                            ui.label(w::strong(&who, pal));
                            ui.label(w::caption(format!("· via {}", sms.from_name), pal));
                        });
                        w::label_wrap(ui, w::body(sms.event.message.body.as_str(), pal));
                    });
                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        if w::icon_button(ui, pal, Icon::Close, "Dismiss").clicked() {
                            actions.push(UiAction::DismissSms);
                        }
                        if thread_id != 0
                            && w::Btn::new("Open")
                                .kind(w::Kind::Plain)
                                .show(ui, pal)
                                .clicked()
                        {
                            actions.push(UiAction::Navigate(PopupTab::Messages));
                            actions.push(UiAction::OpenSmsThread(thread_id));
                            actions.push(UiAction::DismissSms);
                        }
                    });
                });
                ui.add_space(space::SM);
                ui.horizontal(|ui| {
                    let fw = (ui.available_width() - 40.0).max(160.0);
                    let resp = w::text_field(ui, pal, &mut sms.reply_draft, "Reply…", fw);
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let can = !sms.reply_draft.trim().is_empty();
                    if (w::Btn::primary("")
                        .icon(Icon::Send)
                        .enabled(can)
                        .tooltip("Send")
                        .show(ui, pal)
                        .clicked()
                        || enter)
                        && can
                    {
                        let req_id = *next_req;
                        *next_req = next_req.wrapping_add(1);
                        actions.push(UiAction::SendSms {
                            to: sms.from,
                            cmd: SmsSendCommand {
                                request_id: req_id,
                                thread_id: Some(sms.event.message.thread_id),
                                address: sms.event.message.address.clone(),
                                body: BStr::truncated(sms.reply_draft.trim()),
                                sim_slot: None,
                            },
                        });
                        actions.push(UiAction::DismissSms);
                    }
                });
            });
        },
    );
    ui.add_space(space::MD);
}

/// Texts sent or received while MeshLink was running — shown when the phone can't share history.
fn session_history(ui: &mut egui::Ui, pal: &Palette, state: &AppState) {
    if state.sms_history.is_empty() {
        return;
    }
    let now = now_unix_ms();
    w::section(ui, pal, "This Session", |_| {});
    w::group(ui, pal, |ui| {
        for (i, msg) in state.sms_history.iter().enumerate() {
            if i > 0 {
                w::row_separator(ui, pal, 0.0);
            }
            let title = msg
                .contact_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&msg.address);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                icons::show(
                    ui,
                    if msg.outgoing {
                        Icon::ArrowUp
                    } else {
                        Icon::ArrowDown
                    },
                    12.0,
                    pal.text_tertiary,
                );
                ui.label(w::strong(title, pal));
                ui.label(w::caption(
                    format!(
                        "via {} · {}",
                        msg.device_name,
                        relative_time(msg.when_unix_ms, now)
                    ),
                    pal,
                ));
            });
            w::label_wrap(ui, w::body(&msg.body, pal).color(pal.text_secondary));
            ui.add_space(6.0);
        }
    });
}
