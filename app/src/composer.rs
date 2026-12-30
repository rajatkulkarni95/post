//! Shared, uncluttered, hyper-powerful rich composer components for both Docked Reply and Compose:
//! - Native Rune rich text (`Bold`, `Italic`, `Underline`, `Strike`, `Code`, `Link`, lists, quotes, code blocks)
//! - Expandable quiet formatting strip (`Aa`) + keyboard shortcuts always active (`Ctrl+B/I/U/E/L`)
//! - Compact inline Link editor bar
//! - Drag-and-drop + native file-picker attachments with removable chips
//! - Live Blitz HTML rendering preview (`Eye` / `Ctrl+Shift+P`)

use crate::ico;
use crate::state::{ComposerDraft, State};
use crate::theme::{Th, fmt_bytes, icon, mono, sans, serif, serif_i};
use rune::{
    Block, Color, El, FileDialogOptions, Key, Mark, RichStyle, ScrollSpec, col, el, row, text,
    text_input,
};

pub fn rich_style(th: Th, aink: Color) -> RichStyle {
    RichStyle {
        code_fg: Some(th.ink),
        code_bg: th.ink.alpha(if th.dark { 0.12 } else { 0.07 }),
        code_block_bg: th.ink.alpha(if th.dark { 0.09 } else { 0.05 }),
        link: aink,
        quote_bar: aink.alpha(0.55),
        marker: Some(th.ink3),
    }
}

fn draft_mut(st: &mut State, is_reply: bool) -> &mut ComposerDraft {
    if is_reply {
        &mut st.reply_draft
    } else {
        &mut st.compose_draft
    }
}

/// Quiet expandable formatting bar (only shown when `draft.show_format` is toggled on).
pub fn format_strip(draft: &ComposerDraft, is_reply: bool, th: Th, aink: Color) -> El {
    let body_key = if is_reply { "reply-input" } else { "compose-body" };
    let cur_block = draft.body.active_block();

    let fmt_btn = |label: &'static str, active: bool, bold: bool, italic: bool, is_mono: bool| {
        let font = if is_mono {
            mono(11.0, 500.0, 14.0)
        } else if italic {
            serif_i(13.0, 500.0, 16.0)
        } else {
            sans(12.0, if bold || active { 700.0 } else { 500.0 }, 15.0)
        };
        row()
            .h(24.0)
            .min_w(26.0)
            .px(7.0)
            .radius(6.0)
            .items_center()
            .justify_center()
            .fill(if active {
                aink.alpha(if th.dark { 0.24 } else { 0.14 })
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(th.wash)
            .child(text(label).font(font).color(if active { aink } else { th.ink2 }))
    };

    let mark_btn = |label: &'static str, mark: Mark, bold: bool, italic: bool, is_mono: bool| {
        let active = draft.body.has_mark(&mark);
        fmt_btn(label, active, bold, italic, is_mono).on_press_tx(move |st: &mut State, tx| {
            draft_mut(st, is_reply).body.toggle_mark(mark.clone());
            tx.focus(body_key, false);
        })
    };

    let block_btn = |label: &'static str, block: Block, is_mono: bool| {
        let active = cur_block.same_kind(block);
        fmt_btn(label, active, false, false, is_mono).on_press_tx(move |st: &mut State, tx| {
            draft_mut(st, is_reply).body.toggle_block(block);
            tx.focus(body_key, false);
        })
    };

    row()
        .h(32.0)
        .px(12.0)
        .gap(3.0)
        .items_center()
        .border_sides([1.0, 0.0, 0.0, 0.0], th.line)
        .child(mark_btn("B", Mark::Bold, true, false, false))
        .child(mark_btn("I", Mark::Italic, false, true, false))
        .child(mark_btn("U", Mark::Underline, false, false, false))
        .child(mark_btn("S", Mark::Strike, false, false, false))
        .child(mark_btn("</>", Mark::Code, false, false, true))
        .child(el().w(1.0).h(14.0).mx(4.0).fill(th.line))
        .child(block_btn("• List", Block::Bullet(0), false))
        .child(block_btn("1. List", Block::Numbered(0), false))
        .child(block_btn("Quote", Block::Quote, false))
        .child(block_btn("Code", Block::Code, true))
        .child(el().grow(1.0))
        .child(
            text(format!("{} B bold · I italic · U underline · E code · L link", crate::keys::mod_word()))
                .font(sans(11.0, 400.0, 14.0))
                .color(th.ink3),
        )
}

/// Compact inline Link editor bar (toggled by `Link` button or `Ctrl+L`).
pub fn link_bar(draft: &ComposerDraft, is_reply: bool, th: Th, aink: Color) -> El {
    let url_key = if is_reply { "reply-link-url" } else { "compose-link-url" };
    let lbl_key = if is_reply { "reply-link-lbl" } else { "compose-link-lbl" };
    let body_key = if is_reply { "reply-input" } else { "compose-body" };
    let (a, b) = draft.body.range();
    let has_selection = a != b;
    let has_active_link = draft.body.active_link().is_some();

    let mut bar = row()
        .h(36.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .fill(th.ink.alpha(if th.dark { 0.05 } else { 0.03 }))
        .border_sides([1.0, 0.0, 0.0, 0.0], th.line)
        .child(icon(ico!("link"), 14.0, aink))
        .child(
            text_input(&draft.link_url, sans(12.5, 400.0, 16.0))
                .key(url_key)
                .placeholder("https://example.com", th.ink3)
                .color(th.ink)
                .grow(1.0)
                .on_edit(move |st: &mut State| &mut draft_mut(st, is_reply).link_url)
                .on_input_key(move |st: &mut State, ev, tx| match ev.key {
                    Key::Escape => {
                        draft_mut(st, is_reply).link_open = false;
                        tx.focus(body_key, false);
                        true
                    }
                    Key::Enter => {
                        draft_mut(st, is_reply).apply_link();
                        tx.focus(body_key, false);
                        true
                    }
                    Key::Tab if !has_selection => {
                        tx.focus(lbl_key, false);
                        true
                    }
                    _ => false,
                }),
        );

    if !has_selection {
        bar = bar
            .child(el().w(1.0).h(14.0).fill(th.line))
            .child(
                text_input(&draft.link_label, sans(12.5, 400.0, 16.0))
                    .key(lbl_key)
                    .placeholder("Link text (optional)", th.ink3)
                    .color(th.ink)
                    .w(150.0)
                    .on_edit(move |st: &mut State| &mut draft_mut(st, is_reply).link_label)
                    .on_input_key(move |st: &mut State, ev, tx| match ev.key {
                        Key::Escape => {
                            draft_mut(st, is_reply).link_open = false;
                            tx.focus(body_key, false);
                            true
                        }
                        Key::Enter => {
                            draft_mut(st, is_reply).apply_link();
                            tx.focus(body_key, false);
                            true
                        }
                        _ => false,
                    }),
            );
    }

    if has_active_link {
        bar = bar.child(
            row()
                .h(24.0)
                .px(8.0)
                .radius(6.0)
                .items_center()
                .hover_fill(th.wash)
                .on_press_tx(move |st: &mut State, tx| {
                    let d = draft_mut(st, is_reply);
                    d.body.set_link(None);
                    d.link_open = false;
                    tx.focus(body_key, false);
                })
                .child(text("Remove").font(sans(11.5, 500.0, 14.0)).color(th.ink3)),
        );
    }

    bar.child(
        row()
            .h(24.0)
            .px(10.0)
            .radius(6.0)
            .items_center()
            .fill(aink)
            .on_press_tx(move |st: &mut State, tx| {
                draft_mut(st, is_reply).apply_link();
                tx.focus(body_key, false);
            })
            .child(text("Apply").font(sans(11.5, 600.0, 14.0)).color(if th.dark { th.sheet } else { Color::WHITE })),
    )
    .child(
        row()
            .size(22.0, 22.0)
            .radius(5.0)
            .items_center()
            .justify_center()
            .hover_fill(th.wash)
            .on_press_tx(move |st: &mut State, tx| {
                draft_mut(st, is_reply).link_open = false;
                tx.focus(body_key, false);
            })
            .child(icon(ico!("x"), 11.0, th.ink3)),
    )
}

/// Removable attachment chip row (hidden completely when there are no attachments).
/// The sending account's signature, set under the text box as its own block: what will go out
/// under your words, visible before it does. Press it (or Ctrl Shift S) to leave it off this
/// one message; it stays on show, struck quiet, so it can be put back.
pub fn signature_block(s: &State, is_reply: bool, th: Th) -> Option<El> {
    let sig = s.signature_on_offer(is_reply)?;
    let off = if is_reply { s.reply_draft.sig_off } else { s.compose_draft.sig_off };
    let px = if is_reply { 14.0 } else { 16.0 };
    let mut block = col()
        .px(px)
        .pb(10.0)
        .gap(3.0)
        .on_press(move |st: &mut State| {
            let d = draft_mut(st, is_reply);
            d.sig_off = !d.sig_off;
        })
        .child(el().w(22.0).h(1.0).fill(th.ink.alpha(0.3)));
    if !off {
        block = block.child(text(sig).font(serif(14.5, 400.0, 21.0)).color(th.ink2).wrap().max_lines(5));
    }
    Some(
        block.child(
            row()
                .gap(6.0)
                .items_center()
                .child(
                    text(if off { "signature left off this message" } else { "signature" })
                        .font(crate::theme::serif_i(12.5, 400.0, 16.0))
                        .color(th.ink3),
                )
                .child(crate::theme::keycap("Ctrl Shift S", th)),
        ),
    )
}

pub fn attachment_strip(draft: &ComposerDraft, is_reply: bool, th: Th) -> Option<El> {
    if draft.attachments.is_empty() {
        return None;
    }
    let mut chips = row().gap(6.0).px(12.0).py(7.0).items_center().wrap();
    for (idx, att) in draft.attachments.iter().enumerate() {
        let name = if att.filename.chars().count() > 26 {
            format!("{}…", att.filename.chars().take(25).collect::<String>())
        } else {
            att.filename.clone()
        };
        let sz = fmt_bytes(att.size_bytes as i64);
        chips = chips.child(
            row()
                .h(26.0)
                .pl(8.0)
                .pr(5.0)
                .gap(6.0)
                .radius(7.0)
                .items_center()
                .fill(th.ink.alpha(if th.dark { 0.08 } else { 0.045 }))
                .border(1.0, th.edge)
                .child(icon(ico!("file-text"), 13.0, th.ink2))
                .child(text(name).font(sans(12.0, 500.0, 15.0)).color(th.ink))
                .child(text(sz).font(mono(10.5, 400.0, 14.0)).color(th.ink3))
                .child(
                    row()
                        .size(18.0, 18.0)
                        .radius(4.0)
                        .items_center()
                        .justify_center()
                        .hover_fill(th.wash)
                        .on_press(move |st: &mut State| {
                            let d = draft_mut(st, is_reply);
                            if idx < d.attachments.len() {
                                d.attachments.remove(idx);
                            }
                        })
                        .child(icon(ico!("x"), 10.0, th.ink3)),
                ),
        );
    }

    Some(
        col()
            .w_full()
            .border_sides([1.0, 0.0, 0.0, 0.0], th.line)
            .child(chips),
    )
}

/// Live Blitz HTML preview pane shown inside the composer when Preview is toggled on.
pub fn preview_pane(draft: &ComposerDraft, is_reply: bool, box_w: f32, max_h: f32, th: Th) -> El {
    let inner_w = (box_w - 36.0).max(280.0);
    let body = if let Some(p) = &draft.preview_plate {
        let draw_w = inner_w;
        let draw_h = (p.logical_h * (draw_w / p.logical_w.max(1.0))).max(64.0);
        col()
            .w_full()
            .fill(p.bg)
            .radius(8.0)
            .border(1.0, th.edge)
            .child(el().size(draw_w, draw_h).pixels(&p.pixels))
            .scroll(ScrollSpec::default())
            .max_h(max_h)
    } else {
        row()
            .w_full()
            .h(100.0)
            .items_center()
            .justify_center()
            .child(text("Rendering HTML preview…").font(serif_i(14.5, 400.0, 18.0)).color(th.ink3))
    };

    col()
        .w_full()
        .px(12.0)
        .pt(8.0)
        .pb(8.0)
        .gap(6.0)
        .child(
            row()
                .items_center()
                .justify_between()
                .child(
                    text("Rendered HTML preview")
                        .font(sans(11.5, 500.0, 14.0))
                        .color(th.ink3),
                )
                .child(
                    row()
                        .h(22.0)
                        .px(8.0)
                        .radius(6.0)
                        .items_center()
                        .hover_fill(th.wash)
                        .on_press_tx(move |st: &mut State, tx| {
                            draft_mut(st, is_reply).preview_open = false;
                            tx.focus_when_shown(if is_reply { "reply-input" } else { "compose-body" }, false);
                        })
                        .child(text("Back to edit").font(sans(11.5, 500.0, 14.0)).color(th.ink2)),
                ),
        )
        .child(body)
}

/// Compute clean local-time Schedule Send presets: (label, subtitle, unix_ts).
pub fn schedule_presets() -> Vec<(&'static str, String, i64)> {
    use chrono::{Datelike, Duration, Local, NaiveTime, TimeZone, Weekday};
    let now = Local::now();
    let mut out = Vec::new();

    // 1. Later today (+3 hours, rounded to next 15 min)
    let later = now + Duration::hours(3);
    out.push((
        "Later today",
        later.format("%a, %-I:%M %p").to_string(),
        later.timestamp(),
    ));

    // 2. Tomorrow morning (9:00 AM)
    let tmrw_date = (now + Duration::days(1)).date_naive();
    if let Some(dt) = Local
        .from_local_datetime(&tmrw_date.and_time(NaiveTime::from_hms_opt(9, 0, 0).unwrap()))
        .earliest()
    {
        out.push((
            "Tomorrow morning",
            dt.format("%a, %b %-d · 9:00 AM").to_string(),
            dt.timestamp(),
        ));
    }

    // 3. Monday morning (next Monday 9:00 AM)
    let days_to_mon = match now.weekday() {
        Weekday::Mon => 7,
        Weekday::Tue => 6,
        Weekday::Wed => 5,
        Weekday::Thu => 4,
        Weekday::Fri => 3,
        Weekday::Sat => 2,
        Weekday::Sun => 1,
    };
    let mon_date = (now + Duration::days(days_to_mon)).date_naive();
    if let Some(dt) = Local
        .from_local_datetime(&mon_date.and_time(NaiveTime::from_hms_opt(9, 0, 0).unwrap()))
        .earliest()
    {
        out.push((
            "Monday morning",
            dt.format("%a, %b %-d · 9:00 AM").to_string(),
            dt.timestamp(),
        ));
    }

    out
}

/// Parse natural custom schedule strings like `"in 2h"`, `"in 45m"`, `"tomorrow 14:30"`,
/// `"17:00"`, or `"2026-12-01 09:00"`.
pub fn parse_custom_schedule(raw: &str) -> Option<i64> {
    use chrono::{Duration, Local, NaiveDateTime, NaiveTime, TimeZone};
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    let now = Local::now();
    if let Some(rest) = s.strip_prefix("in ") {
        let rest = rest.trim();
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let n: i64 = digits.parse().ok()?;
        let unit = rest[digits.len()..].trim();
        let dur = if unit.starts_with('m') {
            Duration::minutes(n)
        } else if unit.starts_with('h') {
            Duration::hours(n)
        } else if unit.starts_with('d') {
            Duration::days(n)
        } else {
            return None;
        };
        return Some((now + dur).timestamp());
    }
    if let Some(rest) = s.strip_prefix("tomorrow") {
        let t_str = rest.trim();
        let time = if t_str.is_empty() {
            NaiveTime::from_hms_opt(9, 0, 0)?
        } else {
            parse_hm(t_str)?
        };
        let d = (now + Duration::days(1)).date_naive();
        return Local.from_local_datetime(&d.and_time(time)).earliest().map(|dt| dt.timestamp());
    }
    if let Some(time) = parse_hm(&s) {
        let mut d = now.date_naive();
        let dt = Local.from_local_datetime(&d.and_time(time)).earliest()?;
        if dt <= now {
            d += Duration::days(1);
            return Local.from_local_datetime(&d.and_time(time)).earliest().map(|x| x.timestamp());
        }
        return Some(dt.timestamp());
    }
    if let Ok(ndt) = NaiveDateTime::parse_from_str(&s, "%Y-%m-%d %H:%M") {
        return Local.from_local_datetime(&ndt).earliest().map(|dt| dt.timestamp());
    }
    None
}

fn parse_hm(s: &str) -> Option<chrono::NaiveTime> {
    let t = s.trim();
    let (body, pm) = if let Some(b) = t.strip_suffix("pm") {
        (b.trim(), Some(true))
    } else if let Some(b) = t.strip_suffix("am") {
        (b.trim(), Some(false))
    } else {
        (t, None)
    };
    let (h_s, m_s) = body.split_once(':').unwrap_or((body, "0"));
    let mut h: u32 = h_s.trim().parse().ok()?;
    let m: u32 = m_s.trim().parse().ok()?;
    if m >= 60 {
        return None;
    }
    if let Some(is_pm) = pm {
        if h == 0 || h > 12 {
            return None;
        }
        if is_pm && h < 12 {
            h += 12;
        } else if !is_pm && h == 12 {
            h = 0;
        }
    }
    chrono::NaiveTime::from_hms_opt(h, m, 0)
}

/// Compact inline Schedule Send bar shown cleanly inside the composer when `schedule_open` is true.
pub fn schedule_bar(draft: &ComposerDraft, is_reply: bool, th: Th, aink: Color) -> El {
    let input_key = if is_reply { "reply-sched-input" } else { "compose-sched-input" };
    let presets = schedule_presets();

    let mut preset_row = row().gap(6.0).items_center().wrap();
    for (lbl, sub, ts) in presets {
        preset_row = preset_row.child(
            row()
                .h(26.0)
                .px(9.0)
                .gap(6.0)
                .radius(7.0)
                .items_center()
                .fill(th.ink.alpha(if th.dark { 0.08 } else { 0.045 }))
                .border(1.0, th.edge)
                .hover_fill(th.wash)
                .on_press(move |st: &mut State| {
                    if is_reply {
                        st.send_reply_at(Some(ts));
                    } else {
                        st.send_compose_at(Some(ts));
                    }
                })
                .child(text(lbl).font(sans(11.5, 600.0, 14.0)).color(th.ink))
                .child(text(sub).font(sans(11.0, 400.0, 14.0)).color(th.ink3)),
        );
    }

    col()
        .w_full()
        .px(12.0)
        .py(9.0)
        .gap(8.0)
        .fill(th.ink.alpha(if th.dark { 0.045 } else { 0.025 }))
        .border_sides([1.0, 0.0, 0.0, 0.0], th.line)
        .child(
            row()
                .items_center()
                .justify_between()
                .child(
                    row()
                        .gap(6.0)
                        .items_center()
                        .child(icon(ico!("clock"), 13.0, aink))
                        .child(text("Schedule send").font(sans(12.0, 600.0, 15.0)).color(th.ink)),
                )
                .child(
                    row()
                        .size(20.0, 20.0)
                        .radius(5.0)
                        .items_center()
                        .justify_center()
                        .hover_fill(th.wash)
                        .on_press(move |st: &mut State| draft_mut(st, is_reply).schedule_open = false)
                        .child(icon(ico!("x"), 11.0, th.ink3)),
                ),
        )
        .child(preset_row)
        .child(
            row()
                .h(30.0)
                .px(9.0)
                .gap(8.0)
                .radius(7.0)
                .items_center()
                .fill(th.sheet)
                .border(1.0, th.edge)
                .child(
                    text_input(&draft.schedule_custom, sans(12.0, 400.0, 15.0))
                        .key(input_key)
                        .placeholder("Custom: in 2h · tomorrow 9am · 2026-12-01 09:00", th.ink3)
                        .color(th.ink)
                        .grow(1.0)
                        .on_edit(move |st: &mut State| &mut draft_mut(st, is_reply).schedule_custom)
                        .on_input_key(move |st: &mut State, ev, _| match ev.key {
                            Key::Escape => {
                                draft_mut(st, is_reply).schedule_open = false;
                                true
                            }
                            Key::Enter => {
                                let raw = draft_mut(st, is_reply).schedule_custom.text.clone();
                                if let Some(ts) = parse_custom_schedule(&raw) {
                                    if is_reply {
                                        st.send_reply_at(Some(ts));
                                    } else {
                                        st.send_compose_at(Some(ts));
                                    }
                                } else {
                                    st.show_toast("Try: in 2h, tomorrow 9am, or 2026-12-01 09:00", 2.5);
                                }
                                true
                            }
                            _ => false,
                        }),
                )
                .child(
                    row()
                        .h(22.0)
                        .px(8.0)
                        .radius(5.0)
                        .items_center()
                        .fill(aink)
                        .on_press(move |st: &mut State| {
                            let raw = draft_mut(st, is_reply).schedule_custom.text.clone();
                            if let Some(ts) = parse_custom_schedule(&raw) {
                                if is_reply {
                                    st.send_reply_at(Some(ts));
                                } else {
                                    st.send_compose_at(Some(ts));
                                }
                            } else {
                                st.show_toast("Try: in 2h, tomorrow 9am, or 2026-12-01 09:00", 2.5);
                            }
                        })
                        .child(
                            text("Schedule")
                                .font(sans(11.5, 600.0, 14.0))
                                .color(if th.dark { th.sheet } else { Color::WHITE }),
                        ),
                ),
        )
}

/// Uncluttered composer footer: Attach · Aa · Link · Preview on the left, Save/Discard + Send ▾ on the right.
pub fn composer_footer(
    draft: &ComposerDraft,
    is_reply: bool,
    th: Th,
    aink: Color,
    on_send: impl Fn(&mut State) + 'static,
) -> El {
    let tool_btn = |svg: &str, label: &'static str, active: bool| {
        row()
            .h(28.0)
            .px(8.0)
            .gap(5.0)
            .radius(7.0)
            .items_center()
            .fill(if active {
                aink.alpha(if th.dark { 0.22 } else { 0.13 })
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(th.wash)
            .child(icon(svg, 14.0, if active { aink } else { th.ink2 }))
            .child(
                text(label)
                    .font(sans(12.0, if active { 600.0 } else { 450.0 }, 15.0))
                    .color(if active { aink } else { th.ink2 }),
            )
    };

    let attach_btn = tool_btn(ico!("paperclip"), "Attach", !draft.attachments.is_empty()).on_press_tx(
        move |_st: &mut State, tx| {
            let opts = FileDialogOptions {
                title: "Attach files".into(),
                ..Default::default()
            };
            tx.open_files(opts, move |st: &mut State, res, _| {
                if let Ok(Some(paths)) = res {
                    match draft_mut(st, is_reply).add_files(&paths) {
                        Ok(n) if n > 0 => st.show_toast(
                            if n == 1 { "Attached 1 file".into() } else { format!("Attached {n} files") },
                            1.8,
                        ),
                        Ok(_) => {}
                        Err(e) => st.show_toast(e, 3.0),
                    }
                }
            });
        },
    );

    let fmt_toggle = row()
        .h(28.0)
        .px(8.0)
        .radius(7.0)
        .items_center()
        .fill(if draft.show_format {
            aink.alpha(if th.dark { 0.22 } else { 0.13 })
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(th.wash)
        .on_press(move |st: &mut State| {
            let d = draft_mut(st, is_reply);
            d.show_format = !d.show_format;
        })
        .child(
            text("Aa")
                .font(serif(13.5, if draft.show_format { 600.0 } else { 500.0 }, 16.0))
                .color(if draft.show_format { aink } else { th.ink2 }),
        );

    let link_btn = tool_btn(ico!("link"), "Link", draft.link_open || draft.body.active_link().is_some())
        .on_press_tx(move |st: &mut State, tx| {
            let d = draft_mut(st, is_reply);
            if d.link_open {
                d.link_open = false;
                tx.focus(if is_reply { "reply-input" } else { "compose-body" }, false);
            } else {
                d.open_link_bar();
                tx.focus_when_shown(
                    if is_reply { "reply-link-url" } else { "compose-link-url" },
                    false,
                );
            }
        });

    let preview_btn = tool_btn(ico!("eye"), "Preview", draft.preview_open).on_press(move |st: &mut State| {
        let next = !draft_mut(st, is_reply).preview_open;
        draft_mut(st, is_reply).preview_open = next;
        if next {
            st.request_draft_preview(is_reply);
        }
    });

    let mut left = row()
        .gap(3.0)
        .items_center()
        .child(attach_btn)
        .child(fmt_toggle)
        .child(link_btn)
        .child(preview_btn);

    if !draft.attachments.is_empty() {
        let total = fmt_bytes(draft.total_attachment_bytes() as i64);
        left = left.child(
            text(format!("· {total}"))
                .font(mono(10.5, 400.0, 14.0))
                .color(th.ink3)
                .pl(4.0),
        );
    }

    let mut right = row().gap(6.0).items_center();
    if draft.draft_id.is_some() || !draft.body.text.trim().is_empty() {
        right = right.child(
            row()
                .h(26.0)
                .px(7.0)
                .radius(6.0)
                .items_center()
                .hover_fill(th.wash)
                .on_press(move |st: &mut State| st.ask_discard(is_reply))
                .child(text("Discard").font(sans(11.5, 450.0, 14.0)).color(th.ink3)),
        );
    }

    // Split Send button: [Send Ctrl Enter | ▾ Schedule]
    right = right.child(
        row()
            .h(28.0)
            .radius(8.0)
            .items_center()
            .fill(th.ink)
            .child(
                row()
                    .h_full()
                    .pl(12.0)
                    .pr(7.0)
                    .gap(7.0)
                    .items_center()
                    .on_press(on_send)
                    .child(text("Send").font(sans(12.5, 600.0, 16.0)).color(th.sheet))
                    .child(
                        row()
                            .h(18.0)
                            .px(5.0)
                            .radius(5.0)
                            .items_center()
                            .fill(th.sheet.alpha(0.16))
                            .child(text(crate::keys::show_key("Ctrl Enter")).font(mono(10.0, 500.0, 14.0)).color(th.sheet.alpha(0.85))),
                    ),
            )
            .child(el().w(1.0).h(16.0).fill(th.sheet.alpha(0.22)))
            .child(
                row()
                    .h_full()
                    .px(7.0)
                    .items_center()
                    .justify_center()
                    .on_press_tx(move |st: &mut State, tx| {
                        let d = draft_mut(st, is_reply);
                        d.schedule_open = !d.schedule_open;
                        if d.schedule_open {
                            tx.focus_when_shown(
                                if is_reply { "reply-sched-input" } else { "compose-sched-input" },
                                false,
                            );
                        }
                    })
                    .gap(5.0)
                    .child(icon(ico!("clock"), 13.0, th.sheet.alpha(0.90)))
                    .child(text("Later").font(sans(12.0, 500.0, 16.0)).color(th.sheet.alpha(0.90))),
            ),
    );

    row()
        .h(42.0)
        .pl(8.0)
        .pr(8.0)
        .items_center()
        .border_sides([1.0, 0.0, 0.0, 0.0], th.line)
        .child(left)
        .child(el().grow(1.0))
        .child(right)
}

/// Wire drag-and-drop file attachment onto any composer pocket container.
pub fn attach_drop_handlers(el_in: El, is_reply: bool) -> El {
    el_in
        .on_drop_hover(move |st: &mut State, hovering: bool, _| {
            draft_mut(st, is_reply).drop_hover = hovering;
        })
        .on_drop_files(move |st: &mut State, files: &[std::path::PathBuf], _| {
            draft_mut(st, is_reply).drop_hover = false;
            match draft_mut(st, is_reply).add_files(files) {
                Ok(n) if n > 0 => st.show_toast(
                    if n == 1 { "Attached 1 file".into() } else { format!("Attached {n} files") },
                    1.8,
                ),
                Ok(_) => {}
                Err(e) => st.show_toast(e, 3.0),
            }
        })
}
