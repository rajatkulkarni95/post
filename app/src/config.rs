//! Persistent user preferences & per-layout window geometry (`~/.config/post/prefs.json`).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    System,
    Light,
    Dark,
    /// Derived from the two custom colors below (EML-38): base stock + accent ink,
    /// with contrast logic keeping every text role readable.
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultView {
    Html,
    Plain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    Comfortable,
    Compact,
}

/// Which new mail is announced on the desktop. The daemon reads this from the same file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotifyPrefs {
    /// `off`, `people` (those you have written to, and replies in your threads) or `direct`
    /// (also anyone who writes to you by name and is not a list or a robot).
    pub level: String,
    /// Sign-in and verification codes.
    pub codes: bool,
    /// Accounts that never notify.
    pub accounts_off: Vec<String>,
}

impl Default for NotifyPrefs {
    fn default() -> Self {
        Self { level: "people".into(), codes: true, accounts_off: Vec::new() }
    }
}

/// How one account signs its mail.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Signature {
    pub text: String,
    /// Add it to new messages.
    pub on_new: bool,
    /// Add it to replies and forwards.
    pub on_reply: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: ThemeMode,
    pub default_view: DefaultView,
    pub density: Density,
    pub show_peek: bool,
    /// Saved right-hand peek sidebar width when window is full-width (>= 1300 pt, e.g. Super+Alt+F).
    pub peek_width_full: f32,
    /// Saved right-hand peek sidebar width when window is half-width (< 1300 pt, scrolling layout default).
    pub peek_width_half: f32,
    pub snooze_hours: i64,
    pub undo_send_secs: i64,
    /// Signatures by account id.
    pub signatures: std::collections::HashMap<String, Signature>,
    /// The account a new message is written from when no single account is in view.
    pub default_account: Option<String>,
    pub notify: NotifyPrefs,
    /// Shortcuts given a different key: the key in the code, to the key you press.
    pub keys: std::collections::HashMap<String, String>,
    /// Keep NSFW mail out of every list until asked for (Shift H). The daemon reads this too:
    /// it is what makes it judge mail at all.
    pub hide_nsfw: bool,
    /// Fetch remote HTTP(S) images in HTML emails (default on). Turn off to block tracking pixels.
    pub load_remote_images: bool,
    /// Force reduced motion (travel jumps, brief fades) regardless of the system setting.
    /// Off follows the host's reduce-motion preference (macOS Accessibility > Display).
    pub reduce_motion: bool,
    /// Custom theme (ThemeMode::Custom): the window stock color, as #rrggbb.
    pub custom_base: String,
    /// Custom theme: the accent the text ink derives from, as #rrggbb.
    pub custom_accent: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            default_view: DefaultView::Html,
            density: Density::Comfortable,
            show_peek: true,
            peek_width_full: 540.0,
            peek_width_half: 390.0,
            snooze_hours: 4,
            undo_send_secs: 5,
            signatures: Default::default(),
            default_account: None,
            notify: NotifyPrefs::default(),
            keys: Default::default(),
            hide_nsfw: false,
            load_remote_images: true,
            reduce_motion: false,
            custom_base: "#1A1B26".into(),
            custom_accent: "#7AA2F7".into(),
        }
    }
}

impl Prefs {
    pub fn path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("post").join("prefs.json")
    }

    pub fn load() -> Self {
        let p = Self::path();
        let mut prefs: Self = std::fs::read_to_string(&p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // EML-38 parked: the custom theme is commented out, so a saved Custom selection
        // falls back to the built-in dark theme instead of activating the parked code.
        if prefs.theme == ThemeMode::Custom {
            prefs.theme = ThemeMode::Dark;
        }
        prefs
    }

    pub fn save(&self) {
        let p = Self::path();
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = p.with_extension("tmp");
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            if std::fs::write(&tmp, &json).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        }
    }

    pub fn is_full_layout(win_w: f32) -> bool {
        win_w >= 1300.0
    }

    pub fn peek_width_for(&self, win_w: f32) -> f32 {
        let raw = if Self::is_full_layout(win_w) {
            self.peek_width_full
        } else {
            self.peek_width_half
        };
        let max_w = (win_w * 0.56).max(280.0);
        raw.clamp(280.0, max_w)
    }

    pub fn set_peek_width_for(&mut self, win_w: f32, w: f32) {
        let max_w = (win_w * 0.58).max(280.0);
        let clamped = w.clamp(260.0, max_w);
        if Self::is_full_layout(win_w) {
            self.peek_width_full = clamped;
        } else {
            self.peek_width_half = clamped;
        }
    }

    pub fn row_height(&self) -> f32 {
        match self.density {
            Density::Comfortable => 38.0,
            Density::Compact => 32.0,
        }
    }
}
