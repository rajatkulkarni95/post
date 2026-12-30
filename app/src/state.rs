//! Application state: 0ms in-memory account/split filtering, pre-cached GPU lining tiles,
//! Blitz HTML plate cache with character/link/image layout, interactive selection state,
//! rich composer drafts (Cc/Bcc, attachments, links, formatting, Blitz preview), and timed toasts.

use crate::client::{
    Account, AttachmentMeta, Client, Cmd, ContactProfile, DraftItem, Event, OtpInfo, OutboxItem,
    PlateLayout, SendAttachment, SendRequest, StatusResponse, ThreadDetail, ThreadSummary,
    fetch_initial_sync,
};
use crate::config::{DefaultView, Density, Prefs, ThemeMode};
use crate::field::{self, Lining, Pat};
use crate::plate::{PlateInteraction, selected_text};
use crate::quicklook::{QlItem, QuickLookState};
use crate::recipients::{
    AutocompleteState, OpenProfilePopover, RecipientField, RecipientTarget, field_ref,
    profile_cache_key,
};
use crate::theme::{self, SCALE, acct_ink, all_ink, hex, pat_from_str};
use rune::tok::motion;
use rune::{Block, Color, Mark, Pixels, TextEdit, Tx};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

pub const TILE_PT: f32 = 180.0;

/// Width of the workspace strip on the far left (EML-35): one stamp button per account.
/// Kept tight so the stamps sit close to the rail panel beside them.
pub const STRIP_W: f32 = 44.0;
/// Single canonical HTML plate width shared by postd's pre-warmer, Peek, and Reader (0ms reuse!).
pub const PLATE_W: u32 = 640;
const MAX_ATTACHMENT_TOTAL: u64 = 24 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Inbox,
    Thread,
    Compose,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReaderMode {
    Html,
    Plain,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dropdown {
    AccountSwitcher,
    SendFrom,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsTab {
    Appearance,
    Accounts,
    Sending,
    Notifications,
    Signatures,
    Muted,
    Shortcuts,
}

impl SettingsTab {
    /// The tabs in rail order; a tab's number key is its place here, from 1.
    pub const ALL: [SettingsTab; 7] = [
        SettingsTab::Appearance,
        SettingsTab::Accounts,
        SettingsTab::Sending,
        SettingsTab::Notifications,
        SettingsTab::Signatures,
        SettingsTab::Muted,
        SettingsTab::Shortcuts,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::Appearance => "Appearance",
            SettingsTab::Accounts => "Accounts",
            SettingsTab::Sending => "Sending",
            SettingsTab::Notifications => "Notifications",
            SettingsTab::Signatures => "Signatures",
            SettingsTab::Muted => "Muted senders",
            SettingsTab::Shortcuts => "Shortcuts",
        }
    }

    /// The tab a typed digit names, if it names one.
    pub fn from_digit(t: &str) -> Option<SettingsTab> {
        let n = t.parse::<usize>().ok()?;
        Self::ALL.get(n.checked_sub(1)?).copied()
    }
}

pub struct CachedPlate {
    /// Seamless vertical GPU texture slices (each <= 2048px tall) with their logical height in CSS pt.
    pub slices: Vec<(Pixels, f32)>,
    pub logical_w: f32,
    pub logical_h: f32,
    pub bg: Color,
    pub layout: PlateLayout,
}

/// Split an arbitrarily tall RGBA8 buffer into <=2048px-tall GPU `Pixels` slices so long
/// newsletters & threads never hit GPU max texture limits or get clipped.
pub fn slice_plate_rgba(width_px: u32, height_px: u32, logical_h: f32, rgba: Vec<u8>) -> Vec<(Pixels, f32)> {
    const MAX_SLICE_PX: u32 = 2048;
    let stride = (width_px as usize) * 4;
    if stride == 0 || height_px == 0 || rgba.len() < stride {
        return Vec::new();
    }
    let actual_h = (rgba.len() / stride) as u32;
    let h = height_px.min(actual_h).max(1);
    if h <= MAX_SLICE_PX {
        let px = Pixels::new();
        px.set(width_px, h, rgba);
        return vec![(px, logical_h)];
    }
    let mut out = Vec::new();
    let mut y = 0u32;
    while y < h {
        let sh = (h - y).min(MAX_SLICE_PX);
        let b0 = (y as usize) * stride;
        let b1 = ((y + sh) as usize) * stride;
        let px = Pixels::new();
        px.set(width_px, sh, rgba[b0..b1].to_vec());
        let frac = (sh as f32) / (h as f32);
        out.push((px, logical_h * frac));
        y += sh;
    }
    out
}

pub struct CachedPreview {
    #[allow(dead_code)]
    pub tag: u64,
    pub pixels: Pixels,
    pub logical_w: f32,
    pub logical_h: f32,
    pub bg: Color,
}

#[derive(Clone, Debug)]
pub struct DraftAttachment {
    pub path: PathBuf,
    pub filename: String,
    pub size_bytes: u64,
}

pub struct Forward {
    pub msg_id: String,
    pub prep: Option<crate::client::ForwardPrep>,
}

pub struct ComposerDraft {
    pub draft_id: Option<String>,
    /// The account's signature is left off this one message.
    pub sig_off: bool,
    pub to: RecipientField,
    pub cc: RecipientField,
    pub bcc: RecipientField,
    pub show_cc: bool,
    pub show_bcc: bool,
    pub body: TextEdit,
    pub attachments: Vec<DraftAttachment>,
    pub show_format: bool,
    pub link_open: bool,
    pub link_url: TextEdit,
    pub link_label: TextEdit,
    pub preview_open: bool,
    pub preview_tag: u64,
    pub preview_plate: Option<CachedPreview>,
    pub schedule_open: bool,
    pub schedule_custom: TextEdit,
    pub drop_hover: bool,
}

impl Default for ComposerDraft {
    fn default() -> Self {
        Self::new()
    }
}

impl ComposerDraft {
    pub fn new() -> Self {
        Self {
            draft_id: None,
            sig_off: false,
            to: RecipientField::new(),
            cc: RecipientField::new(),
            bcc: RecipientField::new(),
            show_cc: false,
            show_bcc: false,
            body: TextEdit::new("").rich(),
            attachments: Vec::new(),
            show_format: false,
            link_open: false,
            link_url: TextEdit::new(""),
            link_label: TextEdit::new(""),
            preview_open: false,
            preview_tag: 0,
            preview_plate: None,
            schedule_open: false,
            schedule_custom: TextEdit::new(""),
            drop_hover: false,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn total_attachment_bytes(&self) -> u64 {
        self.attachments.iter().map(|a| a.size_bytes).sum()
    }

    pub fn add_files(&mut self, paths: &[PathBuf]) -> Result<usize, String> {
        let mut added = 0usize;
        let mut running = self.total_attachment_bytes();
        for p in paths {
            let Ok(meta) = std::fs::metadata(p) else { continue };
            if !meta.is_file() {
                continue;
            }
            if self.attachments.iter().any(|a| &a.path == p) {
                continue;
            }
            let sz = meta.len();
            if running + sz > MAX_ATTACHMENT_TOTAL {
                return Err("Attachments exceed 24 MB limit".into());
            }
            let filename = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("attachment")
                .to_string();
            running += sz;
            self.attachments.push(DraftAttachment {
                path: p.clone(),
                filename,
                size_bytes: sz,
            });
            added += 1;
        }
        Ok(added)
    }

    pub fn open_link_bar(&mut self) {
        self.link_open = true;
        let existing = self.body.active_link().unwrap_or("").to_string();
        self.link_url = TextEdit::new(existing);
        let sel = self.body.selected().to_string();
        self.link_label = TextEdit::new(sel);
    }

    pub fn apply_link(&mut self) -> bool {
        let raw_url = self.link_url.text.trim().to_string();
        if raw_url.is_empty() {
            self.body.set_link(None);
            self.link_open = false;
            return true;
        }
        let url = if raw_url.contains("://") || raw_url.starts_with("mailto:") {
            raw_url
        } else {
            format!("https://{raw_url}")
        };
        let (a, b) = self.body.range();
        if a == b {
            let label = self.link_label.text.trim();
            let text_to_insert = if label.is_empty() { url.as_str() } else { label };
            let start = a;
            self.body.insert(text_to_insert);
            let end = start + text_to_insert.len();
            self.body.set_selection(start, end);
            self.body.set_link(Some(&url));
            self.body.set_caret(end);
        } else {
            self.body.set_link(Some(&url));
        }
        self.link_open = false;
        true
    }

    pub fn to_send_attachments(&self) -> Vec<SendAttachment> {
        self.attachments
            .iter()
            .map(|a| SendAttachment {
                path: a.path.to_string_lossy().into_owned(),
                filename: a.filename.clone(),
                mime_type: String::new(),
            })
            .collect()
    }

    pub fn html_for_send(&self) -> Option<String> {
        if self.body.is_plain() {
            None
        } else {
            Some(self.body.to_html())
        }
    }

    pub fn html_for_preview(&self) -> String {
        if self.body.text.trim().is_empty() {
            "<p style=\"color:#888\"><i>(empty message)</i></p>".into()
        } else {
            self.body.to_html()
        }
    }
}

#[derive(Clone, Debug)]
pub enum InboxListItem {
    DayHeader(&'static str, usize),
    Thread(usize),
    LoadMore,
}

pub struct State {
    pub api_url: String,
    pub client: Option<Client>,
    pub prefs: Prefs,
    pub system_dark: bool,

    // Live window dimensions from Rune's on_layout (adapts smoothly to half-screen vs Super+Alt+F full-width)
    pub win_w: f32,
    pub win_h: f32,
    pub peek_drag_start: f32,

    pub screen: Screen,
    pub settings_tab: SettingsTab,
    pub settings_row: usize,
    pub reader_mode: ReaderMode,
    pub dropdown: Option<Dropdown>,
    pub dropdown_selected: usize,
    /// Two-key navigation chord (`g` then `i`/`w`/`s`/`t`/`a`/`g`)
    pub go_mode: bool,

    // Live scroll state (offset_y, max_y) for smooth Up/Down/Space email scrolling
    pub peek_scroll: Rc<Cell<(f32, f32)>>,
    pub reader_scroll: Rc<Cell<(f32, f32)>>,
    pub peek_target_y: f32,
    pub reader_target_y: f32,

    // Command palette (Ctrl+K / Cmd+K) & Keybinding sheet (?)
    pub cmd_open: bool,
    pub cmd_edit: TextEdit,
    pub cmd_selected: usize,
    pub cmd_mail_results: Vec<ThreadSummary>,
    pub pending_open_tid: Option<String>,
    pub help_open: bool,
    /// Which page of the help sheet is showing; 0 is the place you opened it from.
    pub help_page: usize,

    /// Dismissed OTP msg_id — if a newer OTP arrives, the banner automatically reappears!
    pub dismissed_otp_id: Option<String>,

    /// Inline Quick Look lightbox state (PDF, image, text preview).
    pub quicklook: Option<QuickLookState>,
    /// Counts files shown in the viewer; each gets the next number as its token.
    pub ql_seq: u64,
    /// Snapshot scenes only: open the viewer on the thread's last file once the client exists.
    pub snap_quicklook: bool,

    /// Saved drafts loaded from SQLite.
    pub drafts: Vec<DraftItem>,

    pub status: StatusResponse,
    /// Full local inbox cache (loaded in 2,500-thread pages as you scroll) for 0ms instant switching.
    pub all_inbox: Vec<ThreadSummary>,
    /// Currently visible thread list (filtered in-memory for inbox, or fetched for sent/done/snoozed/search).
    pub threads: Vec<ThreadSummary>,
    /// Precomputed flat list of DayHeader + Thread indices for Rune's O(1) `virtual_rows` list!
    pub list_items: Vec<InboxListItem>,
    pub list_version: u64,
    pub loading_more: bool,
    pub has_more_inbox: bool,
    pub has_more_view: bool,
    pub last_push_refresh: Option<std::time::Instant>,
    pub selected: usize,
    pub scope: Option<String>, // None = All inboxes, Some(account_id)
    pub mailbox: String,       // inbox, waiting, snoozed, sent, done
    pub split: String,         // everything, important, waiting, receipts, feeds

    pub search_open: bool,
    pub search_edit: TextEdit,

    pub thread_cache: HashMap<String, ThreadDetail>,
    pub active_thread: Option<ThreadDetail>,
    pub expanded_msgs: HashSet<String>,
    /// Messages whose To and Cc are written out in full, with addresses.
    pub recipients_open: HashSet<String>,
    pub collapsed_msgs: HashSet<String>,
    pub inline_html_msgs: HashSet<String>,
    pub show_all_folded: bool,
    /// The thread's file index (under the heading) is showing.
    pub thread_files_open: bool,
    pub focused_msg_idx: Option<usize>,
    pub reply_open: bool,
    /// What the open menu is about, when it is about a file, an account or a draft.
    pub menu_about: crate::menu::About,
    /// The open menu, if any (`.` on a message, right-click).
    pub menu: Option<crate::menu::Menu>,
    /// Where the target message's handle is on screen, so its menu can drop from it.
    pub handle_rect: std::rc::Rc<std::cell::Cell<[f32; 4]>>,
    /// Set while the reply box holds a forward: the message being forwarded and, once the
    /// daemon has made it, what goes under your note.
    pub forward: Option<Forward>,
    /// Pictures shown in letters, by message and attachment. `None` while one is on its way.
    pub pictures: HashMap<(String, usize), Option<(Pixels, u32, u32)>>,
    /// The open source view (Shift+S).
    pub source_view: Option<crate::source_view::SourceView>,
    /// The link under the pointer in a letter: its real address, and the host its words claim
    /// when that differs.
    pub prose_hover: Option<(String, Option<String>)>,
    /// Messages whose quoted history is written out.
    pub quoted_open: HashSet<String>,
    /// The thread heading's list of who is on the thread.
    pub thread_people_open: bool,
    /// The message the open reply answers. `None` is the latest.
    pub reply_target: Option<String>,
    pub reply_draft: ComposerDraft,

    pub compose_acct: usize,
    pub compose_subject: TextEdit,
    pub compose_draft: ComposerDraft,
    pub next_preview_tag: u64,

    // Recipient autocomplete & quiet contact profile detail cache
    pub autocomplete: AutocompleteState,
    pub contact_profiles: HashMap<String, ContactProfile>,
    pub profile_inflight: HashSet<String>,
    pub recipient_profile_open: Option<OpenProfilePopover>,
    pub recipient_rects: [Option<[f32; 4]>; 6],

    // Multi-width Blitz HTML plate cache: (msg_id, width_bucket) -> CachedPlate
    pub plate_cache: HashMap<(String, u32), CachedPlate>,
    pub plate_inflight: HashSet<(String, u32)>,
    pub plate_sel: PlateInteraction,

    // Pre-cached 180x180 GPU lining tiles keyed by (account_id, dark) — 0ms account & theme switching!
    pub frame_tiles: HashMap<(Option<String>, bool), Pixels>,
    pub pocket_tiles: HashMap<(Option<String>, bool), Pixels>,
    pub stamp_tiles: HashMap<(Option<String>, bool), Pixels>,

    pub last_archived: Option<String>,
    /// Addresses you asked never to be offered as recipients.
    pub hidden_contacts: Vec<String>,
    /// People's pictures by address. `None` once asked for and there is none (or not yet).
    pub contact_photos: HashMap<String, Option<Pixels>>,
    /// The sign-in under way, as the daemon reports it.
    pub signin: Option<crate::client::SigninProgress>,
    /// Text to put on the clipboard at the next tick (a sign-in code).
    pub copy_pending: Option<String>,
    /// What each notification setting would have shown lately, for Settings.
    pub notify_preview: Option<serde_json::Value>,
    /// Signature editors in Settings, by account id.
    pub sig_edit: HashMap<String, TextEdit>,
    /// The account whose signature is open for editing in Settings.
    pub sig_open: Option<String>,
    /// How each account usually signs off, asked of the daemon when Settings opens.
    pub sig_suggest: HashMap<String, Option<String>>,
    /// A line under the list's heading in Spam and Trash: reading, or which accounts are missing.
    pub folder_note: Option<String>,
    /// Settings is waiting for the new key of this shortcut (its key in the table).
    pub rebinding: Option<String>,
    /// Hidden mail is in sight for now (Shift H). Never saved: every launch starts with it hidden.
    pub nsfw_shown: bool,
    /// Everything the daemon sent for the view on screen, hidden mail included, so showing it
    /// and putting it away is a matter of this list and needs no fetch. (The inbox has `all_inbox`.)
    pub view_all: Vec<ThreadSummary>,
    /// Bring the selected row into sight at the next tick (rows were added or taken away around it).
    pub show_selected_pending: bool,
    /// The send checks were shown and answered "send anyway"; the next send goes through.
    pub send_confirmed: bool,
    /// Take keyboard focus out of whatever input has it, at the next tick (a question opened
    /// over a composer must get the keys, not the text box behind it).
    pub blur_pending: bool,
    /// A new view was opened (a mailbox, a tab, an account): at the next tick the list and the
    /// reading pane go back to the top, where the selection already is.
    pub list_top_pending: u8,
    /// The new view's threads are still on their way from the daemon; go to the top when they land.
    pub list_top_on_arrival: bool,
    /// The reply box takes the height of the sheet.
    pub reply_tall: bool,
    /// Threads selected in the list, to act on together.
    pub sel: HashSet<String>,
    /// Where a growing selection started.
    pub sel_anchor: Option<usize>,
    /// What was done to threads, newest last; `U` takes the last one back.
    pub undo: Vec<crate::triage::Undo>,
    pub pending_outbox: Option<OutboxItem>,
    pub toast: Option<String>,
    pub toast_until: Option<std::time::Instant>,
    /// A sync was asked for and hasn't come back yet.
    pub syncing: bool,
    pub poll_tick: f64,
}

impl Default for State {
    fn default() -> Self {
        let api_url = std::env::var("POSTD_URL").unwrap_or_else(|_| "http://127.0.0.1:4729".into());
        let prefs = Prefs::load();
        let default_reader = match prefs.default_view {
            DefaultView::Html => ReaderMode::Html,
            DefaultView::Plain => ReaderMode::Plain,
        };
        let mut s = Self {
            api_url: api_url.clone(),
            client: None,
            prefs,
            system_dark: false,
            win_w: 1440.0,
            win_h: 900.0,
            peek_drag_start: 420.0,
            screen: Screen::Inbox,
            settings_tab: SettingsTab::Appearance,
            settings_row: 0,
            reader_mode: default_reader,
            dropdown: None,
            dropdown_selected: 0,
            go_mode: false,
            peek_scroll: Rc::new(Cell::new((0.0, 0.0))),
            reader_scroll: Rc::new(Cell::new((0.0, 0.0))),
            peek_target_y: 0.0,
            reader_target_y: 0.0,
            cmd_open: false,
            cmd_edit: TextEdit::new(""),
            cmd_selected: 0,
            cmd_mail_results: Vec::new(),
            pending_open_tid: None,
            help_open: false,
            help_page: 0,
            dismissed_otp_id: None,
            quicklook: None,
            ql_seq: 0,
            snap_quicklook: false,
            drafts: Vec::new(),
            status: StatusResponse::default(),
            all_inbox: Vec::new(),
            threads: Vec::new(),
            list_items: Vec::new(),
            list_version: 0,
            loading_more: false,
            has_more_inbox: true,
            has_more_view: true,
            last_push_refresh: None,
            selected: 0,
            scope: None,
            mailbox: "inbox".into(),
            split: "everything".into(),
            search_open: false,
            search_edit: TextEdit::new(""),
            thread_cache: HashMap::new(),
            active_thread: None,
            expanded_msgs: HashSet::new(),
            recipients_open: HashSet::new(),
            collapsed_msgs: HashSet::new(),
            inline_html_msgs: HashSet::new(),
            show_all_folded: false,
            thread_files_open: false,
            focused_msg_idx: None,
            reply_open: false,
            reply_target: None,
            menu_about: crate::menu::About::None,
            menu: None,
            handle_rect: Default::default(),
            thread_people_open: false,
            prose_hover: None,
            source_view: None,
            pictures: HashMap::new(),
            forward: None,
            quoted_open: HashSet::new(),
            reply_draft: ComposerDraft::new(),
            compose_acct: 0,
            compose_subject: TextEdit::new(""),
            compose_draft: ComposerDraft::new(),
            next_preview_tag: 1,
            autocomplete: AutocompleteState::default(),
            contact_profiles: HashMap::new(),
            profile_inflight: HashSet::new(),
            recipient_profile_open: None,
            recipient_rects: [None; 6],
            plate_cache: HashMap::new(),
            plate_inflight: HashSet::new(),
            plate_sel: PlateInteraction::default(),
            frame_tiles: HashMap::new(),
            pocket_tiles: HashMap::new(),
            stamp_tiles: HashMap::new(),
            last_archived: None,
            hidden_contacts: Vec::new(),
            contact_photos: HashMap::new(),
            signin: None,
            copy_pending: None,
            notify_preview: None,
            sig_edit: HashMap::new(),
            sig_open: None,
            sig_suggest: HashMap::new(),
            folder_note: None,
            rebinding: None,
            nsfw_shown: false,
            view_all: Vec::new(),
            show_selected_pending: false,
            send_confirmed: false,
            blur_pending: false,
            list_top_pending: 0,
            list_top_on_arrival: false,
            reply_tall: false,
            sel: HashSet::new(),
            sel_anchor: None,
            undo: Vec::new(),
            pending_outbox: None,
            toast: None,
            toast_until: None,
            syncing: false,
            poll_tick: 0.0,
        };
        if let Some((status, threads, first)) = fetch_initial_sync(&api_url) {
            s.status = status;
            s.snap_fake_trouble();
            s.all_inbox = threads.clone();
            s.has_more_inbox = s.all_inbox.len() >= 2500;
            s.threads = threads;
            s.rebuild_list_items();
            if let Some(td) = first {
                s.thread_cache.insert(td.summary.id.clone(), td.clone());
                s.active_thread = Some(td);
            }
        }
        s.ensure_tiles_built();
        s
    }
}

impl State {
    pub fn show_toast(&mut self, msg: impl Into<String>, secs: f32) {
        self.toast = Some(msg.into());
        self.toast_until = Some(std::time::Instant::now() + std::time::Duration::from_secs_f32(secs));
    }

    pub fn expire_toast(&mut self) -> bool {
        if let Some(until) = self.toast_until {
            if std::time::Instant::now() >= until {
                self.toast = None;
                self.toast_until = None;
                return true;
            }
        }
        false
    }

    #[allow(dead_code)]
    pub fn is_dark(&self) -> bool {
        match self.prefs.theme {
            ThemeMode::System => self.system_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::Custom => self.resolved_theme(self.system_dark).dark,
        }
    }

    /// The theme to draw with: built-ins by name, or the two custom colors run through the
    /// contrast logic (EML-38).
    pub fn resolved_theme(&self, system_dark: bool) -> crate::theme::Th {
        match self.prefs.theme {
            ThemeMode::System => crate::theme::theme(system_dark),
            ThemeMode::Light => crate::theme::theme(false),
            ThemeMode::Dark => crate::theme::theme(true),
            ThemeMode::Custom => crate::theme::derive(
                crate::theme::hex(&self.prefs.custom_base),
                crate::theme::hex(&self.prefs.custom_accent),
            ),
        }
    }

    /// Pick the custom theme's two colors; tiles rebuild so the lining follows the new stock.
    pub fn set_custom_colors(&mut self, base: &str, accent: &str) {
        self.prefs.custom_base = base.to_string();
        self.prefs.custom_accent = accent.to_string();
        self.prefs.theme = ThemeMode::Custom;
        self.prefs.save();
        self.frame_tiles.clear();
        self.pocket_tiles.clear();
        self.stamp_tiles.clear();
    }

    #[allow(dead_code)]
    pub fn is_narrow(&self) -> bool {
        self.win_w < 1220.0
    }

    /// The total width of the left chrome: the workspace strip (EML-35) plus the rail panel.
    /// Everything that lays the main content out reads `win_w - rail_width()`, so the strip is
    /// accounted for everywhere at once.
    pub fn rail_width(&self) -> f32 {
        let panel = if self.win_w < 1050.0 {
            188.0
        } else if self.win_w < 1300.0 {
            210.0
        } else {
            232.0
        };
        panel + STRIP_W
    }

    pub fn peek_width(&self) -> f32 {
        self.prefs.peek_width_for(self.win_w)
    }

    #[allow(dead_code)]
    pub fn width_bucket(w: f32) -> u32 {
        let clamped = w.clamp(320.0, 960.0);
        (((clamped / 40.0).round() as u32) * 40).max(320)
    }

    pub fn find_account(&self, id: &str) -> Option<&Account> {
        self.status.accounts.iter().find(|a| a.id == id)
    }

    pub fn scope_account(&self) -> Option<&Account> {
        self.scope.as_deref().and_then(|id| self.find_account(id))
    }

    /// Ask the daemon to check every account now. Quiet is for the check made when the window
    /// opens: nobody asked, so nothing is announced. Asking again while one is running does nothing.
    pub fn sync_now(&mut self, quiet: bool) {
        if self.syncing {
            if !quiet {
                self.show_toast("Still syncing…", 1.5);
            }
            return;
        }
        let Some(c) = &self.client else { return };
        c.send(Cmd::SyncNow { quiet });
        self.syncing = true;
        if !quiet {
            self.show_toast("Syncing…", 1.5);
        }
    }

    pub fn active_sending_account(&self) -> Option<&Account> {
        if self.screen == Screen::Compose {
            return self
                .status
                .accounts
                .get(self.compose_acct)
                .or_else(|| self.status.accounts.first());
        }
        if let Some(td) = &self.active_thread {
            if let Some(a) = self.find_account(&td.summary.account_id) {
                return Some(a);
            }
        }
        self.scope_account().or_else(|| self.status.accounts.first())
    }

    /// Pre-build tiny seamless tiles (180x180 pt = ~0.9ms each!) for every account in BOTH light & dark
    /// so switching accounts or themes is literally 0ms with zero main-thread stutter.
    pub fn ensure_tiles_built(&mut self) {
        let accts: Vec<Option<Account>> = std::iter::once(None)
            .chain(self.status.accounts.iter().cloned().map(Some))
            .collect();

        // Built-in modes keep both variants prebuilt (switching is 0ms); a custom theme has
        // one effective variant, derived from its two colors.
        let variants: Vec<(bool, theme::Th)> = match self.prefs.theme {
            ThemeMode::Custom => {
                let th = self.resolved_theme(self.system_dark);
                vec![(th.dark, th)]
            }
            _ => vec![(false, theme::theme(false)), (true, theme::theme(true))],
        };

        for (dark, th) in variants {
            // EML-37: keep the lining present but quiet — roughly half the pattern's former
            // strength, a lighter flat wash, so mail stays the loudest thing on screen.
            let (f_tint, f_print) = if dark { (0.07, 0.10) } else { (0.08, 0.17) };
            let (p_tint, p_print) = if dark { (0.08, 0.13) } else { (0.07, 0.15) };

            for maybe in &accts {
                let key = (maybe.as_ref().map(|a| a.id.clone()), dark);
                if self.frame_tiles.contains_key(&key) {
                    continue;
                }
                let (pat, ink) = match maybe {
                    Some(a) => (pat_from_str(&a.pattern), acct_ink(a, th)),
                    None => (Pat::Weave, all_ink(th)),
                };

                let fl = Lining { pat, stock: th.stock, ink, tint: f_tint, print: f_print };
                let (fw, fh, fpx) = field::render(&fl, TILE_PT, TILE_PT, SCALE, |_, _| (1.0, 1.0));
                let fp = Pixels::new();
                fp.set(fw, fh, fpx);
                self.frame_tiles.insert(key.clone(), fp);

                let pl = Lining { pat, stock: th.stock, ink, tint: p_tint, print: p_print };
                let (pw, ph, ppx) = field::render(&pl, TILE_PT, TILE_PT, SCALE, |_, _| (1.0, 1.0));
                let pp = Pixels::new();
                pp.set(pw, ph, ppx);
                self.pocket_tiles.insert(key.clone(), pp);

                let ground = if dark { ink.mix(th.stock, 0.52) } else { ink.mix(th.sheet, 0.08) };
                let sl = Lining {
                    pat,
                    stock: ground,
                    ink: if dark { ink.mix(Color::WHITE, 0.35) } else { th.sheet },
                    tint: 0.0,
                    print: if dark { 0.85 } else { 0.62 },
                };
                let (sw, sh, spx) = field::render(&sl, 22.0, 22.0, SCALE, |_, _| (1.0, 1.0));
                let sp = Pixels::new();
                sp.set(sw, sh, spx);
                self.stamp_tiles.insert(key, sp);
            }
        }
    }

    pub fn frame_tile(&self, account_id: Option<&str>, dark: bool) -> Option<&Pixels> {
        self.frame_tiles
            .get(&(account_id.map(String::from), dark))
            .or_else(|| self.frame_tiles.get(&(None, dark)))
    }

    pub fn pocket_tile(&self, account_id: Option<&str>, dark: bool) -> Option<&Pixels> {
        self.pocket_tiles
            .get(&(account_id.map(String::from), dark))
            .or_else(|| self.pocket_tiles.get(&(None, dark)))
    }

    pub fn stamp_tile(&self, account_id: Option<&str>, dark: bool) -> Option<&Pixels> {
        self.stamp_tiles
            .get(&(account_id.map(String::from), dark))
            .or_else(|| self.stamp_tiles.get(&(None, dark)))
    }

    pub fn rebuild_list_items(&mut self) {
        self.list_items.clear();
        self.list_items.reserve(self.threads.len() + 14);
        let mut last_day = "";
        let mut hdr_seq = 0usize;
        for (i, item) in self.threads.iter().enumerate() {
            let day = crate::theme::day_bucket(item.last_ts);
            if day != last_day {
                self.list_items.push(InboxListItem::DayHeader(day, hdr_seq));
                hdr_seq += 1;
                last_day = day;
            }
            self.list_items.push(InboxListItem::Thread(i));
        }
        let more_avail = if self.mailbox == "inbox" && self.search_edit.text.trim().is_empty() {
            self.has_more_inbox
        } else {
            self.has_more_view
        };
        if more_avail && !self.threads.is_empty() {
            self.list_items.push(InboxListItem::LoadMore);
        }
        self.list_version = self.list_version.wrapping_add(1);
    }

    pub fn apply_local_filter(&mut self) {
        if self.mailbox == "inbox" && self.search_edit.text.trim().is_empty() {
            let scope = self.scope.as_deref();
            let split = self.split.as_str();
            let hiding = self.hiding_nsfw();
            self.threads = self
                .all_inbox
                .iter()
                .filter(|t| !t.archived && t.snoozed_until.is_none())
                .filter(|t| scope.is_none_or(|aid| t.account_id == aid))
                .filter(|t| split == "everything" || t.split == split)
                .filter(|t| !(hiding && t.nsfw))
                .cloned()
                .collect();
            if self.selected >= self.threads.len() {
                self.selected = self.threads.len().saturating_sub(1);
            }
            self.rebuild_list_items();
            // Never yank away a thread the user is actively reading (e.g. opened from Ctrl+K) on background sync!
            if self.screen != Screen::Thread {
                self.sync_active_to_selected();
            }
        }
    }

    pub fn load_more_if_needed(&mut self) {
        if self.loading_more {
            return;
        }
        let Some(c) = &self.client else { return };
        if self.mailbox == "inbox" && self.search_edit.text.trim().is_empty() {
            if self.has_more_inbox {
                self.loading_more = true;
                c.send(Cmd::LoadMoreInbox(self.all_inbox.len()));
            }
        } else if self.mailbox != "drafts" && self.has_more_view {
            self.loading_more = true;
            c.send(Cmd::Refresh {
                account: self.scope.clone(),
                mailbox: self.mailbox.clone(),
                split: if self.mailbox == "inbox" { Some(self.split.clone()) } else { None },
                query: self.search_edit.text.clone(),
                offset: self.threads.len(),
            });
        }
    }

    pub fn sync_active_to_selected(&mut self) {
        let Some(cur) = self.threads.get(self.selected).cloned() else {
            self.active_thread = None;
            self.plate_sel.clear();
            return;
        };
        let same_thread = self
            .active_thread
            .as_ref()
            .is_some_and(|t| t.summary.id == cur.id);
        if !same_thread {
            self.plate_sel.clear();
        }
        if let Some(cached) = self.thread_cache.get(&cur.id).cloned() {
            self.active_thread = Some(cached);
            self.request_plate_for_active();
        } else if let Some(c) = &self.client {
            // Not here yet. The pane keeps what it shows until this arrives (a few frames):
            // blanking it made every tab switch flicker.
            c.send(Cmd::FetchThread(cur.id.clone()));
        }
        let mut to_fetch_threads: Vec<String> = Vec::new();
        let mut to_fetch_plates: Vec<String> = Vec::new();
        for offset in [1isize, 2, 3, -1, 4, 5, -2, 6] {
            let ni = self.selected as isize + offset;
            if ni >= 0 && (ni as usize) < self.threads.len() {
                let ntid = &self.threads[ni as usize].id;
                if let Some(td) = self.thread_cache.get(ntid) {
                    if let Some(last) = td.messages.last() {
                        if last.has_html && self.prefs.default_view == DefaultView::Html {
                            to_fetch_plates.push(last.id.clone());
                        }
                    }
                } else {
                    to_fetch_threads.push(ntid.clone());
                }
            }
        }
        if let Some(c) = &self.client {
            for ntid in to_fetch_threads {
                c.send(Cmd::FetchThread(ntid));
            }
        }
        for mid in to_fetch_plates {
            self.request_plate(&mid, PLATE_W);
        }
    }

    pub fn request_plate_for_active(&mut self) {
        let Some(td) = &self.active_thread else { return };
        let Some(last) = td.messages.last() else { return };
        if !last.has_html {
            return;
        }
        self.request_plate(&last.id.clone(), PLATE_W);
    }

    pub fn request_plate(&mut self, msg_id: &str, width: u32) {
        let key = (msg_id.to_string(), width);
        if self.plate_cache.contains_key(&key) || self.plate_inflight.contains(&key) {
            return;
        }
        self.plate_inflight.insert(key);
        if let Some(c) = &self.client {
            c.send(Cmd::FetchPlate {
                msg_id: msg_id.to_string(),
                width,
                scale: 1.5,
            });
        }
    }

    pub fn get_plate(&self, msg_id: &str, preferred_width: u32) -> Option<&CachedPlate> {
        if let Some(exact) = self.plate_cache.get(&(msg_id.to_string(), preferred_width)) {
            return Some(exact);
        }
        self.plate_cache
            .iter()
            .find(|((id, _), _)| id == msg_id)
            .map(|(_, v)| v)
    }

    /// Copy active HTML plate selection (text or selected image) via `Ctrl+C`.
    pub fn copy_plate_selection(&mut self, tx: &mut Tx) -> bool {
        let mid = self.plate_sel.msg_id.clone();
        if mid.is_empty() {
            return false;
        }
        let Some(plate) = self.get_plate(&mid, PLATE_W) else { return false };
        if let Some(range) = self.plate_sel.ordered_range() {
            let txt = selected_text(&plate.layout, range);
            if !txt.trim().is_empty() {
                tx.copy(txt);
                self.show_toast("Copied text", 1.5);
                return true;
            }
        }
        if let Some(si) = self.plate_sel.selected_image {
            if let Some(img) = plate.layout.images.get(si) {
                let url = img.src.clone();
                if let Some(c) = &self.client {
                    c.send(Cmd::CopyImageAsset { url });
                }
                return true;
            }
        }
        false
    }

    pub fn select_all_plate_text(&mut self, msg_id: &str) -> bool {
        let Some(plate) = self.get_plate(msg_id, PLATE_W) else { return false };
        if plate.layout.lines.is_empty() {
            return false;
        }
        let last_li = plate.layout.lines.len() - 1;
        let last_ci = plate.layout.lines[last_li].text.chars().count();
        self.plate_sel.msg_id = msg_id.to_string();
        self.plate_sel.selected_image = None;
        self.plate_sel.anchor = Some((0, 0));
        self.plate_sel.focus = Some((last_li, last_ci));
        true
    }

    pub fn quote_into_reply(&mut self, snippet: &str, tx: &mut Tx) {
        let trimmed = snippet.trim();
        if trimmed.is_empty() {
            return;
        }
        if self.screen == Screen::Inbox {
            self.open_selected();
        }
        self.reply_open = true;
        self.plate_sel.clear();
        let draft = &mut self.reply_draft.body;
        if !draft.text.is_empty() && !draft.text.ends_with('\n') {
            let end = draft.text.len();
            draft.set_caret(end);
            draft.insert("\n");
        }
        let start = draft.text.len();
        draft.set_caret(start);
        draft.insert(trimmed);
        let q_end = draft.text.len();
        draft.set_selection(start, q_end);
        draft.set_block(Block::Quote);
        draft.set_caret(q_end);
        draft.insert("\n\n");
        let after = draft.text.len();
        draft.set_caret(after);
        draft.set_block(Block::Paragraph);
        tx.focus_when_shown("reply-input", false);
    }

    pub fn request_draft_preview(&mut self, is_reply: bool) {
        self.next_preview_tag += 1;
        let tag = self.next_preview_tag;
        let html = if is_reply {
            self.reply_draft.preview_tag = tag;
            self.reply_draft.html_for_preview()
        } else {
            self.compose_draft.preview_tag = tag;
            self.compose_draft.html_for_preview()
        };
        if let Some(c) = &self.client {
            c.send(Cmd::RenderPreview {
                tag,
                html,
                width: 620,
                scale: 1.5,
            });
        }
    }

    /// A new view (mailbox, tab, account, search) always opens with its first thread selected
    /// and in sight. The list is moved now, and once more when the view's threads arrive if
    /// they have to be fetched, since a list that is still showing the old view cannot be
    /// trusted to stay where it was put.
    pub fn open_at_top(&mut self) {
        self.selected = 0;
        self.list_top_pending = 2;
        self.list_top_on_arrival = !(self.mailbox == "inbox" && self.search_edit.text.trim().is_empty());
    }

    /// NSFW mail is being kept out of sight right now.
    pub fn hiding_nsfw(&self) -> bool {
        self.prefs.hide_nsfw && !self.nsfw_shown
    }

    /// Settings: hide NSFW mail, or stop. Turning it on also starts the daemon judging mail.
    pub fn set_hide_nsfw(&mut self, on: bool) {
        self.prefs.hide_nsfw = on;
        self.prefs.save();
        self.nsfw_shown = false;
        crate::keys::set_hiding(on);
        self.apply_local_filter();
        // the daemon only marks threads while this is on, so the lists are asked for again
        self.refresh();
    }

    /// Shift H: bring hidden mail into sight, or put it away. Putting it away is immediate and
    /// complete: a hidden thread that is open, in the reading pane or in the viewer is closed.
    /// Nothing is fetched either way; the thread the cursor was on stays under the cursor.
    pub fn toggle_nsfw_shown(&mut self) {
        if !self.prefs.hide_nsfw {
            return;
        }
        self.nsfw_shown = !self.nsfw_shown;
        let hiding = !self.nsfw_shown;
        let was_on = self.threads.get(self.selected).map(|t| (t.id.clone(), t.nsfw));
        let was_at = self.selected;
        if hiding && self.active_thread.as_ref().is_some_and(|t| t.summary.nsfw) {
            self.quicklook = None;
            self.reply_open = false;
            self.menu = None;
            self.active_thread = None;
            if self.screen == Screen::Thread {
                self.screen = Screen::Inbox;
            }
        }
        self.cmd_mail_results.retain(|t| !(hiding && t.nsfw));
        if self.mailbox == "inbox" && self.search_edit.text.trim().is_empty() {
            self.apply_local_filter();
        } else if hiding {
            self.threads.retain(|t| !t.nsfw);
        } else {
            // put the hidden ones back where they belong among the rows already here (rows
            // archived or moved since the list arrived stay gone)
            let here: HashSet<&str> = self.threads.iter().map(|t| t.id.as_str()).collect();
            self.threads = self.view_all.iter().filter(|t| t.nsfw || here.contains(t.id.as_str())).cloned().collect();
        }
        // the same thread stays selected; if it was the one put away, the row that took its place
        self.selected = match &was_on {
            Some((id, _)) => self.threads.iter().position(|t| &t.id == id).unwrap_or_else(|| {
                // rows above it that were also hidden no longer count
                let gone_above = self.view_or_inbox_hidden_above(id);
                was_at.saturating_sub(gone_above)
            }),
            None => 0,
        }
        .min(self.threads.len().saturating_sub(1));
        self.rebuild_list_items();
        if self.screen != Screen::Thread {
            self.sync_active_to_selected();
        }
        self.show_selected_pending = true;
    }

    /// How many hidden rows sit above thread `id` in the list as the daemon sent it.
    fn view_or_inbox_hidden_above(&self, id: &str) -> usize {
        let all = if self.mailbox == "inbox" && self.search_edit.text.trim().is_empty() { &self.all_inbox } else { &self.view_all };
        all.iter().take_while(|t| t.id != id).filter(|t| t.nsfw).count()
    }

    /// From a thread's menu: always hide its sender, or never.
    pub fn mark_sender_nsfw(&mut self, nsfw: bool) {
        let Some(t) = self.targets().first().and_then(|id| self.threads.iter().find(|t| &t.id == id)).cloned() else { return };
        if let Some(c) = &self.client {
            c.send(Cmd::NsfwSender(t.id.clone(), Some(nsfw)));
        }
        // here at once; the daemon's answer follows with the next refresh
        let same = |x: &ThreadSummary| x.sender_name == t.sender_name && x.sender_email == t.sender_email;
        for x in self.all_inbox.iter_mut().chain(self.threads.iter_mut()) {
            if same(x) {
                x.nsfw = nsfw;
            }
        }
        if nsfw && self.hiding_nsfw() {
            self.threads.retain(|x| !x.nsfw);
            self.selected = self.selected.min(self.threads.len().saturating_sub(1));
            self.rebuild_list_items();
            self.sync_active_to_selected();
        }
        self.show_toast(if nsfw { format!("{} is hidden from now on", t.sender_name) } else { format!("{} is never hidden", t.sender_name) }, 2.2);
    }

    pub fn refresh(&self) {
        if let Some(c) = &self.client {
            if self.mailbox == "inbox" && self.search_edit.text.trim().is_empty() {
                c.send(Cmd::LoadAllInbox);
            } else {
                c.send(Cmd::Refresh {
                    account: self.scope.clone(),
                    mailbox: self.mailbox.clone(),
                    split: if self.mailbox == "inbox" { Some(self.split.clone()) } else { None },
                    query: self.search_edit.text.clone(),
                    offset: 0,
                });
            }
        }
    }

    pub fn select_row(&mut self, idx: usize) {
        if self.threads.is_empty() {
            self.selected = 0;
            return;
        }
        self.selected = idx.min(self.threads.len() - 1);
        self.peek_target_y = 0.0;
        self.reader_target_y = 0.0;
        self.sync_active_to_selected();
    }

    /// Move selection by `delta` (`+1` for `j`, `-1` for `k`), smoothly auto-scrolling the inbox list
    /// so the focused row never leaves the viewport, and resetting the email viewer to the top.
    pub fn move_selected(&mut self, delta: isize, tx: &mut Tx) {
        if self.threads.is_empty() {
            return;
        }
        let next = (self.selected as isize + delta).clamp(0, (self.threads.len() - 1) as isize) as usize;
        if next == self.selected {
            return;
        }
        self.jump_selected(next, tx);
    }

    pub fn jump_selected(&mut self, idx: usize, tx: &mut Tx) {
        if self.threads.is_empty() {
            return;
        }
        self.select_row(idx);
        if self.selected + 40 >= self.threads.len() {
            self.load_more_if_needed();
        }
        if let Some(t) = self.threads.get(self.selected) {
            let row_key = format!("row-{}", t.id);
            tx.scroll_into_view_in("inbox-list-scroll", row_key);
        }
        if self.screen == Screen::Thread {
            tx.scroll_to_y("reader-scroll", 0.0);
        } else {
            tx.scroll_to_y("peek-scroll", 0.0);
        }
    }

    /// Smoothly scroll the currently visible email pane (Peek in Inbox, Reader in Thread).
    pub fn scroll_active_email(&mut self, delta: f32, tx: &mut Tx) {
        let (key, cell, target) = if self.screen == Screen::Thread {
            ("reader-scroll", &self.reader_scroll, &mut self.reader_target_y)
        } else {
            ("peek-scroll", &self.peek_scroll, &mut self.peek_target_y)
        };
        let (cur, max_y) = cell.get();
        // If user wheeled/dragged elsewhere since last key press, re-anchor from live offset
        if (*target - cur).abs() > 260.0 {
            *target = cur;
        }
        let upper = if max_y > 0.0 { max_y } else { (cur + delta.abs() + 2000.0).max(0.0) };
        *target = (*target + delta).clamp(0.0, upper);
        tx.scroll_to_with(key, 0.0, *target, motion::SNAPPY);
    }

    pub fn cycle_split(&mut self, dir: isize) {
        const SPLITS: &[&str] = &["everything", "important", "waiting", "receipts", "feeds"];
        let cur = SPLITS.iter().position(|&s| s == self.split).unwrap_or(0) as isize;
        let next = (cur + dir).rem_euclid(SPLITS.len() as isize) as usize;
        self.set_split(SPLITS[next]);
    }

    pub fn cycle_settings_tab(&mut self, dir: isize) {
        let tabs = SettingsTab::ALL;
        let cur = tabs.iter().position(|&t| t == self.settings_tab).unwrap_or(0) as isize;
        self.set_settings_tab(tabs[(cur + dir).rem_euclid(tabs.len() as isize) as usize]);
    }

    pub fn set_settings_tab(&mut self, tab: SettingsTab) {
        if self.settings_tab != tab {
            self.settings_tab = tab;
            self.settings_row = 0;
        }
    }

    pub fn settings_row_count(&self) -> usize {
        match self.settings_tab {
            // the two custom-color rows exist only while the custom theme is on
            SettingsTab::Appearance => {
                if matches!(self.prefs.theme, ThemeMode::Custom) { 10 } else { 8 }
            }
            SettingsTab::Accounts => 1,
            SettingsTab::Shortcuts => 0,
            _ => self.settings_rows().len(),
        }
    }

    /// A key on the focused settings row: left, right, or a press (Enter, Space).
    pub fn settings_step(&mut self, step: crate::settings::Step, tx: &mut Tx) {
        use crate::settings::{Step, step_choice};
        let press = step == Step::Press;
        match self.settings_tab {
            SettingsTab::Appearance => {
                // Visible rows map to logical rows: 0 Theme, 1-2 the custom colors (only while
                // Custom is on, nested under Theme), then 3..9 the rest in display order.
                let custom = matches!(self.prefs.theme, ThemeMode::Custom);
                let row = if custom || self.settings_row == 0 {
                    self.settings_row
                } else {
                    self.settings_row + 2
                };
                match row {
                    0 => {
                        let all = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark, ThemeMode::Custom];
                        let cur = all.iter().position(|t| *t == self.prefs.theme).unwrap_or(0);
                        self.set_theme(all[step_choice(cur, all.len(), step)]);
                    }
                    1 => {
                        // custom theme base: step through the preset stocks
                        let all = crate::theme::CUSTOM_BASES;
                        let cur = all.iter().position(|c| *c == self.prefs.custom_base).unwrap_or(0);
                        let next = all[step_choice(cur, all.len(), step)];
                        let accent = self.prefs.custom_accent.clone();
                        self.set_custom_colors(next, &accent);
                    }
                    2 => {
                        // custom theme accent: step through the preset tints
                        let all = crate::theme::CUSTOM_ACCENTS;
                        let cur = all.iter().position(|c| *c == self.prefs.custom_accent).unwrap_or(0);
                        let next = all[step_choice(cur, all.len(), step)];
                        let base = self.prefs.custom_base.clone();
                        self.set_custom_colors(&base, next);
                    }
                    3 => {
                        let all = [DefaultView::Html, DefaultView::Plain];
                        let cur = all.iter().position(|t| *t == self.prefs.default_view).unwrap_or(0);
                        self.set_default_view(all[step_choice(cur, all.len(), step)]);
                    }
                    4 => {
                        let all = [Density::Comfortable, Density::Compact];
                        let cur = all.iter().position(|t| *t == self.prefs.density).unwrap_or(0);
                        self.set_density(all[step_choice(cur, all.len(), step)]);
                    }
                    5 => {
                        // shown is the first choice, hidden the second
                        let want = step_choice(if self.prefs.show_peek { 0 } else { 1 }, 2, step) == 0;
                        if want != self.prefs.show_peek {
                            self.toggle_peek();
                        }
                    }
                    6 if press => {
                        self.prefs.peek_width_half = 390.0;
                        self.prefs.peek_width_full = 540.0;
                        self.prefs.save();
                        self.show_toast("Reset peek widths", 1.8);
                    }
                    7 => {
                        let want = step_choice(if self.prefs.load_remote_images { 0 } else { 1 }, 2, step) == 0;
                        if want != self.prefs.load_remote_images {
                            self.set_load_remote_images(want);
                        }
                    }
                    8 => {
                        let want = step_choice(if self.prefs.hide_nsfw { 1 } else { 0 }, 2, step) == 1;
                        if want != self.prefs.hide_nsfw {
                            self.set_hide_nsfw(want);
                        }
                    }
                    9 => {
                        // full is the first choice, reduced the second
                        let want = step_choice(if self.prefs.reduce_motion { 1 } else { 0 }, 2, step) == 1;
                        if want != self.prefs.reduce_motion {
                            self.set_reduce_motion(want);
                        }
                    }
                    _ => {}
                }
            }
            SettingsTab::Accounts if press => self.sync_now(false),
            SettingsTab::Accounts | SettingsTab::Shortcuts => {}
            _ => {
                if let Some(ctl) = self.settings_rows().get(self.settings_row).copied() {
                    self.settings_ctl(ctl, step, tx);
                }
            }
        }
    }

    pub fn open_dropdown(&mut self, dd: Dropdown) {
        self.dropdown = Some(dd);
        self.dropdown_selected = match dd {
            Dropdown::AccountSwitcher => match self.scope.as_deref() {
                None => 0,
                Some(id) => self
                    .status
                    .accounts
                    .iter()
                    .position(|a| a.id == id)
                    .map(|i| i + 1)
                    .unwrap_or(0),
            },
            Dropdown::SendFrom => {
                let cur_id = self.active_sending_account().map(|a| a.id.as_str());
                cur_id
                    .and_then(|id| self.status.accounts.iter().position(|a| a.id == id))
                    .unwrap_or(0)
            }
        };
    }

    pub fn dropdown_len(&self) -> usize {
        match self.dropdown {
            Some(Dropdown::AccountSwitcher) => self.status.accounts.len() + 1,
            Some(Dropdown::SendFrom) => self.status.accounts.len(),
            None => 0,
        }
    }

    pub fn activate_dropdown(&mut self) {
        let Some(dd) = self.dropdown else { return };
        let idx = self.dropdown_selected;
        match dd {
            Dropdown::AccountSwitcher => {
                if idx == 0 {
                    self.set_scope(None);
                } else if let Some(a) = self.status.accounts.get(idx - 1).cloned() {
                    self.set_scope(Some(a.id));
                }
            }
            Dropdown::SendFrom => {
                if let Some(a) = self.status.accounts.get(idx).cloned() {
                    self.compose_acct = idx;
                    if let Some(td) = &mut self.active_thread {
                        td.summary.account_id = a.id.clone();
                        td.summary.account_label = a.label.clone();
                        td.summary.account_email = a.email.clone();
                    }
                    self.dropdown = None;
                    self.refresh_autocomplete_account();
                    self.show_toast(format!("Sending from {}", a.label), 1.6);
                }
            }
        }
    }

    /// Return the freshest active OTP across ALL accounts unless the user already dismissed that exact msg_id.
    /// If a newer OTP arrives (e.g. "Resend code"), its msg_id differs so it pops right back up!
    pub fn active_otp(&self) -> Option<&OtpInfo> {
        let otp = self.status.latest_otp.as_ref()?;
        if self.dismissed_otp_id.as_deref() == Some(otp.msg_id.as_str()) {
            return None;
        }
        Some(otp)
    }

    /// Copy the active global OTP (or the currently viewed email's OTP as fallback).
    /// When `archive_after` is true, also archives the OTP email so it never clutters the inbox.
    pub fn copy_active_otp(&mut self, archive_after: bool, tx: &mut Tx) -> bool {
        if let Some(otp) = self.active_otp().cloned() {
            tx.copy(otp.code.clone());
            self.dismissed_otp_id = Some(otp.msg_id.clone());
            if archive_after {
                self.archive_thread_by_id(&otp.thread_id);
                self.show_toast(format!("Copied {} ({}) · archived", otp.code, otp.service), 2.4);
            } else {
                // Mark the OTP thread read quietly so it doesn't stay bold after you used it
                if let Some(c) = &self.client {
                    c.send(Cmd::MarkRead {
                        thread_id: otp.thread_id.clone(),
                        read: true,
                    });
                }
                self.show_toast(format!("Copied {} · {}", otp.code, otp.service), 2.2);
            }
            return true;
        }
        // Fallback: if viewing an older email that itself contains an OTP code, copy it!
        if let Some(td) = &self.active_thread {
            if let Some(code) = td.messages.iter().rev().find_map(|m| m.otp_code.clone()) {
                let tid = td.summary.id.clone();
                tx.copy(code.clone());
                if archive_after {
                    self.archive_thread_by_id(&tid);
                    self.show_toast(format!("Copied {code} · archived"), 2.2);
                } else {
                    self.show_toast(format!("Copied {code}"), 2.0);
                }
                return true;
            }
        }
        false
    }

    pub fn archive_thread_by_id(&mut self, tid: &str) {
        self.last_archived = Some(tid.to_string());
        self.threads.retain(|t| t.id != tid);
        self.all_inbox.retain(|t| t.id != tid);
        if self.selected >= self.threads.len() && !self.threads.is_empty() {
            self.selected = self.threads.len() - 1;
        }
        self.rebuild_list_items();
        if let Some(c) = &self.client {
            c.send(Cmd::Archive(tid.to_string()));
        }
        if self.active_thread.as_ref().is_some_and(|t| t.summary.id == tid) {
            if self.screen == Screen::Thread {
                self.screen = Screen::Inbox;
            }
            self.sync_active_to_selected();
        }
    }

    pub fn open_selected(&mut self) {
        let Some(row) = self.threads.get(self.selected).cloned() else { return };
        self.dropdown = None;
        self.plate_sel.clear();
        self.screen = Screen::Thread;
        self.reply_open = false;
        self.reply_draft.reset();
        self.close_autocomplete();
        self.recipient_profile_open = None;
        self.expanded_msgs.clear();
        self.recipients_open.clear();
        self.collapsed_msgs.clear();
        self.inline_html_msgs.clear();
        self.show_all_folded = true;
        self.thread_files_open = false;
        self.focused_msg_idx = None;
        self.reply_target = None;
        self.menu = None;
        self.thread_people_open = false;
        self.prose_hover = None;
        self.quoted_open.clear();
        self.forward = None;
        self.reader_target_y = 0.0;
        self.pending_open_tid = None;
        self.reader_mode = if row.message_count > 1 {
            ReaderMode::Plain
        } else {
            match self.prefs.default_view {
                DefaultView::Html => ReaderMode::Html,
                DefaultView::Plain => ReaderMode::Plain,
            }
        };
        if row.unread {
            if let Some(r) = self.threads.get_mut(self.selected) {
                r.unread = false;
            }
            if let Some(r) = self.all_inbox.iter_mut().find(|t| t.id == row.id) {
                r.unread = false;
            }
            if let Some(a) = self.status.accounts.iter_mut().find(|a| a.id == row.account_id) {
                a.unread_count = (a.unread_count - 1).max(0);
            }
            if let Some(c) = &self.client {
                c.send(Cmd::MarkRead { thread_id: row.id.clone(), read: true });
            }
        }
        self.sync_active_to_selected();
        self.request_plate_for_active();
    }

    /// Open ANY thread by ID (even archived, sent, or 40,000 rows deep from `Ctrl+K` global search!).
    pub fn open_thread_by_id(&mut self, tid: String) {
        if let Some(idx) = self.threads.iter().position(|t| t.id == tid) {
            self.select_row(idx);
            self.open_selected();
            return;
        }
        self.dropdown = None;
        self.plate_sel.clear();
        self.screen = Screen::Thread;
        self.reply_open = false;
        self.reply_draft.reset();
        self.close_autocomplete();
        self.recipient_profile_open = None;
        self.expanded_msgs.clear();
        self.recipients_open.clear();
        self.collapsed_msgs.clear();
        self.inline_html_msgs.clear();
        self.show_all_folded = true;
        self.thread_files_open = false;
        self.focused_msg_idx = None;
        self.reply_target = None;
        self.menu = None;
        self.thread_people_open = false;
        self.prose_hover = None;
        self.quoted_open.clear();
        self.forward = None;
        self.reader_target_y = 0.0;
        self.reader_mode = match self.prefs.default_view {
            DefaultView::Html => ReaderMode::Html,
            DefaultView::Plain => ReaderMode::Plain,
        };
        self.pending_open_tid = Some(tid.clone());
        if let Some(cached) = self.thread_cache.get(&tid).cloned() {
            self.active_thread = Some(cached);
            self.request_plate_for_active();
        } else {
            self.active_thread = None;
            if let Some(c) = &self.client {
                c.send(Cmd::FetchThread(tid));
            }
        }
    }

    pub fn toggle_fold_all_msgs(&mut self) {
        let Some(td) = &self.active_thread else { return };
        let n = td.messages.len();
        if n <= 1 {
            return;
        }
        if !self.collapsed_msgs.is_empty() {
            // Anything folded -> expand all
            self.collapsed_msgs.clear();
            self.expanded_msgs.clear();
            self.show_all_folded = true;
        } else {
            // All open -> fold earlier messages (keep last 3 open)
            let keep_from = n.saturating_sub(3);
            for m in td.messages.iter().take(keep_from) {
                self.collapsed_msgs.insert(m.id.clone());
            }
            self.show_all_folded = false;
        }
    }

    pub fn jump_to_thread_msg(&mut self, idx: usize, tx: &mut Tx) {
        let Some(td) = &self.active_thread else { return };
        if td.messages.is_empty() {
            return;
        }
        let target = idx.min(td.messages.len() - 1);
        let mid = td.messages[target].id.clone();
        self.collapsed_msgs.remove(&mid);
        self.expanded_msgs.insert(mid.clone());
        self.focused_msg_idx = Some(target);
        if target == 0 {
            tx.scroll_to_with("reader-scroll", 0.0, 0.0, motion::SNAPPY);
        } else {
            tx.scroll_key_to(format!("msg-card-{mid}"), 20.0);
        }
    }

    /// `i`: write out, or put away, the full To and Cc of the focused message (the last one when
    /// nothing is focused). A folded message is opened first so there is somewhere to show them.
    pub fn toggle_recipients(&mut self, tx: &mut Tx) {
        let idx = self.target_idx();
        let Some(td) = &self.active_thread else { return };
        let Some(mid) = td.messages.get(idx).map(|m| m.id.clone()) else { return };
        if self.recipients_open.remove(&mid) {
            return;
        }
        self.recipients_open.insert(mid.clone());
        if self.collapsed_msgs.remove(&mid) {
            self.expanded_msgs.insert(mid.clone());
        }
        tx.scroll_key_to(format!("msg-card-{mid}"), 20.0);
    }

    /// Snapshots only: `POST_SNAP_TROUBLE=<n>` makes the nth account look like it stopped syncing
    /// two days ago, so the warning can be looked at without breaking a real account.
    fn snap_fake_trouble(&mut self) {
        if !cfg!(debug_assertions) {
            return;
        }
        // `POST_SNAP_SIG=1`: every account signs "Thanks, / Ada" for this run only (never saved).
        if std::env::var("POST_SNAP_SIG").is_ok() {
            for a in &self.status.accounts {
                self.prefs.signatures.insert(
                    a.id.clone(),
                    crate::config::Signature { text: "Thanks,\nAda Example".into(), on_new: true, on_reply: true },
                );
            }
        }
        let Some(i) = std::env::var("POST_SNAP_TROUBLE").ok().and_then(|v| v.parse::<usize>().ok()) else { return };
        if let Some(a) = self.status.accounts.get_mut(i) {
            a.sync_error = Some("IMAP login failed: AUTHENTICATE failed (token expired)".into());
            a.last_ok_at = Some(crate::theme::now_unix() - 2 * 86400);
        }
    }

    pub fn step_thread_msg(&mut self, delta: isize, tx: &mut Tx) {
        let Some(td) = &self.active_thread else { return };
        let n = td.messages.len();
        if n <= 1 {
            self.scroll_active_email(if delta > 0 { 140.0 } else { -140.0 }, tx);
            return;
        }
        // Nothing focused yet: the page opens at the top, so stepping starts from the first.
        let cur = self.focused_msg_idx.unwrap_or(0) as isize;
        let next = (cur + delta).clamp(0, (n - 1) as isize) as usize;
        self.jump_to_thread_msg(next, tx);
    }

    /// A link in a letter was pressed. One whose words name a different place than it goes to
    /// opens the list of links instead, where both are written out.
    pub fn press_link(&mut self, msg_id: &str, li: usize, tx: &mut Tx) {
        let Some(td) = &self.active_thread else { return };
        let Some((idx, m)) = td.messages.iter().enumerate().find(|(_, m)| m.id == msg_id) else { return };
        let Some(l) = m.links.get(li) else { return };
        if l.claims(&m.clean_body[l.start..l.end]).is_some() {
            self.focused_msg_idx = Some(idx);
            self.open_links_menu(Some(li));
            return;
        }
        let url = l.url.clone();
        self.open_link(&url, tx);
    }

    /// Open an address: mail addresses start a new message here, the rest go to the browser.
    pub fn open_link(&mut self, url: &str, tx: &mut Tx) {
        if let Some(addr) = url.strip_prefix("mailto:") {
            self.compose_draft.reset();
            self.compose_subject = TextEdit::new("");
            self.compose_draft.to = RecipientField::from_addrs(&[addr.to_string()]);
            self.dropdown = None;
            self.screen = Screen::Compose;
            tx.focus_when_shown("compose-body", false);
        } else {
            crate::plate::open_url_safe(url);
        }
    }

    /// `G`: back to the latest message, which is also what a reply answers again.
    pub fn jump_to_latest(&mut self, tx: &mut Tx) {
        let last = self.active_thread.as_ref().map(|td| td.messages.len().saturating_sub(1)).unwrap_or(0);
        self.jump_to_thread_msg(last, tx);
    }

    /// The open reply stops answering an earlier message and answers the latest. What you have
    /// written stays; the people are worked out again.
    pub fn retarget_reply_latest(&mut self, tx: &mut Tx) {
        let all = self.reply_draft.show_cc || self.reply_draft.cc.has_any();
        self.focused_msg_idx = None;
        self.open_reply(all, tx);
    }

    /// The message every per-message key acts on: the focused one, or the latest.
    pub fn target_idx(&self) -> usize {
        let n = self.active_thread.as_ref().map(|t| t.messages.len()).unwrap_or(0);
        self.focused_msg_idx.unwrap_or(n.saturating_sub(1)).min(n.saturating_sub(1))
    }

    /// Index of the message the open reply answers.
    pub fn reply_target_idx(&self) -> usize {
        let Some(td) = &self.active_thread else { return 0 };
        let last = td.messages.len().saturating_sub(1);
        match &self.reply_target {
            Some(id) => td.messages.iter().position(|m| &m.id == id).unwrap_or(last),
            None => last,
        }
    }

    /// `W`: forward the target message. The reply box becomes a forward: To is empty and waits
    /// for a name, your note goes on top, and the original and its files go underneath.
    pub fn open_forward(&mut self, tx: &mut Tx) {
        if self.screen == Screen::Inbox {
            self.open_selected();
        }
        let idx = self.target_idx();
        let Some(m) = self.active_thread.as_ref().and_then(|td| td.messages.get(idx)) else { return };
        let mid = m.id.clone();
        self.close_autocomplete();
        self.recipient_profile_open = None;
        self.reply_draft.reset();
        self.reply_target = None;
        self.forward = Some(Forward { msg_id: mid.clone(), prep: None });
        self.reply_open = true;
        if let Some(c) = &self.client {
            c.send(Cmd::PrepForward(mid));
        }
        tx.focus_when_shown("reply-to", false);
    }

    /// Ask for the pictures a thread's messages enclose, so they can sit in the letter. At most
    /// a dozen a thread; the rest stay as files to look at.
    pub fn request_pictures(&mut self, td: &ThreadDetail) {
        let mut asked = 0;
        for m in td.messages.iter().rev() {
            for (i, a) in m.attachments.iter().enumerate() {
                if !a.is_picture() || asked >= 12 {
                    continue;
                }
                asked += 1;
                let key = (m.id.clone(), i);
                if self.pictures.contains_key(&key) {
                    continue;
                }
                self.pictures.insert(key, None);
                if let Some(c) = &self.client {
                    c.send(Cmd::FetchPicture { msg_id: m.id.clone(), att_idx: i });
                }
            }
        }
        // Keep the cache from growing without end across a long session.
        if self.pictures.len() > 160 {
            let keep: HashSet<&str> = td.messages.iter().map(|m| m.id.as_str()).collect();
            self.pictures.retain(|(mid, _), _| keep.contains(mid.as_str()));
        }
    }

    /// The saved reply draft for the open thread, if there is one.
    pub fn thread_draft(&self, thread_id: &str) -> Option<&DraftItem> {
        self.drafts.iter().find(|d| d.reply_to_thread_id.as_deref() == Some(thread_id))
    }

    pub fn open_reply(&mut self, all: bool, tx: &mut Tx) {
        if self.screen == Screen::Inbox {
            self.open_selected();
        }
        // A forward in the box gives way to a reply; its files and block go with it.
        if self.forward.take().is_some() {
            self.reply_draft.reset();
            self.reply_open = false;
        }
        self.close_autocomplete();
        self.recipient_profile_open = None;
        let idx = self.target_idx();
        let Some(td) = &self.active_thread else {
            self.reply_open = true;
            tx.focus_when_shown("reply-input", false);
            return;
        };
        let last = td.messages.len().saturating_sub(1);
        let fresh = self.reply_draft.draft_id.is_none()
            && self.reply_draft.body.text.trim().is_empty()
            && self.reply_draft.attachments.is_empty();

        // A reply you started earlier comes back as you left it.
        if fresh && !self.reply_open {
            if let Some(d) = self.thread_draft(&td.summary.id).cloned() {
                self.reply_target = d
                    .in_reply_to
                    .as_ref()
                    .and_then(|rid| td.messages.iter().position(|m| &m.rfc_message_id == rid))
                    .filter(|i| *i != last)
                    .map(|i| td.messages[i].id.clone());
                self.reply_draft.draft_id = Some(d.id);
                self.reply_draft.to = RecipientField::from_addrs(&d.to);
                self.reply_draft.cc = RecipientField::from_addrs(&d.cc);
                self.reply_draft.show_cc = !d.cc.is_empty();
                self.reply_draft.bcc = RecipientField::from_addrs(&d.bcc);
                self.reply_draft.show_bcc = !d.bcc.is_empty();
                self.reply_draft.body = match d.body_html.as_deref() {
                    Some(html) if !html.trim().is_empty() => TextEdit::from_html(html),
                    _ => TextEdit::new(d.body_text).rich(),
                };
                let paths: Vec<PathBuf> = d.attachments.iter().map(|a| PathBuf::from(&a.path)).collect();
                let _ = self.reply_draft.add_files(&paths);
                self.reply_open = true;
                tx.focus_when_shown("reply-input", false);
                return;
            }
        }

        // Answering a different message than before: its people replace the old ones; what you
        // have written stays.
        let want = (idx != last).then(|| td.messages[idx].id.clone());
        if want != self.reply_target {
            self.reply_draft.to = RecipientField::new();
            self.reply_draft.cc = RecipientField::new();
            self.reply_draft.show_cc = false;
        }
        self.reply_target = want;
        self.reply_open = true;
        let (to, cc) = crate::audience::reply_targets(td, idx, all);
        if self.reply_draft.to.items.is_empty() {
            for r in to {
                self.reply_draft.to.add_unique(r);
            }
        }
        for r in cc {
            if !self.reply_draft.to.contains_email(&r.email) {
                self.reply_draft.cc.add_unique(r);
            }
        }
        if all && !self.reply_draft.cc.items.is_empty() {
            self.reply_draft.show_cc = true;
        }
        tx.focus_when_shown("reply-input", false);
    }

    pub fn archive_current(&mut self) {
        // in Spam and Trash the one thing to do is take a thread back out
        if matches!(self.mailbox.as_str(), "spam" | "trash") {
            return self.restore_to_inbox();
        }
        self.triage(crate::triage::Op::Archive);
    }

    pub fn undo_archive(&mut self) {
        self.undo_last();
    }

    pub fn snooze_current(&mut self, hours: i64) {
        self.triage(crate::triage::Op::Snooze(crate::theme::now_unix() + hours * 3600));
    }

    pub fn toggle_read_current(&mut self) {
        // one row decides for the whole selection: if any is unread, all become read
        let ids = self.targets();
        let any_unread = self
            .threads
            .iter()
            .filter(|t| ids.contains(&t.id))
            .map(|t| t.unread)
            .chain(self.active_thread.iter().filter(|t| ids.contains(&t.summary.id)).map(|t| t.summary.unread))
            .any(|u| u);
        self.triage(crate::triage::Op::Read(any_unread));
    }

    pub fn set_scope(&mut self, scope: Option<String>) {
        self.dropdown = None;
        self.reply_open = false;
        self.search_open = false;
        self.go_mode = false;
        self.plate_sel.clear();
        self.scope = scope;
        self.selected = 0;
        self.open_at_top();
        if self.screen == Screen::Settings || self.screen == Screen::Thread {
            self.screen = Screen::Inbox;
        }
        if self.mailbox == "inbox" && self.search_edit.text.trim().is_empty() {
            self.apply_local_filter();
        } else {
            self.refresh();
        }
    }

    pub fn set_mailbox(&mut self, mb: &str) {
        self.dropdown = None;
        self.reply_open = false;
        self.search_open = false;
        self.go_mode = false;
        self.plate_sel.clear();
        if mb == "inbox" && self.mailbox == "inbox" && self.screen == Screen::Inbox && self.scope.is_some() {
            self.scope = None;
        }
        self.mailbox = mb.to_string();
        self.selected = 0;
        self.open_at_top();
        self.screen = Screen::Inbox;
        if mb == "drafts" {
            if let Some(c) = &self.client {
                c.send(Cmd::LoadDrafts);
                c.send(Cmd::LoadAllInbox);
            }
            return;
        }
        if self.mailbox == "inbox" && self.search_edit.text.trim().is_empty() {
            self.apply_local_filter();
        } else {
            self.refresh();
        }
        // Spam and Trash are read from the servers each time you look.
        if matches!(mb, "spam" | "trash") {
            self.folder_note = Some("reading from the servers…".into());
            if let Some(c) = &self.client {
                c.send(Cmd::RefreshFolder(mb.to_string()));
            }
        } else {
            self.folder_note = None;
        }
    }

    /// Put the targets, which are in Spam or Trash, back in the inbox.
    pub fn restore_to_inbox(&mut self) {
        let ids = self.targets();
        if ids.is_empty() {
            return;
        }
        self.threads.retain(|t| !ids.contains(&t.id));
        self.selected = self.selected.min(self.threads.len().saturating_sub(1));
        self.rebuild_list_items();
        if self.screen == Screen::Thread {
            self.screen = Screen::Inbox;
        }
        self.sel.clear();
        self.show_toast(if ids.len() == 1 { "Moved back to the inbox".to_string() } else { format!("Moved {} threads back to the inbox", ids.len()) }, 2.5);
        if let Some(c) = &self.client {
            c.send(Cmd::RestoreThreads(ids));
            c.send(Cmd::LoadAllInbox);
        }
        self.sync_active_to_selected();
    }

    pub fn set_split(&mut self, sp: &str) {
        self.dropdown = None;
        self.reply_open = false;
        self.search_open = false;
        self.go_mode = false;
        self.plate_sel.clear();
        self.mailbox = "inbox".into();
        self.split = sp.to_string();
        self.selected = 0;
        self.open_at_top();
        self.screen = Screen::Inbox;
        if self.search_edit.text.trim().is_empty() {
            self.apply_local_filter();
        } else {
            self.refresh();
        }
    }

    pub fn set_theme(&mut self, mode: ThemeMode) {
        self.prefs.theme = mode;
        self.prefs.save();
        let label = match mode {
            ThemeMode::System => "Theme: System",
            ThemeMode::Light => "Theme: Light",
            ThemeMode::Dark => "Theme: Dark",
            ThemeMode::Custom => "Theme: Custom",
        };
        self.show_toast(label, 1.5);
    }

    pub fn cycle_theme(&mut self) {
        let next = match self.prefs.theme {
            ThemeMode::System => if self.system_dark { ThemeMode::Light } else { ThemeMode::Dark },
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
            // the t key cycles the built-ins; Custom is picked in Settings
            ThemeMode::Custom => ThemeMode::System,
        };
        self.set_theme(next);
    }

    pub fn set_default_view(&mut self, v: DefaultView) {
        self.prefs.default_view = v;
        self.prefs.save();
        self.reader_mode = match v {
            DefaultView::Html => ReaderMode::Html,
            DefaultView::Plain => ReaderMode::Plain,
        };
        if v == DefaultView::Html {
            self.request_plate_for_active();
        }
    }

    pub fn set_density(&mut self, d: Density) {
        self.prefs.density = d;
        self.prefs.save();
    }

    pub fn set_load_remote_images(&mut self, on: bool) {
        self.prefs.load_remote_images = on;
        self.prefs.save();
        self.plate_cache.clear();
        self.plate_inflight.clear();
        self.request_plate_for_active();
    }

    /// Force reduced motion on, or follow the system's reduce-motion preference again.
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.prefs.reduce_motion = on;
        self.prefs.save();
    }

    pub fn toggle_peek(&mut self) {
        self.prefs.show_peek = !self.prefs.show_peek;
        self.prefs.save();
    }

    pub fn split_counts_local(&self) -> (usize, usize, usize, usize, usize) {
        let scope = self.scope.as_deref();
        let hiding = self.hiding_nsfw();
        let mut all = 0;
        let mut imp = 0;
        let mut wait = 0;
        let mut rec = 0;
        let mut feeds = 0;
        for t in &self.all_inbox {
            if t.archived || t.snoozed_until.is_some() {
                continue;
            }
            if !scope.is_none_or(|aid| t.account_id == aid) || (hiding && t.nsfw) {
                continue;
            }
            all += 1;
            match t.split.as_str() {
                "important" => imp += 1,
                "waiting" => wait += 1,
                "receipts" => rec += 1,
                "feeds" => feeds += 1,
                _ => {}
            }
        }
        (all, imp, wait, rec, feeds)
    }

    pub fn send_reply(&mut self) {
        self.send_reply_at(None);
    }

    /// The signature that goes under this message, if the sending account has one for this kind
    /// of message and it has not been left off.
    pub fn signature_for(&self, is_reply: bool) -> Option<String> {
        let draft = if is_reply { &self.reply_draft } else { &self.compose_draft };
        if draft.sig_off {
            return None;
        }
        self.signature_on_offer(is_reply)
    }

    /// The account's signature for this kind of message, whether or not it is left off.
    pub fn signature_on_offer(&self, is_reply: bool) -> Option<String> {
        let acct = self.active_sending_account()?;
        let sig = self.prefs.signatures.get(&acct.id)?;
        let wanted = if is_reply { sig.on_reply } else { sig.on_new };
        let text = sig.text.trim();
        (wanted && !text.is_empty()).then(|| text.to_string())
    }

    /// A body with the signature under it, as text and (when the body is rich) as HTML. The
    /// "-- " line is the old convention that lets other mail programs tell a signature from the
    /// letter and fold it.
    fn with_signature(&self, is_reply: bool, text: String, html: Option<String>) -> (String, Option<String>) {
        let Some(sig) = self.signature_for(is_reply) else { return (text, html) };
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let sig_html = sig.lines().map(esc).collect::<Vec<_>>().join("<br>");
        let html = html.map(|h| format!("{h}<br><div>-- <br>{sig_html}</div>"));
        (format!("{}\n\n-- \n{sig}", text.trim_end()), html)
    }

    /// Start a new message: from the account in view, else the one chosen as the default.
    pub fn start_compose(&mut self, tx: &mut Tx) {
        self.dropdown = None;
        self.plate_sel.clear();
        let want = self.scope.clone().or_else(|| self.prefs.default_account.clone());
        if let Some(i) = want.and_then(|id| self.status.accounts.iter().position(|a| a.id == id)) {
            self.compose_acct = i;
        }
        self.screen = Screen::Compose;
        tx.focus_when_shown("compose-to", false);
    }

    /// Start signing in to an account of this kind. The daemon runs it; this opens the page.
    pub fn start_signin(&mut self, provider: &str) {
        self.signin = Some(crate::client::SigninProgress { stage: "starting".into(), provider: provider.to_string(), ..Default::default() });
        if let Some(c) = &self.client {
            c.send(Cmd::SigninStart(provider.to_string()));
        }
    }

    /// Settings is about to show signatures: make an editor for each account and ask how each
    /// usually signs off.
    pub fn prepare_signature_settings(&mut self) {
        if self.notify_preview.is_none() {
            if let Some(c) = &self.client {
                c.send(Cmd::NotifyPreview);
                c.send(Cmd::LoadHiddenContacts);
            }
        }
        for a in self.status.accounts.clone() {
            if !self.sig_edit.contains_key(&a.id) {
                let text = self.prefs.signatures.get(&a.id).map(|s| s.text.clone()).unwrap_or_default();
                self.sig_edit.insert(a.id.clone(), TextEdit::new(text));
            }
            if !self.sig_suggest.contains_key(&a.id) {
                if let Some(c) = &self.client {
                    c.send(Cmd::SuggestSignature(a.id.clone()));
                }
            }
        }
    }

    /// Keep what was typed in a signature editor.
    pub fn save_signature(&mut self, account_id: &str) {
        let Some(text) = self.sig_edit.get(account_id).map(|e| e.text.clone()) else { return };
        let sig = self.prefs.signatures.entry(account_id.to_string()).or_default();
        if sig.text.is_empty() && !text.trim().is_empty() && !sig.on_new && !sig.on_reply {
            // a first signature goes on new mail unless you say otherwise
            sig.on_new = true;
        }
        if sig.text != text {
            sig.text = text;
            self.prefs.save();
        }
    }

    /// What should stop a send, or at least be asked about, before a message leaves. Returns
    /// `true` when the send may go ahead now.
    fn send_checks(&mut self, is_reply: bool, send_at: Option<i64>) -> bool {
        let (draft, subject_empty) = if is_reply {
            (&self.reply_draft, false)
        } else {
            (&self.compose_draft, self.compose_subject.text.trim().is_empty())
        };
        // An address that cannot be one is not a question; it has to be fixed.
        let mut bad = draft.to.bad();
        bad.extend(draft.cc.bad());
        bad.extend(draft.bcc.bad());
        if let Some(first) = bad.first() {
            self.show_toast(format!("\"{first}\" is not an address. Fix or remove it first."), 3.5);
            return false;
        }
        if self.send_confirmed {
            self.send_confirmed = false;
            return true;
        }
        let mut asks: Vec<&str> = Vec::new();
        if subject_empty {
            asks.push("no subject");
        }
        let low = draft.body.text.to_lowercase();
        // only your own words count: what you quote may well mention an attachment
        let mine: String = low.lines().filter(|l| !l.trim_start().starts_with('>')).collect::<Vec<_>>().join("\n");
        let says_attached = ["attached", "attaching", "attachment", "enclosed", "see the file"].iter().any(|w| mine.contains(w));
        if says_attached && draft.attachments.is_empty() {
            asks.push("you mention an attachment and none is attached");
        }
        if asks.is_empty() {
            return true;
        }
        self.open_send_question(asks.join(" · "), is_reply, send_at);
        false
    }

    /// Your note with the forwarded message under it, as text and as HTML. `None` until the
    /// daemon has made the forwarded block.
    fn forward_bodies(&self) -> Option<(String, String, String)> {
        let prep = self.forward.as_ref()?.prep.as_ref()?;
        // the signature belongs under your note, above what you forward
        let (note, note_html) = self.with_signature(
            true,
            self.reply_draft.body.text.trim().to_string(),
            Some(if self.reply_draft.body.text.trim().is_empty() { String::new() } else { self.reply_draft.body.to_html() }),
        );
        let note = note.trim();
        let note_html = note_html.unwrap_or_default();
        let text = if note.is_empty() { prep.block_text.clone() } else { format!("{note}\n\n{}", prep.block_text) };
        Some((prep.subject.clone(), text, format!("{note_html}{}", prep.block_html)))
    }

    fn send_forward_at(&mut self, send_at: Option<i64>) {
        let to = self.reply_draft.to.to_send_addrs();
        if to.is_empty() {
            self.show_toast("Add someone to forward this to", 2.2);
            return;
        }
        let Some((subject, body_text, body_html)) = self.forward_bodies() else {
            self.show_toast("Still fetching the message to forward", 2.0);
            return;
        };
        let Some(td) = &self.active_thread else { return };
        let send_acct = self
            .active_sending_account()
            .map(|a| a.id.clone())
            .unwrap_or_else(|| td.summary.account_id.clone());
        let req = SendRequest {
            account_id: send_acct,
            to,
            cc: self.reply_draft.cc.to_send_addrs(),
            bcc: self.reply_draft.bcc.to_send_addrs(),
            subject,
            body_text,
            body_html: Some(body_html),
            attachments: self.reply_draft.to_send_attachments(),
            // The forward stays with the thread it came from, but answers nobody in it.
            reply_to_thread_id: Some(td.summary.id.clone()),
            in_reply_to: None,
            immediate: send_at.is_none() && self.prefs.undo_send_secs <= 0,
            send_at,
        };
        if let Some(did) = self.reply_draft.draft_id.take() {
            if let Some(c) = &self.client {
                c.send(Cmd::DeleteDraft(did));
            }
        }
        if let Some(c) = &self.client {
            c.send(Cmd::Send(req));
        }
        if send_at.is_some() {
            self.show_toast("Forward scheduled · view in Drafts", 2.8);
        }
        self.forward = None;
        self.reply_draft.reset();
        self.reply_open = false;
        self.close_autocomplete();
        self.recipient_profile_open = None;
    }

    pub fn send_reply_at(&mut self, send_at: Option<i64>) {
        if !self.send_checks(true, send_at) {
            return;
        }
        if self.forward.is_some() {
            self.send_forward_at(send_at);
            return;
        }
        let body = self.reply_draft.body.text.trim().to_string();
        if body.is_empty() && self.reply_draft.attachments.is_empty() {
            return;
        }
        let ridx = self.reply_target_idx();
        let Some(td) = &self.active_thread else { return };
        let Some(last) = td.messages.get(ridx) else { return };
        // The reply box always holds who it goes to. If it was opened without them (a quoted
        // selection), fall back to the same people the reply bar names, never to anyone hidden.
        let mut to = self.reply_draft.to.to_send_addrs();
        if to.is_empty() {
            to = crate::audience::reply_targets(td, ridx, false).0.iter().map(|r| r.to_header_string()).collect();
        }
        let cc = self.reply_draft.cc.to_send_addrs();
        let bcc = self.reply_draft.bcc.to_send_addrs();
        let subj = if td.summary.subject.to_ascii_lowercase().starts_with("re:") {
            td.summary.subject.clone()
        } else {
            format!("Re: {}", td.summary.subject)
        };
        let send_acct = self
            .active_sending_account()
            .map(|a| a.id.clone())
            .unwrap_or_else(|| td.summary.account_id.clone());
        let (body, body_html) = self.with_signature(true, body, self.reply_draft.html_for_send());
        let req = SendRequest {
            account_id: send_acct,
            to,
            cc,
            bcc,
            subject: subj,
            body_text: body,
            body_html,
            attachments: self.reply_draft.to_send_attachments(),
            reply_to_thread_id: Some(td.summary.id.clone()),
            in_reply_to: Some(last.rfc_message_id.clone()),
            immediate: send_at.is_none() && self.prefs.undo_send_secs <= 0,
            send_at,
        };
        if let Some(did) = self.reply_draft.draft_id.take() {
            if let Some(c) = &self.client {
                c.send(Cmd::DeleteDraft(did));
            }
        }
        if let Some(c) = &self.client {
            c.send(Cmd::Send(req));
        }
        if send_at.is_some() {
            self.show_toast("Reply scheduled · view in Drafts", 2.8);
        }
        self.reply_draft.reset();
        self.reply_open = false;
        self.close_autocomplete();
        self.recipient_profile_open = None;
    }

    pub fn send_compose(&mut self) {
        self.send_compose_at(None);
    }

    pub fn send_compose_at(&mut self, send_at: Option<i64>) {
        let to = self.compose_draft.to.to_send_addrs();
        let cc = self.compose_draft.cc.to_send_addrs();
        let bcc = self.compose_draft.bcc.to_send_addrs();
        let body = self.compose_draft.body.text.trim().to_string();
        if to.is_empty() || (body.is_empty() && self.compose_draft.attachments.is_empty()) {
            self.show_toast("Need recipient and message", 2.5);
            return;
        }
        if !self.send_checks(false, send_at) {
            return;
        }
        let Some(acct) = self.active_sending_account().cloned() else { return };
        let (body, body_html) = self.with_signature(false, body, self.compose_draft.html_for_send());
        let req = SendRequest {
            account_id: acct.id,
            to,
            cc,
            bcc,
            subject: self.compose_subject.text.trim().to_string(),
            body_text: body,
            body_html,
            attachments: self.compose_draft.to_send_attachments(),
            reply_to_thread_id: None,
            in_reply_to: None,
            immediate: send_at.is_none() && self.prefs.undo_send_secs <= 0,
            send_at,
        };
        if let Some(did) = self.compose_draft.draft_id.take() {
            if let Some(c) = &self.client {
                c.send(Cmd::DeleteDraft(did));
            }
        }
        if let Some(c) = &self.client {
            c.send(Cmd::Send(req));
        }
        if send_at.is_some() {
            self.show_toast("Message scheduled · view in Drafts", 2.8);
        }
        self.compose_subject = TextEdit::new("");
        self.compose_draft.reset();
        self.close_autocomplete();
        self.recipient_profile_open = None;
        self.screen = Screen::Inbox;
    }

    /// Persist a non-empty Compose or Reply draft to SQLite when leaving the editor.
    pub fn save_draft_if_nonempty(&mut self, is_reply: bool) {
        let now = crate::theme::now_unix();
        // A forward you leave is kept whole (note, forwarded message, files) as an ordinary
        // draft, once you have given it a recipient or a note.
        if is_reply && self.forward.is_some() {
            let started = self.reply_draft.to.has_any() || !self.reply_draft.body.text.trim().is_empty();
            if let (true, Some((subject, body_text, body_html))) = (started, self.forward_bodies()) {
                let acct_id = self.active_sending_account().map(|a| a.id.clone()).unwrap_or_default();
                let id = self.reply_draft.draft_id.clone().unwrap_or_else(|| format!("dr-fwd-{now}"));
                let item = DraftItem {
                    id,
                    account_id: acct_id,
                    to: self.reply_draft.to.to_send_addrs(),
                    cc: self.reply_draft.cc.to_send_addrs(),
                    bcc: self.reply_draft.bcc.to_send_addrs(),
                    subject,
                    body_text,
                    body_html: Some(body_html),
                    attachments: self.reply_draft.to_send_attachments(),
                    reply_to_thread_id: None,
                    in_reply_to: None,
                    updated_at: now,
                };
                if let Some(c) = &self.client {
                    c.send(Cmd::SaveDraft(item));
                }
                self.show_toast("Forward saved to Drafts", 1.8);
            }
            self.forward = None;
            self.reply_draft.reset();
            return;
        }
        if is_reply {
            let has_content = !self.reply_draft.body.text.trim().is_empty()
                || !self.reply_draft.attachments.is_empty();
            if !has_content {
                return;
            }
            let ridx = self.reply_target_idx();
            let Some(td) = &self.active_thread else { return };
            let Some(last) = td.messages.get(ridx) else { return };
            let id = self
                .reply_draft
                .draft_id
                .get_or_insert_with(|| format!("dr-reply-{}", td.summary.id))
                .clone();
            let acct_id = self
                .active_sending_account()
                .map(|a| a.id.clone())
                .unwrap_or_else(|| td.summary.account_id.clone());
            let to = self.reply_draft.to.to_send_addrs();
            let item = DraftItem {
                id,
                account_id: acct_id,
                to,
                cc: self.reply_draft.cc.to_send_addrs(),
                bcc: self.reply_draft.bcc.to_send_addrs(),
                subject: format!("Re: {}", td.summary.subject),
                body_text: self.reply_draft.body.text.clone(),
                body_html: self.reply_draft.html_for_send(),
                attachments: self.reply_draft.to_send_attachments(),
                reply_to_thread_id: Some(td.summary.id.clone()),
                in_reply_to: Some(last.rfc_message_id.clone()),
                updated_at: now,
            };
            if let Some(c) = &self.client {
                c.send(Cmd::SaveDraft(item));
            }
            self.show_toast("Draft saved", 1.5);
        } else {
            let has_content = self.compose_draft.to.has_any()
                || !self.compose_subject.text.trim().is_empty()
                || !self.compose_draft.body.text.trim().is_empty()
                || !self.compose_draft.attachments.is_empty();
            if !has_content {
                return;
            }
            let id = self
                .compose_draft
                .draft_id
                .get_or_insert_with(|| format!("dr-{now}"))
                .clone();
            let acct_id = self
                .active_sending_account()
                .map(|a| a.id.clone())
                .unwrap_or_default();
            let item = DraftItem {
                id,
                account_id: acct_id,
                to: self.compose_draft.to.to_send_addrs(),
                cc: self.compose_draft.cc.to_send_addrs(),
                bcc: self.compose_draft.bcc.to_send_addrs(),
                subject: self.compose_subject.text.clone(),
                body_text: self.compose_draft.body.text.clone(),
                body_html: self.compose_draft.html_for_send(),
                attachments: self.compose_draft.to_send_attachments(),
                reply_to_thread_id: None,
                in_reply_to: None,
                updated_at: now,
            };
            if let Some(c) = &self.client {
                c.send(Cmd::SaveDraft(item));
            }
            self.show_toast("Draft saved", 1.5);
        }
    }

    /// Discard asks first when there is something to lose.
    pub fn ask_discard(&mut self, is_reply: bool) {
        let d = if is_reply { &self.reply_draft } else { &self.compose_draft };
        let words = d.body.text.split_whitespace().count();
        if words == 0 && d.attachments.is_empty() {
            self.discard_draft(is_reply);
            return;
        }
        let what = match (words, d.attachments.len()) {
            (w, 0) => format!("{w} words"),
            (0, f) => format!("{f} files"),
            (w, f) => format!("{w} words and {f} files"),
        };
        self.open_discard_question(what, is_reply);
    }

    pub fn discard_draft(&mut self, is_reply: bool) {
        self.forward = None;
        self.close_autocomplete();
        self.recipient_profile_open = None;
        if is_reply {
            if let Some(did) = self.reply_draft.draft_id.take() {
                if let Some(c) = &self.client {
                    c.send(Cmd::DeleteDraft(did));
                }
            }
            self.reply_draft.reset();
            self.reply_open = false;
        } else {
            if let Some(did) = self.compose_draft.draft_id.take() {
                if let Some(c) = &self.client {
                    c.send(Cmd::DeleteDraft(did));
                }
            }
            self.compose_subject = TextEdit::new("");
            self.compose_draft.reset();
            self.screen = Screen::Inbox;
        }
        self.show_toast("Draft discarded", 1.6);
    }

    pub fn open_saved_draft(&mut self, d: DraftItem, tx: &mut Tx) {
        // A reply draft belongs to its thread: open the thread and put the reply back in its box,
        // so it is still sent as a reply.
        if let Some(tid) = d.reply_to_thread_id.clone() {
            if let Some(pos) = self.all_inbox.iter().position(|t| t.id == tid) {
                let row = self.all_inbox[pos].clone();
                self.set_mailbox("inbox");
                if let Some(i) = self.threads.iter().position(|t| t.id == row.id) {
                    self.selected = i;
                    self.open_selected();
                    self.open_reply(false, tx);
                    return;
                }
            }
        }
        if let Some(idx) = self.status.accounts.iter().position(|a| a.id == d.account_id) {
            self.compose_acct = idx;
        }
        self.compose_subject = TextEdit::new(d.subject);
        self.compose_draft.reset();
        self.compose_draft.draft_id = Some(d.id);
        self.compose_draft.to = RecipientField::from_addrs(&d.to);
        self.compose_draft.cc = RecipientField::from_addrs(&d.cc);
        self.compose_draft.show_cc = !d.cc.is_empty();
        self.compose_draft.bcc = RecipientField::from_addrs(&d.bcc);
        self.compose_draft.show_bcc = !d.bcc.is_empty();
        self.compose_draft.body = match d.body_html.as_deref() {
            Some(html) if !html.trim().is_empty() => TextEdit::from_html(html),
            _ => TextEdit::new(d.body_text).rich(),
        };
        let paths: Vec<PathBuf> = d.attachments.iter().map(|a| PathBuf::from(&a.path)).collect();
        let _ = self.compose_draft.add_files(&paths);
        self.close_autocomplete();
        self.recipient_profile_open = None;
        self.screen = Screen::Compose;
        tx.focus_when_shown("compose-body", false);
    }

    pub fn unsubscribe_current(&mut self) {
        let tid = if self.screen == Screen::Thread {
            self.active_thread.as_ref().map(|t| t.summary.id.clone())
        } else {
            self.threads.get(self.selected).map(|t| t.id.clone())
        };
        let Some(tid) = tid else { return };
        if let Some(c) = &self.client {
            c.send(Cmd::Unsubscribe(tid));
        }
        self.show_toast("Unsubscribing…", 2.0);
    }

    pub fn mute_sender_current(&mut self) {
        let sender = if self.screen == Screen::Thread {
            self.active_thread.as_ref().map(|t| t.summary.sender_email.clone())
        } else {
            self.threads.get(self.selected).map(|t| t.sender_email.clone())
        };
        let Some(email) = sender.filter(|s| !s.is_empty()) else { return };
        let low = email.to_ascii_lowercase();
        self.threads.retain(|t| t.sender_email.to_ascii_lowercase() != low);
        self.all_inbox.retain(|t| t.sender_email.to_ascii_lowercase() != low);
        self.selected = if self.threads.is_empty() { 0 } else { self.selected.min(self.threads.len() - 1) };
        self.rebuild_list_items();
        self.reply_open = false;
        self.search_open = false;
        self.go_mode = false;
        self.dropdown = None;
        self.close_quicklook();
        self.plate_sel.clear();
        if self.screen == Screen::Thread {
            self.screen = Screen::Inbox;
        }
        if let Some(c) = &self.client {
            c.send(Cmd::SetSenderRule {
                sender_email: email,
                action: "mute".into(),
            });
        }
        self.sync_active_to_selected();
    }

    pub fn unmute_sender(&mut self, sender_email: &str) {
        self.status
            .sender_rules
            .retain(|r| !r.sender_email.eq_ignore_ascii_case(sender_email));
        if let Some(c) = &self.client {
            c.send(Cmd::SetSenderRule {
                sender_email: sender_email.to_string(),
                action: "unmute".into(),
            });
        }
    }

    /// Open the viewer on one file. It holds every file of the open thread, so `[` and `]` reach
    /// the rest without going back to the letter.
    pub fn open_quicklook(&mut self, msg_id: String, attachments: Vec<AttachmentMeta>, att_idx: usize) {
        if att_idx >= attachments.len() {
            return;
        }
        let mut items: Vec<QlItem> = Vec::new();
        if let Some(td) = self.active_thread.as_ref().filter(|td| td.messages.iter().any(|m| m.id == msg_id)) {
            for m in &td.messages {
                let who = crate::thread_cards::short_name(&m.from_name, m.is_from_me).to_lowercase();
                for (i, a) in m.attachments.iter().enumerate() {
                    items.push(QlItem { msg_id: m.id.clone(), att_idx: i, meta: a.clone(), who: who.clone() });
                }
            }
        }
        if items.is_empty() {
            items = attachments
                .into_iter()
                .enumerate()
                .map(|(i, meta)| QlItem { msg_id: msg_id.clone(), att_idx: i, meta, who: String::new() })
                .collect();
        }
        let cur = items.iter().position(|i| i.msg_id == msg_id && i.att_idx == att_idx).unwrap_or(0);
        self.ql_seq += 1;
        self.quicklook = Some(QuickLookState::new(items, cur, self.ql_seq));
        self.quicklook_load();
    }

    /// Ask for the file the viewer is on.
    fn quicklook_load(&mut self) {
        let Some(ql) = &mut self.quicklook else { return };
        // the first pages are asked for along with the file's details
        ql.requested.borrow_mut().extend(1..=4u32);
        if let Some(c) = &self.client {
            c.set_ql_token(ql.token);
            c.send(Cmd::OpenQuickLook {
                msg_id: ql.msg_id().to_string(),
                att_idx: ql.att_idx(),
                scale: crate::quicklook::QL_SCALE,
                token: ql.token,
            });
        }
    }

    pub fn close_quicklook(&mut self) {
        self.quicklook = None;
        if let Some(c) = &self.client {
            c.set_ql_token(0);
        }
    }

    pub fn open_quicklook_active(&mut self) -> bool {
        let Some(td) = &self.active_thread else { return false };
        for m in td.messages.iter().rev() {
            if !m.attachments.is_empty() {
                let mid = m.id.clone();
                let atts = m.attachments.clone();
                self.open_quicklook(mid, atts, 0);
                return true;
            }
        }
        false
    }

    /// Scroll the viewer by `delta` points.
    pub fn quicklook_scroll(&mut self, delta: f32, tx: &mut Tx) {
        let Some(ql) = &mut self.quicklook else { return };
        let (cur, max_y, _) = ql.scroll.get();
        if (ql.target_y - cur).abs() > 400.0 {
            ql.target_y = cur;
        }
        let upper = if max_y > 0.0 { max_y } else { 1.0e7 };
        ql.target_y = (ql.target_y + delta).clamp(0.0, upper);
        tx.scroll_to_with(format!("ql-scroll-{}", ql.token), 0.0, ql.target_y, motion::SNAPPY);
    }

    /// One screenful, less a little so the last lines stay in view.
    pub fn quicklook_page_scroll(&mut self, dir: f32, tx: &mut Tx) {
        let view_h = self.quicklook.as_ref().map(|q| q.scroll.get().2).filter(|h| *h > 0.0).unwrap_or(600.0);
        self.quicklook_scroll(dir * (view_h - 60.0).max(120.0), tx);
    }

    /// Put the top of the next or previous page at the top of the view.
    pub fn quicklook_step_page(&mut self, delta: i32, tx: &mut Tx) {
        let win_w = self.win_w;
        let Some(ql) = &mut self.quicklook else { return };
        let (cur_y, _, _) = ql.scroll.get();
        let (_, ph) = ql.page_size(win_w);
        let pitch = ph + 14.0;
        let at = ((cur_y + 2.0) / pitch).floor() as i32 + 1;
        // going back from the middle of a page returns to its top first
        let on_top = (cur_y - ql.page_top(at as u32, win_w)).abs() < 4.0;
        let next = if delta < 0 && !on_top { at } else { at + delta };
        let next = next.clamp(1, ql.page_count() as i32) as u32;
        ql.target_y = ql.page_top(next, win_w);
        tx.scroll_to_with(format!("ql-scroll-{}", ql.token), 0.0, ql.target_y, motion::SNAPPY);
    }

    /// Show another file of the thread.
    pub fn quicklook_select(&mut self, idx: usize, _tx: &mut Tx) {
        let Some(ql) = &mut self.quicklook else { return };
        if idx >= ql.items.len() || idx == ql.cur {
            return;
        }
        self.ql_seq += 1;
        let items = std::mem::take(&mut ql.items);
        self.quicklook = Some(QuickLookState::new(items, idx, self.ql_seq));
        self.quicklook_load();
    }

    /// `[` and `]`: the file before or after, around the ends.
    pub fn quicklook_step_file(&mut self, delta: isize, tx: &mut Tx) {
        let Some(ql) = &self.quicklook else { return };
        let n = ql.items.len() as isize;
        if n > 1 {
            self.quicklook_select((ql.cur as isize + delta).rem_euclid(n) as usize, tx);
        }
    }

    /// Zoom by `delta`; zero returns to the fitted size. The page you are on stays put.
    pub fn quicklook_zoom(&mut self, delta: f32, tx: &mut Tx) {
        let win_w = self.win_w;
        let Some(ql) = &mut self.quicklook else { return };
        let (cur_y, _, _) = ql.scroll.get();
        let (_, old_h) = ql.page_size(win_w);
        ql.zoom = if delta == 0.0 { 1.0 } else { (ql.zoom + delta).clamp(0.6, 2.4) };
        let (_, new_h) = ql.page_size(win_w);
        ql.target_y = cur_y * (new_h + 14.0) / (old_h + 14.0).max(1.0);
        tx.scroll_to(format!("ql-scroll-{}", ql.token), 0.0, ql.target_y);
    }

    pub fn quicklook_open_external(&mut self) {
        let path = self.quicklook.as_ref().and_then(|q| q.info.as_ref()).map(|i| i.local_path.clone()).unwrap_or_default();
        if path.is_empty() {
            self.show_toast("Still fetching the file", 1.6);
        } else {
            let _ = std::process::Command::new("xdg-open").arg(&path).spawn();
            self.show_toast("Opened in its own app", 1.8);
        }
    }

    pub fn send_rsvp(&mut self, msg_id: &str, status: &str) {
        // Optimistically update the displayed card immediately
        if let Some(td) = &mut self.active_thread {
            for m in &mut td.messages {
                if m.id == msg_id {
                    if let Some(ev) = &mut m.calendar_event {
                        ev.my_rsvp = Some(status.to_string());
                    }
                }
            }
            self.thread_cache.insert(td.summary.id.clone(), td.clone());
        }
        if let Some(c) = &self.client {
            c.send(Cmd::Rsvp {
                msg_id: msg_id.to_string(),
                status: status.to_string(),
            });
        }
    }

    pub fn close_autocomplete(&mut self) {
        self.autocomplete.close();
    }

    pub fn refresh_autocomplete_account(&mut self) {
        if !self.autocomplete.open {
            return;
        }
        let Some(target) = self.autocomplete.target else {
            return;
        };
        let q = self.autocomplete.query.clone();
        if q.is_empty() {
            return;
        }
        let account_id = self
            .active_sending_account()
            .map(|a| a.id.clone())
            .unwrap_or_default();
        if account_id == self.autocomplete.account_id {
            return;
        }
        self.autocomplete.seq = self.autocomplete.seq.wrapping_add(1);
        let seq = self.autocomplete.seq;
        self.autocomplete.account_id = account_id.clone();
        self.autocomplete.selected = 0;
        self.autocomplete.remote_loading = false;
        self.autocomplete.remote_due = None;
        let _ = target;
        if let Some(c) = &self.client {
            c.send(Cmd::SuggestContacts {
                seq,
                account_id: account_id.clone(),
                query: q.clone(),
                remote: false,
            });
            if q.chars().count() >= 2 {
                self.autocomplete.remote_loading = true;
                c.send(Cmd::SuggestContacts {
                    seq,
                    account_id,
                    query: q,
                    remote: true,
                });
            }
        }
    }

    /// Fire debounced remote directory search once the user pauses typing for ~220ms.
    pub fn poll_autocomplete_debounce(&mut self, tx: &mut Tx) -> bool {
        let Some((due, seq, acct, query)) = self.autocomplete.remote_due.clone() else {
            return false;
        };
        let now = std::time::Instant::now();
        if now < due {
            tx.wake_after(due - now);
            return false;
        }
        self.autocomplete.remote_due = None;
        if !self.autocomplete.open || self.autocomplete.seq != seq {
            return false;
        }
        // Only issue remote directory lookup if the daemon reported remote is available (or unknown yet)
        if let Some(c) = &self.client {
            if self.autocomplete.remote_available {
                self.autocomplete.remote_loading = true;
                c.send(Cmd::SuggestContacts {
                    seq,
                    account_id: acct,
                    query,
                    remote: true,
                });
                return true;
            }
        }
        false
    }

    pub fn request_contact_profile(&mut self, account_id: &str, email: &str, remote: bool) {
        let norm = email.trim().to_ascii_lowercase();
        if norm.is_empty() {
            return;
        }
        let key = profile_cache_key(account_id, &norm);
        if self.contact_profiles.contains_key(&key) || self.profile_inflight.contains(&key) {
            return;
        }
        self.profile_inflight.insert(key);
        if let Some(c) = &self.client {
            // What your own mail knows comes back at once; a directory can take seconds, and
            // fills in the rest when it answers.
            c.send(Cmd::FetchContactProfile { account_id: account_id.to_string(), email: norm.clone(), remote: false });
            if remote {
                c.send(Cmd::FetchContactProfile { account_id: account_id.to_string(), email: norm, remote: true });
            }
        }
    }

    pub fn request_highlighted_contact_profile(&mut self) {
        if !self.autocomplete.open || self.autocomplete.items.is_empty() {
            return;
        }
        let sel = self.autocomplete.selected.min(self.autocomplete.items.len() - 1);
        let email = self.autocomplete.items[sel].email.clone();
        let acct = self.autocomplete.account_id.clone();
        let allow_remote = self.autocomplete.remote_available;
        self.request_contact_profile(&acct, &email, allow_remote);
        self.request_contact_photo(&acct, &email);
    }

    /// Ask once for a person's picture. Most people have none; that is remembered too.
    pub fn request_contact_photo(&mut self, account_id: &str, email: &str) {
        let key = email.to_ascii_lowercase();
        if self.contact_photos.contains_key(&key) {
            return;
        }
        self.contact_photos.insert(key, None);
        if let Some(c) = &self.client {
            c.send(Cmd::FetchContactPhoto { account_id: account_id.to_string(), email: email.to_string() });
        }
    }

    /// Never offer this address as a recipient again (it is wrong, dead, or unwanted). It can be
    /// brought back from Settings.
    pub fn forget_suggestion(&mut self, idx: usize) {
        if idx >= self.autocomplete.items.len() {
            return;
        }
        let email = self.autocomplete.items.remove(idx).email;
        self.autocomplete.selected = self.autocomplete.selected.min(self.autocomplete.items.len().saturating_sub(1));
        if let Some(c) = &self.client {
            c.send(Cmd::HideContact { email: email.clone(), hidden: true });
        }
        self.show_toast(format!("{email} will not be suggested again · bring it back in Settings"), 4.0);
        self.request_highlighted_contact_profile();
    }

    pub fn toggle_recipient_profile(&mut self, target: RecipientTarget, email: String, name: String) {
        let already = self
            .recipient_profile_open
            .as_ref()
            .is_some_and(|p| p.target == target && p.email.eq_ignore_ascii_case(&email));
        if already {
            self.recipient_profile_open = None;
            return;
        }
        self.close_autocomplete();
        let anchor_rect = self.recipient_rects[target.idx()].unwrap_or([0.0; 4]);
        let acct_id = self
            .active_sending_account()
            .map(|a| a.id.clone())
            .unwrap_or_default();
        self.recipient_profile_open = Some(OpenProfilePopover {
            target,
            email: email.clone(),
            name,
            anchor_rect,
        });
        self.request_contact_profile(&acct_id, &email, true);
    }

    pub fn drain_events(&mut self) -> bool {
        let events = match &self.client {
            Some(c) => c.drain(),
            None => return false,
        };
        if events.is_empty() {
            return false;
        }
        let mut need_tiles = false;
        for ev in events {
            match ev {
                Event::Status(mut st) => {
                    if st.accounts.len() != self.status.accounts.len() {
                        need_tiles = true;
                    }
                    // Preserve synthetic scene OTP during headless snapshots if daemon has none
                    if st.latest_otp.is_none()
                        && self.status.latest_otp.as_ref().is_some_and(|o| o.msg_id.starts_with("demo-otp-"))
                    {
                        st.latest_otp = self.status.latest_otp.clone();
                    }
                    self.status = st;
                    self.snap_fake_trouble();
                }
                Event::AllInbox(list) => {
                    self.loading_more = false;
                    self.has_more_inbox = list.len() >= 2500;
                    // Preserve any older pages already loaded beyond 2500 if user scrolled deep
                    if self.all_inbox.len() > list.len() {
                        let mut merged = list;
                        let seen: HashSet<String> = merged.iter().map(|t| t.id.clone()).collect();
                        for old in &self.all_inbox {
                            if !seen.contains(&old.id) {
                                merged.push(old.clone());
                            }
                        }
                        self.all_inbox = merged;
                    } else {
                        self.all_inbox = list;
                    }
                    if self.mailbox == "inbox" && self.search_edit.text.trim().is_empty() {
                        self.apply_local_filter();
                    }
                }
                Event::MoreInbox(more) => {
                    self.loading_more = false;
                    self.has_more_inbox = more.len() >= 2500;
                    if !more.is_empty() {
                        let seen: HashSet<String> = self.all_inbox.iter().map(|t| t.id.clone()).collect();
                        for t in more {
                            if !seen.contains(&t.id) {
                                self.all_inbox.push(t);
                            }
                        }
                        if self.mailbox == "inbox" && self.search_edit.text.trim().is_empty() {
                            self.apply_local_filter();
                        }
                    }
                }
                Event::Threads { items, append } => {
                    let hiding = self.hiding_nsfw();
                    self.loading_more = false;
                    self.has_more_view = items.len() >= 2000;
                    if append {
                        let seen: HashSet<String> = self.view_all.iter().map(|t| t.id.clone()).collect();
                        self.view_all.extend(items.into_iter().filter(|t| !seen.contains(&t.id)));
                    } else {
                        self.view_all = items;
                    }
                    self.threads = self.view_all.iter().filter(|t| !(hiding && t.nsfw)).cloned().collect();
                    if !append && std::mem::take(&mut self.list_top_on_arrival) {
                        self.selected = 0;
                        self.list_top_pending = 2;
                    }
                    if self.selected >= self.threads.len() && !self.threads.is_empty() {
                        self.selected = self.threads.len() - 1;
                    }
                    self.rebuild_list_items();
                    if !append {
                        self.sync_active_to_selected();
                    }
                }
                Event::CmdPaletteMail(q, items) => {
                    if self.cmd_edit.text.trim() == q {
                        let hiding = self.hiding_nsfw();
                        self.cmd_mail_results = items.into_iter().filter(|t| !(hiding && t.nsfw)).collect();
                    }
                }
                Event::Thread(detail) => {
                    let tid = detail.summary.id.clone();
                    let is_pending = self.pending_open_tid.as_deref() == Some(tid.as_str());
                    let is_current = is_pending
                        || self
                            .threads
                            .get(self.selected)
                            .is_some_and(|t| t.id == tid)
                        || self
                            .active_thread
                            .as_ref()
                            .is_some_and(|t| t.summary.id == tid);
                    self.thread_cache.insert(tid, detail.clone());
                    if is_current {
                        if is_pending {
                            self.pending_open_tid = None;
                            if detail.messages.len() > 1 {
                                self.reader_mode = ReaderMode::Plain;
                            }
                        }
                        self.request_pictures(&detail);
                        self.active_thread = Some(detail);
                        self.request_plate_for_active();
                    } else if let Some(last) = detail.messages.last() {
                        if last.has_html && self.prefs.default_view == DefaultView::Html {
                            self.request_plate(&last.id.clone(), PLATE_W);
                        }
                    }
                }
                Event::Plate(p) => {
                    let key = (p.msg_id.clone(), p.req_width);
                    self.plate_inflight.remove(&key);
                    let slices = slice_plate_rgba(p.width_px, p.height_px, p.logical_h, p.rgba);
                    if self.plate_cache.len() > 80 {
                        self.plate_cache.clear();
                    }
                    self.plate_cache.insert(
                        key,
                        CachedPlate {
                            slices,
                            logical_w: p.logical_w,
                            logical_h: p.logical_h,
                            bg: hex(&p.bg_hex),
                            layout: p.layout,
                        },
                    );
                }
                Event::PlateFailed(mid, w) => {
                    self.plate_inflight.remove(&(mid, w));
                }
                Event::PreviewPlate(pp) => {
                    let px = Pixels::new();
                    px.set(pp.width_px, pp.height_px, pp.rgba);
                    let cached = CachedPreview {
                        tag: pp.tag,
                        pixels: px,
                        logical_w: pp.logical_w,
                        logical_h: pp.logical_h,
                        bg: hex(&pp.bg_hex),
                    };
                    if self.reply_draft.preview_tag == pp.tag {
                        self.reply_draft.preview_plate = Some(cached);
                    } else if self.compose_draft.preview_tag == pp.tag {
                        self.compose_draft.preview_plate = Some(cached);
                    }
                }
                Event::ForwardReady(msg_id, res) => {
                    if let Some(f) = self.forward.as_mut().filter(|f| f.msg_id == msg_id) {
                        match res {
                            Ok(prep) => {
                                // The original's files go along, each removable like any other.
                                for a in &prep.attachments {
                                    let path = PathBuf::from(&a.path);
                                    if !self.reply_draft.attachments.iter().any(|x| x.path == path) {
                                        self.reply_draft.attachments.push(DraftAttachment {
                                            path,
                                            filename: a.filename.clone(),
                                            size_bytes: a.size_bytes,
                                        });
                                    }
                                }
                                f.prep = Some(prep);
                            }
                            Err(e) => {
                                self.forward = None;
                                self.reply_open = false;
                                self.show_toast(format!("Could not prepare the forward: {e}"), 3.0);
                            }
                        }
                    }
                }
                Event::Picture(pg) => {
                    let px = Pixels::new();
                    px.set(pg.width_px, pg.height_px, pg.rgba);
                    self.pictures.insert((pg.msg_id, pg.att_idx), Some((px, pg.width_px, pg.height_px)));
                }
                Event::AllReadDone(ids) => self.all_read_done(ids),
                Event::FolderRead(which, not_read) => {
                    if self.mailbox == which {
                        self.folder_note = (!not_read.is_empty()).then(|| format!("could not read {} just now", not_read.join(", ")));
                        self.refresh();
                    }
                }
                Event::HiddenContacts(list) => self.hidden_contacts = list,
                Event::ContactPhoto { email, rgba } => {
                    let px = rgba.map(|b| {
                        let p = Pixels::new();
                        p.set(96, 96, b);
                        p
                    });
                    self.contact_photos.insert(email.to_ascii_lowercase(), px);
                }
                Event::SigninChanged => {
                    if let Some(c) = &self.client {
                        c.send(Cmd::SigninStatus);
                    }
                }
                Event::Signin(p) => {
                    let was = self.signin.as_ref().map(|s| (s.stage.clone(), s.url.clone()));
                    let now = (p.stage.clone(), p.url.clone());
                    if was.as_ref() != Some(&now) {
                        // a new step: open its page, and put a code on the clipboard
                        match (p.stage.as_str(), &p.url) {
                            ("browser" | "code", Some(url)) => {
                                crate::plate::open_url_safe(url);
                                if let Some(code) = &p.code {
                                    self.copy_pending = Some(code.clone());
                                }
                            }
                            ("done", _) => {
                                self.show_toast(format!("Signed in as {}", p.detail), 3.0);
                                self.sync_now(true);
                            }
                            _ => {}
                        }
                    }
                    self.signin = Some(p);
                }
                Event::OpenThread(tid) => {
                    self.menu = None;
                    self.close_quicklook();
                    self.open_thread_by_id(tid);
                }
                Event::NotifyPreview(v) => self.notify_preview = Some(v),
                Event::SignatureSuggestion(account, text) => {
                    self.sig_suggest.insert(account, text);
                }
                Event::Source(msg_id, res) => {
                    if let Some(v) = self.source_view.as_mut().filter(|v| v.msg_id == msg_id) {
                        v.source = Some(res);
                    }
                }
                Event::QuickLookInfo { msg_id, att_idx, info } => {
                    if let Some(ql) = &mut self.quicklook {
                        if ql.msg_id() == msg_id && ql.att_idx() == att_idx {
                            let is_raster = matches!(info.kind.as_str(), "pdf" | "image");
                            ql.info = Some(info);
                            if !is_raster {
                                ql.loading = false;
                            }
                        }
                    }
                }
                Event::QuickLookPage(pg) => {
                    if let Some(ql) = &mut self.quicklook {
                        if ql.msg_id() == pg.msg_id && ql.att_idx() == pg.att_idx {
                            let px = Pixels::new();
                            px.set(pg.width_px, pg.height_px, pg.rgba);
                            ql.pages.insert(pg.page, (px, pg.width_px, pg.height_px));
                            ql.loading = false;
                            ql.error = None;
                            ql.evict_far();
                        }
                    }
                }
                Event::QlScrolled { token, page } => {
                    if let Some(ql) = self.quicklook.as_mut().filter(|q| q.token == token) {
                        ql.page = page;
                        ql.evict_far();
                    }
                }
                Event::QuickLookError(err) => {
                    if let Some(ql) = &mut self.quicklook {
                        ql.loading = false;
                        ql.error = Some(err);
                    }
                }
                Event::Drafts(list) => {
                    self.status.mailbox_counts.drafts = list.len() as i64;
                    self.drafts = list;
                }
                Event::RsvpSaved { status, sent_reply, .. } => {
                    let lbl = match status.as_str() {
                        "accepted" => "Accepted",
                        "tentative" => "Marked Maybe",
                        _ => "Declined",
                    };
                    if sent_reply {
                        self.show_toast(format!("{lbl} · RSVP sent to organizer"), 2.4);
                    } else {
                        self.show_toast(format!("{lbl} (saved locally)"), 2.0);
                    }
                }
                Event::SentQueued(ob) => {
                    let now = crate::theme::now_unix();
                    if ob.send_after > now + 15 {
                        self.show_toast("Scheduled send · view or cancel in Drafts", 3.0);
                        if let Some(c) = &self.client {
                            c.send(Cmd::LoadAllInbox);
                        }
                    } else {
                        self.pending_outbox = Some(ob);
                        self.show_toast("Sending in 5s · press Z to undo", 5.2);
                    }
                }
                Event::OutboxCancelled(()) => {
                    self.pending_outbox = None;
                    self.show_toast("Send cancelled", 2.0);
                }
                Event::ContactSuggestions {
                    seq,
                    items,
                    remote_available,
                    is_remote,
                    ..
                } => {
                    if self.autocomplete.open && seq == self.autocomplete.seq {
                        self.autocomplete.remote_available = remote_available;
                        if is_remote {
                            self.autocomplete.remote_loading = false;
                        }
                        let prev_email = self
                            .autocomplete
                            .items
                            .get(self.autocomplete.selected)
                            .map(|c| c.email.clone());
                        let target = self.autocomplete.target;
                        let filtered: Vec<_> = items
                            .into_iter()
                            .filter(|c| {
                                target.is_none_or(|t| !field_ref(self, t).contains_email(&c.email))
                            })
                            .collect();
                        if is_remote {
                            // Merge without making the highlighted row jump out from under the cursor!
                            if let Some(prev) = prev_email {
                                if let Some(idx) = filtered
                                    .iter()
                                    .position(|c| c.email.eq_ignore_ascii_case(&prev))
                                {
                                    self.autocomplete.selected = idx;
                                } else {
                                    self.autocomplete.selected =
                                        self.autocomplete.selected.min(filtered.len().saturating_sub(1));
                                }
                            } else {
                                self.autocomplete.selected = 0;
                            }
                        } else {
                            self.autocomplete.selected = 0;
                        }
                        self.autocomplete.items = filtered;
                        self.request_highlighted_contact_profile();
                    }
                }
                Event::ContactProfile {
                    account_id,
                    profile,
                } => {
                    let key = profile_cache_key(&account_id, &profile.email);
                    self.profile_inflight.remove(&key);
                    self.contact_profiles.insert(key, profile);
                }
                Event::PushWake => {
                    let now = std::time::Instant::now();
                    let ok = self
                        .last_push_refresh
                        .is_none_or(|prev| now.duration_since(prev) >= std::time::Duration::from_secs(3));
                    if ok {
                        self.last_push_refresh = Some(now);
                        self.refresh();
                    }
                }
                Event::Toast(msg) => self.show_toast(msg, 2.0),
                Event::SyncDone { ok, quiet } => {
                    self.syncing = false;
                    if !ok {
                        self.show_toast("Sync failed. Is postd running?", 3.0);
                    } else if !quiet {
                        self.show_toast("Up to date", 1.5);
                    }
                }
                Event::Error(e) => self.show_toast(e, 4.0),
            }
        }
        if need_tiles {
            self.ensure_tiles_built();
        }
        true
    }
}

/// Apply common rich-editor keyboard shortcuts (`Ctrl+E` code, `Ctrl+Shift+X` strike,
/// `Ctrl+Shift+7/8/9` lists & quote, `Ctrl+L` link, `Ctrl+Shift+P` preview).
/// Note: `Ctrl+B`, `Ctrl+I`, `Ctrl+U` are already handled natively by `TextEdit::rich()`.
/// A paste into a composer's text box: pictures and files on the clipboard become attachments;
/// text is left to the text box. Returns `true` when the paste was taken.
pub fn handle_composer_paste(st: &mut State, is_reply: bool, content: &rune::ClipboardContent) -> bool {
    let mut paths: Vec<PathBuf> = content.files().to_vec();
    if let Some(img) = content.image() {
        // a screenshot or a copied picture has no file of its own yet; give it one
        let dir = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .unwrap_or_else(std::env::temp_dir)
            .join("post")
            .join("pasted");
        let name = format!("pasted {}.png", chrono::Local::now().format("%Y-%m-%d %H.%M.%S"));
        if std::fs::create_dir_all(&dir).is_ok() && std::fs::write(dir.join(&name), img.png()).is_ok() {
            paths.push(dir.join(name));
        }
    }
    if paths.is_empty() {
        return false;
    }
    let draft = if is_reply { &mut st.reply_draft } else { &mut st.compose_draft };
    match draft.add_files(&paths) {
        Ok(0) => st.show_toast("Already attached", 1.6),
        Ok(1) => st.show_toast("Attached what you pasted", 1.8),
        Ok(n) => st.show_toast(format!("Attached {n} files"), 1.8),
        Err(e) => st.show_toast(e, 3.0),
    }
    true
}

pub fn handle_rich_editor_shortcut(st: &mut State, is_reply: bool, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if !ev.mods.cmd {
        return false;
    }
    let ch = match &ev.key {
        rune::Key::Command(c) => Some(c.to_ascii_lowercase()),
        rune::Key::Text(t) if t.len() == 1 => t.chars().next().map(|c| c.to_ascii_lowercase()),
        _ => None,
    };
    let Some(c) = ch else { return false };
    let draft = if is_reply { &mut st.reply_draft } else { &mut st.compose_draft };
    match (c, ev.mods.shift) {
        ('e', false) => {
            draft.body.toggle_mark(Mark::Code);
            true
        }
        ('x', true) => {
            draft.body.toggle_mark(Mark::Strike);
            true
        }
        ('8', true) => {
            draft.body.toggle_block(Block::Bullet(0));
            true
        }
        ('7', true) => {
            draft.body.toggle_block(Block::Numbered(0));
            true
        }
        ('9', true) => {
            draft.body.toggle_block(Block::Quote);
            true
        }
        ('l', false) => {
            draft.open_link_bar();
            let key = if is_reply { "reply-link-url" } else { "compose-link-url" };
            tx.focus_when_shown(key, false);
            true
        }
        ('f', true) => {
            draft.show_format = !draft.show_format;
            true
        }
        // Ctrl+Shift+S: leave the signature off this message, or put it back
        ('s', true) => {
            draft.sig_off = !draft.sig_off;
            true
        }
        // Ctrl+Shift+C / B: open the Cc or Bcc line and go to it
        ('c', true) => {
            draft.show_cc = true;
            tx.focus_when_shown(if is_reply { "reply-cc" } else { "compose-cc" }, false);
            true
        }
        ('b', true) => {
            draft.show_bcc = true;
            tx.focus_when_shown(if is_reply { "reply-bcc" } else { "compose-bcc" }, false);
            true
        }
        // Ctrl+Shift+E: the reply box at full height, or back
        ('e', true) if is_reply => {
            st.reply_tall = !st.reply_tall;
            true
        }
        ('p', true) => {
            let next = !draft.preview_open;
            draft.preview_open = next;
            if next {
                st.request_draft_preview(is_reply);
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod nsfw_tests {
    use super::*;

    fn thread(id: &str, nsfw: bool) -> ThreadSummary {
        serde_json::from_value(serde_json::json!({
            "id": id, "account_id": "a", "account_label": "A", "account_email": "me@example.org",
            "subject": id, "sender_name": "Ada", "sender_email": "ada@example.org", "snippet": "",
            "last_ts": 0, "unread": false, "starred": false, "archived": false, "snoozed_until": null,
            "split": "important", "message_count": 1, "has_attachments": false, "has_html_plate": false,
            "nsfw": nsfw
        }))
        .unwrap()
    }

    fn detail(t: &ThreadSummary) -> ThreadDetail {
        ThreadDetail { summary: t.clone(), messages: Vec::new(), participants: Vec::new(), first_unread_idx: None }
    }

    fn state_with(hide: bool) -> State {
        let mut s = State::default();
        s.client = None;
        s.prefs.hide_nsfw = hide;
        s.nsfw_shown = false;
        s.mailbox = "inbox".into();
        s.split = "everything".into();
        s.scope = None;
        s.all_inbox = vec![thread("plain-1", false), thread("hidden", true), thread("plain-2", false)];
        s.apply_local_filter();
        s
    }

    fn ids(s: &State) -> Vec<&str> {
        s.threads.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn hidden_until_asked_for_and_away_again_in_one_press() {
        let mut s = state_with(true);
        assert_eq!(ids(&s), ["plain-1", "plain-2"]);
        s.toggle_nsfw_shown();
        assert_eq!(ids(&s), ["plain-1", "hidden", "plain-2"]);
        // reading the hidden thread, with its file open in the viewer
        let t = s.threads[1].clone();
        s.selected = 1;
        s.active_thread = Some(detail(&t));
        s.screen = Screen::Thread;
        s.toggle_nsfw_shown();
        assert!(s.screen == Screen::Inbox, "the open thread is closed");
        assert!(s.active_thread.as_ref().is_none_or(|a| !a.summary.nsfw), "nothing hidden is left in the reading pane");
        assert!(s.quicklook.is_none());
        assert_eq!(ids(&s), ["plain-1", "plain-2"]);
        // the cursor stays where it was: on the row that took the hidden one's place
        assert_eq!(s.threads[s.selected].id, "plain-2");
    }

    #[test]
    fn the_cursor_stays_on_its_thread_when_rows_appear_and_go() {
        let mut s = state_with(true);
        s.selected = 1; // plain-2
        s.toggle_nsfw_shown();
        assert_eq!(s.threads[s.selected].id, "plain-2", "showing hidden mail above does not move the cursor off its thread");
        s.toggle_nsfw_shown();
        assert_eq!(s.threads[s.selected].id, "plain-2");
        assert!(s.show_selected_pending);
    }

    #[test]
    fn a_fetched_view_is_shown_and_put_away_without_asking_again() {
        let mut s = state_with(true);
        s.mailbox = "done".into();
        s.view_all = vec![thread("a", false), thread("x", true), thread("b", false), thread("c", false)];
        // "b" was archived out of this view since the list arrived
        s.threads = vec![thread("a", false), thread("c", false)];
        s.selected = 1;
        s.toggle_nsfw_shown();
        assert_eq!(ids(&s), ["a", "x", "c"], "hidden rows come back in place; a row triaged away stays away");
        assert_eq!(s.threads[s.selected].id, "c");
        s.toggle_nsfw_shown();
        assert_eq!(ids(&s), ["a", "c"]);
        assert_eq!(s.threads[s.selected].id, "c");
    }

    #[test]
    fn switched_off_nothing_is_hidden_and_the_key_does_nothing() {
        let mut s = state_with(false);
        assert_eq!(ids(&s), ["plain-1", "hidden", "plain-2"]);
        s.toggle_nsfw_shown();
        assert!(!s.nsfw_shown);
        assert_eq!(ids(&s), ["plain-1", "hidden", "plain-2"]);
    }
}
