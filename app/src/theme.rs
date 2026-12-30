//! Visual system for `post`: security-envelope linings, typography roles, icons, and atoms.

use crate::client::Account;
use crate::field::Pat;
use rune::tok::{Family, TextStyle};
use rune::{Color, El, Pixels, Shape, canvas, col, el, oklch, row, text};

pub const FONT_INTER: &[u8] = include_bytes!("../../assets/fonts/Inter.ttf");
pub const FONT_MONO: &[u8] = include_bytes!("../../assets/fonts/CommitMono-400.ttf");
pub const FONT_MONO_M: &[u8] = include_bytes!("../../assets/fonts/CommitMono-500.ttf");
pub const FONT_SERIF: &[u8] = include_bytes!("../../assets/fonts/SourceSerif4.ttf");
pub const FONT_SERIF_I: &[u8] = include_bytes!("../../assets/fonts/SourceSerif4-Italic.ttf");

pub const W: f32 = 1440.0;
pub const H: f32 = 900.0;
#[allow(dead_code)]
pub const RAIL: f32 = 236.0;
pub const GUT: f32 = 8.0;
pub const SCALE: f32 = 2.0;
pub const SERIF: Family = Family::Named("Source Serif 4");

#[macro_export]
macro_rules! ico {
    ($n:literal) => {
        include_str!(concat!("../../assets/icons/", $n, ".svg"))
    };
}

pub fn hex(s: &str) -> Color {
    rune::color::hex(s).unwrap_or(Color::WHITE)
}

/// Preset base (stock) colors for the custom theme picker in Settings.
#[allow(dead_code)] // parked (EML-38)
pub const CUSTOM_BASES: &[&str] = &[
    "#1A1B26", "#0E0D0C", "#101B14", "#1F1420", "#0F1B2A", "#2A1A12", "#F5F5F3", "#F3EDE4",
];

/// Preset accent colors the custom theme's ink derives from.
#[allow(dead_code)] // parked (EML-38)
pub const CUSTOM_ACCENTS: &[&str] = &[
    "#7AA2F7", "#E8EAF0", "#F7768E", "#9ECE6A", "#E0AF68", "#BB9AF7", "#FF9E64", "#17181C",
];

/// WCAG contrast ratio between two opaque colors: 1 (identical) to 21 (black on white).
#[allow(dead_code)] // parked (EML-38)
pub fn contrast(a: Color, b: Color) -> f32 {
    let (la, lb) = (a.luminance(), b.luminance());
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Walk `c` toward `target` in linear light until its contrast against `bg` reaches `want`.
#[allow(dead_code)] // parked (EML-38)
fn ensure_contrast(c: Color, bg: Color, target: Color, want: f32) -> Color {
    let mut out = c;
    for _ in 0..24 {
        if contrast(out, bg) >= want {
            break;
        }
        out = out.mix(target, 0.08);
    }
    out
}

/// EML-38 PARKED (commented out of the UI at the maintainer's request): the functions below
/// (contrast, ensure_contrast, derive, CUSTOM_BASES, CUSTOM_ACCENTS) are the custom-theme
/// implementation, kept intact for restoration. Nothing calls them while the feature is parked.
///
/// A full theme derived from two colors: `base` (the window stock) and `accent` (a tint for the
/// text). Text stays near-neutral like the built-in themes — the accent only tints it slightly —
/// because a fully saturated ink makes every word the same hue and reads as unreadable. Light
/// vs dark picks whichever of white/black text contrasts better with the base, and the contrast
/// logic then guarantees the ramp: primary >= 7:1 (WCAG AAA), secondary >= 4.5:1 (AA),
/// tertiary >= 3:1, walking toward the chosen text color. Panels lift off the stock the way the
/// built-in themes do, and hairlines/washes stay alphas of the ink.
#[allow(dead_code)] // parked (EML-38)
pub fn derive(base: Color, accent: Color) -> Th {
    let (white, black) = (hex("#FFFFFF"), hex("#000000"));
    // Light text on a dark base, or dark text on a light one — whichever contrasts better.
    let dark = contrast(white, base) >= contrast(black, base);
    let toward = if dark { white } else { black };
    let stock = base;
    let sheet = stock.mix(white, if dark { 0.08 } else { 0.55 });
    let neutral_ink = if dark { hex("#ECEAE4") } else { hex("#17181C") };
    let ink = ensure_contrast(neutral_ink.mix(accent, 0.22), stock, toward, 7.0);
    let ink2 = ensure_contrast(ink.mix(stock, 0.30), stock, ink, 4.5);
    let ink3 = ensure_contrast(ink.mix(stock, 0.52), stock, ink, 3.0);
    let ink4 = ink.mix(stock, 0.70);
    Th {
        dark,
        stock,
        sheet,
        ink,
        ink2,
        ink3,
        ink4,
        line: ink.alpha(if dark { 0.07 } else { 0.075 }),
        edge: ink.alpha(if dark { 0.09 } else { 0.10 }),
        wash: ink.alpha(if dark { 0.05 } else { 0.04 }),
        shadow: if dark { Color::BLACK } else { hex("#1B2030") },
    }
}

#[derive(Clone, Copy)]
pub struct Th {
    pub dark: bool,
    pub stock: Color,
    pub sheet: Color,
    pub ink: Color,
    pub ink2: Color,
    pub ink3: Color,
    pub ink4: Color,
    pub line: Color,
    pub edge: Color,
    pub wash: Color,
    pub shadow: Color,
}

pub fn theme(dark: bool) -> Th {
    if dark {
        let ink = hex("#ECEAE4");
        Th {
            dark,
            stock: hex("#0E0D0C"),
            sheet: hex("#1A1917"),
            ink,
            ink2: hex("#BDBAB3"),
            ink3: hex("#8B8881"),
            ink4: hex("#5F5C57"),
            line: ink.alpha(0.07),
            edge: ink.alpha(0.09),
            wash: ink.alpha(0.05),
            shadow: Color::BLACK,
        }
    } else {
        let ink = hex("#17181C");
        Th {
            dark,
            stock: hex("#F5F5F3"),
            sheet: hex("#FEFEFC"),
            ink,
            ink2: hex("#464850"),
            ink3: hex("#7B7E87"),
            ink4: hex("#A9ACB3"),
            line: ink.alpha(0.075),
            edge: ink.alpha(0.10),
            wash: ink.alpha(0.04),
            shadow: hex("#1B2030"),
        }
    }
}

pub fn pat_from_str(s: &str) -> Pat {
    match s {
        "hatch" => Pat::Hatch,
        "wave" => Pat::Wave,
        "dots" => Pat::Dots,
        "plus" => Pat::Plus,
        "herring" => Pat::Herring,
        "basket" => Pat::Basket,
        "scale" => Pat::Scale,
        "confetti" => Pat::Confetti,
        _ => Pat::Weave,
    }
}

pub fn acct_ink(a: &Account, th: Th) -> Color {
    if th.dark {
        oklch(0.78, a.chroma * 0.85, a.hue)
    } else {
        oklch(a.lightness, a.chroma, a.hue)
    }
}

pub fn all_ink(th: Th) -> Color {
    if th.dark {
        oklch(0.78, 0.010, 85.0)
    } else {
        oklch(0.45, 0.012, 85.0)
    }
}

pub fn sans(size: f32, weight: f32, lh: f32) -> TextStyle {
    TextStyle {
        family: Family::Sans,
        line_height: lh,
        features: "'calt' 1, 'ss03' 1",
        ..TextStyle::new(size, weight)
    }
}

pub fn num(size: f32, weight: f32, lh: f32) -> TextStyle {
    TextStyle {
        family: Family::Sans,
        line_height: lh,
        features: "'tnum' 1, 'calt' 1",
        ..TextStyle::new(size, weight)
    }
}

pub fn serif(size: f32, weight: f32, lh: f32) -> TextStyle {
    TextStyle {
        family: SERIF,
        line_height: lh,
        ..TextStyle::new(size, weight)
    }
}

pub fn serif_i(size: f32, weight: f32, lh: f32) -> TextStyle {
    TextStyle {
        family: SERIF,
        line_height: lh,
        italic: true,
        ..TextStyle::new(size, weight)
    }
}

pub fn mono(size: f32, weight: f32, lh: f32) -> TextStyle {
    TextStyle {
        family: Family::Mono,
        line_height: lh,
        ..TextStyle::new(size, weight)
    }
}

pub fn icon(svg: &str, size: f32, c: Color) -> El {
    let mut sh = Shape::new();
    for part in svg.split(" d=\"").skip(1) {
        if let Some(end) = part.find('"') {
            sh = sh.fill_svg(&part[..end], c);
        }
    }
    canvas(sh.view_box(256.0, 256.0)).size(size, size)
}

pub fn tile(px: &Pixels, size: f32) -> El {
    el().size(size, size).radius(size * 0.27).pixels(px)
}

pub fn keycap(label: &str, th: Th) -> El {
    let (bg, bd) = if th.dark {
        (th.ink.alpha(0.06), th.ink.alpha(0.14))
    } else {
        (th.sheet, th.ink.alpha(0.13))
    };
    row()
        .h(18.0)
        .min_w(18.0)
        .px(5.0)
        .radius(5.0)
        .fill(bg)
        .border(1.0, bd)
        .items_center()
        .justify_center()
        .shadow(1.0, 0.0, th.ink.alpha(if th.dark { 0.0 } else { 0.08 }))
        // a shortcut given another key shows the key you actually press
        .child(text(crate::keys::shown(label)).font(mono(10.5, 500.0, 14.0)).color(th.ink2))
}

pub fn hint(key: &str, label: &str, th: Th) -> El {
    row()
        .gap(6.0)
        .items_center()
        .child(keycap(key, th))
        .child(text(label).font(sans(12.0, 400.0, 16.0)).color(th.ink3))
}

pub fn sheet(th: Th) -> El {
    col()
        .fill(th.sheet)
        .radius(12.0)
        .border(1.0, th.edge)
        .shadow(1.0, 2.0, th.shadow.alpha(if th.dark { 0.40 } else { 0.05 }))
        .shadow(10.0, 30.0, th.shadow.alpha(if th.dark { 0.45 } else { 0.07 }))
}

pub fn icon_btn(svg: &str, th: Th) -> El {
    row()
        .size(30.0, 30.0)
        .radius(8.0)
        .items_center()
        .justify_center()
        .hover_fill(th.wash)
        .child(icon(svg, 16.0, th.ink2))
}

pub fn fmt_time_short(ts: i64) -> String {
    use chrono::{Local, TimeZone};
    let now = Local::now();
    let Some(dt) = Local.timestamp_opt(ts, 0).single() else {
        return String::new();
    };
    if dt.date_naive() == now.date_naive() {
        dt.format("%H:%M").to_string()
    } else if (now.timestamp() - ts) < 86400 * 6 && now.timestamp() >= ts {
        dt.format("%a").to_string()
    } else if needs_year(ts) {
        dt.format("%b %Y").to_string()
    } else {
        dt.format("%b %-d").to_string()
    }
}

/// A date carries its year unless it falls within the last eleven months. A date without a year
/// is then never ambiguous, and nothing changes on January 1.
pub fn needs_year(ts: i64) -> bool {
    let now = chrono::Local::now().timestamp();
    !(now - 334 * 86400..=now + 86400).contains(&ts)
}

pub fn day_bucket(ts: i64) -> &'static str {
    use chrono::{Local, TimeZone};
    let now = Local::now().date_naive();
    let Some(dt) = Local.timestamp_opt(ts, 0).single() else {
        return "Earlier";
    };
    let days = (now - dt.date_naive()).num_days();
    if days <= 0 {
        "Today"
    } else if days == 1 {
        "Yesterday"
    } else if days < 7 {
        "Earlier this week"
    } else {
        "Earlier"
    }
}

pub fn fmt_bytes(b: i64) -> String {
    if b <= 0 {
        "".into()
    } else if b < 1024 {
        format!("{b} B")
    } else if b < 1024 * 1024 {
        format!("{} KB", b / 1024)
    } else {
        format!("{:.1} MB", b as f64 / (1024.0 * 1024.0))
    }
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
