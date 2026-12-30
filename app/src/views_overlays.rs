//! Floating dropdowns (account switcher, send-from selector), Ctrl+K command bar,
//! well-organized Settings screen, and `?` keybinding reference modal.

use crate::client::Cmd;
use crate::config::{DefaultView, Density, ThemeMode};
use crate::ico;
use crate::plate::open_url_safe;
use crate::state::{Screen, SettingsTab, State};
use crate::theme::{
    GUT, Th, acct_ink, all_ink, fmt_time_short, icon, keycap, mono, now_unix, num, sans, serif,
    serif_i, sheet, tile,
};
use rune::tok::motion;
use rune::{Color, El, Key, ScrollSpec, col, el, row, text, text_input};

// ───────────────────────────────────────────────────────────── dropdowns

pub fn account_switcher_menu(s: &State, th: Th, top: f32) -> El {
    let mut items = col().gap(2.0);
    let total_unread: i64 = s.status.accounts.iter().map(|a| a.unread_count).sum();
    let all_on = s.scope.is_none();

    let mut all_row = row()
        .h(34.0)
        .px(8.0)
        .gap(10.0)
        .radius(7.0)
        .items_center()
        .hover_fill(th.wash)
        .on_press(|st: &mut State| st.set_scope(None))
        .child(match s.stamp_tile(None, th.dark) {
            Some(px) => tile(px, 18.0),
            None => el().size(18.0, 18.0),
        })
        .child(
            col()
                .grow(1.0)
                .child(text("All inboxes").font(sans(12.5, if all_on { 600.0 } else { 500.0 }, 15.0)).color(th.ink))
                .child(text(format!("{} accounts", s.status.accounts.len())).font(sans(11.0, 400.0, 13.0)).color(th.ink3)),
        );
    if total_unread > 0 {
        all_row = all_row.child(text(format!("{total_unread}")).font(num(11.5, 500.0, 14.0)).color(th.ink3));
    }
    all_row = all_row.child(keycap("0", th));
    if all_on || s.dropdown_selected == 0 {
        all_row = all_row.fill(th.ink.alpha(if s.dropdown_selected == 0 {
            if th.dark { 0.13 } else { 0.08 }
        } else if th.dark {
            0.07
        } else {
            0.045
        }));
    }
    items = items.child(all_row).child(el().h(1.0).my(3.0).fill(th.line));

    for (idx, a) in s.status.accounts.iter().enumerate() {
        let on = s.scope.as_deref() == Some(a.id.as_str());
        let focused = s.dropdown_selected == idx + 1;
        let aid = a.id.clone();
        let mut r = row()
            .h(34.0)
            .px(8.0)
            .gap(10.0)
            .radius(7.0)
            .items_center()
            .hover_fill(th.wash)
            .on_press(move |st: &mut State| st.set_scope(Some(aid.clone())))
            .child(match s.stamp_tile(Some(&a.id), th.dark) {
                Some(px) => tile(px, 18.0),
                None => el().size(18.0, 18.0),
            })
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(text(a.label.clone()).font(sans(12.5, if on || focused { 600.0 } else { 500.0 }, 15.0)).color(th.ink))
                    .child(text(a.email.clone()).font(sans(11.0, 400.0, 13.0)).color(th.ink3).truncate()),
            );
        if a.unread_count > 0 {
            r = r.child(text(format!("{}", a.unread_count)).font(num(11.5, 500.0, 14.0)).color(th.ink3));
        }
        if idx < 8 {
            r = r.child(keycap(&format!("{}", idx + 1), th));
        }
        if on || focused {
            r = r.fill(th.ink.alpha(if focused {
                if th.dark { 0.13 } else { 0.08 }
            } else if th.dark {
                0.07
            } else {
                0.045
            }));
        }
        items = items.child(r);
    }

    el()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .on_press(|st: &mut State| st.dropdown = None)
        .child(
            col()
                .absolute(10.0 + crate::state::STRIP_W, 56.0 + top)
                .w(268.0)
                .padding(6.0)
                .radius(12.0)
                .fill(th.sheet)
                .border(1.0, th.edge)
                .shadow(4.0, 18.0, th.shadow.alpha(if th.dark { 0.55 } else { 0.14 }))
                .child(items),
        )
}

pub fn send_from_menu(s: &State, th: Th, top: f32) -> El {
    let cur_id = s.active_sending_account().map(|a| a.id.clone());
    let mut items = col().gap(2.0);
    for (idx, a) in s.status.accounts.iter().enumerate() {
        let on = cur_id.as_deref() == Some(a.id.as_str());
        let focused = s.dropdown_selected == idx;
        let a_clone = a.clone();
        let mut r = row()
            .h(36.0)
            .px(10.0)
            .gap(10.0)
            .radius(7.0)
            .items_center()
            .hover_fill(th.wash)
            .on_press(move |st: &mut State| {
                st.compose_acct = idx;
                if let Some(td) = &mut st.active_thread {
                    td.summary.account_id = a_clone.id.clone();
                    td.summary.account_label = a_clone.label.clone();
                    td.summary.account_email = a_clone.email.clone();
                }
                st.dropdown = None;
                st.refresh_autocomplete_account();
            })
            .child(match s.stamp_tile(Some(&a.id), th.dark) {
                Some(px) => tile(px, 18.0),
                None => el().size(18.0, 18.0),
            })
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(text(a.label.clone()).font(sans(12.5, if on || focused { 600.0 } else { 500.0 }, 15.0)).color(th.ink))
                    .child(text(a.email.clone()).font(sans(11.0, 400.0, 13.0)).color(th.ink3).truncate()),
            );
        if on || focused {
            r = r.fill(th.ink.alpha(if focused {
                if th.dark { 0.13 } else { 0.08 }
            } else if th.dark {
                0.07
            } else {
                0.045
            }));
        }
        if on {
            r = r.child(icon(ico!("check"), 14.0, th.ink));
        }
        items = items.child(r);
    }

    let menu_x = (s.rail_width() + (s.win_w - s.rail_width()) * 0.5 - 320.0).max(s.rail_width() + 24.0);
    let menu_y = (if s.screen == Screen::Compose { 126.0 } else { 220.0 }) + top;

    el()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .on_press(|st: &mut State| st.dropdown = None)
        .child(
            col()
                .absolute(menu_x, menu_y)
                .w(300.0)
                .padding(6.0)
                .radius(12.0)
                .fill(th.sheet)
                .border(1.0, th.edge)
                .shadow(4.0, 18.0, th.shadow.alpha(if th.dark { 0.55 } else { 0.14 }))
                .child(text("Send from").font(sans(11.0, 500.0, 14.0)).color(th.ink3).px(8.0).py(4.0))
                .child(items),
        )
}

// ───────────────────────────────────────────────────────────── Ctrl+K command palette

#[derive(Clone)]
pub enum CmdAction {
    CopyOtp(bool),
    Compose,
    SyncNow,
    OpenSettings,
    OpenHelp,
    SetTheme(ThemeMode),
    ToggleDefaultView,
    TogglePeek,
    ToggleDensity,
    SetScope(Option<String>),
    SetMailbox(String),
    SetSplit(String),
    Archive,
    UndoArchive,
    Unsubscribe,
    MuteSender,
    QuickLook,
    Snooze(i64),
    ToggleRead,
    Reply(bool),
    OpenThread(String),
    /// Something done to the message the keys are on.
    Msg(crate::menu::Act),
}

#[derive(Clone)]
pub struct CmdEntry {
    pub group: &'static str,
    pub title: String,
    pub subtitle: String,
    pub shortcut: Option<&'static str>,
    pub action: CmdAction,
}

pub fn build_commands(s: &State) -> Vec<CmdEntry> {
    let q = s.cmd_edit.text.trim().to_ascii_lowercase();
    let mut all = Vec::new();
    if let Some(otp) = s.active_otp() {
        all.push(CmdEntry {
            group: "Verification code",
            title: format!("Copy OTP {} ({})", otp.code, otp.service),
            subtitle: format!("{} · press Y from anywhere", otp.account_label),
            shortcut: Some("Y"),
            action: CmdAction::CopyOtp(false),
        });
        all.push(CmdEntry {
            group: "Verification code",
            title: format!("Copy OTP {} & archive email", otp.code),
            subtitle: format!("Copy {} and archive from {}", otp.service, otp.account_label),
            shortcut: Some("Shift Y"),
            action: CmdAction::CopyOtp(true),
        });
    }
    // Everything the message menu offers, when a thread is open.
    if s.screen == Screen::Thread {
        for it in crate::menu::msg_actions(s) {
            all.push(CmdEntry {
                group: "This message",
                title: it.label,
                subtitle: "The message the keys are on (the latest when none is focused)".into(),
                shortcut: Some(it.key),
                action: CmdAction::Msg(it.act),
            });
        }
    }
    all.extend([
        CmdEntry { group: "Actions", title: "Compose new message".into(), subtitle: "Start a new email in your sending pocket".into(), shortcut: Some("C"), action: CmdAction::Compose },
        CmdEntry { group: "Actions", title: "Sync all accounts now".into(), subtitle: "Force delta sync across all connected mailboxes".into(), shortcut: Some("N"), action: CmdAction::SyncNow },
        CmdEntry { group: "Actions", title: "Archive thread".into(), subtitle: "Move focused thread to Archive · press U to undo".into(), shortcut: Some("E"), action: CmdAction::Archive },
        CmdEntry { group: "Actions", title: "Unsubscribe from list".into(), subtitle: "RFC 8058 one-click / mailto / web unsubscribe & archive".into(), shortcut: Some("X"), action: CmdAction::Unsubscribe },
        CmdEntry { group: "Actions", title: "Mute sender".into(), subtitle: "Auto-archive all current and future mail from this sender".into(), shortcut: Some("Shift X"), action: CmdAction::MuteSender },
        CmdEntry { group: "Actions", title: "Quick Look attachment".into(), subtitle: "Preview PDF, image, or text attachment inline".into(), shortcut: Some("Q"), action: CmdAction::QuickLook },
        CmdEntry { group: "Actions", title: "Reply".into(), subtitle: "Reply to focused thread".into(), shortcut: Some("R"), action: CmdAction::Reply(false) },
        CmdEntry { group: "Actions", title: "Reply all".into(), subtitle: "Reply to all participants".into(), shortcut: Some("A"), action: CmdAction::Reply(true) },
        CmdEntry { group: "Actions", title: "Toggle read / unread".into(), subtitle: "Flip unread state on focused thread".into(), shortcut: Some("M"), action: CmdAction::ToggleRead },
        CmdEntry { group: "Actions", title: "Snooze until…".into(), subtitle: "Pick when the thread comes back".into(), shortcut: Some("S"), action: CmdAction::Msg(crate::menu::Act::SnoozeMenu) },
        CmdEntry { group: "Actions", title: "Star or unstar".into(), subtitle: "Starred threads are under Starred in the rail (G R)".into(), shortcut: Some("*"), action: CmdAction::Msg(crate::menu::Act::StarToggle) },
        CmdEntry { group: "Actions", title: "Move to a tab…".into(), subtitle: "Important, Receipts or Newsletters; or file the sender for good".into(), shortcut: Some("Shift T"), action: CmdAction::Msg(crate::menu::Act::MoveMenu) },
        CmdEntry { group: "Actions", title: "Mark all unread as read…".into(), subtitle: "Every unread thread in this view, after one question".into(), shortcut: None, action: CmdAction::Msg(crate::menu::Act::AllReadAsk) },
        CmdEntry { group: "Actions", title: "Select everything shown".into(), subtitle: "Then E, M, S or * act on all of it".into(), shortcut: Some("Ctrl A"), action: CmdAction::Msg(crate::menu::Act::SelectAll) },
        CmdEntry { group: "Actions", title: "Undo".into(), subtitle: "Take back the last archive, snooze, read, star or move".into(), shortcut: Some("U"), action: CmdAction::UndoArchive },
        CmdEntry { group: "Actions", title: "Snooze 4 hours".into(), subtitle: "Resurface later today".into(), shortcut: None, action: CmdAction::Snooze(4) },
        CmdEntry { group: "Actions", title: "Snooze until tomorrow".into(), subtitle: "Resurface in 18 hours".into(), shortcut: None, action: CmdAction::Snooze(18) },
        CmdEntry { group: "Actions", title: "Snooze 1 week".into(), subtitle: "Resurface in 7 days".into(), shortcut: None, action: CmdAction::Snooze(168) },
        CmdEntry { group: "Appearance", title: "Theme: Light (enamel & paper)".into(), subtitle: "Switch to cool enamel light theme".into(), shortcut: None, action: CmdAction::SetTheme(ThemeMode::Light) },
        CmdEntry { group: "Appearance", title: "Theme: Dark (warm charcoal tweed)".into(), subtitle: "Switch to warm charcoal dark theme".into(), shortcut: None, action: CmdAction::SetTheme(ThemeMode::Dark) },
        CmdEntry { group: "Appearance", title: "Theme: Follow system".into(), subtitle: "Match desktop light/dark appearance".into(), shortcut: None, action: CmdAction::SetTheme(ThemeMode::System) },
        CmdEntry { group: "Appearance", title: "Toggle HTML / Plain reader".into(), subtitle: "Switch between Blitz HTML (As sent) and Plain serif".into(), shortcut: Some("P"), action: CmdAction::ToggleDefaultView },
        CmdEntry { group: "Appearance", title: "Toggle right-hand peek pane".into(), subtitle: "Show or hide the reading sidebar in inbox".into(), shortcut: Some("V"), action: CmdAction::TogglePeek },
        CmdEntry { group: "Appearance", title: "Toggle row density".into(), subtitle: "Switch between Comfortable (38pt) and Compact (32pt)".into(), shortcut: None, action: CmdAction::ToggleDensity },
        CmdEntry { group: "Navigate", title: "Open Settings".into(), subtitle: "Appearance, accounts, sending, shortcuts".into(), shortcut: Some(","), action: CmdAction::OpenSettings },
        CmdEntry { group: "Navigate", title: "Keyboard shortcuts".into(), subtitle: "Show full keybinding reference".into(), shortcut: Some("?"), action: CmdAction::OpenHelp },
        CmdEntry { group: "Accounts", title: "All inboxes".into(), subtitle: format!("Unified across {} accounts", s.status.accounts.len()), shortcut: Some("0"), action: CmdAction::SetScope(None) },
    ]);

    for (idx, a) in s.status.accounts.iter().enumerate() {
        let key = match idx {
            0 => Some("1"), 1 => Some("2"), 2 => Some("3"), 3 => Some("4"),
            4 => Some("5"), 5 => Some("6"), 6 => Some("7"), 7 => Some("8"),
            _ => None,
        };
        all.push(CmdEntry {
            group: "Accounts",
            title: format!("Switch to {}", a.label),
            subtitle: a.email.clone(),
            shortcut: key,
            action: CmdAction::SetScope(Some(a.id.clone())),
        });
    }

    for (label, key) in [
        ("Go to Inbox", "inbox"),
        ("Go to Needs you", "needs"),
        ("Go to Awaiting reply", "waiting"),
        ("Go to Snoozed", "snoozed"),
        ("Go to Drafts & Scheduled", "drafts"),
        ("Go to Sent", "sent"),
        ("Go to Archived", "done"),
    ] {
        all.push(CmdEntry {
            group: "Navigate",
            title: label.into(),
            subtitle: "Mailbox".into(),
            shortcut: None,
            action: CmdAction::SetMailbox(key.into()),
        });
    }

    for (label, key) in [
        ("Filter: All mail", "everything"),
        ("Filter: Important", "important"),
        ("Filter: Awaiting reply", "waiting"),
        ("Filter: Receipts", "receipts"),
        ("Filter: Newsletters", "feeds"),
    ] {
        all.push(CmdEntry {
            group: "Navigate",
            title: label.into(),
            subtitle: "Inbox filter".into(),
            shortcut: None,
            action: CmdAction::SetSplit(key.into()),
        });
    }

    // Filter commands first
    let mut matches: Vec<CmdEntry> = if q.is_empty() {
        all.into_iter().take(12).collect()
    } else {
        let terms: Vec<&str> = q.split_whitespace().collect();
        all.into_iter()
            .filter(|e| {
                let hay = format!("{} {} {}", e.group, e.title, e.subtitle).to_ascii_lowercase();
                terms.iter().all(|t| hay.contains(t))
            })
            .take(10)
            .collect()
    };

    // When the user types a query, show ALL matching mail from full-history SQLite FTS5 + live remote search
    // (merged cleanly with instant local inbox hits so results appear on the very first keystroke!)
    if !q.is_empty() {
        let mut seen_ids = std::collections::HashSet::new();
        for t in &s.cmd_mail_results {
            if seen_ids.insert(t.id.clone()) {
                let tag = if t.archived { " · Archived" } else { "" };
                matches.push(CmdEntry {
                    group: "Mail (all history)",
                    title: t.subject.clone(),
                    subtitle: format!(
                        "{} · {} · {}{}",
                        t.sender_name,
                        t.account_label,
                        fmt_time_short(t.last_ts),
                        tag
                    ),
                    shortcut: None,
                    action: CmdAction::OpenThread(t.id.clone()),
                });
            }
            if matches.len() >= 18 {
                break;
            }
        }
        if matches.len() < 16 {
            let terms: Vec<&str> = q.split_whitespace().collect();
            for t in s.all_inbox.iter() {
                if seen_ids.contains(&t.id) {
                    continue;
                }
                let hay = format!("{} {} {} {}", t.sender_name, t.subject, t.snippet, t.account_label).to_ascii_lowercase();
                if terms.iter().all(|w| hay.contains(w)) {
                    seen_ids.insert(t.id.clone());
                    matches.push(CmdEntry {
                        group: "Mail (all history)",
                        title: t.subject.clone(),
                        subtitle: format!("{} · {} · {}", t.sender_name, t.account_label, fmt_time_short(t.last_ts)),
                        shortcut: None,
                        action: CmdAction::OpenThread(t.id.clone()),
                    });
                    if matches.len() >= 16 {
                        break;
                    }
                }
            }
        }
    }

    matches
}

pub fn run_command_action(s: &mut State, action: CmdAction, tx: &mut rune::Tx) {
    s.cmd_open = false;
    s.cmd_edit = rune::TextEdit::new("");
    s.cmd_mail_results.clear();
    s.cmd_selected = 0;
    tx.blur();
    match action {
        CmdAction::CopyOtp(archive) => {
            s.copy_active_otp(archive, tx);
        }
        CmdAction::Compose => s.start_compose(tx),
        CmdAction::SyncNow => {
            s.sync_now(false);
        }
        CmdAction::Msg(act) => crate::menu::run(s, act, tx),
        CmdAction::OpenSettings => s.screen = Screen::Settings,
        CmdAction::OpenHelp => {
            s.help_open = true;
            s.help_page = 0;
        }
        CmdAction::SetTheme(m) => s.set_theme(m),
        CmdAction::ToggleDefaultView => {
            let next = match s.prefs.default_view {
                DefaultView::Html => DefaultView::Plain,
                DefaultView::Plain => DefaultView::Html,
            };
            s.set_default_view(next);
            s.show_toast(
                match next {
                    DefaultView::Html => "Default view: HTML (As sent)",
                    DefaultView::Plain => "Default view: Plain serif",
                },
                1.8,
            );
        }
        CmdAction::TogglePeek => s.toggle_peek(),
        CmdAction::ToggleDensity => {
            let next = match s.prefs.density {
                Density::Comfortable => Density::Compact,
                Density::Compact => Density::Comfortable,
            };
            s.set_density(next);
        }
        CmdAction::SetScope(sc) => s.set_scope(sc),
        CmdAction::SetMailbox(mb) => s.set_mailbox(&mb),
        CmdAction::SetSplit(sp) => s.set_split(&sp),
        CmdAction::Archive => s.archive_current(),
        CmdAction::UndoArchive => s.undo_archive(),
        CmdAction::Unsubscribe => s.unsubscribe_current(),
        CmdAction::MuteSender => s.mute_sender_current(),
        CmdAction::QuickLook => {
            if !s.open_quicklook_active() {
                s.show_toast("No attachments on this thread", 1.8);
            }
        }
        CmdAction::Snooze(h) => s.snooze_current(h),
        CmdAction::ToggleRead => s.toggle_read_current(),
        CmdAction::Reply(all) => {
            s.open_reply(all, tx);
        }
        CmdAction::OpenThread(tid) => {
            s.open_thread_by_id(tid);
        }
    }
}

pub fn view_command_palette(s: &State, th: Th) -> El {
    let items = build_commands(s);
    let sel = s.cmd_selected.min(items.len().saturating_sub(1));
    let w = 580.0f32.min(s.win_w - 48.0);
    let x = ((s.win_w - w) * 0.5).max(16.0);
    let y = (s.win_h * 0.14).max(56.0);

    let mut list = col().gap(2.0).padding(6.0);
    let mut last_group = "";
    for (idx, item) in items.iter().enumerate() {
        if item.group != last_group {
            list = list.child(
                text(item.group)
                    .font(sans(11.0, 500.0, 14.0))
                    .color(th.ink3)
                    .px(10.0)
                    .pt(if last_group.is_empty() { 4.0 } else { 10.0 })
                    .pb(3.0),
            );
            last_group = item.group;
        }
        let active = idx == sel;
        let act = item.action.clone();
        let mut r = row()
            .key(format!("cmd-{idx}"))
            .h(36.0)
            .px(10.0)
            .gap(10.0)
            .radius(8.0)
            .items_center()
            .hover_fill(th.wash)
            .on_press_tx(move |st: &mut State, tx| run_command_action(st, act.clone(), tx))
            .child(
                text(item.title.clone())
                    .font(sans(13.0, if active { 600.0 } else { 500.0 }, 16.0))
                    .color(th.ink)
                    .truncate(),
            )
            .child(
                text(item.subtitle.clone())
                    .font(sans(12.0, 400.0, 16.0))
                    .color(th.ink3)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .truncate(),
            );
        if let Some(sc) = item.shortcut {
            r = r.child(keycap(sc, th));
        }
        if active {
            r = r.fill(th.ink.alpha(if th.dark { 0.10 } else { 0.06 }));
        }
        list = list.child(r);
    }

    if items.is_empty() {
        list = list.child(
            row()
                .h(56.0)
                .items_center()
                .justify_center()
                .child(text("No matching commands or mail").font(serif_i(14.0, 400.0, 18.0)).color(th.ink3)),
        );
    }

    el()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(Color::BLACK.alpha(if th.dark { 0.45 } else { 0.22 }))
        .on_press(|st: &mut State| {
            st.cmd_open = false;
            st.cmd_edit = rune::TextEdit::new("");
        })
        .child(
            col()
                .absolute(x, y)
                .w(w)
                .max_h(s.win_h * 0.68)
                .radius(14.0)
                .fill(th.sheet)
                .border(1.0, th.edge)
                .shadow(10.0, 36.0, th.shadow.alpha(if th.dark { 0.65 } else { 0.20 }))
                .child(
                    row()
                        .h(48.0)
                        .px(14.0)
                        .gap(10.0)
                        .items_center()
                        .child(icon(ico!("magnifying-glass"), 16.0, th.ink2))
                        .child(
                            text_input(&s.cmd_edit, sans(14.5, 400.0, 20.0))
                                .key("cmd-input")
                                .placeholder("Type a command, account, theme, or mail…", th.ink3)
                                .color(th.ink)
                                .grow(1.0)
                                .on_edit(|st: &mut State| &mut st.cmd_edit)
                                .on_input_change(|st: &mut State, _| {
                                    st.cmd_selected = 0;
                                    let q = st.cmd_edit.text.trim().to_string();
                                    if q.len() >= 2 {
                                        if let Some(c) = &st.client {
                                            c.send(Cmd::SearchCmdPalette(q));
                                        }
                                    } else {
                                        st.cmd_mail_results.clear();
                                    }
                                })
                                .on_input_key(|st: &mut State, ev, tx| match ev.key {
                                    Key::Escape => {
                                        st.cmd_open = false;
                                        st.cmd_edit = rune::TextEdit::new("");
                                        st.cmd_mail_results.clear();
                                        st.cmd_selected = 0;
                                        tx.blur();
                                        true
                                    }
                                    Key::Down => {
                                        let len = build_commands(st).len();
                                        if len > 0 {
                                            st.cmd_selected = (st.cmd_selected + 1).min(len - 1);
                                        }
                                        true
                                    }
                                    Key::Up => {
                                        st.cmd_selected = st.cmd_selected.saturating_sub(1);
                                        true
                                    }
                                    Key::Enter => {
                                        let items = build_commands(st);
                                        if let Some(pick) = items.get(st.cmd_selected).or_else(|| items.first()) {
                                            run_command_action(st, pick.action.clone(), tx);
                                        }
                                        true
                                    }
                                    _ => false,
                                }),
                        )
                        .child(keycap("Esc", th)),
                )
                .child(el().w_full().h(1.0).fill(th.line))
                .child(list.scroll(ScrollSpec::default()).max_h(s.win_h * 0.56).min_h(0.0)),
        )
}

// ───────────────────────────────────────────────────────────── Keybindings modal (?)

/// Where the help sheet is being read from.
fn help_here(s: &State) -> crate::keys::Place {
    use crate::keys::Place;
    if s.quicklook.is_some() {
        return Place::Files;
    }
    match s.screen {
        Screen::Thread if s.reply_open => Place::Writing,
        Screen::Thread => Place::Thread,
        Screen::Compose => Place::Writing,
        Screen::Settings => Place::Settings,
        _ => Place::List,
    }
}

/// One line of the help sheet, and one column of it.
const HELP_LINE: f32 = 24.0;
const HELP_COL: f32 = 360.0;
const HELP_COL_GAP: f32 = 28.0;
/// The sheet's padding, heading, rules and foot: everything that is not a column.
const HELP_CHROME: f32 = 135.0;

/// How many columns the window has room for, and how many lines each can hold.
fn help_shape(s: &State) -> (usize, usize) {
    let ncols = if s.win_w - 32.0 >= HELP_COL * 2.0 + HELP_COL_GAP + 48.0 { 2 } else { 1 };
    // one column has no room for the places beside the title: they take a line of their own
    let chrome = HELP_CHROME + if ncols == 1 { 34.0 } else { 0.0 };
    let fit = ((s.win_h - 48.0 - chrome) / HELP_LINE).floor().max(6.0) as usize;
    (fit, ncols)
}

/// The pages of the help sheet as this window sets them, the place you are in first.
pub fn help_page_list(s: &State) -> Vec<crate::keys::PageRef> {
    let (fit, ncols) = help_shape(s);
    crate::keys::help_pages(help_here(s), fit, ncols)
}

/// The help sheet: what you can press where you are, on one page, with the keys that work
/// anywhere beside it. Every other place has a page of its own a Tab away. It is drawn from the
/// same table the keys are read from, so it cannot fall behind, and it is laid out by line count,
/// so it cannot run off the sheet.
pub fn view_help_modal(s: &State, th: Th) -> El {
    use crate::keys::{Cell, cap, current, lay_out, sections};
    let here = help_here(s);
    let (fit, ncols) = help_shape(s);
    let pages = help_page_list(s);
    let at = s.help_page.min(pages.len().saturating_sub(1));
    let page = pages[at];
    let secs = sections(page.place, page.place == here);
    let laid = lay_out(&secs, fit, ncols);
    let columns = &laid[page.part.min(laid.len() - 1)];

    let w = (ncols as f32 * HELP_COL + (ncols as f32 - 1.0) * HELP_COL_GAP + 48.0).min(s.win_w - 32.0);

    let column = |cells: &[Cell]| {
        let mut c = col().w(HELP_COL).shrink().min_w(0.0);
        for cell in cells {
            c = c.child(match *cell {
                Cell::Gap => el().h(HELP_LINE),
                Cell::Head(si) => row().h(HELP_LINE).items_center().child(
                    text(secs[si].title.clone())
                        .font(serif_i(14.0, 400.0, 18.0))
                        .color(if si == 0 { th.ink } else { th.ink3 })
                        .truncate(),
                ),
                Cell::Row(si, ri) => {
                    let r = &secs[si].rows[ri];
                    let mut caps = row().w(112.0).gap(4.0).justify_end().items_center();
                    for b in &r.keys {
                        // a key that can be changed shows the key you press for it now
                        let label = if b.single { cap(current(&s.prefs.keys, b.key)) } else { b.key.to_string() };
                        caps = caps.child(keycap_plain(&label, th));
                    }
                    row().h(HELP_LINE).gap(10.0).items_center().child(caps).child(
                        text(r.what)
                            .font(sans(12.5, 400.0, 16.0))
                            .color(if si == 0 { th.ink } else { th.ink2 })
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .truncate(),
                    )
                }
            });
        }
        c
    };

    // The places, as words: the one on the page is inked, and a press goes to it.
    let mut places = row().gap(2.0).items_center().wrap();
    for place in crate::keys::PAGED {
        let on = place == page.place;
        let to = pages.iter().position(|p| p.place == place).unwrap_or(0);
        places = places.child(
            row()
                .h(24.0)
                .px(7.0)
                .radius(6.0)
                .items_center()
                .hover_fill(th.wash)
                .cursor(rune::Cursor::Pointer)
                .on_press(move |st: &mut State| st.help_page = to)
                .child(text(place.title()).font(serif_i(13.5, 400.0, 18.0)).color(if on { th.ink } else { th.ink3 }).nowrap()),
        );
    }
    let title = text("Keys").font(serif(22.0, 500.0, 26.0)).color(th.ink);
    let close = keycap("Esc", th);
    let head = if ncols == 1 {
        col()
            .gap(8.0)
            .child(row().items_center().child(title).child(el().grow(1.0)).child(close))
            .child(places)
    } else {
        col().child(row().h(26.0).gap(14.0).items_center().child(title).child(places.grow(1.0)).child(close))
    };

    let lines = columns.iter().map(|c| c.len()).max().unwrap_or(0);
    let chrome = HELP_CHROME + if ncols == 1 { 34.0 } else { 0.0 };
    let tallest = chrome + crate::keys::help_lines(here, fit, ncols) as f32 * HELP_LINE;
    let top = ((s.win_h - tallest) * 0.5).max(16.0);

    let mut body = row().gap(HELP_COL_GAP).items_start();
    for cells in columns {
        body = body.child(column(cells));
    }

    let mut foot = row().h(18.0).gap(8.0).items_center().child(
        text("the . key lists what you can do to a row or message · change a key in Settings > Shortcuts")
            .font(serif_i(12.5, 400.0, 16.0))
            .color(th.ink3)
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .truncate(),
    );
    if page.parts > 1 {
        foot = foot.child(text(format!("{} of {}", page.part + 1, page.parts)).font(num(11.5, 400.0, 16.0)).color(th.ink2).nowrap());
    }
    foot = foot.child(keycap("Tab", th)).child(text("next place").font(sans(12.0, 400.0, 16.0)).color(th.ink3).nowrap());

    el().absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(Color::BLACK.alpha(if th.dark { 0.45 } else { 0.22 }))
        .on_press(|st: &mut State| st.help_open = false)
        .child(
            // Centred across the window. Its top edge sits where the tallest page's would if that
            // page were centred, so each page is only as tall as its keys and the heading never moves.
            col().w_full().h_full().items_center().pt(top).child(
                col()
                    .w(w)
                    .padding(24.0)
                    .gap(14.0)
                    .radius(14.0)
                    .fill(th.sheet)
                    .border(1.0, th.edge)
                    .shadow(10.0, 36.0, th.shadow.alpha(if th.dark { 0.65 } else { 0.20 }))
                    .on_press(|_: &mut State| {})
                    .child(head)
                    .child(el().w_full().h(1.0).fill(th.line))
                    .child(body.h(lines as f32 * HELP_LINE))
                    .child(foot),
            ),
        )
}

/// A keycap that shows exactly the text given (the caller has already applied any remap).
fn keycap_plain(label: &str, th: Th) -> El {
    let (bg, bd) = if th.dark { (th.ink.alpha(0.06), th.ink.alpha(0.14)) } else { (th.sheet, th.ink.alpha(0.13)) };
    row()
        .h(18.0)
        .min_w(18.0)
        .px(5.0)
        .radius(5.0)
        .fill(bg)
        .border(1.0, bd)
        .items_center()
        .justify_center()
        .child(text(crate::keys::show_key(label)).font(mono(10.5, 500.0, 14.0)).color(th.ink2).nowrap())
}

// ───────────────────────────────────────────────────────────── Settings screen

pub fn view_settings(s: &State, th: Th) -> El {
    // A tab in the rail: its name, and the number that goes straight to it.
    let tab_btn = |n: usize, tab: SettingsTab| {
        let on = s.settings_tab == tab;
        let r = row()
            .h(32.0)
            .px(12.0)
            .radius(8.0)
            .items_center()
            .on_press(move |st: &mut State| st.set_settings_tab(tab))
            .child(
                text(tab.label())
                    .font(sans(13.0, if on { 600.0 } else { 450.0 }, 16.0))
                    .color(if on { th.ink } else { th.ink2 })
                    .grow(1.0),
            )
            .child(text(n.to_string()).font(num(11.0, 400.0, 14.0)).color(if on { th.ink3 } else { th.ink4 }));
        if on {
            r.fill(th.ink.alpha(if th.dark { 0.09 } else { 0.06 }))
        } else {
            r.hover_fill(th.wash)
        }
    };

    let seg_btn = |label: &'static str, on: bool, f: Box<dyn Fn(&mut State)>| {
        let r = row()
            .h(26.0)
            .px(12.0)
            .radius(6.0)
            .items_center()
            .on_press(move |st: &mut State| f(st))
            .child(
                text(label)
                    .font(sans(12.5, if on { 600.0 } else { 450.0 }, 16.0))
                    .color(if on { th.ink } else { th.ink3 }),
            );
        if on {
            r.fill(th.sheet)
                .border(1.0, th.edge)
                .shadow(1.0, 2.0, th.shadow.alpha(0.08))
        } else {
            r.hover_fill(th.wash)
        }
    };

    let setting_row = |idx: usize, title: &'static str, desc: &'static str, control: El| {
        let focused = s.settings_row == idx;
        let mut r = row()
            .w_full()
            .px(10.0)
            .py(13.0)
            .radius(9.0)
            .items_center()
            .justify_between()
            .gap(16.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], th.line)
            .child(
                col()
                    .grow(1.0)
                    // cap the text column so long descriptions wrap to two lines instead of
                    // stretching the row out under the control
                    .max_w(330.0)
                    .gap(2.0)
                    .child(text(title).font(sans(13.5, if focused { 600.0 } else { 500.0 }, 18.0)).color(th.ink))
                    .child(text(desc).font(sans(12.0, 400.0, 16.0)).color(th.ink3).wrap()),
            )
            .child(control);
        if focused {
            r = r.fill(th.ink.alpha(if th.dark { 0.06 } else { 0.035 }));
        }
        r
    };

    let body = match s.settings_tab {
        SettingsTab::Appearance => {
            let theme_seg = row()
                .padding(3.0)
                .gap(2.0)
                .radius(9.0)
                .fill(th.ink.alpha(if th.dark { 0.07 } else { 0.05 }))
                .child(seg_btn("System", s.prefs.theme == ThemeMode::System, Box::new(|st| st.set_theme(ThemeMode::System))))
                .child(seg_btn("Light", s.prefs.theme == ThemeMode::Light, Box::new(|st| st.set_theme(ThemeMode::Light))))
                .child(seg_btn("Dark", s.prefs.theme == ThemeMode::Dark, Box::new(|st| st.set_theme(ThemeMode::Dark))));
                // EML-38 parked (commented out at the maintainer's request):
                // .child(seg_btn("Custom", s.prefs.theme == ThemeMode::Custom, Box::new(|st| st.set_theme(ThemeMode::Custom))))

            let view_seg = row()
                .padding(3.0)
                .gap(2.0)
                .radius(9.0)
                .fill(th.ink.alpha(if th.dark { 0.07 } else { 0.05 }))
                .child(seg_btn("As sent (HTML)", s.prefs.default_view == DefaultView::Html, Box::new(|st| st.set_default_view(DefaultView::Html))))
                .child(seg_btn("Plain serif", s.prefs.default_view == DefaultView::Plain, Box::new(|st| st.set_default_view(DefaultView::Plain))));

            let dens_seg = row()
                .padding(3.0)
                .gap(2.0)
                .radius(9.0)
                .fill(th.ink.alpha(if th.dark { 0.07 } else { 0.05 }))
                .child(seg_btn("Comfortable", s.prefs.density == Density::Comfortable, Box::new(|st| st.set_density(Density::Comfortable))))
                .child(seg_btn("Compact", s.prefs.density == Density::Compact, Box::new(|st| st.set_density(Density::Compact))));

            let peek_seg = row()
                .padding(3.0)
                .gap(2.0)
                .radius(9.0)
                .fill(th.ink.alpha(if th.dark { 0.07 } else { 0.05 }))
                .child(seg_btn("Shown", s.prefs.show_peek, Box::new(|st| { st.prefs.show_peek = true; st.prefs.save(); })))
                .child(seg_btn("Hidden", !s.prefs.show_peek, Box::new(|st| { st.prefs.show_peek = false; st.prefs.save(); })));

            let images_seg = row()
                .padding(3.0)
                .gap(2.0)
                .radius(9.0)
                .fill(th.ink.alpha(if th.dark { 0.07 } else { 0.05 }))
                .child(seg_btn("Load", s.prefs.load_remote_images, Box::new(|st| st.set_load_remote_images(true))))
                .child(seg_btn("Block", !s.prefs.load_remote_images, Box::new(|st| st.set_load_remote_images(false))));

            let nsfw_seg = row()
                .padding(3.0)
                .gap(2.0)
                .radius(9.0)
                .fill(th.ink.alpha(if th.dark { 0.07 } else { 0.05 }))
                .child(seg_btn("Shown", !s.prefs.hide_nsfw, Box::new(|st| st.set_hide_nsfw(false))))
                .child(seg_btn("Hidden", s.prefs.hide_nsfw, Box::new(|st| st.set_hide_nsfw(true))));

            let motion_seg = row()
                .padding(3.0)
                .gap(2.0)
                .radius(9.0)
                .fill(th.ink.alpha(if th.dark { 0.07 } else { 0.05 }))
                .child(seg_btn("Full", !s.prefs.reduce_motion, Box::new(|st| st.set_reduce_motion(false))))
                .child(seg_btn("Reduced", s.prefs.reduce_motion, Box::new(|st| st.set_reduce_motion(true))));

            let reset_widths = row()
                .h(28.0)
                .px(10.0)
                .radius(7.0)
                .items_center()
                .fill(th.ink.alpha(if th.dark { 0.07 } else { 0.05 }))
                .hover_fill(th.wash)
                .on_press(|st: &mut State| {
                    st.prefs.peek_width_full = 540.0;
                    st.prefs.peek_width_half = 390.0;
                    st.prefs.save();
                    st.show_toast("Reset peek widths", 1.8);
                })
                .child(
                    text(format!(
                        "Half: {:.0}pt · Full: {:.0}pt · Reset",
                        s.prefs.peek_width_half, s.prefs.peek_width_full
                    ))
                    .font(num(12.0, 500.0, 16.0))
                    .color(th.ink2),
                );

            // EML-38 parked: the custom-theme swatch picker, kept for restoration.
            //             // EML-38: two colors in, a full readable theme out. Base sets the stock, accent
            //             // seeds the ink; contrast logic walks every text role to a readable ratio.
            //             let swatches = |row_idx: usize, title: &'static str, desc: &'static str, presets: &'static [&'static str], current: String, is_base: bool| {
            //                 let mut strip = row().gap(6.0).items_center();
            //                 for preset in presets {
            //                     let on = *preset == current;
            //                     let base = *preset;
            //                     let accent = s.prefs.custom_accent.clone();
            //                     let base_cur = s.prefs.custom_base.clone();
            //                     strip = strip.child(
            //                         el()
            //                             .size(22.0, 22.0)
            //                             .radius(6.0)
            //                             .fill(crate::theme::hex(preset))
            //                             .border(if on { 2.0 } else { 1.0 }, if on { th.ink } else { th.edge })
            //                             .hover_fill(crate::theme::hex(preset).mix(th.ink, 0.15))
            //                             .on_press(move |st: &mut State| {
            //                                 if is_base {
            //                                     st.set_custom_colors(base, &accent);
            //                                 } else {
            //                                     st.set_custom_colors(&base_cur, base);
            //                                 }
            //                             }),
            //                     );
            //                 }
            //                 setting_row(row_idx, title, desc, strip)
            //             };

            let appearance = col()
                .max_w(560.0)
                .child(text("Appearance").font(serif(26.0, 500.0, 32.0)).color(th.ink).pb(8.0))
                .child(setting_row(0, "Theme", "Cool enamel light, warm charcoal tweed dark, or follow system", theme_seg));

            // EML-38 parked: the custom base/accent rows (nested under Theme) are commented out.
            // if matches!(s.prefs.theme, ThemeMode::Custom) {
            //     appearance = appearance.child(
            //         col()
            //             .pl(18.0)
            //             .border_sides([0.0, 1.0, 0.0, 0.0], th.line)
            //             .child(swatches(1, "Custom base", "The window stock color; light or dark is derived from it", crate::theme::CUSTOM_BASES, s.prefs.custom_base.clone(), true))
            //             .child(swatches(2, "Custom accent", "Tints the text slightly; contrast logic keeps every role readable", crate::theme::CUSTOM_ACCENTS, s.prefs.custom_accent.clone(), false)),
            //     );
            // }

            appearance
                .child(setting_row(1, "Default message view", "Render HTML emails in-app via Blitz by default, or clean Source Serif 4", view_seg))
                .child(setting_row(2, "List density", "Row height in the inbox list", dens_seg))
                .child(setting_row(3, "Right-hand peek pane", "Show the live email preview beside the inbox list (drag divider to resize)", peek_seg))
                .child(setting_row(4, "Saved peek widths", "Remembered separately for half-screen and Super+Alt+F full-width", reset_widths))
                .child(setting_row(
                    5,
                    "Remote images",
                    "Fetch external images in HTML emails, or block them to prevent tracking pixels",
                    images_seg,
                ))
                .child(setting_row(
                    6,
                    "NSFW mail",
                    "Out of every list, search and notification until Shift H; again puts it away",
                    nsfw_seg,
                ))
                .child(setting_row(
                    7,
                    "Motion",
                    "Full animations, or reduced: travel jumps and brief fades. Off follows the system's reduce-motion setting",
                    motion_seg,
                ))
        }
        SettingsTab::Accounts => {
            let mut list = col()
                .max_w(560.0)
                .child(
                    row()
                        .items_center()
                        .justify_between()
                        .pb(12.0)
                        .child(text("Connected accounts").font(serif(26.0, 500.0, 32.0)).color(th.ink))
                        .child(
                            row()
                                .h(30.0)
                                .px(12.0)
                                .radius(8.0)
                                .items_center()
                                .fill(th.ink)
                                .on_press(|st: &mut State| {
                                    st.sync_now(false);
                                })
                                .child(text("Sync all now").font(sans(12.5, 600.0, 16.0)).color(th.sheet)),
                        ),
                );

            for a in &s.status.accounts {
                let proto = match a.provider.as_str() {
                    "gmail" => "Gmail REST + IMAP IDLE push",
                    "m365_graph" => "Microsoft Graph + IMAP IDLE push",
                    "m365_imap" => "Office 365 IMAP/SMTP + IDLE push",
                    _ => "Demo",
                };
                let synced = match a.last_ok_at.or(a.last_sync_at) {
                    Some(ts) => {
                        let d = (now_unix() - ts).max(0);
                        if d < 60 { format!("synced {d}s ago") } else { format!("synced {}m ago", d / 60) }
                    }
                    None => "not synced yet".into(),
                };
                let prog = if a.remote_total > 0 {
                    if a.backfill_done {
                        format!("{} / {} indexed", a.synced_messages, a.remote_total)
                    } else {
                        format!("indexing {} / {}…", a.synced_messages, a.remote_total)
                    }
                } else {
                    format!("{} msgs", a.synced_messages)
                };
                list = list.child(
                    row()
                        .w_full()
                        .py(12.0)
                        .gap(12.0)
                        .items_center()
                        .border_sides([0.0, 0.0, 1.0, 0.0], th.line)
                        .child(match s.stamp_tile(Some(&a.id), th.dark) {
                            Some(px) => tile(px, 26.0),
                            None => el().size(26.0, 26.0),
                        })
                        .child(
                            col()
                                .grow(1.0)
                                .gap(2.0)
                                .child(
                                    row()
                                        .gap(8.0)
                                        .items_center()
                                        .child(text(a.label.clone()).font(sans(13.5, 600.0, 17.0)).color(th.ink))
                                        .child(text(a.email.clone()).font(sans(12.0, 400.0, 16.0)).color(th.ink3)),
                                )
                                .child(
                                    text(format!("{proto} · {prog} · {synced}")).font(sans(11.5, 400.0, 15.0)).color(th.ink3),
                                )
                                .child(match a.sync_trouble(now_unix()) {
                                    Some((since, todo)) => col()
                                        .pt(3.0)
                                        .gap(1.0)
                                        .child(
                                            text(format!("{since}: {todo}"))
                                                .font(serif_i(13.5, 400.0, 18.0))
                                                .color(th.ink),
                                        )
                                        .child(
                                            text(a.sync_error.clone().unwrap_or_default())
                                                .font(mono(11.0, 400.0, 15.0))
                                                .color(th.ink3)
                                                .wrap()
                                                .selectable(true),
                                        ),
                                    None => el(),
                                }),
                        )
                        .child(text(format!("{} unread", a.unread_count)).font(num(12.0, 500.0, 16.0)).color(th.ink2))
                        .child({
                            // signing in again renews a lapsed sign-in; it is set darker when that is what is wrong
                            let wanted = a.sync_trouble(now_unix()).is_some_and(|(_, todo)| todo == "sign in again");
                            let prov = a.provider.clone();
                            row()
                                .h(26.0)
                                .px(9.0)
                                .radius(6.0)
                                .items_center()
                                .fill(if wanted { th.ink } else { th.ink.alpha(if th.dark { 0.08 } else { 0.05 }) })
                                .hover_fill(if wanted { th.ink } else { th.wash })
                                .on_press(move |st: &mut State| st.start_signin(&prov))
                                .child(
                                    text("Sign in again")
                                        .font(sans(11.5, if wanted { 600.0 } else { 500.0 }, 14.0))
                                        .color(if wanted { th.sheet } else { th.ink2 }),
                                )
                        }),
                );
            }

            // Where a sign-in stands, while one is under way.
            if let Some(p) = s.signin.as_ref().filter(|p| !p.stage.is_empty() && p.stage != "idle") {
                let kind = match p.provider.as_str() {
                    "gmail" => "Google",
                    _ => "Microsoft",
                };
                let mut panel = col().w_full().mt(14.0).px(14.0).py(12.0).gap(6.0).radius(10.0).border(1.0, th.edge);
                panel = match p.stage.as_str() {
                    "done" => panel.child(text(format!("signed in as {}", p.detail)).font(serif_i(15.0, 400.0, 20.0)).color(th.ink)),
                    "failed" => panel
                        .child(text("signing in did not finish").font(serif_i(15.0, 400.0, 20.0)).color(th.ink))
                        .child(text(p.detail.clone()).font(mono(11.0, 400.0, 15.0)).color(th.ink3).wrap().selectable(true)),
                    "code" => {
                        let code = p.code.clone().unwrap_or_default();
                        let url = p.url.clone().unwrap_or_default();
                        panel
                            .child(
                                text(format!("{kind} is waiting for this code on the page that just opened. It is on your clipboard."))
                                    .font(serif_i(15.0, 400.0, 20.0))
                                    .color(th.ink)
                                    .wrap(),
                            )
                            .child(text(code).font(mono(22.0, 500.0, 28.0)).color(th.ink).selectable(true))
                            .child(
                                row().child(
                                    row()
                                        .h(24.0)
                                        .px(9.0)
                                        .radius(6.0)
                                        .items_center()
                                        .fill(th.ink.alpha(if th.dark { 0.08 } else { 0.05 }))
                                        .hover_fill(th.wash)
                                        .on_press(move |_: &mut State| crate::plate::open_url_safe(&url))
                                        .child(text("Open the page again").font(sans(11.5, 500.0, 14.0)).color(th.ink2)),
                                ),
                            )
                    }
                    "browser" => {
                        let url = p.url.clone().unwrap_or_default();
                        panel
                            .child(
                                text(format!("{kind} is waiting for you in the browser page that just opened."))
                                    .font(serif_i(15.0, 400.0, 20.0))
                                    .color(th.ink),
                            )
                            .child(
                                row().child(
                                    row()
                                        .h(24.0)
                                        .px(9.0)
                                        .radius(6.0)
                                        .items_center()
                                        .fill(th.ink.alpha(if th.dark { 0.08 } else { 0.05 }))
                                        .hover_fill(th.wash)
                                        .on_press(move |_: &mut State| crate::plate::open_url_safe(&url))
                                        .child(text("Open the page again").font(sans(11.5, 500.0, 14.0)).color(th.ink2)),
                                ),
                            )
                    }
                    _ => panel.child(text("starting…").font(serif_i(15.0, 400.0, 20.0)).color(th.ink3)),
                };
                list = list.child(panel);
            }

            // Adding an account is the same sign-in, for an address post does not have yet.
            let add = |label: &'static str, what: &'static str, provider: &'static str| {
                row()
                    .w_full()
                    .py(10.0)
                    .gap(12.0)
                    .items_center()
                    .border_sides([0.0, 0.0, 1.0, 0.0], th.line)
                    .child(
                        col()
                            .grow(1.0)
                            .gap(2.0)
                            .child(text(label).font(sans(13.5, 500.0, 17.0)).color(th.ink))
                            .child(text(what).font(sans(12.0, 400.0, 16.0)).color(th.ink3)),
                    )
                    .child(
                        row()
                            .h(26.0)
                            .px(10.0)
                            .radius(6.0)
                            .items_center()
                            .fill(th.ink.alpha(if th.dark { 0.08 } else { 0.05 }))
                            .hover_fill(th.wash)
                            .on_press(move |st: &mut State| st.start_signin(provider))
                            .child(text("Sign in").font(sans(11.5, 500.0, 14.0)).color(th.ink2)),
                    )
            };
            list.child(text("Add an account").font(serif(20.0, 500.0, 26.0)).color(th.ink).pt(24.0).pb(4.0))
                .child(add("Gmail or Google Workspace", "Opens Google's sign-in page in your browser", "gmail"))
                .child(add("Microsoft 365 or Outlook", "Shows a code to enter on Microsoft's sign-in page", "m365_graph"))
                .child(add(
                    "Microsoft 365 over IMAP",
                    "For a school or company that does not allow the usual Microsoft sign-in",
                    "m365_imap",
                ))
        }
        SettingsTab::Sending => crate::settings::view_sending(s, th),
        SettingsTab::Notifications => crate::settings::view_notifications(s, th),
        SettingsTab::Signatures => crate::settings::view_signatures(s, th),
        SettingsTab::Muted => crate::settings::view_muted(s, th),
        SettingsTab::Shortcuts => {
            use crate::keys::{BINDS, Place, cap, current};
            let changed = !s.prefs.keys.is_empty();
            let mut c = col().max_w(700.0).child(
                row()
                    .items_center()
                    .justify_between()
                    .pb(4.0)
                    .child(text("Keyboard shortcuts").font(serif(26.0, 500.0, 32.0)).color(th.ink))
                    .child(if changed {
                        row()
                            .h(26.0)
                            .px(10.0)
                            .radius(6.0)
                            .items_center()
                            .fill(th.ink.alpha(if th.dark { 0.08 } else { 0.05 }))
                            .hover_fill(th.wash)
                            .on_press(|st: &mut State| {
                                st.prefs.keys.clear();
                                crate::keys::publish(&st.prefs.keys);
                                st.prefs.save();
                                st.show_toast("Every key is back to its own", 1.8);
                            })
                            .child(text("Put every key back").font(sans(11.5, 500.0, 14.0)).color(th.ink2))
                    } else {
                        el()
                    }),
            );
            c = c.child(
                text("Press Change, then the key you want. If another shortcut has that key, the two trade. Keys with Ctrl, Enter, arrows and the like are fixed.")
                    .font(sans(12.5, 400.0, 17.0))
                    .color(th.ink3)
                    .pb(8.0)
                    .wrap(),
            );
            for place in [Place::Anywhere, Place::List, Place::Thread, Place::Writing, Place::Files, Place::Settings, Place::Help] {
                c = c.child(text(place.title()).font(serif_i(15.0, 400.0, 20.0)).color(th.ink2).pt(14.0).pb(2.0));
                for b in BINDS.iter().filter(|b| b.place == place && crate::keys::listed(b)) {
                    let waiting = s.rebinding.as_deref() == Some(b.key) && b.single;
                    let moved = b.single && s.prefs.keys.contains_key(b.key);
                    let key = if b.single { cap(current(&s.prefs.keys, b.key)) } else { b.key.to_string() };
                    let mut r = row()
                        .min_h(30.0)
                        .gap(10.0)
                        .items_center()
                        .border_sides([0.0, 0.0, 1.0, 0.0], th.line)
                        .child(text(b.what).font(sans(13.0, 400.0, 17.0)).color(th.ink2).grow(1.0).shrink().min_w(0.0).truncate());
                    if waiting {
                        r = r.child(text("press a key · Esc keeps it").font(serif_i(13.0, 400.0, 18.0)).color(th.ink));
                    } else {
                        if moved {
                            r = r.child(text(format!("was {}", cap(b.key))).font(serif_i(12.5, 400.0, 16.0)).color(th.ink3));
                        }
                        r = r.child(keycap_plain(&key, th));
                    }
                    if b.single {
                        let k = b.key;
                        r = r.child(
                            row()
                                .h(22.0)
                                .w(62.0)
                                .radius(6.0)
                                .items_center()
                                .justify_center()
                                .hover_fill(th.wash)
                                .on_press(move |st: &mut State| {
                                    st.rebinding = if st.rebinding.as_deref() == Some(k) { None } else { Some(k.to_string()) };
                                })
                                .child(text(if waiting { "Cancel" } else { "Change" }).font(sans(11.5, 500.0, 14.0)).color(th.ink3)),
                        );
                    } else {
                        r = r.child(el().w(62.0));
                    }
                    c = c.child(r);
                }
            }
            c
        }
    };

    let sh = sheet(th)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(
            row()
                .h(48.0)
                .px(14.0)
                .items_center()
                .justify_between()
                .border_sides([0.0, 0.0, 1.0, 0.0], th.line)
                .child(
                    row()
                        .gap(8.0)
                        .items_center()
                        .on_press(|st: &mut State| st.screen = Screen::Inbox)
                        .child(icon(ico!("arrow-left"), 16.0, th.ink2))
                        .child(text("Back to mail").font(sans(13.0, 500.0, 16.0)).color(th.ink2)),
                )
                .child(text("Settings").font(sans(13.0, 600.0, 16.0)).color(th.ink)),
        )
        .child(
            row()
                .grow(1.0)
                .min_h(0.0)
                .child(
                    {
                        let mut rail = col().w(180.0).padding(14.0).gap(3.0).border_sides([0.0, 1.0, 0.0, 0.0], th.line);
                        for (i, tab) in SettingsTab::ALL.into_iter().enumerate() {
                            rail = rail.child(tab_btn(i + 1, tab));
                        }
                        let mut hints = col().pl(6.0).gap(1.0);
                        for line in ["Tab tabs · J/K rows", "←/→ change · Enter"] {
                            hints = hints.child(text(line).font(mono(10.0, 400.0, 14.0)).color(th.ink4));
                        }
                        rail.child(el().grow(1.0)).child(hints)
                    },
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .padding(28.0)
                        .child(row().w_full().justify_center().child(body))
                        .scroll(ScrollSpec::default())
                        .min_h(0.0),
                ),
        );

    row().grow(1.0).min_w(0.0).h_full().pt(GUT).pb(GUT).pr(GUT).child(sh)
}

// ───────────────────────────────────────────────────────────── Global OTP floating banner

/// Floating one-click / one-key (`Y`) OTP pill shown over ANY screen or account whenever a fresh
/// verification code arrives across any connected mailbox.
pub fn view_otp_banner(s: &State, th: Th, top: f32) -> Option<El> {
    let otp = s.active_otp()?.clone();
    let aink = s
        .find_account(&otp.account_id)
        .map(|a| acct_ink(a, th))
        .unwrap_or_else(|| all_ink(th));

    let ago_secs = (now_unix() - otp.ts).max(0);
    let age_str = if ago_secs < 60 {
        "just now".to_string()
    } else {
        format!("{}m ago", ago_secs / 60)
    };
    let meta_str = if otp.attempt_count > 1 {
        format!("{} · {} · latest of {}", otp.account_label, age_str, otp.attempt_count)
    } else {
        format!("{} · {}", otp.account_label, age_str)
    };

    let msg_id_dismiss = otp.msg_id.clone();
    let bw = 420.0f32.min(s.win_w - s.rail_width() - 36.0).max(300.0);
    let bx = (s.win_w - bw - 18.0).max(s.rail_width() + 14.0);

    let mut actions = row()
        .gap(5.0)
        .items_center()
        .child(
            row()
                .h(28.0)
                .pl(10.0)
                .pr(7.0)
                .gap(7.0)
                .radius(8.0)
                .items_center()
                .fill(aink)
                .on_press_tx(|st: &mut State, tx| {
                    st.copy_active_otp(false, tx);
                })
                .child(icon(ico!("copy"), 13.0, if th.dark { th.sheet } else { Color::WHITE }))
                .child(
                    text("Copy")
                        .font(sans(12.0, 600.0, 15.0))
                        .color(if th.dark { th.sheet } else { Color::WHITE }),
                )
                .child(
                    row()
                        .h(16.0)
                        .px(4.5)
                        .radius(4.0)
                        .items_center()
                        .fill(Color::BLACK.alpha(0.18))
                        .child(
                            text("Y")
                                .font(mono(10.0, 600.0, 13.0))
                                .color(if th.dark { th.sheet } else { Color::WHITE }),
                        ),
                ),
        )
        .child(
            row()
                .h(28.0)
                .px(8.0)
                .gap(5.0)
                .radius(8.0)
                .items_center()
                .fill(th.ink.alpha(if th.dark { 0.08 } else { 0.05 }))
                .hover_fill(th.wash)
                .on_press_tx(|st: &mut State, tx| {
                    st.copy_active_otp(true, tx);
                })
                .child(icon(ico!("archive"), 13.0, th.ink2))
                .child(text("Copy & archive").font(sans(11.5, 500.0, 14.0)).color(th.ink2)),
        );

    if let Some(url) = otp.verify_url.clone() {
        actions = actions.child(
            row()
                .h(28.0)
                .px(8.0)
                .gap(5.0)
                .radius(8.0)
                .items_center()
                .hover_fill(th.wash)
                .on_press(move |st: &mut State| {
                    open_url_safe(&url);
                    st.show_toast("Opened verification link", 1.8);
                })
                .child(icon(ico!("link"), 13.0, th.ink2))
                .child(text("Verify").font(sans(11.5, 500.0, 14.0)).color(th.ink2)),
        );
    }

    Some(
        col()
            .key("otp-floating-banner")
            .absolute(bx, 16.0 + top)
            .w(bw)
            .px(14.0)
            .py(11.0)
            .gap(9.0)
            .radius(13.0)
            .motion(motion::SNAPPY)
            .fill(th.sheet)
            .border(1.2, aink.alpha(0.45))
            .shadow(8.0, 28.0, th.shadow.alpha(if th.dark { 0.60 } else { 0.16 }))
            .child(
                row()
                    .gap(10.0)
                    .items_center()
                    .child(match s.stamp_tile(Some(&otp.account_id), th.dark) {
                        Some(px) => tile(px, 20.0),
                        None => el().size(20.0, 20.0),
                    })
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(1.0)
                            .child(
                                row()
                                    .gap(8.0)
                                    .items_center()
                                    .child(text(otp.service.clone()).font(sans(13.0, 600.0, 16.0)).color(th.ink).truncate())
                                    .child(
                                        text(otp.code.clone())
                                            .font(mono(16.0, 700.0, 20.0))
                                            .color(aink),
                                    ),
                            )
                            .child(text(meta_str).font(sans(11.5, 400.0, 14.0)).color(th.ink3).truncate()),
                    )
                    .child(
                        row()
                            .size(22.0, 22.0)
                            .radius(6.0)
                            .items_center()
                            .justify_center()
                            .hover_fill(th.wash)
                            .on_press(move |st: &mut State| {
                                st.dismissed_otp_id = Some(msg_id_dismiss.clone());
                            })
                            .child(icon(ico!("x"), 12.0, th.ink3)),
                    ),
            )
            .child(actions),
    )
}

// ───────────────────────────────────────────────────────────── Two-key `g` navigation chord hint

pub fn view_go_chord_bar(s: &State, th: Th) -> Option<El> {
    if !s.go_mode {
        return None;
    }
    let needs = s.status.mailbox_counts.needs.is_some();
    let items: &[(&str, &str)] = &[
        ("I", "Inbox"),
        ("N", "Needs you"),
        ("W", "Awaiting"),
        ("S", "Snoozed"),
        ("D", "Drafts"),
        ("T", "Sent"),
        ("A", "Archived"),
        ("R", "Starred"),
        ("P", "Spam"),
        ("X", "Trash"),
        ("G", "Top"),
    ];
    let mut r = row()
        .h(34.0)
        .px(12.0)
        .gap(10.0)
        .radius(10.0)
        .items_center()
        .fill(th.sheet)
        .border(1.0, th.edge)
        .shadow(6.0, 22.0, th.shadow.alpha(if th.dark { 0.55 } else { 0.16 }))
        .child(text("Go to").font(sans(12.0, 600.0, 15.0)).color(th.ink2));
    for &(k, lbl) in items.iter().filter(|(k, _)| *k != "N" || needs) {
        r = r.child(
            row()
                .gap(4.0)
                .items_center()
                .child(keycap(k, th))
                .child(text(lbl).font(sans(12.0, 450.0, 15.0)).color(th.ink)),
        );
    }
    let gx = ((s.win_w - if needs { 590.0 } else { 490.0 }) * 0.5).max(s.rail_width() + 14.0);
    let gy = (s.win_h - 52.0).max(20.0);
    Some(r.absolute(gx, gy))
}
