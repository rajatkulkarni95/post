//! Responsive left rail (with real account-switcher dropdown + Settings/Theme/Shortcuts),
//! inbox list with compactable splits, draggable peek divider (per-layout width memory),
//! and HTML-by-default right-hand peek pane.

use crate::client::{Cmd, ThreadSummary};
use crate::config::DefaultView;
use crate::ico;
use crate::plate::plate_surface;
use crate::quicklook::view_calendar_card;
use crate::state::{Dropdown, InboxListItem, PLATE_W, Screen, State};
use crate::theme::{
    GUT, Th, acct_ink, all_ink, fmt_bytes, fmt_time_short, hint, icon, keycap, mono, now_unix,
    num, sans, serif, serif_i, sheet, theme, tile,
};
use crate::audience::Person;
use crate::thread_cards::{BarTail, peek_thread, reply_bar};
use rune::tok::motion;
use rune::{
    Color, Cursor, Drag, El, GrowthSpec, Key, Phase, ScrollPos, ScrollSpec, col, el, row, text,
    text_input,
};

/// EML-35: accounts as workspaces. A narrow strip on the far left — All inboxes plus one stamp
/// button per account — instead of an account list below the mailbox actions. Click switches
/// scope (the same thing keys 0-8 do); right-click opens the account's menu. Unread mail shows
/// as a dot on the stamp.
pub fn workspace_strip(s: &State, th: Th) -> El {
    let mut strip = col()
        .w(crate::state::STRIP_W)
        .h_full()
        .pt(GUT)
        .pb(GUT)
        .gap(6.0)
        // stamps hug the rail side so the strip and the panel read as one sidebar
        .items_end();

    let btn_style = |on: bool| {
        row()
            .size(36.0, 36.0)
            .radius(10.0)
            .items_center()
            .justify_center()
            .fill(if on { th.ink.alpha(if th.dark { 0.12 } else { 0.08 }) } else { Color::TRANSPARENT })
            .border(1.0, if on { th.ink.alpha(0.22) } else { Color::TRANSPARENT })
            .hover_fill(th.wash)
    };

    let all_on = s.scope.is_none();
    strip = strip
        .child(
            btn_style(all_on)
                .on_press(|st: &mut State| st.set_scope(None))
                .child(match s.stamp_tile(None, th.dark) {
                    Some(px) => tile(px, 24.0),
                    None => icon(ico!("tray"), 20.0, all_ink(th)),
                }),
        )
        .child(el().w(24.0).h(1.0).fill(th.line));

    for a in &s.status.accounts {
        let on = s.scope.as_deref() == Some(a.id.as_str());
        let aid = a.id.clone();
        let aid_menu = a.id.clone();
        let aink = acct_ink(a, th);
        let mut b = btn_style(on)
            .on_press(move |st: &mut State| {
                if st.scope.as_deref() == Some(aid.as_str()) {
                    st.set_scope(None);
                } else {
                    st.set_scope(Some(aid.clone()));
                }
            })
            .on_secondary_press(move |st: &mut State, pt, _| {
                st.open_about_menu(crate::menu::About::Account(aid_menu.clone()), (pt.x, pt.y));
            })
            .child(match s.stamp_tile(Some(&a.id), th.dark) {
                Some(px) => tile(px, 24.0),
                None => el().size(24.0, 24.0).radius(6.0).fill(aink),
            });
        if a.unread_count > 0 {
            b = b.child(el().absolute(27.0, 1.0).size(8.0, 8.0).radius(4.0).fill(aink).border(1.5, th.stock));
        }
        strip = strip.child(b);
    }
    strip
}

pub fn rail(s: &State, th: Th) -> El {
    let scope_acct = s.scope_account();
    let scope_name = scope_acct.map(|a| a.label.as_str()).unwrap_or("All inboxes");
    let scope_addr = scope_acct
        .map(|a| a.email.clone())
        .unwrap_or_else(|| format!("{} accounts", s.status.accounts.len()));
    let scope_ink = scope_acct.map(|a| acct_ink(a, th)).unwrap_or_else(|| all_ink(th));
    let quiet = if th.dark { th.ink2.alpha(0.85) } else { th.ink3 };
    // rail_width() is the whole left chrome; the panel itself sits right of the workspace strip
    let rail_w = s.rail_width() - crate::state::STRIP_W;

    let switcher = row()
        .key("acct-switcher")
        .h(40.0)
        .px(8.0)
        .gap(10.0)
        .radius(9.0)
        .items_center()
        .motion(motion::SNAPPY)
        .fill(if s.dropdown == Some(Dropdown::AccountSwitcher) {
            th.ink.alpha(if th.dark { 0.11 } else { 0.08 })
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(if s.dropdown == Some(Dropdown::AccountSwitcher) {
            th.ink.alpha(if th.dark { 0.11 } else { 0.08 })
        } else {
            th.wash
        })
        .on_press(|st: &mut State| {
            if st.dropdown == Some(Dropdown::AccountSwitcher) {
                st.dropdown = None;
            } else {
                st.open_dropdown(Dropdown::AccountSwitcher);
            }
        })
        .child(match s.stamp_tile(s.scope.as_deref(), th.dark) {
            Some(px) => tile(px, 22.0),
            None => el().size(22.0, 22.0),
        })
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(0.0)
                .child(text(scope_name).font(sans(13.5, 600.0, 17.0)).color(th.ink).truncate())
                .child(text(scope_addr).font(sans(11.5, 400.0, 14.0)).color(quiet).truncate()),
        )
        .child(icon(ico!("caret-up-down"), 13.0, quiet));

    let compose = row()
        .h(34.0)
        .px(10.0)
        .gap(8.0)
        .radius(9.0)
        .items_center()
        .fill(th.sheet)
        .border(1.0, th.edge)
        .shadow(1.0, 2.0, th.shadow.alpha(if th.dark { 0.35 } else { 0.06 }))
        .on_press_tx(|st: &mut State, tx| {
            st.start_compose(tx);
        })
        .child(icon(ico!("pencil-simple-line"), 15.0, th.ink))
        .child(text("Compose").font(sans(13.0, 500.0, 16.0)).color(th.ink).grow(1.0))
        .child(keycap("C", th));

    let mb = &s.status.mailbox_counts;
    let nav = |svg: &str, label: &'static str, key_name: &'static str, count: i64| {
        let active = s.screen != Screen::Settings && s.mailbox == key_name;
        let mut r = row()
            .h(30.0)
            .px(8.0)
            .gap(10.0)
            .radius(8.0)
            .items_center()
            .on_press(move |st: &mut State| st.set_mailbox(key_name))
            .child(icon(svg, 16.0, if active { th.ink } else { th.ink2 }))
            .child(
                text(label)
                    .font(sans(13.0, if active { 600.0 } else { 450.0 }, 16.0))
                    .color(if active { th.ink } else { th.ink2 })
                    .grow(1.0),
            );
        if count > 0 {
            // A dot before the number means unread, as it does on a row; a bare number is a total.
            if key_name == "inbox" {
                r = r.child(el().size(5.0, 5.0).radius(2.5).mr(-4.0).fill(if active { th.ink } else { quiet }));
            }
            r = r.child(
                text(format!("{count}"))
                    .font(num(12.0, if active { 600.0 } else { 450.0 }, 16.0))
                    .color(if active { th.ink } else { quiet }),
            );
        }
        if active {
            r.fill(th.ink.alpha(if th.dark { 0.09 } else { 0.07 }))
        } else {
            r.hover_fill(th.wash)
        }
    };

    let total_synced: i64 = s.status.accounts.iter().map(|a| a.synced_messages).sum();
    let total_remote: i64 = s.status.accounts.iter().map(|a| a.remote_total).sum();
    let backfilling = s.status.accounts.iter().any(|a| !a.backfill_done && a.remote_total > 0);
    let fmt_k = |n: i64| -> String {
        if n >= 1000 {
            format!("{:.1}k", n as f64 / 1000.0)
        } else {
            format!("{n}")
        }
    };
    let troubled = s.status.accounts.iter().filter(|a| a.sync_trouble(now_unix()).is_some()).count();
    let sync_text = if troubled > 0 {
        match troubled {
            1 => "1 not syncing".to_string(),
            n => format!("{n} not syncing"),
        }
    } else if backfilling && total_remote > total_synced {
        format!("Sync {}/{}", fmt_k(total_synced), fmt_k(total_remote))
    } else {
        match s.status.last_sync_at {
            Some(ts) => {
                let ago = (now_unix() - ts).max(0);
                if ago < 60 {
                    format!("Live · {ago}s")
                } else {
                    format!("Live · {}m", ago / 60)
                }
            }
            None => "Offline".into(),
        }
    };

    let cmd_btn = row()
        .h(30.0)
        .px(8.0)
        .gap(9.0)
        .radius(8.0)
        .items_center()
        .hover_fill(th.wash)
        .on_press_tx(|st: &mut State, tx| {
            st.dropdown = None;
            st.cmd_open = true;
            st.cmd_selected = 0;
            tx.focus_when_shown("cmd-input", false);
        })
        .child(icon(ico!("magnifying-glass"), 15.0, th.ink2))
        .child(text("Commands").font(sans(12.5, 450.0, 16.0)).color(th.ink2).grow(1.0))
        .child(keycap("Ctrl K", th));

    let settings_btn = row()
        .h(30.0)
        .px(8.0)
        .gap(9.0)
        .radius(8.0)
        .items_center()
        .fill(if s.screen == Screen::Settings {
            th.ink.alpha(if th.dark { 0.09 } else { 0.07 })
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(th.wash)
        .on_press(|st: &mut State| {
            st.dropdown = None;
            st.screen = if st.screen == Screen::Settings { Screen::Inbox } else { Screen::Settings };
        })
        .child(icon(ico!("dots-three"), 15.0, th.ink2))
        .child(text("Settings").font(sans(12.5, 450.0, 16.0)).color(th.ink2).grow(1.0))
        .child(keycap(",", th));

    let theme_lbl = if th.dark { "Dark" } else { "Light" };
    let status_strip = row()
        .h(30.0)
        .px(8.0)
        .gap(6.0)
        .radius(8.0)
        .items_center()
        .fill(th.ink.alpha(if th.dark { 0.055 } else { 0.04 }))
        .child(
            row()
                .gap(6.0)
                .items_center()
                .grow(1.0)
                .on_press(|st: &mut State| {
                    st.sync_now(false);
                })
                .child(el().size(6.0, 6.0).radius(3.0).fill(scope_ink))
                .child(text(sync_text).font(sans(11.5, 450.0, 14.0)).color(th.ink2)),
        )
        .child(
            row()
                .h(22.0)
                .px(7.0)
                .radius(6.0)
                .items_center()
                .hover_fill(th.wash)
                .on_press(move |st: &mut State| {
                    st.set_theme(if th.dark { crate::config::ThemeMode::Light } else { crate::config::ThemeMode::Dark });
                })
                .child(text(theme_lbl).font(sans(11.5, 500.0, 14.0)).color(th.ink2)),
        )
        .child(
            row()
                .size(22.0, 22.0)
                .radius(6.0)
                .items_center()
                .justify_center()
                .hover_fill(th.wash)
                .on_press(|st: &mut State| {
                    st.help_open = !st.help_open;
                    st.help_page = 0;
                })
                .child(text("?").font(sans(11.5, 600.0, 14.0)).color(th.ink2)),
        );

    // Floating rounded rail panel matching the inbox and peek sheets' gutters & 12pt radius
    let rail_panel = col()
        .w_full()
        .h_full()
        .radius(12.0)
        .fill(th.sheet.alpha(if th.dark { 0.68 } else { 0.72 }))
        .border(1.0, th.edge)
        .pt(10.0)
        .pb(10.0)
        .px(10.0)
        .child(switcher)
        .child(el().h(8.0))
        .child(compose)
        .child(el().h(14.0))
        .child(
            col()
                .gap(1.0)
                .child(nav(ico!("tray"), "Inbox", "inbox", mb.inbox))
                // only when the daemon has a decisions model to ask
                .child(match mb.needs {
                    Some(n) => nav(ico!("at"), "Needs you", "needs", n),
                    None => el(),
                })
                .child(nav(ico!("hourglass-medium"), "Awaiting reply", "waiting", mb.waiting))
                .child(nav(ico!("clock"), "Snoozed", "snoozed", mb.snoozed))
                .child(nav(
                    ico!("note-pencil"),
                    "Drafts",
                    "drafts",
                    mb.drafts + s.status.pending_outbox.len() as i64,
                ))
                .child(nav(ico!("star"), "Starred", "starred", 0))
                .child(nav(ico!("paper-plane-tilt"), "Sent", "sent", 0))
                .child(nav(ico!("archive"), "Archived", "done", 0))
                .child(nav(ico!("warning-octagon"), "Spam", "spam", 0))
                .child(nav(ico!("trash"), "Trash", "trash", 0)),
        )
        .child(el().grow(1.0))
        .child(status_strip)
        .child(el().h(6.0))
        .child(el().w_full().h(1.0).fill(th.line))
        .child(el().h(6.0))
        .child(cmd_btn)
        .child(settings_btn);

    // left gutter tightened (EML-35 follow-up): the panel sits close to the workspace strip
    col().w(rail_w).h_full().pt(GUT).pb(GUT).pl(4.0).pr(GUT).child(rail_panel)
}

fn mail_row(s: &State, th: Th, item: &ThreadSummary, sel: bool, compact_w: bool) -> El {
    let aink = s
        .find_account(&item.account_id)
        .map(|a| acct_ink(a, th))
        .unwrap_or_else(|| all_ink(th));
    let picked = s.sel.contains(&item.id);
    let mark = if picked {
        // a selected row trades its dot for a tick, in the same ink
        icon(ico!("check"), 12.0, aink)
    } else if item.unread {
        el().size(7.0, 7.0).radius(3.5).fill(aink)
    } else {
        el()
            .size(5.0, 5.0)
            .radius(2.5)
            .ml(1.0)
            .fill(aink.alpha(if th.dark { 0.50 } else { 0.38 }))
    };
    let (sender_c, subj_c) = if item.unread || sel || picked {
        (th.ink, th.ink)
    } else {
        (th.ink2, th.ink.mix(th.ink2, 0.35))
    };
    let sender_w = if item.unread { 600.0 } else { 400.0 };
    let subj_w = if item.unread { 500.0 } else { 400.0 };
    let row_h = s.prefs.row_height();

    let mut meta = row().gap(6.0).items_center();
    if item.starred {
        meta = meta.child(icon(ico!("star"), 12.0, aink));
    }
    if item.has_attachments {
        meta = meta.child(icon(ico!("paperclip"), 13.0, th.ink3));
    }
    if item.message_count > 1 {
        // How many messages the thread holds. Plain and quiet: a boxed number reads as unread.
        meta = meta.child(
            text(format!("{} msgs", item.message_count)).font(num(11.5, 400.0, 14.0)).color(th.ink3).nowrap(),
        );
    }
    // In All inboxes the dot's colour is the only sign of the account, so the row you are on
    // names it.
    if sel && s.scope.is_none() && s.status.accounts.len() > 1 {
        meta = meta.child(text(item.account_label.clone()).font(sans(11.5, 500.0, 14.0)).color(aink).nowrap());
    }

    let sender_col_w = if compact_w { 112.0 } else { 142.0 };
    let mut middle = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .items_center()
        .child(text(item.subject.clone()).font(sans(13.0, subj_w, 18.0)).color(subj_c).truncate());
    if let Some(d) = s.thread_draft(&item.id).filter(|_| !compact_w) {
        // A reply you started and left: the word in your ink, then how it begins.
        let words = d.body_text.lines().next().unwrap_or("").trim().to_string();
        middle = middle.child(
            row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .pl(10.0)
                .gap(6.0)
                .items_center()
                .child(text("draft").font(serif_i(13.0, 400.0, 16.0)).color(aink).nowrap())
                .child(text(words).font(sans(13.0, 400.0, 16.0)).color(th.ink3).truncate().shrink().min_w(0.0)),
        );
    } else if !compact_w && !item.snippet.is_empty() {
        middle = middle.child(
            row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .pl(10.0)
                .child(text(item.snippet.clone()).font(sans(13.0, 400.0, 18.0)).color(th.ink3).truncate()),
        );
    }

    let tid_click = item.id.clone();
    let tid_menu = item.id.clone();
    let tid_dbl = item.id.clone();
    row()
        .key(format!("row-{}", item.id))
        .h(row_h)
        .mx(6.0)
        .pl(10.0)
        .pr(12.0)
        .radius(9.0)
        .items_center()
        .motion(motion::SNAPPY)
        .fill(if sel {
            th.ink
                .alpha(0.03)
                .mix(aink.alpha(if th.dark { 0.16 } else { 0.10 }), 0.75)
        } else if picked {
            aink.alpha(if th.dark { 0.09 } else { 0.06 })
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(th.wash)
        .on_press_tx(move |st: &mut State, tx| {
            let Some(pos) = st.threads.iter().position(|t| t.id == tid_click) else { return };
            // Ctrl+click adds or removes one row; Shift+click takes everything in between.
            let mods = tx.mods();
            if mods.shift {
                st.select_range_to(pos);
            } else if mods.cmd || mods.ctrl {
                st.toggle_select(pos);
            } else {
                st.clear_selection();
                st.sel_anchor = Some(pos);
            }
            st.jump_selected(pos, tx);
        })
        .on_secondary_press(move |st: &mut State, pt, tx| {
            // right-click acts on the selection when the row is part of it, else on this row
            if let Some(pos) = st.threads.iter().position(|t| t.id == tid_menu) {
                if !st.sel.contains(&tid_menu) {
                    st.clear_selection();
                }
                st.jump_selected(pos, tx);
                st.open_thread_menu(Some((pt.x, pt.y)));
            }
        })
        .on_double_press(move |st: &mut State| {
            if let Some(pos) = st.threads.iter().position(|t| t.id == tid_dbl) {
                st.select_row(pos);
                st.open_selected();
            }
        })
        .child(row().w(19.0).items_center().child(mark))
        .child(
            row()
                .w(sender_col_w)
                .pr(10.0)
                .child(text(item.sender_name.clone()).font(sans(13.0, sender_w, 18.0)).color(sender_c).truncate()),
        )
        .child(middle)
        .child(meta.pl(8.0))
        .child(
            row()
                .w(48.0)
                .justify_end()
                .child(
                    text(fmt_time_short(item.last_ts))
                        .font(num(12.0, 400.0, 16.0))
                        .color(if item.unread { th.ink2 } else { th.ink3 }),
                ),
        )
}

fn list_header(s: &State, th: Th, list_w: f32) -> El {
    let (_all_c, imp_c, wait_c, rec_c, feed_c) = s.split_counts_local();
    let tight = list_w < 680.0;
    let tab_px = if tight { 7.0 } else { 10.0 };

    let tab = |label: &'static str, key_name: &'static str, count: usize| {
        let active = s.mailbox == "inbox" && s.split == key_name;
        let mut r = row()
            .h(28.0)
            .px(tab_px)
            .gap(5.0)
            .radius(8.0)
            .items_center()
            .on_press(move |st: &mut State| st.set_split(key_name))
            .child(
                text(label)
                    .font(sans(if tight { 12.0 } else { 13.0 }, if active { 600.0 } else { 450.0 }, 16.0))
                    .color(if active { th.ink } else { th.ink3 }),
            );
        if count > 0 && !tight && key_name != "everything" {
            r = r.child(
                text(format!("{count}"))
                    .font(num(11.5, 450.0, 16.0))
                    .color(if active { th.ink2 } else { th.ink4 }),
            );
        }
        if active {
            r.fill(th.ink.alpha(if th.dark { 0.08 } else { 0.06 }))
        } else {
            r.hover_fill(th.wash)
        }
    };

    let search_w = if tight { 126.0 } else { 196.0 };
    let search_box = if s.search_open || !s.search_edit.text.is_empty() {
        row()
            .w(search_w + 30.0)
            .h(30.0)
            .px(9.0)
            .gap(7.0)
            .radius(8.0)
            .items_center()
            .fill(th.ink.alpha(if th.dark { 0.08 } else { 0.05 }))
            .border(1.0, th.edge)
            .child(icon(ico!("magnifying-glass"), 14.0, th.ink2))
            .child(
                text_input(&s.search_edit, sans(12.5, 400.0, 16.0))
                    .key("search-input")
                    .placeholder("Search all mail…", th.ink3)
                    .color(th.ink)
                    .grow(1.0)
                    .on_edit(|st: &mut State| &mut st.search_edit)
                    .on_input_change(|st: &mut State, _| {
                        st.open_at_top();
                        st.refresh();
                    })
                    .on_input_key(|st: &mut State, ev, tx| match ev.key {
                        Key::Escape => {
                            st.search_open = false;
                            st.search_edit = rune::TextEdit::new("");
                            st.apply_local_filter();
                            tx.blur();
                            true
                        }
                        Key::Enter => {
                            st.search_open = false;
                            tx.blur();
                            true
                        }
                        _ => false,
                    }),
            )
    } else {
        row()
            .w(search_w)
            .h(30.0)
            .px(9.0)
            .gap(7.0)
            .radius(8.0)
            .items_center()
            .fill(th.ink.alpha(if th.dark { 0.06 } else { 0.04 }))
            .on_press_tx(|st: &mut State, tx| {
                st.search_open = true;
                tx.focus_when_shown("search-input", false);
            })
            .child(icon(ico!("magnifying-glass"), 14.0, th.ink3))
            .child(text(if tight { "Search" } else { "Search mail" }).font(sans(12.5, 400.0, 16.0)).color(th.ink3).grow(1.0))
            .child(keycap("/", th))
    };

    let tabs = row()
        .gap(2.0)
        .items_center()
        .child(tab("All", "everything", 0))
        .child(tab("Important", "important", imp_c))
        .child(tab(if tight { "Awaiting" } else { "Awaiting reply" }, "waiting", wait_c))
        .child(tab("Receipts", "receipts", rec_c))
        .child(tab(if tight { "News" } else { "Newsletters" }, "feeds", feed_c));

    // With rows selected, the tabs give way to what can be done to them.
    let left = if !s.sel.is_empty() {
        row()
            .gap(12.0)
            .items_center()
            .pl(6.0)
            .child(text(format!("{} selected", s.sel.len())).font(sans(13.0, 600.0, 16.0)).color(th.ink).nowrap())
            .child(hint("E", "archive", th))
            .child(hint("M", "read", th))
            .child(hint("S", "snooze", th))
            .child(hint("*", "star", th))
            .child(hint(".", "more", th))
            .child(hint("Esc", "clear", th))
    } else {
        tabs
    };
    let bar = row().h(50.0).pl(10.0).pr(10.0).gap(8.0).items_center().justify_between().child(left).child(search_box);
    // While the search box is open and empty, say what it looks through and how to narrow it.
    if s.search_open && s.search_edit.text.trim().is_empty() {
        col().child(bar).child(
            text("searches all mail in every account · narrow with  from:ada  to:grace  has:file  is:unread  in:sent  before:2026-11  after:2026")
                .font(serif_i(12.5, 400.0, 16.0))
                .color(th.ink3)
                .px(18.0)
                .pb(8.0)
                .truncate(),
        )
    } else {
        bar
    }
}

pub fn view_inbox(s: &State, th: Th) -> El {
    let show_peek = s.prefs.show_peek && s.win_w >= 860.0;
    let peek_w = if show_peek { s.peek_width() } else { 0.0 };
    let list_w = (s.win_w - s.rail_width() - peek_w - GUT * 3.0).max(320.0);
    let compact_w = list_w < 540.0;

    let mut list = col().w_full().pb(12.0);
    if s.mailbox == "drafts" {
        let now = now_unix();
        let scheduled: Vec<_> = s
            .status
            .pending_outbox
            .iter()
            .filter(|o| o.send_after > now && o.status != "failed")
            .cloned()
            .collect();
        let failed: Vec<_> = s.status.pending_outbox.iter().filter(|o| o.status == "failed").cloned().collect();
        // What did not leave comes first, with the server's reason and a way to send it again.
        if !failed.is_empty() {
            list = list.child(row().h(30.0).pl(16.0).pb(5.0).items_end().child(text("Not sent").font(serif_i(14.0, 400.0, 18.0)).color(th.ink)));
            for ob in &failed {
                let (retry_id, drop_id) = (ob.id.clone(), ob.id.clone());
                let subj = if ob.subject.is_empty() { "(no subject)".to_string() } else { ob.subject.clone() };
                let why = ob.error.clone().unwrap_or_else(|| "the server gave no reason".into());
                let button = |label: &'static str| {
                    row()
                        .h(26.0)
                        .px(9.0)
                        .radius(7.0)
                        .items_center()
                        .fill(th.ink.alpha(if th.dark { 0.08 } else { 0.05 }))
                        .hover_fill(th.wash)
                        .child(text(label).font(sans(12.0, 500.0, 15.0)).color(th.ink2))
                };
                list = list.child(
                    row()
                        .min_h(62.0)
                        .mx(6.0)
                        .px(12.0)
                        .py(8.0)
                        .gap(10.0)
                        .radius(9.0)
                        .items_center()
                        .child(icon(ico!("warning-octagon"), 15.0, th.ink))
                        .child(
                            col()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text(subj).font(sans(13.0, 600.0, 17.0)).color(th.ink).truncate())
                                .child(text(format!("To {}", ob.to_addrs.join(", "))).font(sans(12.0, 400.0, 15.0)).color(th.ink3).truncate())
                                .child(text(why).font(sans(12.0, 400.0, 16.0)).color(th.ink2).wrap().selectable(true)),
                        )
                        .child(button("Send again").on_press(move |st: &mut State| {
                            if let Some(c) = &st.client {
                                c.send(Cmd::RetryOutbox(retry_id.clone()));
                            }
                            st.status.pending_outbox.retain(|x| x.id != retry_id);
                            st.show_toast("Sending again", 1.8);
                        }))
                        .child(button("Dismiss").on_press(move |st: &mut State| {
                            if let Some(c) = &st.client {
                                c.send(Cmd::CancelOutbox(drop_id.clone()));
                            }
                            st.status.pending_outbox.retain(|x| x.id != drop_id);
                        })),
                );
            }
        }
        if s.drafts.is_empty() && scheduled.is_empty() && failed.is_empty() {
            list = list.child(
                col()
                    .w_full()
                    .pt(80.0)
                    .items_center()
                    .gap(8.0)
                    .child(text("No saved drafts or scheduled sends.").font(serif(20.0, 400.0, 26.0)).color(th.ink2))
                    .child(text("Press C to compose — closing a non-empty draft saves it automatically.").font(sans(13.0, 400.0, 18.0)).color(th.ink3)),
            );
        } else {
            if !scheduled.is_empty() {
                list = list.child(
                    row()
                        .h(30.0)
                        .pl(16.0)
                        .pb(5.0)
                        .items_end()
                        .child(text("Scheduled to send").font(serif_i(14.0, 400.0, 18.0)).color(th.ink3)),
                );
                for ob in scheduled {
                    let ob_id = ob.id.clone();
                    let to_lbl = if ob.to_addrs.is_empty() {
                        "(no recipient)".to_string()
                    } else {
                        ob.to_addrs.join(", ")
                    };
                    let subj_lbl = if ob.subject.is_empty() {
                        "(no subject)".to_string()
                    } else {
                        ob.subject.clone()
                    };
                    let when = chrono::DateTime::from_timestamp(ob.send_after, 0)
                        .map(|u| u.with_timezone(&chrono::Local).format("%a %b %-d · %-I:%M %p").to_string())
                        .unwrap_or_else(|| fmt_time_short(ob.send_after));
                    list = list.child(
                        row()
                            .h(46.0)
                            .mx(6.0)
                            .px(12.0)
                            .gap(10.0)
                            .radius(9.0)
                            .items_center()
                            .hover_fill(th.wash)
                            .child(icon(ico!("clock"), 15.0, th.ink2))
                            .child(
                                col()
                                    .grow(1.0)
                                    .shrink()
                                    .min_w(0.0)
                                    .gap(1.0)
                                    .child(text(subj_lbl).font(sans(13.0, 600.0, 17.0)).color(th.ink).truncate())
                                    .child(text(format!("To {to_lbl} · sends {when}")).font(sans(12.0, 400.0, 15.0)).color(th.ink3).truncate()),
                            )
                            .child(
                                row()
                                    .h(26.0)
                                    .px(9.0)
                                    .radius(7.0)
                                    .items_center()
                                    .fill(th.ink.alpha(if th.dark { 0.08 } else { 0.05 }))
                                    .hover_fill(th.wash)
                                    .on_press(move |st: &mut State| {
                                        if let Some(c) = &st.client {
                                            c.send(Cmd::CancelOutbox(ob_id.clone()));
                                            c.send(Cmd::LoadAllInbox);
                                        }
                                        st.status.pending_outbox.retain(|x| x.id != ob_id);
                                    })
                                    .child(text("Cancel").font(sans(12.0, 500.0, 15.0)).color(th.ink2)),
                            ),
                    );
                }
            }
            if !s.drafts.is_empty() {
                list = list.child(
                    row()
                        .h(32.0)
                        .pl(16.0)
                        .pb(5.0)
                        .items_end()
                        .child(text("Saved drafts").font(serif_i(14.0, 400.0, 18.0)).color(th.ink3)),
                );
                for d in &s.drafts {
                    let d_open = d.clone();
                    let d_menu = d.clone();
                    let d_del = d.id.clone();
                    let to_lbl = if d.to.is_empty() {
                        "(no recipient)".to_string()
                    } else {
                        d.to.join(", ")
                    };
                    let subj_lbl = if d.subject.trim().is_empty() {
                        "(no subject)".to_string()
                    } else {
                        d.subject.clone()
                    };
                    let snip = d.body_text.lines().next().unwrap_or("").trim().to_string();
                    list = list.child(
                        row()
                            .h(46.0)
                            .mx(6.0)
                            .px(12.0)
                            .gap(10.0)
                            .radius(9.0)
                            .items_center()
                            .hover_fill(th.wash)
                            .on_press_tx(move |st: &mut State, tx| st.open_saved_draft(d_open.clone(), tx))
                            .on_secondary_press(move |st: &mut State, pt, _| {
                                st.open_about_menu(crate::menu::About::Draft(d_menu.clone()), (pt.x, pt.y));
                            })
                            .child(icon(ico!("note-pencil"), 15.0, th.ink2))
                            .child(
                                col()
                                    .grow(1.0)
                                    .shrink()
                                    .min_w(0.0)
                                    .gap(1.0)
                                    .child(text(subj_lbl).font(sans(13.0, 600.0, 17.0)).color(th.ink).truncate())
                                    .child(
                                        text(format!("To {to_lbl} · {snip}"))
                                            .font(sans(12.0, 400.0, 15.0))
                                            .color(th.ink3)
                                            .truncate(),
                                    ),
                            )
                            .child(text(fmt_time_short(d.updated_at)).font(num(12.0, 400.0, 15.0)).color(th.ink3))
                            .child(
                                row()
                                    .size(24.0, 24.0)
                                    .radius(6.0)
                                    .items_center()
                                    .justify_center()
                                    .hover_fill(th.wash)
                                    .on_press(move |st: &mut State| {
                                        if let Some(c) = &st.client {
                                            c.send(Cmd::DeleteDraft(d_del.clone()));
                                        }
                                        st.drafts.retain(|x| x.id != d_del);
                                        st.show_toast("Draft deleted", 1.5);
                                    })
                                    .child(icon(ico!("x"), 11.0, th.ink3)),
                            ),
                    );
                }
            }
        }
    } else if s.threads.is_empty() {
        list = list.child(
            col()
                .w_full()
                .pt(80.0)
                .items_center()
                .gap(8.0)
                .child(text("Nothing here.").font(serif(22.0, 400.0, 28.0)).color(th.ink2))
                .child(
                    text(s.folder_note.clone().unwrap_or_else(|| if s.mailbox == "needs" { "Nobody is waiting on you.".into() } else { "Press 0 for All inboxes or switch splits.".into() }))
                        .font(sans(13.0, 400.0, 18.0))
                        .color(th.ink3),
                ),
        );
    } else {
        let count = s.list_items.len();
        let est_h = s.prefs.row_height();
        let vrows = col()
            .key("inbox-vrows")
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows_version((
                s.list_version,
                s.selected,
                compact_w,
                th.dark,
                s.prefs.row_height() as u32,
                s.loading_more,
            ))
            .virtual_rows(
                count,
                est_h,
                |st: &State, idx: usize| match st.list_items.get(idx) {
                    Some(InboxListItem::DayHeader(day, seq)) => format!("hdr-{day}-{seq}").into(),
                    Some(InboxListItem::Thread(ti)) => st
                        .threads
                        .get(*ti)
                        .map(|t| format!("row-{}", t.id))
                        .unwrap_or_else(|| format!("row-idx-{idx}"))
                        .into(),
                    Some(InboxListItem::LoadMore) => "row-load-more".into(),
                    None => format!("empty-{idx}").into(),
                },
                move |st: &State, idx: usize| match st.list_items.get(idx) {
                    Some(InboxListItem::DayHeader(day, seq)) => row()
                        .h(if *seq == 0 { 28.0 } else { 38.0 })
                        .pl(16.0)
                        .pb(5.0)
                        .items_end()
                        .child(text(*day).font(serif_i(14.0, 400.0, 18.0)).color(th.ink3)),
                    Some(InboxListItem::Thread(ti)) => match st.threads.get(*ti) {
                        Some(item) => mail_row(st, th, item, *ti == st.selected, compact_w),
                        None => el(),
                    },
                    Some(InboxListItem::LoadMore) => {
                        let lbl = if st.loading_more {
                            "Loading older mail…".to_string()
                        } else {
                            format!("Load older mail ({} loaded)", st.threads.len())
                        };
                        row()
                            .w_full()
                            .py(14.0)
                            .justify_center()
                            .child(
                                row()
                                    .h(30.0)
                                    .px(14.0)
                                    .radius(8.0)
                                    .items_center()
                                    .fill(th.ink.alpha(if th.dark { 0.08 } else { 0.05 }))
                                    .hover_fill(th.wash)
                                    .on_press(|st: &mut State| st.load_more_if_needed())
                                    .child(text(lbl).font(sans(12.5, 500.0, 16.0)).color(th.ink2)),
                            )
                    }
                    None => el(),
                },
            );
        list = list.child(vrows);
    }

    let list_sheet = sheet(th)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(list_header(s, th, list_w))
        .child(el().w_full().h(1.0).fill(th.line))
        .child(el().h(4.0))
        .child(
            list.key("inbox-list-scroll")
                .scroll(ScrollSpec::default())
                .grow(1.0)
                .min_h(0.0),
        );

    let mut split_row = row()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .pt(GUT)
        .pb(GUT)
        .pr(GUT)
        .child(list_sheet);

    if show_peek {
        // Draggable resize handle between list and right peek pane — remembers separate widths for half & full layouts!
        let handle = row()
            .key("peek-divider")
            .w(10.0)
            .h_full()
            .items_center()
            .justify_center()
            .cursor(Cursor::ResizeEw)
            .on_drag(|st: &mut State, drag: &mut Drag, _| match drag.phase {
                Phase::Down => {
                    st.peek_drag_start = st.peek_width();
                }
                Phase::Move => {
                    let target = st.peek_drag_start - drag.dx;
                    st.prefs.set_peek_width_for(st.win_w, target);
                }
                Phase::Up => {
                    st.prefs.save();
                    st.request_plate_for_active();
                }
            })
            .child(
                el()
                    .w(3.0)
                    .h(44.0)
                    .radius(1.5)
                    .fill(th.ink.alpha(if th.dark { 0.14 } else { 0.12 })),
            );

        split_row = split_row.child(handle).child(peek(s, th, peek_w));
    }

    split_row
}

fn peek(s: &State, th: Th, peek_w: f32) -> El {
    let Some(td) = &s.active_thread else {
        return sheet(th)
            .w(peek_w)
            .h_full()
            .items_center()
            .justify_center()
            .child(text("Select a thread").font(serif_i(15.0, 400.0, 20.0)).color(th.ink3));
    };

    let last = td.messages.last();
    let n = td.messages.len();
    // Single designed HTML emails show their full-bleed Blitz plate; multi-message conversations
    // use the editorial stationery thread peek so you can read the full exchange at a glance.
    let want_html = n == 1 && s.prefs.default_view == DefaultView::Html && last.is_some_and(|m| m.has_html);
    let target_w = PLATE_W;
    let cached_plate = if want_html {
        last.and_then(|m| s.get_plate(&m.id, target_w))
    } else {
        None
    };

    let (reply_to, reply_cc) = crate::audience::reply_people(td, td.messages.len().saturating_sub(1));
    let saved = s.thread_draft(&td.summary.id).map(|d| (d.body_text.lines().next().unwrap_or("").trim().to_string(), d.updated_at));
    let saved = saved.as_ref().map(|(w, t)| (w.as_str(), *t));
    let bar_ink = s.find_account(&td.summary.account_id).map(|a| acct_ink(a, th)).unwrap_or_else(|| all_ink(th));
    let scroll_cell = s.peek_scroll.clone();

    let otp_inline_chip = |code: &str, tid: &str, aink: Color, pth: Th| {
        let c1 = code.to_string();
        let t1 = tid.to_string();
        row()
            .h(26.0)
            .pl(9.0)
            .pr(8.0)
            .gap(7.0)
            .radius(7.0)
            .items_center()
            .fill(aink.alpha(0.12))
            .border(1.0, aink.alpha(0.28))
            .hover_fill(aink.alpha(0.18))
            .on_press_tx(move |st: &mut State, tx| {
                tx.copy(c1.clone());
                if let Some(c) = &st.client {
                    c.send(Cmd::MarkRead { thread_id: t1.clone(), read: true });
                }
                st.show_toast(format!("Copied {c1}"), 2.0);
            })
            .child(icon(ico!("copy"), 12.0, aink))
            .child(text(code.to_string()).font(mono(12.5, 600.0, 15.0)).color(pth.ink))
            .child(text("Copy").font(sans(11.5, 500.0, 14.0)).color(aink))
    };

    // HTML peek: flood the sheet to the email's paper background (and if an old uncached email is
    // still rendering for ~150ms, keep a calm clean paper sheet rather than flashing raw plain text!)
    if let (Some(m), true) = (last, want_html) {
        let pth = theme(false);
        let aink = s
            .find_account(&td.summary.account_id)
            .map(|a| acct_ink(a, pth))
            .unwrap_or_else(|| all_ink(pth));
        let sel_c = aink.alpha(0.24);
        let draw_w = (peek_w - 28.0).max(240.0);
        let paper_bg = cached_plate.map(|p| p.bg).unwrap_or(pth.sheet);

        let mut head = col()
            .w_full()
            .px(20.0)
            .pt(16.0)
            .pb(10.0)
            .child(
                row()
                    .items_center()
                    .gap(8.0)
                    .pb(8.0)
                    .child(match s.stamp_tile(Some(&td.summary.account_id), false) {
                        Some(px) => tile(px, 14.0),
                        None => el().size(14.0, 14.0),
                    })
                    .child(text(td.summary.account_label.clone()).font(sans(12.0, 500.0, 16.0)).color(pth.ink2).grow(1.0))
                    .child(
                        text(if n == 1 { "1 message".into() } else { format!("{n} messages") })
                            .font(sans(12.0, 400.0, 16.0))
                            .color(pth.ink3),
                    ),
            )
            .child(
                text(td.summary.subject.clone())
                    .font(serif(21.0, 500.0, 26.0))
                    .color(pth.ink)
                    .wrap()
                    .selectable(true)
                    .selection_color(sel_c),
            )
            .child(
                row()
                    .pt(6.0)
                    .items_center()
                    .justify_between()
                    .child(
                        text(m.from_name.clone())
                            .font(sans(12.5, 600.0, 16.0))
                            .color(pth.ink2)
                            .truncate()
                            .selectable(true)
                            .selection_color(sel_c),
                    )
                    .child(text(fmt_time_short(m.ts)).font(num(12.0, 400.0, 16.0)).color(pth.ink3)),
            );

        if let Some(code) = &m.otp_code {
            head = head.child(row().pt(10.0).child(otp_inline_chip(code, &td.summary.id, aink, pth)));
        }
        if let Some(ev) = &m.calendar_event {
            head = head.child(col().w_full().pt(10.0).child(view_calendar_card(ev, &m.id, aink, pth, true)));
        }
        if !m.attachments.is_empty() {
            let mut chips = row().gap(6.0).pt(10.0).items_center().wrap();
            for (idx, att) in m.attachments.iter().enumerate() {
                let mid_ql = m.id.clone();
                let all_atts = m.attachments.clone();
                let short = if att.filename.chars().count() > 24 {
                    format!("{}…", att.filename.chars().take(23).collect::<String>())
                } else {
                    att.filename.clone()
                };
                chips = chips.child(
                    row()
                        .h(26.0)
                        .pl(8.0)
                        .pr(9.0)
                        .gap(6.0)
                        .radius(7.0)
                        .items_center()
                        .fill(pth.sheet)
                        .border(1.0, pth.edge)
                        .hover_fill(pth.wash)
                        .on_press(move |st: &mut State| {
                            st.open_quicklook(mid_ql.clone(), all_atts.clone(), idx);
                        })
                        .child(icon(ico!("file-text"), 13.0, pth.ink2))
                        .child(text(short).font(sans(11.5, 500.0, 14.0)).color(pth.ink))
                        .child(text(fmt_bytes(att.size_bytes)).font(mono(10.5, 400.0, 14.0)).color(pth.ink3)),
                );
            }
            head = head.child(chips);
        }

        let plate_view = if let Some(plate) = cached_plate {
            plate_surface(s, "peek-plate", &m.id, plate, draw_w, aink, pth)
        } else {
            row()
                .w(draw_w)
                .h(180.0)
                .items_center()
                .justify_center()
                .child(text("Rendering…").font(serif_i(14.5, 400.0, 18.0)).color(pth.ink4))
        };

        return sheet(th)
            .fill(paper_bg)
            .w(peek_w)
            .h_full()
            .child(
                col()
                    .key("peek-scroll")
                    .w_full()
                    .items_center()
                    .pb(16.0)
                    .child(head)
                    .child(el().w_full().h(1.0).fill(pth.line))
                    .child(el().h(8.0))
                    .child(plate_view)
                    .scroll(ScrollSpec::default())
                    .on_scroll_offset(move |pos: ScrollPos| {
                        scroll_cell.set((pos.offset[1], pos.max[1]));
                    })
                    .grow(1.0)
                    .min_h(0.0),
            )
            .child(peek_footer(pth, &s.mailbox, &reply_to, &reply_cc, saved, bar_ink, td.summary.has_attachments));
    }

    // Multi-message conversations & plain-text correspondence use Fable's editorial stationery peek.
    let aink = s
        .find_account(&td.summary.account_id)
        .map(|a| acct_ink(a, th))
        .unwrap_or_else(|| all_ink(th));
    let content = peek_thread(s, td, aink, th);

    sheet(th)
        .w(peek_w)
        .h_full()
        .child(
            content
                .key("peek-scroll")
                .scroll(ScrollSpec::default())
                .on_scroll_offset(move |pos: ScrollPos| {
                    scroll_cell.set((pos.offset[1], pos.max[1]));
                })
                .grow(1.0)
                .min_h(0.0),
        )
        .child(peek_footer(th, &s.mailbox, &reply_to, &reply_cc, saved, bar_ink, td.summary.has_attachments))
}

fn peek_footer(th: Th, mailbox: &str, to: &[Person], all_cc: &[Person], saved: Option<(&str, i64)>, aink: Color, files: bool) -> El {
    let folder = matches!(mailbox, "spam" | "trash");
    let look = if files { hint("Q", "files", th) } else { el() };
    col()
        .px(14.0)
        .pb(12.0)
        .pt(8.0)
        .gap(10.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], th.line)
        .child(reply_bar(to, all_cc, saved, BarTail::None, aink, th))
        .child(
            row()
                .px(4.0)
                .gap(12.0)
                .items_center()
                .child(hint("Enter", "open", th))
                // in Spam and Trash the one thing to do is take a thread back
                .child(hint("E", if folder || mailbox == "done" { "back to the inbox" } else { "archive" }, th))
                .child(if folder { el() } else { hint("M", "read", th) })
                .child(if folder { el() } else { hint("S", "snooze", th) })
                .child(look)
                .child(el().grow(1.0))
                .child(hint("↑↓", "scroll", th))
                .child(hint("J/K", "next", th)),
        )
}
