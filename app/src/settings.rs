//! The settings pages for sending, notifications, signatures and muted senders.
//!
//! One table says what is on a page: `rows` lists its controls in order, the keyboard walks that
//! list, and the views draw from the same list, so nothing can be on the page without being
//! reachable by J/K. Every control is one row on one measure, with its value at the right edge.

use crate::client::{Account, Cmd};
use crate::ico;
use crate::state::{SettingsTab, State};
use crate::theme::{GUT, Th, acct_ink, icon, sans, serif, serif_i, tile};
use rune::{Color, El, Key, Tx, col, el, row, text, text_input};

/// The measure every settings page is set on.
pub const MEASURE: f32 = 680.0;
/// The seconds a sent message can be held for.
pub const UNDO_SECS: [i64; 4] = [0, 5, 10, 30];
/// Who a notification is raised for, as the prefs file spells it.
pub const LEVELS: [&str; 3] = ["off", "people", "direct"];

/// One control on a page. An index is an account's place in the account list, or a row's place
/// in its own list (muted senders, hidden addresses).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ctl {
    Undo,
    /// 0 is "the account in view"; `n` is account `n - 1`.
    From(usize),
    Suggest(usize),
    Level,
    Codes,
    NotifyAcct(usize),
    NotifyTest,
    Sig(usize),
    SigText(usize),
    SigNew(usize),
    SigReply(usize),
    SigUse(usize),
    Unmute(usize),
}

/// What a key asks of the focused control.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Prev,
    Next,
    Press,
}

/// Everything about the data that decides which rows a page has.
#[derive(Clone, Copy, Default, Debug)]
pub struct Shape {
    pub accounts: usize,
    pub muted: usize,
    pub hidden: usize,
    /// The account whose signature is open for editing.
    pub sig_open: Option<usize>,
    /// The open signature is empty and there is a usual sign-off to offer.
    pub sig_offer: bool,
}

/// The controls on a page, top to bottom. Empty for the pages that keep their own list.
pub fn rows(tab: SettingsTab, sh: &Shape) -> Vec<Ctl> {
    let mut out = Vec::new();
    match tab {
        SettingsTab::Sending => {
            out.push(Ctl::Undo);
            out.extend((0..=sh.accounts).map(Ctl::From));
            out.extend((0..sh.hidden).map(Ctl::Suggest));
        }
        SettingsTab::Notifications => {
            out.extend([Ctl::Level, Ctl::Codes]);
            out.extend((0..sh.accounts).map(Ctl::NotifyAcct));
            out.push(Ctl::NotifyTest);
        }
        SettingsTab::Signatures => {
            for i in 0..sh.accounts {
                out.push(Ctl::Sig(i));
                if sh.sig_open == Some(i) {
                    out.extend([Ctl::SigText(i), Ctl::SigNew(i), Ctl::SigReply(i)]);
                    if sh.sig_offer {
                        out.push(Ctl::SigUse(i));
                    }
                }
            }
        }
        SettingsTab::Muted => out.extend((0..sh.muted).map(Ctl::Unmute)),
        SettingsTab::Appearance | SettingsTab::Accounts | SettingsTab::Shortcuts => {}
    }
    out
}

/// Where a choice among `n` lands: left and right stop at the ends, a press goes round.
pub fn step_choice(cur: usize, n: usize, step: Step) -> usize {
    if n == 0 {
        return 0;
    }
    match step {
        Step::Prev => cur.saturating_sub(1),
        Step::Next => (cur + 1).min(n - 1),
        Step::Press => (cur + 1) % n,
    }
}

/// "about 2 a day lately", "3 in the last 14 days", or "counting…" before the daemon has answered.
fn per_day(s: &State, key: &str) -> String {
    match s.notify_preview.as_ref().and_then(|p| Some((p[key].as_u64()?, p["days"].as_u64()?.max(1)))) {
        Some((n, days)) => {
            let rate = n as f32 / days as f32;
            if rate < 0.75 { format!("{n} in the last {days} days") } else { format!("about {:.0} a day lately", rate.max(1.0)) }
        }
        None => "counting…".into(),
    }
}

impl State {
    pub fn settings_shape(&self) -> Shape {
        let sig_open = self.sig_open.as_ref().and_then(|id| self.status.accounts.iter().position(|a| &a.id == id));
        let sig_offer = self.sig_open.as_ref().is_some_and(|id| {
            self.sig_edit.get(id).is_none_or(|e| e.text.trim().is_empty()) && matches!(self.sig_suggest.get(id), Some(Some(_)))
        });
        Shape {
            accounts: self.status.accounts.len(),
            muted: self.status.sender_rules.len(),
            hidden: self.hidden_contacts.len(),
            sig_open,
            sig_offer,
        }
    }

    pub fn settings_rows(&self) -> Vec<Ctl> {
        rows(self.settings_tab, &self.settings_shape())
    }

    /// Move the focus to a row and keep it in view.
    pub fn settings_focus(&mut self, row: usize, tx: &mut Tx) {
        self.settings_row = row;
        tx.scroll_into_view(format!("set-row-{row}"));
    }

    /// Set a segmented control to its `k`th choice.
    pub fn settings_pick(&mut self, ctl: Ctl, k: usize) {
        match ctl {
            Ctl::Undo => self.prefs.undo_send_secs = UNDO_SECS[k.min(UNDO_SECS.len() - 1)],
            Ctl::Level => self.prefs.notify.level = LEVELS[k.min(LEVELS.len() - 1)].to_string(),
            _ => return,
        }
        self.prefs.save();
    }

    /// Open or close an account's signature. Opening puts the caret in its editor.
    pub fn settings_open_sig(&mut self, i: usize, open: bool, tx: &mut Tx) {
        let Some(id) = self.status.accounts.get(i).map(|a| a.id.clone()) else { return };
        self.sig_open = open.then_some(id);
        let at = self.settings_rows().iter().position(|c| *c == if open { Ctl::SigText(i) } else { Ctl::Sig(i) });
        if let Some(at) = at {
            self.settings_focus(at, tx);
        }
        if open {
            tx.focus_when_shown(format!("sig-{i}"), false);
        } else {
            tx.blur();
        }
    }

    /// Act on one of this module's controls: a key on the focused row, or a press with the mouse.
    pub fn settings_ctl(&mut self, ctl: Ctl, step: Step, tx: &mut Tx) {
        let press = step == Step::Press;
        match ctl {
            Ctl::Undo => {
                let cur = UNDO_SECS.iter().position(|v| *v == self.prefs.undo_send_secs).unwrap_or(0);
                self.settings_pick(ctl, step_choice(cur, UNDO_SECS.len(), step));
            }
            Ctl::Level => {
                let cur = LEVELS.iter().position(|v| *v == self.prefs.notify.level).unwrap_or(1);
                self.settings_pick(ctl, step_choice(cur, LEVELS.len(), step));
            }
            Ctl::From(k) if press => {
                self.prefs.default_account = k.checked_sub(1).and_then(|i| self.status.accounts.get(i)).map(|a| a.id.clone());
                self.prefs.save();
            }
            Ctl::Suggest(i) if press => {
                if let (Some(email), Some(c)) = (self.hidden_contacts.get(i).cloned(), &self.client) {
                    c.send(Cmd::HideContact { email, hidden: false });
                }
            }
            Ctl::Codes if press => {
                self.prefs.notify.codes = !self.prefs.notify.codes;
                self.prefs.save();
            }
            Ctl::NotifyAcct(i) if press => {
                let Some(id) = self.status.accounts.get(i).map(|a| a.id.clone()) else { return };
                let off = &mut self.prefs.notify.accounts_off;
                if off.contains(&id) { off.retain(|x| x != &id) } else { off.push(id) }
                self.prefs.save();
            }
            Ctl::NotifyTest if press => {
                if let Some(c) = &self.client {
                    c.send(Cmd::NotifyTest);
                }
            }
            Ctl::Sig(i) => {
                let is_open = self.settings_shape().sig_open == Some(i);
                let want = match step {
                    Step::Press => !is_open,
                    Step::Next => true,
                    Step::Prev => false,
                };
                if want != is_open {
                    self.settings_open_sig(i, want, tx);
                }
            }
            Ctl::SigText(i) if press => tx.focus(format!("sig-{i}"), false),
            Ctl::SigNew(i) | Ctl::SigReply(i) if press => {
                let Some(id) = self.status.accounts.get(i).map(|a| a.id.clone()) else { return };
                let sg = self.prefs.signatures.entry(id).or_default();
                if matches!(ctl, Ctl::SigNew(_)) { sg.on_new = !sg.on_new } else { sg.on_reply = !sg.on_reply }
                self.prefs.save();
            }
            Ctl::SigUse(i) if press => {
                let Some(id) = self.status.accounts.get(i).map(|a| a.id.clone()) else { return };
                if let Some(Some(usual)) = self.sig_suggest.get(&id).cloned() {
                    self.sig_edit.insert(id.clone(), rune::TextEdit::new(usual));
                    self.save_signature(&id);
                    // the offer is gone now it is taken: the keyboard goes to the words it left
                    if let Some(at) = self.settings_rows().iter().position(|c| *c == Ctl::SigText(i)) {
                        self.settings_focus(at, tx);
                    }
                }
            }
            Ctl::Unmute(i) if press => {
                if let Some(email) = self.status.sender_rules.get(i).map(|r| r.sender_email.clone()) {
                    self.unmute_sender(&email);
                }
            }
            _ => {}
        }
        // a row may have gone (an unmuted sender, a used suggestion): stay on the page
        self.settings_row = self.settings_row.min(self.settings_row_count().saturating_sub(1));
    }
}

// ───────────────────────────────────────────────────────────── views

/// What every row on these pages is built with.
struct Page<'a> {
    s: &'a State,
    th: Th,
    rows: Vec<Ctl>,
    /// Too narrow for words and a wide control side by side: the control goes under the words.
    stack: bool,
}

impl<'a> Page<'a> {
    fn new(s: &'a State, th: Th) -> Self {
        let avail = s.win_w - s.rail_width() - GUT - 180.0 - 56.0;
        Page { s, th, rows: s.settings_rows(), stack: avail < 560.0 }
    }

    fn at(&self, ctl: Ctl) -> usize {
        self.rows.iter().position(|c| *c == ctl).unwrap_or(usize::MAX)
    }

    fn focused(&self, ctl: Ctl) -> bool {
        self.s.settings_row == self.at(ctl)
    }

    /// A row's ground: the hairline under it, the wash when the keyboard is on it, and a press
    /// that brings the keyboard to it.
    fn frame(&self, ctl: Ctl, indent: f32, stacked: bool) -> El {
        let (th, idx) = (self.th, self.at(ctl));
        let r = if stacked { col().gap(10.0).items_start() } else { row().gap(16.0).items_center() };
        let r = r
            .key(format!("set-row-{idx}"))
            .w_full()
            .pl(10.0 + indent)
            .pr(10.0)
            .py(13.0)
            .radius(9.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], th.line);
        if self.focused(ctl) { r.fill(th.ink.alpha(if th.dark { 0.06 } else { 0.035 })) } else { r.hover_fill(th.wash) }
    }

    /// A row whose whole width is the control: pressing it anywhere does what Enter does.
    fn pressable(&self, ctl: Ctl, indent: f32) -> El {
        let idx = self.at(ctl);
        self.frame(ctl, indent, false).cursor(rune::Cursor::Pointer).on_press_tx(move |st: &mut State, tx| {
            st.settings_row = idx;
            st.settings_ctl(ctl, Step::Press, tx);
        })
    }

    fn words(&self, ctl: Ctl, title: &str, descs: &[String]) -> El {
        let th = self.th;
        let mut c = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(2.0)
            .child(text(title.to_string()).font(sans(13.5, if self.focused(ctl) { 600.0 } else { 500.0 }, 18.0)).color(th.ink));
        for d in descs {
            c = c.child(text(d.clone()).font(sans(12.0, 400.0, 16.0)).color(th.ink3).wrap());
        }
        c
    }

    /// A choice among a few, set as the Appearance page sets its own.
    fn seg(&self, ctl: Ctl, labels: &[&'static str], cur: usize) -> El {
        let (th, idx) = (self.th, self.at(ctl));
        let mut seg = row().padding(3.0).gap(2.0).radius(9.0).fill(th.ink.alpha(if th.dark { 0.07 } else { 0.05 }));
        for (k, label) in labels.iter().enumerate() {
            let on = k == cur;
            let b = row()
                .h(26.0)
                .px(12.0)
                .radius(6.0)
                .items_center()
                .on_press(move |st: &mut State| {
                    st.settings_row = idx;
                    st.settings_pick(ctl, k);
                })
                .child(text(*label).font(sans(12.5, if on { 600.0 } else { 450.0 }, 16.0)).color(if on { th.ink } else { th.ink3 }).nowrap());
            seg = seg.child(if on { b.fill(th.sheet).border(1.0, th.edge).shadow(1.0, 2.0, th.shadow.alpha(0.08)) } else { b.hover_fill(th.wash) });
        }
        seg
    }

    fn seg_row(&self, ctl: Ctl, title: &str, descs: &[String], labels: &[&'static str], cur: usize) -> El {
        let idx = self.at(ctl);
        self.frame(ctl, 0.0, self.stack)
            .on_press(move |st: &mut State| st.settings_row = idx)
            .child(self.words(ctl, title, descs))
            .child(self.seg(ctl, labels, cur))
    }

    /// A tick: the mark when on, an empty box when off. `c` is the mark's ink.
    fn tick(&self, on: bool, c: Color) -> El {
        let th = self.th;
        let b = row().size(18.0, 18.0).radius(5.0).items_center().justify_center();
        if on {
            b.fill(th.ink.alpha(if th.dark { 0.10 } else { 0.06 })).child(icon(ico!("check"), 12.0, c))
        } else {
            b.border(1.0, th.ink.alpha(0.30))
        }
    }

    /// The word a button row ends in.
    fn button(&self, label: &'static str) -> El {
        let th = self.th;
        row()
            .h(26.0)
            .px(11.0)
            .radius(7.0)
            .items_center()
            .fill(th.ink.alpha(if th.dark { 0.08 } else { 0.05 }))
            .child(text(label).font(sans(12.0, 500.0, 16.0)).color(th.ink2).nowrap())
    }

    /// An account as a row leads with it: its stamp, its name, its address.
    fn account(&self, ctl: Ctl, a: &Account) -> El {
        let th = self.th;
        row()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(8.0)
            .items_center()
            .child(match self.s.stamp_tile(Some(&a.id), th.dark) {
                Some(px) => tile(px, 16.0),
                None => el().size(16.0, 16.0),
            })
            .child(text(a.label.clone()).font(sans(13.5, if self.focused(ctl) { 600.0 } else { 500.0 }, 18.0)).color(th.ink).nowrap())
            .child(text(a.email.clone()).font(sans(12.0, 400.0, 16.0)).color(th.ink3).shrink().min_w(0.0).truncate())
    }
}

fn title(label: &'static str, th: Th) -> El {
    text(label).font(serif(26.0, 500.0, 32.0)).color(th.ink).pb(8.0)
}

fn lead(words: &str, th: Th) -> El {
    text(words.to_string()).font(sans(12.5, 400.0, 17.0)).color(th.ink3).pb(8.0).wrap()
}

/// A run of rows gets a name in the app's own italic, as the Shortcuts page names its places.
fn section(label: &'static str, th: Th) -> El {
    text(label).font(serif_i(15.0, 400.0, 20.0)).color(th.ink2).pt(22.0).pb(4.0).px(10.0)
}

fn quiet(words: &'static str, th: Th) -> El {
    text(words).font(serif_i(14.0, 400.0, 20.0)).color(th.ink3).px(10.0).py(12.0)
}

pub fn view_sending(s: &State, th: Th) -> El {
    let p = Page::new(s, th);
    let undo = UNDO_SECS.iter().position(|v| *v == s.prefs.undo_send_secs).unwrap_or(0);
    let mut c = col()
        .max_w(MEASURE)
        .child(title("Sending", th))
        .child(p.seg_row(
            Ctl::Undo,
            "Undo-send delay",
            &["Hold a sent message this long before it leaves (U or Z recalls it)".to_string()],
            &["Off", "5s", "10s", "30s"],
            undo,
        ))
        .child(section("new mail is written from", th));

    let chosen = s.prefs.default_account.as_ref().and_then(|d| s.status.accounts.iter().position(|a| &a.id == d)).map_or(0, |i| i + 1);
    let ctl = Ctl::From(0);
    c = c.child(
        p.pressable(ctl, 0.0)
            .child(p.words(ctl, "The account in view", &["Whichever account you are looking at; in All inboxes, the first one".to_string()]))
            .child(if chosen == 0 { icon(ico!("check"), 14.0, th.ink) } else { el().size(14.0, 14.0) }),
    );
    for (i, a) in s.status.accounts.iter().enumerate() {
        let ctl = Ctl::From(i + 1);
        c = c.child(
            p.pressable(ctl, 0.0)
                .child(p.account(ctl, a))
                .child(if chosen == i + 1 { icon(ico!("check"), 14.0, acct_ink(a, th)) } else { el().size(14.0, 14.0) }),
        );
    }

    if !s.hidden_contacts.is_empty() {
        c = c.child(section("addresses never suggested", th));
        for (i, email) in s.hidden_contacts.iter().enumerate() {
            let ctl = Ctl::Suggest(i);
            c = c.child(
                p.pressable(ctl, 0.0)
                    .child(
                        text(email.clone())
                            .font(sans(13.5, if p.focused(ctl) { 600.0 } else { 500.0 }, 18.0))
                            .color(th.ink)
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(p.button("Suggest again")),
            );
        }
    }
    c
}

pub fn view_notifications(s: &State, th: Th) -> El {
    let p = Page::new(s, th);
    let level = LEVELS.iter().position(|v| *v == s.prefs.notify.level).unwrap_or(1);
    let mut c = col()
        .max_w(MEASURE)
        .child(title("Notifications", th))
        .child(lead("post speaks up for people, not for mail. Lists, receipts and robots never notify. Pressing a notification opens its thread.", th))
        .child(p.seg_row(
            Ctl::Level,
            "Announce new mail from",
            &[
                format!("People you write to, and replies in your threads: {}", per_day(s, "people")),
                format!("Anyone who writes to you directly: {}", per_day(s, "direct")),
            ],
            &["Off", "People I write to", "Anyone"],
            level,
        ))
        .child(
            p.pressable(Ctl::Codes, 0.0)
                .child(p.words(Ctl::Codes, "Sign-in codes", &[format!("A code is announced as it arrives: {}", per_day(s, "codes"))]))
                .child(p.tick(s.prefs.notify.codes, th.ink)),
        )
        .child(section("accounts that may notify", th));
    for (i, a) in s.status.accounts.iter().enumerate() {
        let ctl = Ctl::NotifyAcct(i);
        c = c.child(p.pressable(ctl, 0.0).child(p.account(ctl, a)).child(p.tick(!s.prefs.notify.accounts_off.contains(&a.id), acct_ink(a, th))));
    }
    c = c.child(section("try it", th)).child(
        p.pressable(Ctl::NotifyTest, 0.0)
            .child(p.words(Ctl::NotifyTest, "See one now", &["Raises a sample notification on this desktop".to_string()]))
            .child(p.button("Show me one")),
    );

    // What the chosen level has meant lately: who, and about what.
    if let Some(ex) = s.notify_preview.as_ref().and_then(|v| v["examples"].as_array()).filter(|e| !e.is_empty()) {
        c = c.child(section("the latest that would have been announced", th));
        for e in ex.iter().take(4) {
            let (Some(from), Some(subject)) = (e["from"].as_str(), e["subject"].as_str()) else { continue };
            c = c.child(
                row()
                    .w_full()
                    .px(10.0)
                    .h(28.0)
                    .gap(12.0)
                    .items_center()
                    .child(text(from.to_string()).font(sans(12.5, 500.0, 16.0)).color(th.ink2).w(if p.stack { 120.0 } else { 170.0 }).truncate())
                    .child(text(subject.to_string()).font(serif(14.0, 400.0, 20.0)).color(th.ink3).grow(1.0).shrink().min_w(0.0).truncate()),
            );
        }
    }
    c
}

pub fn view_signatures(s: &State, th: Th) -> El {
    let p = Page::new(s, th);
    let open = p.s.settings_shape().sig_open;
    let mut c = col()
        .max_w(MEASURE)
        .child(title("Signatures", th))
        .child(lead(&format!("A signature goes under what you write, as its own block: you see it before sending, and {} Shift S leaves it off one message.", crate::keys::mod_word()), th));

    for (i, a) in s.status.accounts.iter().enumerate() {
        let aink = acct_ink(a, th);
        let sig = s.prefs.signatures.get(&a.id).cloned().unwrap_or_default();
        let is_open = open == Some(i);
        let head = Ctl::Sig(i);

        // Closed, an account is one line: what it signs with, and where.
        let mut r = p.pressable(head, 0.0).child(p.account(head, a));
        if !is_open {
            let first = sig.text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" / ");
            if first.is_empty() {
                r = r.child(text("no signature").font(serif_i(13.5, 400.0, 18.0)).color(th.ink3).nowrap());
            } else {
                let whereto = match (sig.on_new, sig.on_reply) {
                    (true, true) => "new mail and replies",
                    (true, false) => "new mail",
                    (false, true) => "replies",
                    (false, false) => "not in use",
                };
                if !p.stack {
                    r = r.child(text(first).font(serif_i(13.5, 400.0, 18.0)).color(th.ink2).max_w(200.0).truncate());
                }
                r = r.child(text(whereto).font(sans(12.0, 400.0, 16.0)).color(th.ink3).nowrap());
            }
        }
        c = c.child(r.child(icon(if is_open { ico!("caret-down") } else { ico!("caret-right") }, 12.0, th.ink3)));
        if !is_open {
            continue;
        }

        // Open, it has room: the words, then where they go. Everything hangs under the name.
        let indent = 24.0;
        let ctl = Ctl::SigText(i);
        let on_row = p.focused(ctl);
        let mut editor = col().grow(1.0).min_w(0.0).gap(6.0);
        if let Some(edit) = s.sig_edit.get(&a.id) {
            let (id_edit, id_change) = (a.id.clone(), a.id.clone());
            editor = editor.child(
                col()
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .radius(8.0)
                    .fill(th.sheet)
                    .border(1.0, if on_row { th.ink.alpha(0.32) } else { th.edge })
                    .child(
                        text_input(edit, serif(14.5, 400.0, 22.0))
                            .key(format!("sig-{i}"))
                            .placeholder("Write a signature…", th.ink3)
                            .color(th.ink)
                            .min_h(44.0)
                            .max_h(160.0)
                            .w_full()
                            .on_edit(move |st: &mut State| st.sig_edit.entry(id_edit.clone()).or_insert_with(|| rune::TextEdit::new("")))
                            .on_input_change(move |st: &mut State, _| st.save_signature(&id_change))
                            .on_input_key(|_: &mut State, ev, tx| {
                                // Esc hands the keyboard back to the rows
                                if ev.key == Key::Escape {
                                    tx.blur();
                                    return true;
                                }
                                false
                            }),
                    ),
            );
        }
        editor = editor.child(text("Enter writes here · Esc comes back to the rows").font(serif_i(12.5, 400.0, 16.0)).color(if on_row { th.ink2 } else { th.ink4 }));
        let idx = p.at(ctl);
        c = c.child(p.frame(ctl, indent, false).on_press(move |st: &mut State| st.settings_row = idx).child(editor));

        for (ctl, label, on) in [(Ctl::SigNew(i), "On new mail", sig.on_new), (Ctl::SigReply(i), "On replies and forwards", sig.on_reply)] {
            c = c.child(p.pressable(ctl, indent).child(p.words(ctl, label, &[])).child(p.tick(on, aink)));
        }
        if let (true, Some(Some(usual))) = (p.rows.contains(&Ctl::SigUse(i)), s.sig_suggest.get(&a.id)) {
            let ctl = Ctl::SigUse(i);
            c = c.child(
                p.pressable(ctl, indent)
                    .child(
                        text(format!("you usually end mail from here with \u{201c}{}\u{201d}", usual.replace('\n', " / ")))
                            .font(serif_i(13.5, 400.0, 18.0))
                            .color(if p.focused(ctl) { th.ink2 } else { th.ink3 })
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(p.button("Use it")),
            );
        }
    }
    c
}

pub fn view_muted(s: &State, th: Th) -> El {
    let p = Page::new(s, th);
    let mut c = col()
        .max_w(MEASURE)
        .child(title("Muted senders", th))
        .child(lead("Mail from a muted sender is archived as it arrives and never notifies. Shift X on a thread mutes its sender.", th));
    if s.status.sender_rules.is_empty() {
        return c.child(quiet("no muted senders", th));
    }
    for (i, rule) in s.status.sender_rules.iter().enumerate() {
        let ctl = Ctl::Unmute(i);
        let mut r = p.pressable(ctl, 0.0).child(
            text(rule.sender_email.clone())
                .font(sans(13.5, if p.focused(ctl) { 600.0 } else { 500.0 }, 18.0))
                .color(th.ink)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        );
        if rule.action != "mute" {
            r = r.child(text(rule.action.clone()).font(serif_i(13.0, 400.0, 18.0)).color(th.ink3).nowrap());
        }
        c = c.child(r.child(p.button("Unmute")));
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape() -> Shape {
        Shape { accounts: 3, muted: 2, hidden: 1, sig_open: None, sig_offer: false }
    }

    #[test]
    fn sending_lists_the_delay_every_account_and_hidden_addresses() {
        let r = rows(SettingsTab::Sending, &shape());
        assert_eq!(r, vec![Ctl::Undo, Ctl::From(0), Ctl::From(1), Ctl::From(2), Ctl::From(3), Ctl::Suggest(0)]);
    }

    #[test]
    fn notifications_reach_every_tick_and_the_test() {
        let r = rows(SettingsTab::Notifications, &shape());
        assert_eq!(r, vec![Ctl::Level, Ctl::Codes, Ctl::NotifyAcct(0), Ctl::NotifyAcct(1), Ctl::NotifyAcct(2), Ctl::NotifyTest]);
    }

    #[test]
    fn a_closed_signature_is_one_row_and_an_open_one_makes_room() {
        let closed = rows(SettingsTab::Signatures, &shape());
        assert_eq!(closed, vec![Ctl::Sig(0), Ctl::Sig(1), Ctl::Sig(2)]);

        let open = rows(SettingsTab::Signatures, &Shape { sig_open: Some(1), ..shape() });
        assert_eq!(open, vec![Ctl::Sig(0), Ctl::Sig(1), Ctl::SigText(1), Ctl::SigNew(1), Ctl::SigReply(1), Ctl::Sig(2)]);

        let offered = rows(SettingsTab::Signatures, &Shape { sig_open: Some(2), sig_offer: true, ..shape() });
        assert_eq!(offered[2..], [Ctl::Sig(2), Ctl::SigText(2), Ctl::SigNew(2), Ctl::SigReply(2), Ctl::SigUse(2)]);
    }

    #[test]
    fn every_muted_sender_can_be_unmuted() {
        assert_eq!(rows(SettingsTab::Muted, &shape()), vec![Ctl::Unmute(0), Ctl::Unmute(1)]);
        assert!(rows(SettingsTab::Muted, &Shape::default()).is_empty());
    }

    #[test]
    fn no_control_appears_twice_on_a_page() {
        let sh = Shape { sig_open: Some(0), sig_offer: true, ..shape() };
        for tab in SettingsTab::ALL {
            let r = rows(tab, &sh);
            for (i, c) in r.iter().enumerate() {
                assert!(!r[..i].contains(c), "{c:?} twice on {tab:?}");
            }
        }
    }

    #[test]
    fn arrows_stop_at_the_ends_and_a_press_goes_round() {
        assert_eq!(step_choice(0, 4, Step::Prev), 0);
        assert_eq!(step_choice(3, 4, Step::Next), 3);
        assert_eq!(step_choice(1, 4, Step::Next), 2);
        assert_eq!(step_choice(3, 4, Step::Press), 0);
        assert_eq!(step_choice(0, 0, Step::Press), 0);
    }

    #[test]
    fn tabs_are_numbered_in_rail_order() {
        assert_eq!(SettingsTab::ALL.len(), 7);
        assert_eq!(SettingsTab::from_digit("3"), Some(SettingsTab::Sending));
        assert_eq!(SettingsTab::from_digit("6"), Some(SettingsTab::Muted));
        assert_eq!(SettingsTab::from_digit("8"), None);
        assert_eq!(SettingsTab::from_digit("0"), None);
    }
}
