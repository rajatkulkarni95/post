//! Every key the app answers to, in one table. The help sheet and the Settings list are drawn
//! from it, and a single-key shortcut can be given a different key: the table's key is what the
//! code matches, and a remap says which key you press to mean it.

use std::cell::RefCell;
use std::collections::HashMap;

/// Where a key applies. The help sheet shows the place you are in first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Anywhere,
    List,
    Thread,
    Writing,
    Files,
    Settings,
    /// The help sheet itself.
    Help,
}

impl Place {
    pub fn title(self) -> &'static str {
        match self {
            Place::Anywhere => "anywhere",
            Place::List => "in the list",
            Place::Thread => "in a thread",
            Place::Writing => "while writing",
            Place::Files => "looking at a file",
            Place::Settings => "in settings",
            Place::Help => "on this sheet",
        }
    }
}

pub struct Bind {
    /// For a key that can be changed: the character it types (`j`, `E` for Shift+E, `*`).
    /// Otherwise the words on its keycap (`Ctrl K`, `Enter`).
    pub key: &'static str,
    pub place: Place,
    /// What it does, short enough for one line of the help sheet.
    pub what: &'static str,
    /// A single plain key, so it can be given another.
    pub single: bool,
    /// On the help sheet this key shares a row with the one after it, and the row reads this.
    pub pair: Option<&'static str>,
    /// A key of the list that does the same in a thread.
    pub too: bool,
}

impl Bind {
    const fn pair(mut self, what: &'static str) -> Bind {
        self.pair = Some(what);
        self
    }
    const fn too(mut self) -> Bind {
        self.too = true;
        self
    }
}

const fn k(key: &'static str, place: Place, what: &'static str) -> Bind {
    Bind { key, place, what, single: true, pair: None, too: false }
}
const fn f(key: &'static str, place: Place, what: &'static str) -> Bind {
    Bind { key, place, what, single: false, pair: None, too: false }
}

use Place::*;

pub const BINDS: &[Bind] = &[
    // anywhere
    f("Ctrl K", Anywhere, "Command bar: do or find anything"),
    k("?", Anywhere, "This sheet"),
    k("/", Anywhere, "Search all mail"),
    k("c", Anywhere, "Write a new message"),
    k("n", Anywhere, "Check for mail"),
    k("g", Anywhere, "Go, then I N W S D T A R P X"),
    k("0", Anywhere, "All inboxes (1 to 8: one account)"),
    k("o", Anywhere, "Pick an account"),
    k("t", Anywhere, "Light or dark"),
    k(",", Anywhere, "Settings"),
    k("u", Anywhere, "Undo"),
    k("y", Anywhere, "Copy sign-in code (Shift Y archives)"),
    // listed only while hiding is switched on in Settings (see `listed`)
    k("H", Anywhere, "Hidden mail: show or hide"),
    // list
    k("j", List, "Next thread, or message").pair("Next or previous thread, or message").too(),
    k("k", List, "Previous thread, or message").too(),
    f("Enter", List, "Open the thread"),
    k("e", List, "Archive").too(),
    k("m", List, "Read or unread").too(),
    k("s", List, "Snooze").too(),
    k("*", List, "Star").too(),
    k("T", List, "Move to a tab, or file the sender").too(),
    k("J", List, "Select one more down").pair("Select one more down or up"),
    k("K", List, "Select one more up"),
    f("Ctrl A", List, "Select all shown (Esc clears)"),
    k(".", List, "What you can do here").too(),
    k("x", List, "Unsubscribe and archive").too(),
    k("X", List, "Mute the sender").too(),
    k("v", List, "Reading pane on or off"),
    f("Tab", List, "Next inbox tab"),
    f("↑ ↓", List, "Scroll the reading pane"),
    // thread
    k("r", Thread, "Reply"),
    k("a", Thread, "Reply to all"),
    k("w", Thread, "Forward, with its files"),
    k("i", Thread, "To and Cc in full"),
    k("p", Thread, "As sent or as text"),
    k("d", Thread, "What it quoted"),
    k("l", Thread, "Its links (in the list: open)"),
    k("q", Thread, "Its files"),
    k("S", Thread, "Source and headers"),
    k("P", Thread, "Who is on the thread"),
    k("f", Thread, "Fold earlier, or unfold all"),
    k("G", Thread, "Latest message"),
    k("h", Thread, "Back to the list"),
    f("Enter", Thread, "Fold or unfold the message"),
    f("[ ]", Thread, "Previous or next thread"),
    // writing
    f("Ctrl Enter", Writing, "Send (with Shift: send later)"),
    f("Esc", Writing, "Close, kept as a draft"),
    f("Ctrl Shift C B", Writing, "Add Cc, Bcc"),
    f("Ctrl Shift S", Writing, "Signature off for this one"),
    f("Ctrl Shift E", Writing, "Reply box at full height"),
    f("Ctrl B I U E", Writing, "Bold, italic, underline, code"),
    f("Ctrl L", Writing, "Add or edit a link"),
    f("Ctrl Shift P", Writing, "Preview as it will be sent"),
    f("↑ ↓ Enter", Writing, "Pick a suggested recipient"),
    f("Shift Del", Writing, "Never suggest that address"),
    f("Backspace", Writing, "Last recipient back to text"),
    // files
    f("↑ ↓ Space", Files, "Scroll"),
    f("← →", Files, "Previous or next page"),
    f("[ ]", Files, "Previous or next file"),
    f("+ − 0", Files, "Zoom in, out, fit"),
    f("S", Files, "Save (Shift S: every file)"),
    f("O", Files, "Open in its own app"),
    // settings
    f("Tab", Settings, "Next tab (1 to 7: straight to one)"),
    f("J/K", Settings, "Down or up a row (↑ ↓ too)"),
    f("← →", Settings, "Step a choice, open a signature"),
    f("Enter", Settings, "Press the row (Space too)"),
    f("Esc", Settings, "Out of a signature, then close it"),
    // this sheet
    f("Tab", Help, "Next place (← → too)"),
    f("? Esc", Help, "Close"),
];

// ───────────────────────────────────────────────────────────── the help sheet's pages

/// One line of the help sheet: one key, or two that go together.
pub struct HelpRow {
    pub keys: Vec<&'static Bind>,
    pub what: &'static str,
}

/// A titled run of rows.
pub struct Section {
    pub title: String,
    pub rows: Vec<HelpRow>,
    /// Starts a column of its own when there is one to start.
    pub own_column: bool,
}

/// Fold paired keys into one row each.
fn fold_rows(binds: impl Iterator<Item = &'static Bind>) -> Vec<HelpRow> {
    let mut out: Vec<HelpRow> = Vec::new();
    let mut open: Option<&'static str> = None;
    for b in binds {
        match open.take() {
            Some(what) => {
                let last = out.last_mut().expect("a pair has a first key");
                last.keys.push(b);
                last.what = what;
            }
            None => {
                open = b.pair;
                out.push(HelpRow { keys: vec![b], what: b.what });
            }
        }
    }
    out
}

/// The places that have a page of their own, in the order the sheet lists them.
pub const PAGED: [Place; 5] = [List, Thread, Writing, Files, Settings];

static HIDING_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Tell the key lists whether hiding NSFW mail is switched on. Its key is not shown otherwise.
pub fn set_hiding(on: bool) {
    HIDING_ON.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether a key belongs in the help sheet and the Shortcuts list right now.
pub fn listed(b: &Bind) -> bool {
    b.key != "H" || HIDING_ON.load(std::sync::atomic::Ordering::Relaxed)
}

/// Everything you can press in `place`: its own keys, the list's keys that work there too, and
/// the keys that work anywhere.
pub fn sections(place: Place, here: bool) -> Vec<Section> {
    let of = |p: Place| BINDS.iter().filter(move |b| b.place == p && listed(b));
    let mut out = vec![Section {
        title: if here { format!("{} (where you are)", place.title()) } else { place.title().to_string() },
        rows: fold_rows(of(place)),
        own_column: true,
    }];
    if place == Thread {
        out.push(Section { title: "as in the list".into(), rows: fold_rows(of(List).filter(|b| b.too)), own_column: false });
    }
    out.push(Section { title: Anywhere.title().into(), rows: fold_rows(of(Anywhere)), own_column: true });
    out
}

/// What sits in one line of a column.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cell {
    /// The title of section `.0`.
    Head(usize),
    /// Row `.1` of section `.0`.
    Row(usize, usize),
    /// An empty line between two sections in one column.
    Gap,
}

/// Set sections into pages of `ncols` columns of at most `fit` lines. A section stays whole in
/// one column when it can; its title is never the last line of a column; and no row is left
/// out: what does not fit goes to the next column, and past the last column to a new page.
pub fn lay_out(sections: &[Section], fit: usize, ncols: usize) -> Vec<Vec<Vec<Cell>>> {
    let (fit, ncols) = (fit.max(3), ncols.max(1));
    let mut pages: Vec<Vec<Vec<Cell>>> = vec![vec![Vec::new()]];
    fn next_col(pages: &mut Vec<Vec<Vec<Cell>>>, ncols: usize) {
        let page = pages.last_mut().expect("a page");
        if page.len() < ncols {
            page.push(Vec::new());
        } else {
            pages.push(vec![Vec::new()]);
        }
    }
    fn col(pages: &mut [Vec<Vec<Cell>>]) -> &mut Vec<Cell> {
        pages.last_mut().and_then(|p| p.last_mut()).expect("a column")
    }
    for (si, sec) in sections.iter().enumerate() {
        if sec.rows.is_empty() {
            continue;
        }
        let used = col(&mut pages).len();
        if used > 0 {
            let room_beside = pages.last().is_some_and(|p| p.len() < ncols);
            // the gap, the title and every row, in what is left of this column
            let whole_fits = used + 2 + sec.rows.len() <= fit;
            if sec.own_column && room_beside || !whole_fits {
                next_col(&mut pages, ncols);
            } else {
                col(&mut pages).push(Cell::Gap);
            }
        }
        // a title needs a row under it
        if col(&mut pages).len() + 2 > fit {
            next_col(&mut pages, ncols);
        }
        col(&mut pages).push(Cell::Head(si));
        for ri in 0..sec.rows.len() {
            if col(&mut pages).len() >= fit {
                next_col(&mut pages, ncols);
            }
            col(&mut pages).push(Cell::Row(si, ri));
        }
    }
    pages
}

/// One page of the sheet: which place it is about, and which of that place's pages it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PageRef {
    pub place: Place,
    pub part: usize,
    pub parts: usize,
}

/// Every page of the sheet, the place you are in first.
pub fn help_pages(here: Place, fit: usize, ncols: usize) -> Vec<PageRef> {
    let mut order = vec![here];
    order.extend(PAGED.into_iter().filter(|p| *p != here));
    order.retain(|p| PAGED.contains(p));
    let mut out = Vec::new();
    for place in order {
        let parts = lay_out(&sections(place, place == here), fit, ncols).len();
        out.extend((0..parts).map(|part| PageRef { place, part, parts }));
    }
    out
}

/// The most lines any column of any page takes: the tallest the sheet gets in this window.
pub fn help_lines(here: Place, fit: usize, ncols: usize) -> usize {
    PAGED
        .into_iter()
        .flat_map(|place| lay_out(&sections(place, place == here), fit, ncols))
        .flatten()
        .map(|column| column.len())
        .max()
        .unwrap_or(0)
}

/// The primary shortcut modifier as it reads on this platform: ⌘ on macOS, Ctrl elsewhere.
/// Rune reports the primary modifier as `Mods::cmd` everywhere, so the shortcuts themselves
/// already answer to either key; only the words on keycaps and in tooltips change.
pub fn mod_word() -> &'static str {
    if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" }
}

/// Key words as they should be shown on this platform: the primary modifier named for it.
/// No-op off macOS, where the table's own words are already right.
pub fn show_key(words: &str) -> String {
    if cfg!(target_os = "macos") { words.replace("Ctrl", "⌘") } else { words.to_string() }
}

/// A typed key as its keycap reads: `j` is "J", `J` is "Shift J", `*` is "*".
pub fn cap(typed: &str) -> String {
    let mut ch = typed.chars();
    match (ch.next(), ch.next()) {
        (Some(c), None) if c.is_ascii_lowercase() => c.to_ascii_uppercase().to_string(),
        (Some(c), None) if c.is_ascii_uppercase() => format!("Shift {c}"),
        _ => typed.to_string(),
    }
}

/// The key you press for the shortcut whose own key is `default`.
pub fn current<'a>(remap: &'a HashMap<String, String>, default: &'a str) -> &'a str {
    remap.get(default).map(String::as_str).unwrap_or(default)
}

/// What a pressed key means: the table key it stands for, or `None` when it has been given away
/// to another shortcut and nothing was put in its place.
pub fn meaning(remap: &HashMap<String, String>, typed: &str) -> Option<String> {
    if let Some((default, _)) = remap.iter().find(|(_, custom)| custom.as_str() == typed) {
        return Some(default.clone());
    }
    match remap.get(typed) {
        Some(custom) if custom != typed => None,
        _ => Some(typed.to_string()),
    }
}

/// Give `default`'s shortcut the key `new`. If another shortcut has that key, the two trade, so
/// no shortcut is ever left without a key and no key does two things.
pub fn assign(remap: &mut HashMap<String, String>, default: &str, new: &str) {
    let old = current(remap, default).to_string();
    if old == new {
        return;
    }
    let other = BINDS
        .iter()
        .filter(|b| b.single && b.key != default)
        .find(|b| current(remap, b.key) == new)
        .map(|b| b.key.to_string());
    let mut set = |d: &str, key: &str| {
        if d == key {
            remap.remove(d);
        } else {
            remap.insert(d.to_string(), key.to_string());
        }
    };
    set(default, new);
    if let Some(o) = other {
        set(&o, &old);
    }
}

thread_local! {
    /// Keycap text as written in the code, to what is shown instead: filled from the remap so
    /// every hint in the app shows the key you actually press.
    static CAPS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// Tell the keycaps about the remap. Called whenever it changes.
pub fn publish(remap: &HashMap<String, String>) {
    CAPS.with(|c| {
        let mut c = c.borrow_mut();
        c.clear();
        for (default, custom) in remap {
            c.insert(cap(default), cap(custom));
        }
    });
}

/// The text a keycap should show for a label written with default keys. "J/K" style pairs are
/// translated piece by piece, then the primary modifier is named for this platform (⌘ on macOS).
pub fn shown(label: &str) -> String {
    let resolved = CAPS.with(|c| {
        let c = c.borrow();
        if c.is_empty() {
            return label.to_string();
        }
        if let Some(x) = c.get(label) {
            return x.clone();
        }
        if label.contains('/') {
            return label.split('/').map(|p| c.get(p.trim()).cloned().unwrap_or_else(|| p.to_string())).collect::<Vec<_>>().join("/");
        }
        label.to_string()
    });
    show_key(&resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_key_trades_with_whoever_had_it() {
        let mut r = HashMap::new();
        assign(&mut r, "e", "d"); // archive on D; "what it quoted" takes E in exchange
        assert_eq!(current(&r, "e"), "d");
        assert_eq!(current(&r, "d"), "e");
        assert_eq!(meaning(&r, "d").as_deref(), Some("e"));
        assert_eq!(meaning(&r, "e").as_deref(), Some("d"));
        assert_eq!(meaning(&r, "j").as_deref(), Some("j"));
        // an unused key: nothing to trade, and the old key now does nothing
        assign(&mut r, "j", ";");
        assert_eq!(meaning(&r, ";").as_deref(), Some("j"));
        assert_eq!(meaning(&r, "j"), None);
        // putting it back clears the entry
        assign(&mut r, "j", "j");
        assert_eq!(meaning(&r, "j").as_deref(), Some("j"));
        assert!(!r.contains_key("j"));
    }

    #[test]
    fn keycaps_read_as_pressed() {
        assert_eq!(cap("j"), "J");
        assert_eq!(cap("T"), "Shift T");
        assert_eq!(cap("*"), "*");
        let mut r = HashMap::new();
        assign(&mut r, "e", ";");
        publish(&r);
        assert_eq!(shown("E"), ";");
        assert_eq!(shown("J/K"), "J/K");
        publish(&HashMap::new());
        assert_eq!(shown("E"), "E");
    }

    #[test]
    fn every_changeable_key_is_one_character_and_unique() {
        let singles: Vec<&str> = BINDS.iter().filter(|b| b.single).map(|b| b.key).collect();
        assert!(singles.iter().all(|k| k.chars().count() == 1));
        let mut seen = std::collections::HashSet::new();
        assert!(singles.iter().all(|k| seen.insert(*k)), "a key is listed twice");
    }
    /// The longest `what` that fits one line of the help sheet.
    const WHAT_MAX: usize = 36;

    fn every_row(place: Place) -> Vec<(usize, usize)> {
        sections(place, true).iter().enumerate().flat_map(|(si, s)| (0..s.rows.len()).map(move |ri| (si, ri))).collect()
    }

    #[test]
    fn no_help_row_is_dropped_and_no_column_overflows() {
        for place in PAGED {
            let secs = sections(place, true);
            for fit in 3..40 {
                for ncols in 1..=3 {
                    let pages = lay_out(&secs, fit, ncols);
                    let mut seen = Vec::new();
                    for page in &pages {
                        assert!(page.len() <= ncols && !page.is_empty());
                        for column in page {
                            assert!(column.len() <= fit, "{place:?} fit {fit} cols {ncols}: {} lines", column.len());
                            assert!(!matches!(column.last(), Some(Cell::Head(_) | Cell::Gap)), "{place:?} fit {fit}: a title or gap ends a column");
                            assert!(!matches!(column.first(), Some(Cell::Gap)));
                            seen.extend(column.iter().filter_map(|c| if let Cell::Row(s, r) = c { Some((*s, *r)) } else { None }));
                        }
                    }
                    assert_eq!(seen, every_row(place), "{place:?} fit {fit} cols {ncols}");
                }
            }
        }
    }

    #[test]
    fn a_page_holds_its_place_and_the_keys_that_work_anywhere() {
        // the three window sizes the sheet is drawn for: two columns, 29 or 21 lines
        for fit in [21, 29] {
            for place in [List, Writing, Files, Settings] {
                assert_eq!(lay_out(&sections(place, true), fit, 2).len(), 1, "{place:?} at {fit} lines");
            }
        }
        assert_eq!(lay_out(&sections(Thread, true), 29, 2).len(), 1);
        let pages = help_pages(Thread, 29, 2);
        assert_eq!(pages[0], PageRef { place: Thread, part: 0, parts: 1 });
        assert_eq!(pages.iter().map(|p| p.place).collect::<Vec<_>>(), vec![Thread, List, Writing, Files, Settings]);
        // short window: the thread's own keys and the list's fill the page, anywhere follows
        let short = lay_out(&sections(Thread, true), 21, 2);
        assert_eq!(short.len(), 2);
        assert_eq!(short[0][1].first(), Some(&Cell::Head(1)));
        assert!(help_lines(Thread, 21, 2) <= 21 && help_lines(List, 29, 2) <= 29);
        // from a place with no page of its own, the list leads
        assert_eq!(help_pages(Anywhere, 29, 2)[0].place, List);
    }

    #[test]
    fn every_key_is_on_the_sheet_once_per_page_set() {
        // each bind belongs to exactly one row of its own place
        for place in PAGED.into_iter().chain([Anywhere, Help]) {
            let rows = fold_rows(BINDS.iter().filter(|b| b.place == place));
            let n: usize = rows.iter().map(|r| r.keys.len()).sum();
            assert_eq!(n, BINDS.iter().filter(|b| b.place == place).count());
            assert!(rows.iter().all(|r| r.keys.len() <= 2));
        }
        // a pair is two keys you can change, side by side in the table
        for (i, b) in BINDS.iter().enumerate() {
            if b.pair.is_some() {
                let next = &BINDS[i + 1];
                assert!(b.single && next.single && next.place == b.place && next.pair.is_none() && next.too == b.too);
            }
        }
    }

    #[test]
    fn every_line_of_help_fits_its_column() {
        for b in BINDS {
            assert!(b.what.chars().count() <= WHAT_MAX, "too long for one line: {}", b.what);
            if let Some(p) = b.pair {
                assert!(p.chars().count() <= WHAT_MAX, "too long for one line: {p}");
            }
        }
    }
}
