mod audience;
mod client;
mod composer;
mod config;
mod field;
mod keys;
mod menu;
mod plate;
mod quicklook;
mod recipients;
mod settings;
mod source_view;
mod state;
mod theme;
mod triage;
mod thread_cards;
mod views_inbox;
mod views_overlays;
mod views_reader;

use client::{Client, Cmd};
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, Waker, col, el, row, text};
use state::{Dropdown, ReaderMode, Screen, SettingsTab, State, TILE_PT};
use theme::{FONT_INTER, FONT_MONO, FONT_MONO_M, FONT_SERIF, FONT_SERIF_I, H, W, sans, theme};
use views_overlays::{build_commands, run_command_action};

fn setup(s: &mut State, waker: Waker) {
    keys::set_hiding(s.prefs.hide_nsfw);
    keys::publish(&s.prefs.keys);
    let client = Client::spawn(s.api_url.clone(), waker);
    client.send(Cmd::LoadAllInbox);
    client.send(Cmd::LoadDrafts);
    s.client = Some(client);
    // opening the window checks for mail once, without saying so
    s.sync_now(true);
    s.request_plate_for_active();
    // a thread put on screen before the client existed (snapshot scenes) still gets its pictures
    if let Some(td) = s.active_thread.clone() {
        s.pictures.clear();
        s.request_pictures(&td);
    }
    if s.snap_quicklook {
        s.open_quicklook_active();
    }
}

fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let mut changed = s.drain_events();
    if s.screen == Screen::Settings && s.sig_edit.len() < s.status.accounts.len() {
        s.prepare_signature_settings();
        changed = true;
    }
    if let Some(text) = s.copy_pending.take() {
        tx.copy(text);
        changed = true;
    }
    if std::mem::take(&mut s.blur_pending) {
        tx.blur();
        changed = true;
    }
    // Twice, a tick apart: the first lands with the new rows, the second after they are laid out.
    if s.list_top_pending > 0 {
        s.list_top_pending -= 1;
        s.peek_target_y = 0.0;
        tx.scroll_to_with("inbox-list-scroll", 0.0, 0.0, rune::tok::motion::SNAPPY);
        tx.scroll_to_with("peek-scroll", 0.0, 0.0, rune::tok::motion::SNAPPY);
        changed = true;
    }
    if std::mem::take(&mut s.show_selected_pending) {
        if let Some(t) = s.threads.get(s.selected) {
            tx.scroll_into_view_in("inbox-list-scroll", format!("row-{}", t.id));
        }
        changed = true;
    }
    if s.poll_autocomplete_debounce(tx) {
        changed = true;
    }
    if s.expire_toast() {
        changed = true;
    } else if let Some(until) = s.toast_until {
        let now = std::time::Instant::now();
        if until > now {
            tx.wake_after(until - now);
        }
    }
    if clock - s.poll_tick > 60.0 {
        s.poll_tick = clock;
        changed = true;
    }
    changed
}

/// Keys pass through the remap first: a shortcut given another key answers to that key, and
/// the key it gave up does nothing unless another shortcut took it.
fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // Settings is waiting for a new key
    if let Some(default) = s.rebinding.clone() {
        match &ev.key {
            Key::Escape => s.rebinding = None,
            Key::Text(t) if t.chars().count() == 1 && t != " " && !ev.mods.cmd && !ev.mods.alt => {
                keys::assign(&mut s.prefs.keys, &default, t);
                keys::publish(&s.prefs.keys);
                s.prefs.save();
                s.rebinding = None;
                s.show_toast(format!("Now on {}", keys::cap(t)), 1.8);
            }
            _ => {}
        }
        return true;
    }
    let typing = s.search_open || (s.screen == Screen::Thread && s.reply_open) || s.screen == Screen::Compose;
    if let (Key::Text(t), false, false) = (&ev.key, typing || ev.mods.cmd || ev.mods.alt, s.prefs.keys.is_empty()) {
        match keys::meaning(&s.prefs.keys, t) {
            None => return true,
            Some(m) if &m != t => {
                let mut as_default = ev.clone();
                as_default.key = Key::Text(m);
                return on_key_default(s, &as_default, tx);
            }
            _ => {}
        }
    }
    on_key_default(s, ev, tx)
}

fn on_key_default(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // Shift H shows or hides NSFW mail from anywhere you are not typing, the viewer included:
    // putting it away has to work in one press wherever you are.
    if s.prefs.hide_nsfw && ev.key == Key::Text("H".into()) && !ev.mods.cmd && !ev.mods.alt {
        let typing = s.search_open || s.cmd_open || (s.screen == Screen::Thread && s.reply_open) || s.screen == Screen::Compose;
        if !typing {
            s.toggle_nsfw_shown();
            tx.blur();
            return true;
        }
    }
    // The viewer owns the keys while it is open: arrows, J/K and Space scroll, ←/→ step pages,
    // [ and ] walk the thread's files, + - 0 zoom, S saves, O opens outside, Esc or Q closes.
    if s.quicklook.is_some() {
        match &ev.key {
            Key::Escape => s.close_quicklook(),
            Key::Down => s.quicklook_scroll(140.0, tx),
            Key::Up => s.quicklook_scroll(-140.0, tx),
            Key::PageDown => s.quicklook_page_scroll(1.0, tx),
            Key::PageUp => s.quicklook_page_scroll(-1.0, tx),
            Key::Home => s.quicklook_scroll(-1.0e7, tx),
            Key::End => s.quicklook_scroll(1.0e7, tx),
            Key::Left => s.quicklook_step_page(-1, tx),
            Key::Right => s.quicklook_step_page(1, tx),
            Key::Tab => s.quicklook_step_file(if ev.mods.shift { -1 } else { 1 }, tx),
            Key::Text(t) if !ev.mods.cmd && !ev.mods.alt => match t.as_str() {
                "q" => s.close_quicklook(),
                "j" => s.quicklook_scroll(140.0, tx),
                "k" => s.quicklook_scroll(-140.0, tx),
                " " => s.quicklook_page_scroll(if ev.mods.shift { -1.0 } else { 1.0 }, tx),
                "g" => s.quicklook_scroll(-1.0e7, tx),
                "G" => s.quicklook_scroll(1.0e7, tx),
                "]" => s.quicklook_step_file(1, tx),
                "[" => s.quicklook_step_file(-1, tx),
                "+" | "=" => s.quicklook_zoom(0.2, tx),
                "-" => s.quicklook_zoom(-0.2, tx),
                "0" => s.quicklook_zoom(0.0, tx),
                "o" => s.quicklook_open_external(),
                "S" => {
                    let items: Vec<(String, usize, String)> = match &s.quicklook {
                        Some(q) => q.items.iter().map(|i| (i.msg_id.clone(), i.att_idx, i.meta.filename.clone())).collect(),
                        None => return true,
                    };
                    let opts = rune::FileDialogOptions { title: format!("Save all {} files into…", items.len()), ..Default::default() };
                    tx.open_folder(opts, move |st: &mut State, res, _| {
                        if let Ok(Some(dir)) = res {
                            if let Some(c) = &st.client {
                                c.send(Cmd::SaveAttachments { items: items.clone(), dir });
                            }
                        }
                    });
                }
                "s" => {
                    let (mid, idx, name) = match &s.quicklook {
                        Some(q) => (q.msg_id().to_string(), q.att_idx(), q.current_meta().map(|m| m.filename.clone()).unwrap_or_default()),
                        None => return true,
                    };
                    let opts = rune::FileDialogOptions { title: "Save attachment".into(), file_name: Some(name), ..Default::default() };
                    tx.save_file(opts, move |st: &mut State, res, _| {
                        if let Ok(Some(dest)) = res {
                            if let Some(c) = &st.client {
                                c.send(Cmd::SaveAttachment { msg_id: mid.clone(), att_idx: idx, dest });
                            }
                        }
                    });
                }
                _ => {}
            },
            // Ctrl+C and the like fall through
            _ => return false,
        }
        return true;
    }

    // The help sheet turns its pages with Tab or the arrows; every other key is still the app's.
    if s.help_open && !ev.mods.cmd && !ev.mods.alt {
        let back = match &ev.key {
            Key::Tab => Some(ev.mods.shift),
            Key::Right => Some(false),
            Key::Left => Some(true),
            _ => None,
        };
        if let Some(back) = back {
            let n = views_overlays::help_page_list(s).len().max(1);
            let at = s.help_page.min(n - 1);
            s.help_page = if back { (at + n - 1) % n } else { (at + 1) % n };
            return true;
        }
    }

    // Ctrl+K / Cmd+K toggles the command bar from anywhere
    if ev.key == Key::Command('k') {
        s.dropdown = None;
        s.help_open = false;
        s.go_mode = false;
        s.plate_sel.context_menu = None;
        s.cmd_open = !s.cmd_open;
        s.cmd_selected = 0;
        if s.cmd_open {
            s.cmd_edit = rune::TextEdit::new("");
            tx.focus_when_shown("cmd-input", false);
        }
        return true;
    }

    // Ctrl+, opens Settings from anywhere
    if ev.key == Key::Command(',') {
        s.cmd_open = false;
        s.help_open = false;
        s.dropdown = None;
        s.go_mode = false;
        s.plate_sel.context_menu = None;
        s.screen = if s.screen == Screen::Settings { Screen::Inbox } else { Screen::Settings };
        s.settings_row = 0;
        return true;
    }

    // Command bar owns Up/Down/Enter/Esc while open
    if s.cmd_open {
        match ev.key {
            Key::Escape => {
                s.cmd_open = false;
                s.cmd_edit = rune::TextEdit::new("");
                s.cmd_mail_results.clear();
                tx.blur();
                return true;
            }
            Key::Down => {
                let len = build_commands(s).len();
                if len > 0 && s.cmd_selected + 1 < len {
                    s.cmd_selected += 1;
                }
                return true;
            }
            Key::Up => {
                if s.cmd_selected > 0 {
                    s.cmd_selected -= 1;
                }
                return true;
            }
            Key::Enter => {
                let items = build_commands(s);
                if let Some(pick) = items.get(s.cmd_selected).or_else(|| items.first()) {
                    run_command_action(s, pick.action.clone(), tx);
                }
                return true;
            }
            _ => return false,
        }
    }

    if s.source_view.is_some() {
        return source_view::source_key(s, ev, tx);
    }

    // An open menu takes every key.
    if s.menu.is_some() {
        return menu::menu_key(s, ev, tx);
    }

    // Open Account Switcher / Send-From dropdowns support full keyboard nav (Up/Down/j/k/Enter/Esc)
    if s.dropdown.is_some() {
        let len = s.dropdown_len();
        match &ev.key {
            Key::Escape => {
                s.dropdown = None;
                return true;
            }
            Key::Down => {
                if len > 0 {
                    s.dropdown_selected = (s.dropdown_selected + 1) % len;
                }
                return true;
            }
            Key::Up => {
                if len > 0 {
                    s.dropdown_selected = (s.dropdown_selected + len - 1) % len;
                }
                return true;
            }
            Key::Text(t) if t == "j" => {
                if len > 0 {
                    s.dropdown_selected = (s.dropdown_selected + 1) % len;
                }
                return true;
            }
            Key::Text(t) if t == "k" => {
                if len > 0 {
                    s.dropdown_selected = (s.dropdown_selected + len - 1) % len;
                }
                return true;
            }
            Key::Enter => {
                s.activate_dropdown();
                return true;
            }
            _ => {}
        }
    }

    // Ctrl+Shift+Enter toggles Schedule Send; Ctrl+Enter sends from reply or compose
    if ev.mods.cmd && ev.key == Key::Enter {
        if ev.mods.shift {
            if s.screen == Screen::Thread && s.reply_open {
                s.reply_draft.schedule_open = !s.reply_draft.schedule_open;
                if s.reply_draft.schedule_open {
                    tx.focus_when_shown("reply-sched-input", false);
                }
                return true;
            }
            if s.screen == Screen::Compose {
                s.compose_draft.schedule_open = !s.compose_draft.schedule_open;
                if s.compose_draft.schedule_open {
                    tx.focus_when_shown("compose-sched-input", false);
                }
                return true;
            }
        }
        if s.screen == Screen::Thread && s.reply_open {
            s.send_reply();
            return true;
        }
        if s.screen == Screen::Compose {
            s.send_compose();
            return true;
        }
    }

    let typing_in_input = s.search_open
        || (s.screen == Screen::Thread && s.reply_open)
        || s.screen == Screen::Compose;

    // Ctrl+C copies active HTML plate text or selected image when not typing in an editor
    if !typing_in_input && ev.key == Key::Command('c') {
        if s.copy_plate_selection(tx) {
            return true;
        }
    }

    // Ctrl+A in the list selects every thread shown
    if !typing_in_input && ev.key == Key::Command('a') && s.screen == Screen::Inbox && s.mailbox != "drafts" {
        s.select_all_shown();
        return true;
    }

    // Ctrl+A selects all text on the active HTML plate when reading an email
    if !typing_in_input && ev.key == Key::Command('a') {
        if let Some(td) = &s.active_thread {
            if let Some(last) = td.messages.last() {
                let mid = last.id.clone();
                if s.select_all_plate_text(&mid) {
                    return true;
                }
            }
        }
    }

    if ev.key == Key::Escape {
        if s.go_mode {
            s.go_mode = false;
            return true;
        }
        if s.screen == Screen::Inbox && !s.sel.is_empty() && !s.search_open {
            s.clear_selection();
            return true;
        }
        if s.plate_sel.context_menu.is_some() {
            s.plate_sel.context_menu = None;
            return true;
        }
        if s.help_open {
            s.help_open = false;
            return true;
        }
        if s.dropdown.is_some() {
            s.dropdown = None;
            return true;
        }
        if s.screen == Screen::Thread && s.thread_people_open && !s.reply_open {
            s.thread_people_open = false;
            return true;
        }
        if s.search_open {
            s.search_open = false;
            s.search_edit = rune::TextEdit::new("");
            s.apply_local_filter();
            tx.blur();
            return true;
        }
        if s.reply_open {
            if s.reply_draft.link_open {
                s.reply_draft.link_open = false;
            } else if s.reply_draft.schedule_open {
                s.reply_draft.schedule_open = false;
            } else if s.reply_draft.preview_open {
                s.reply_draft.preview_open = false;
            } else {
                s.save_draft_if_nonempty(true);
                s.reply_open = false;
                tx.blur();
            }
            return true;
        }
        if s.screen == Screen::Compose {
            if s.compose_draft.link_open {
                s.compose_draft.link_open = false;
                return true;
            }
            if s.compose_draft.schedule_open {
                s.compose_draft.schedule_open = false;
                return true;
            }
            if s.compose_draft.preview_open {
                s.compose_draft.preview_open = false;
                return true;
            }
            s.save_draft_if_nonempty(false);
            tx.blur();
        }
        if !s.plate_sel.msg_id.is_empty() && s.plate_sel.has_any_selection(&s.plate_sel.msg_id.clone()) {
            s.plate_sel.clear();
            return true;
        }
        if s.screen != Screen::Inbox {
            s.screen = Screen::Inbox;
            return true;
        }
        return false;
    }

    // Don't hijack single-letter shortcuts while typing in search/reply/compose
    if typing_in_input {
        return false;
    }

    // Two-key `g` go-to chord: gi Inbox · gw Awaiting · gs Snoozed · gt Sent · ga Archived · gg Top
    if s.go_mode {
        s.go_mode = false;
        if let Key::Text(t) = &ev.key {
            match t.as_str() {
                "i" => {
                    s.set_mailbox("inbox");
                    return true;
                }
                "w" => {
                    s.set_mailbox("waiting");
                    return true;
                }
                "n" if s.status.mailbox_counts.needs.is_some() => {
                    s.set_mailbox("needs");
                    return true;
                }
                "s" => {
                    s.set_mailbox("snoozed");
                    return true;
                }
                "d" => {
                    s.set_mailbox("drafts");
                    return true;
                }
                "t" => {
                    s.set_mailbox("sent");
                    return true;
                }
                "a" => {
                    s.set_mailbox("done");
                    return true;
                }
                "r" => {
                    s.set_mailbox("starred");
                    return true;
                }
                "p" => {
                    s.set_mailbox("spam");
                    return true;
                }
                "x" => {
                    s.set_mailbox("trash");
                    return true;
                }
                "g" => {
                    if s.screen == Screen::Thread {
                        if s.reader_mode == ReaderMode::Plain {
                            s.jump_to_thread_msg(0, tx);
                        } else {
                            s.scroll_active_email(-99999.0, tx);
                        }
                    } else {
                        s.jump_selected(0, tx);
                    }
                    return true;
                }
                _ => return true,
            }
        }
        return true;
    }

    // Settings by keyboard: Tab or a number picks a tab, J/K or ↑/↓ a row, ←/→ steps a choice,
    // Enter or Space presses the row.
    if s.screen == Screen::Settings {
        use settings::Step;
        let n = s.settings_row_count();
        let go = |s: &mut State, tx: &mut Tx, d: usize| {
            if n > 0 {
                let to = (s.settings_row.min(n - 1) + d) % n;
                s.settings_focus(to, tx);
            }
        };
        match &ev.key {
            Key::Tab => {
                s.cycle_settings_tab(if ev.mods.shift { -1 } else { 1 });
                return true;
            }
            // an open signature closes first; then Esc is the app's usual way out
            Key::Escape if s.settings_tab == SettingsTab::Signatures && s.sig_open.is_some() => {
                if let Some(i) = s.settings_shape().sig_open {
                    s.settings_open_sig(i, false, tx);
                } else {
                    s.sig_open = None;
                }
                return true;
            }
            Key::Left => {
                s.settings_step(Step::Prev, tx);
                return true;
            }
            Key::Right => {
                s.settings_step(Step::Next, tx);
                return true;
            }
            Key::Down => {
                go(s, tx, 1);
                return true;
            }
            Key::Up => {
                go(s, tx, n.saturating_sub(1));
                return true;
            }
            Key::Enter => {
                s.settings_step(Step::Press, tx);
                return true;
            }
            Key::Text(t) if !ev.mods.cmd && !ev.mods.alt => match t.as_str() {
                "j" => {
                    go(s, tx, 1);
                    return true;
                }
                "k" => {
                    go(s, tx, n.saturating_sub(1));
                    return true;
                }
                " " => {
                    s.settings_step(Step::Press, tx);
                    return true;
                }
                "[" => {
                    s.cycle_settings_tab(-1);
                    return true;
                }
                "]" => {
                    s.cycle_settings_tab(1);
                    return true;
                }
                "h" | "," => { s.screen = Screen::Inbox; return true; }
                "y" => { return s.copy_active_otp(false, tx); }
                "Y" => { return s.copy_active_otp(true, tx); }
                d => match SettingsTab::from_digit(d) {
                    Some(tab) => {
                        s.set_settings_tab(tab);
                        return true;
                    }
                    None => return false,
                },
            },
            _ => return false,
        }
    }

    match &ev.key {
        // ↑ / ↓ smoothly scroll inside the active email (Peek in Inbox, Reader in Thread)
        Key::Down => {
            s.scroll_active_email(120.0, tx);
            true
        }
        Key::Up => {
            s.scroll_active_email(-120.0, tx);
            true
        }
        Key::PageDown => {
            s.scroll_active_email(440.0, tx);
            true
        }
        Key::PageUp => {
            s.scroll_active_email(-440.0, tx);
            true
        }
        Key::Home => {
            s.scroll_active_email(-99999.0, tx);
            true
        }
        Key::End => {
            s.scroll_active_email(99999.0, tx);
            true
        }
        // Tab / Shift+Tab cycles inbox filters cleanly
        Key::Tab if s.screen == Screen::Inbox => {
            s.cycle_split(if ev.mods.shift { -1 } else { 1 });
            true
        }
        Key::Enter => {
            if s.screen == Screen::Inbox {
                s.open_selected();
                true
            } else if s.screen == Screen::Thread && s.reader_mode == ReaderMode::Plain {
                // Fold or unfold the message the keys are on.
                let many = s.active_thread.as_ref().is_some_and(|t| t.messages.len() > 1);
                if many {
                    menu::run(s, menu::Act::Fold, tx);
                }
                many
            } else {
                false
            }
        }
        Key::Text(t) if !ev.mods.cmd && !ev.mods.alt => match t.as_str() {
            "?" => {
                s.help_open = !s.help_open;
                s.help_page = 0;
                true
            }
            "," => {
                s.screen = Screen::Settings;
                s.settings_row = 0;
                true
            }
            " " => {
                s.scroll_active_email(if ev.mods.shift { -420.0 } else { 420.0 }, tx);
                true
            }
            "j" => {
                if s.screen == Screen::Thread {
                    if s.reader_mode == ReaderMode::Plain {
                        s.step_thread_msg(1, tx);
                    } else {
                        s.scroll_active_email(140.0, tx);
                    }
                } else {
                    s.move_selected(1, tx);
                }
                true
            }
            "k" => {
                if s.screen == Screen::Thread {
                    if s.reader_mode == ReaderMode::Plain {
                        s.step_thread_msg(-1, tx);
                    } else {
                        s.scroll_active_email(-140.0, tx);
                    }
                } else {
                    s.move_selected(-1, tx);
                }
                true
            }
            "g" => {
                s.go_mode = true;
                true
            }
            "G" => {
                if s.screen == Screen::Thread {
                    if s.reader_mode == ReaderMode::Plain {
                        s.jump_to_latest(tx);
                    } else {
                        s.scroll_active_email(99999.0, tx);
                    }
                } else {
                    let last = s.threads.len().saturating_sub(1);
                    s.jump_selected(last, tx);
                }
                true
            }
            "[" if s.screen == Screen::Inbox => {
                s.cycle_split(-1);
                true
            }
            "]" if s.screen == Screen::Inbox => {
                s.cycle_split(1);
                true
            }
            "[" if s.screen == Screen::Thread => {
                s.move_selected(-1, tx);
                true
            }
            "]" if s.screen == Screen::Thread => {
                s.move_selected(1, tx);
                true
            }
            "f" if s.screen == Screen::Thread => {
                s.toggle_fold_all_msgs();
                true
            }
            "o" => {
                s.open_dropdown(Dropdown::AccountSwitcher);
                true
            }
            "y" => s.copy_active_otp(false, tx),
            "Y" => s.copy_active_otp(true, tx),
            "q" => {
                if s.screen == Screen::Thread {
                    menu::run(s, menu::Act::Files, tx);
                } else if !s.open_quicklook_active() {
                    s.show_toast("No attachments on this thread", 1.8);
                }
                true
            }
            "x" => {
                s.unsubscribe_current();
                tx.blur();
                true
            }
            "X" => {
                s.mute_sender_current();
                tx.blur();
                true
            }
            "l" if s.screen == Screen::Inbox => {
                s.open_selected();
                true
            }
            "h" if s.screen == Screen::Thread => {
                s.screen = Screen::Inbox;
                s.reply_open = false;
                tx.blur();
                true
            }
            "e" => {
                s.archive_current();
                tx.blur();
                true
            }
            "u" => {
                s.undo_archive();
                true
            }
            "z" => {
                if let Some(ob) = s.pending_outbox.take() {
                    if let Some(c) = &s.client {
                        c.send(Cmd::CancelOutbox(ob.id));
                    }
                }
                true
            }
            "s" => {
                s.open_snooze_menu();
                true
            }
            "*" => {
                menu::run(s, menu::Act::StarToggle, tx);
                true
            }
            "T" => {
                s.open_move_menu();
                true
            }
            "." if s.screen == Screen::Inbox => {
                s.open_thread_menu(None);
                true
            }
            "J" if s.screen == Screen::Inbox => {
                s.extend_select(1, tx);
                true
            }
            "K" if s.screen == Screen::Inbox => {
                s.extend_select(-1, tx);
                true
            }
            "m" => {
                s.toggle_read_current();
                true
            }
            "r" | "a" => {
                s.open_reply(t == "a", tx);
                true
            }
            "w" => {
                s.open_forward(tx);
                true
            }
            "i" if s.screen == Screen::Thread => {
                s.toggle_recipients(tx);
                true
            }
            "c" => {
                s.start_compose(tx);
                true
            }
            "/" => {
                s.screen = Screen::Inbox;
                s.search_open = true;
                tx.focus_when_shown("search-input", false);
                true
            }
            "S" if s.screen == Screen::Thread => {
                menu::run(s, menu::Act::Source, tx);
                true
            }
            "d" if s.screen == Screen::Thread && s.reader_mode == ReaderMode::Plain => {
                menu::run(s, menu::Act::Quoted, tx);
                true
            }
            "l" if s.screen == Screen::Thread && s.reader_mode == ReaderMode::Plain => {
                s.open_links_menu(None);
                true
            }
            "." if s.screen == Screen::Thread && s.reader_mode == ReaderMode::Plain => {
                let idx = s.target_idx();
                s.open_msg_menu(idx, None);
                true
            }
            "P" if s.screen == Screen::Thread => {
                s.thread_people_open = !s.thread_people_open;
                if s.thread_people_open {
                    tx.scroll_to_with("reader-scroll", 0.0, 0.0, rune::tok::motion::SNAPPY);
                }
                true
            }
            // In a thread, P shows the message the keys are on as its sender designed it.
            "p" if s.screen == Screen::Thread
                && s.reader_mode == ReaderMode::Plain
                && s.active_thread.as_ref().is_some_and(|t| t.messages.len() > 1) =>
            {
                menu::run(s, menu::Act::AsSent, tx);
                true
            }
            "p" if s.screen == Screen::Thread => {
                s.plate_sel.clear();
                s.reader_mode = match s.reader_mode {
                    ReaderMode::Plain => {
                        s.request_plate_for_active();
                        ReaderMode::Html
                    }
                    ReaderMode::Html => ReaderMode::Plain,
                };
                true
            }
            "v" => {
                s.toggle_peek();
                true
            }
            "t" => {
                s.cycle_theme();
                true
            }
            "n" | "R" => {
                s.sync_now(false);
                true
            }
            "0" => {
                s.set_scope(None);
                true
            }
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" => {
                let idx = (t.as_bytes()[0] - b'1') as usize;
                if let Some(acct) = s.status.accounts.get(idx).cloned() {
                    s.set_scope(Some(acct.id));
                }
                true
            }
            _ => false,
        },
        _ => false,
    }
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = match s.prefs.theme {
        config::ThemeMode::System => cx.system_dark(),
        config::ThemeMode::Light => false,
        config::ThemeMode::Dark => true,
    };
    let th = theme(dark);
    // Force reduced motion when the setting asks for it; off leaves the host's own
    // reduce-motion preference (macOS Accessibility) in charge.
    if s.prefs.reduce_motion {
        cx.reduced_motion(true);
    }
    // The row the window's own controls sit in (macOS traffic lights): the declared titlebar's
    // height where Rune replaced the native one, 0 where the native frame stays (X11, KDE), so
    // the band only takes space where the controls would otherwise overlap the UI.
    let band_h = cx.chrome_insets().height;
    let main = match s.screen {
        Screen::Inbox => views_inbox::view_inbox(s, th),
        Screen::Thread => views_reader::view_thread(s, th),
        Screen::Compose => views_reader::view_compose(s, th),
        Screen::Settings => views_overlays::view_settings(s, th),
    };

    let mut bg_layer = el().absolute(0.0, 0.0).w_full().h_full();
    if let Some(px) = s.frame_tile(s.scope.as_deref(), th.dark) {
        bg_layer = bg_layer.pixels_tile(px, [TILE_PT, TILE_PT]);
    }

    let mut root = col()
        .w_full()
        .h_full()
        .fill(th.stock)
        .on_layout(|st: &mut State, rect: [f32; 4]| {
            let nw = rect[2];
            let nh = rect[3];
            if (nw - st.win_w).abs() > 2.0 || (nh - st.win_h).abs() > 2.0 {
                st.win_w = nw.max(420.0);
                st.win_h = nh.max(360.0);
                st.request_plate_for_active();
            }
        })
        .child(bg_layer)
        // Own row for the traffic lights; drags the window like a native titlebar.
        .child(row().w_full().h(band_h).window_drag())
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(views_inbox::rail(s, th))
                .child(main),
        );

    if let Some(otp_el) = views_overlays::view_otp_banner(s, th, band_h) {
        root = root.child(otp_el);
    }

    if let Some(pill) = plate::hover_link_pill(s, th) {
        root = root.child(pill);
    }

    if let Some(ctx) = plate::plate_context_menu_overlay(s, th) {
        root = root.child(ctx);
    }

    if let Some(dd) = s.dropdown {
        root = root.child(match dd {
            Dropdown::AccountSwitcher => views_overlays::account_switcher_menu(s, th, band_h),
            Dropdown::SendFrom => views_overlays::send_from_menu(s, th, band_h),
        });
    }

    if let Some(m) = menu::view_menu(s, th) {
        root = root.child(m);
    }

    if let Some(ac) = recipients::view_autocomplete_overlay(s, th) {
        root = root.child(ac);
    }
    if let Some(card) = recipients::view_recipient_profile_overlay(s, th) {
        root = root.child(card);
    }

    if s.cmd_open {
        root = root.child(views_overlays::view_command_palette(s, th));
    }

    if s.help_open {
        root = root.child(views_overlays::view_help_modal(s, th));
    }

    if let Some(src) = source_view::view_source(s, th) {
        root = root.child(src);
    }

    if let Some(ql_el) = quicklook::view_quicklook(s, th) {
        root = root.child(ql_el);
    }

    if let Some(go_bar) = views_overlays::view_go_chord_bar(s, th) {
        root = root.child(go_bar);
    }

    if let Some(msg) = &s.toast {
        let tx_x = (s.win_w * 0.5 - 150.0).max(20.0);
        let ty_y = (s.win_h - 52.0).max(20.0);
        root = root.child(
            row()
                .absolute(tx_x, ty_y)
                .h(34.0)
                .px(14.0)
                .radius(10.0)
                .items_center()
                .fill(th.ink)
                .shadow(4.0, 14.0, th.shadow.alpha(0.35))
                .on_press(|st: &mut State| st.toast = None)
                .child(text(msg.clone()).font(sans(12.5, 500.0, 16.0)).color(th.sheet)),
        );
    }

    root
}

/// Default thread id for `--scene thread-64` snapshots.
const SNAP_LONG_THREAD: &str = "demo-t-trail";

/// Snapshot scene: a real thread in the letter view. `POST_SNAP_SUBJECT` picks the first thread
/// whose subject contains it (default: the 64-message one); `POST_SNAP_STATE` is any of `all`
/// (unfold the middle run to index lines), `open` (unfold every message), `files` (show the file
/// index), `reply`, `recipients` (every To and Cc written out), `html` (last message as sent), `focus=<n>`.
fn snap_thread(s: &mut State, mode: config::ThemeMode) {
    s.prefs.theme = mode;
    s.screen = Screen::Thread;
    s.reader_mode = ReaderMode::Plain;
    // Headless runs never get a resize event, so take the layout width from `--size WxH`.
    let args: Vec<String> = std::env::args().collect();
    if let Some((w, h)) = args.iter().position(|a| a == "--size").and_then(|i| args.get(i + 1)).and_then(|v| v.split_once('x')) {
        if let (Ok(w), Ok(h)) = (w.parse(), h.parse()) {
            (s.win_w, s.win_h) = (w, h);
        }
    }
    let agent = ureq::Agent::new_with_defaults();
    let mut tid = SNAP_LONG_THREAD.to_string();
    if let Ok(want) = std::env::var("POST_SNAP_SUBJECT") {
        for mailbox in ["inbox", "sent"] {
            let url = format!("{}/api/threads?mailbox={mailbox}&limit=400", s.api_url);
            let list = agent.get(&url).call().ok().and_then(|mut r| r.body_mut().read_json::<Vec<client::ThreadSummary>>().ok());
            if let Some(t) = list.unwrap_or_default().into_iter().find(|t| t.subject.contains(&want)) {
                tid = t.id;
                break;
            }
        }
    }
    if let Ok(mut dr) = agent.get(&format!("{}/api/threads/{}", s.api_url, urlencoding::encode(&tid))).call() {
        if let Ok(detail) = dr.body_mut().read_json::<client::ThreadDetail>() {
            s.thread_cache.insert(detail.summary.id.clone(), detail.clone());
            s.request_pictures(&detail);
            s.active_thread = Some(detail);
        }
    }
    for flag in std::env::var("POST_SNAP_STATE").unwrap_or_default().split(',') {
        match flag {
            "all" => s.show_all_folded = true,
            "open" => s.toggle_fold_all_msgs(),
            "files" => s.thread_files_open = true,
            "reply" => s.reply_open = true,
            "recipients" => {
                let ids: Vec<String> = s.active_thread.iter().flat_map(|t| t.messages.iter().map(|m| m.id.clone())).collect();
                s.recipients_open.extend(ids);
            }
            "html" => {
                if let Some(mid) = s.active_thread.as_ref().and_then(|t| t.messages.last()).map(|m| m.id.clone()) {
                    s.inline_html_msgs.insert(mid.clone());
                    s.request_plate(&mid, state::PLATE_W);
                }
            }
            f => {
                if let Some(i) = f.strip_prefix("focus=").and_then(|v| v.parse().ok()) {
                    s.focused_msg_idx = Some(i);
                }
            }
        }
    }
}

/// Height of the top row reserved for the window's own controls (the macOS traffic lights).
/// Rune centers the lights in this band and reports it through `Cx::chrome_insets`, which is
/// what `view` reads to push the UI down; platforms that keep a native frame report 0.
const TITLEBAR_H: f32 = 36.0;

fn main() {
    rune::App::new(AppSpec::<State> {
        fonts: &[FONT_INTER, FONT_MONO, FONT_MONO_M, FONT_SERIF, FONT_SERIF_I],
        families: ("Inter", "CommitMono"),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        scenes: &[
            ("inbox-half", |s| { s.win_w = 1070.0; s.win_h = 900.0; s.screen = Screen::Inbox; }),
            ("inbox-full", |s| { s.win_w = 2100.0; s.win_h = 900.0; s.screen = Screen::Inbox; }),
            ("inbox-dark", |s| { s.prefs.theme = config::ThemeMode::Dark; s.screen = Screen::Inbox; }),
            ("otp-banner", |s| {
                s.prefs.theme = config::ThemeMode::Dark;
                s.screen = Screen::Inbox;
                s.status.latest_otp = Some(client::OtpInfo {
                    code: "772190".into(),
                    service: "OpenRouter".into(),
                    account_id: s.status.accounts.first().map(|a| a.id.clone()).unwrap_or_default(),
                    account_label: "Personal".into(),
                    thread_id: "demo".into(),
                    msg_id: "demo-otp-1".into(),
                    ts: theme::now_unix() - 35,
                    expires_at: theme::now_unix() + 565,
                    attempt_count: 2,
                    verify_url: None,
                });
            }),
            ("go-chord", |s| {
                s.prefs.theme = config::ThemeMode::Dark;
                s.screen = Screen::Inbox;
                s.go_mode = true;
            }),
            ("reply-html", |s| {
                s.prefs.theme = config::ThemeMode::Dark;
                s.open_selected();
                s.reply_open = true;
            }),
            ("compose-clean", |s| {
                s.prefs.theme = config::ThemeMode::Dark;
                s.screen = Screen::Compose;
            }),
            // Recipient autocomplete: `POST_SNAP_ACCT` picks the sending account by position (0 first),
            // `POST_SNAP_LIGHT=1` the light theme. Drive the typing with `--script`.
            ("compose-suggest", |s| {
                s.prefs.theme = if std::env::var("POST_SNAP_LIGHT").is_ok() { config::ThemeMode::Light } else { config::ThemeMode::Dark };
                s.screen = Screen::Compose;
                s.compose_acct = std::env::var("POST_SNAP_ACCT").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
            }),
            ("compose-full", |s| {
                s.prefs.theme = config::ThemeMode::Dark;
                s.screen = Screen::Compose;
                s.compose_draft.to = recipients::RecipientField::from_addrs(&["Ada Example <ada@example.org>".into()]);
                s.compose_subject = rune::TextEdit::new("Workshop notes & slides");
                s.compose_draft.show_cc = true;
                s.compose_draft.cc = recipients::RecipientField::from_addrs(&["team@example.org".into()]);
                s.compose_draft.show_format = true;
                s.compose_draft.link_open = true;
                s.compose_draft.link_url = rune::TextEdit::new("https://example.org/workshop");
                s.compose_draft.body = rune::TextEdit::from_html(
                    "<p>Attached the <b>final deck</b> and notes from <a href=\"https://example.org\">the workshop</a>.</p><blockquote>Keep the demo under 8 minutes.</blockquote><p>Code is in <code>post/daemon</code>.</p>",
                );
                s.compose_draft.attachments.push(state::DraftAttachment {
                    path: std::path::PathBuf::from("/tmp/workshop-deck.pdf"),
                    filename: "workshop-deck.pdf".into(),
                    size_bytes: 1_420_000,
                });
                s.compose_draft.attachments.push(state::DraftAttachment {
                    path: std::path::PathBuf::from("/tmp/benchmark.png"),
                    filename: "benchmark.png".into(),
                    size_bytes: 284_000,
                });
            }),
            ("compose-schedule", |s| {
                s.prefs.theme = config::ThemeMode::Dark;
                s.screen = Screen::Compose;
                s.compose_draft.to = recipients::RecipientField::from_addrs(&["Ada Example <ada@example.org>".into()]);
                s.compose_subject = rune::TextEdit::new("Workshop slides");
                s.compose_draft.body = rune::TextEdit::new("Sending these over before the morning keynote.").rich();
                s.compose_draft.schedule_open = true;
            }),
            ("ics-card", |s| {
                s.prefs.theme = config::ThemeMode::Dark;
                s.screen = Screen::Thread;
                let agent = ureq::Agent::new_with_defaults();
                if let Ok(mut r) = agent.get(&format!("{}/api/threads?mailbox=inbox&limit=400", s.api_url)).call() {
                    if let Ok(list) = r.body_mut().read_json::<Vec<client::ThreadSummary>>() {
                        if let Some((idx, t)) = list.iter().enumerate().find(|(_, t)| t.subject.contains("Please join me as a host")) {
                            s.selected = idx;
                            if let Ok(mut dr) = agent.get(&format!("{}/api/threads/{}", s.api_url, urlencoding::encode(&t.id))).call() {
                                if let Ok(detail) = dr.body_mut().read_json::<client::ThreadDetail>() {
                                    s.thread_cache.insert(detail.summary.id.clone(), detail.clone());
                                    s.active_thread = Some(detail);
                                }
                            }
                        }
                    }
                }
            }),
            // The viewer on a real PDF: `POST_SNAP_SUBJECT` picks the thread (see `snap_thread`).
            ("quicklook-pdf", |s| {
                snap_thread(s, config::ThemeMode::Dark);
                s.snap_quicklook = true;
            }),
            ("thread-64", |s| snap_thread(s, config::ThemeMode::Dark)),
            ("thread-64-light", |s| snap_thread(s, config::ThemeMode::Light)),
            ("peek-thread", |s| {
                s.prefs.theme = config::ThemeMode::Dark;
                s.screen = Screen::Inbox;
                let agent = ureq::Agent::new_with_defaults();
                if let Ok(mut r) = agent.get(&format!("{}/api/threads?mailbox=all&limit=200", s.api_url)).call() {
                    if let Ok(list) = r.body_mut().read_json::<Vec<client::ThreadSummary>>() {
                        let want = std::env::var("POST_SNAP_SUBJECT").ok();
                        let pos = list.iter().position(|t| match &want {
                            Some(w) => t.subject.contains(w),
                            None => t.message_count >= 2 && t.message_count <= 5,
                        });
                        if let Some(i) = pos {
                            s.selected = i;
                        }
                        if let Some(t) = pos.map(|i| &list[i]) {
                            if let Ok(mut dr) = agent.get(&format!("{}/api/threads/{}", s.api_url, urlencoding::encode(&t.id))).call() {
                                if let Ok(detail) = dr.body_mut().read_json::<client::ThreadDetail>() {
                                    s.thread_cache.insert(detail.summary.id.clone(), detail.clone());
                                    s.active_thread = Some(detail);
                                }
                            }
                        }
                    }
                }
            }),
            ("cmdk", |s| { s.cmd_open = true; }),
            ("settings", |s| { s.prefs.theme = config::ThemeMode::Dark; s.screen = Screen::Settings; }),
            ("help", |s| { s.prefs.theme = config::ThemeMode::Dark; s.help_open = true; }),
            ("dropdown", |s| { s.dropdown = Some(Dropdown::AccountSwitcher); }),
        ],
        ..AppSpec::new("post", (W, H), State::default, view)
    })
    .titlebar(rune::Titlebar::new(TITLEBAR_H))
    .run();
}
