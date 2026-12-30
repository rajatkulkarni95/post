//! Interactive Blitz HTML plate surface:
//! - 120fps local character-accurate text drag-selection (single drag, double-click word, triple-click line)
//! - Image selection with tasteful ring & Copy / Save actions
//! - Link hover cursor + subtle URL status pill + click-to-open
//! - Right-click context menu for text, links, and images

use crate::client::{Cmd, PlateImage, PlateLayout};
use crate::ico;
use crate::state::{CachedPlate, Screen, State};
use crate::theme::{Th, icon, mono, sans};
use rune::{Color, Cursor, Drag, El, FileDialogOptions, Phase, PointerEvent, col, el, row, text};

#[derive(Clone, Debug)]
pub struct PlateContextMenu {
    pub x: f32,
    pub y: f32,
    pub msg_id: String,
    pub selected_text: Option<String>,
    pub link: Option<String>,
    pub image: Option<PlateImage>,
}

#[derive(Default, Clone)]
pub struct PlateInteraction {
    pub msg_id: String,
    pub anchor: Option<(usize, usize)>,
    pub focus: Option<(usize, usize)>,
    pub selected_image: Option<usize>,
    pub dragging: bool,
    pub drag_moved: bool,
    pub hover_link: Option<String>,
    pub hover_image: Option<usize>,
    pub hover_text: bool,
    pub context_menu: Option<PlateContextMenu>,
}

impl PlateInteraction {
    pub fn clear(&mut self) {
        self.anchor = None;
        self.focus = None;
        self.selected_image = None;
        self.dragging = false;
        self.drag_moved = false;
        self.context_menu = None;
    }

    pub fn has_text_selection(&self, msg_id: &str) -> bool {
        self.msg_id == msg_id && self.anchor.is_some() && self.focus.is_some() && self.anchor != self.focus
    }

    pub fn has_any_selection(&self, msg_id: &str) -> bool {
        self.msg_id == msg_id && (self.has_text_selection(msg_id) || self.selected_image.is_some())
    }

    pub fn ordered_range(&self) -> Option<((usize, usize), (usize, usize))> {
        let a = self.anchor?;
        let b = self.focus?;
        if a == b {
            return None;
        }
        if a <= b { Some((a, b)) } else { Some((b, a)) }
    }
}

/// Find the closest text line and character boundary for a plate-logical point `(lx, ly)`.
pub fn hit_text_pos(layout: &PlateLayout, lx: f32, ly: f32) -> Option<(usize, usize)> {
    if layout.lines.is_empty() {
        return None;
    }
    let mut best_line = 0usize;
    let mut best_dist = f32::INFINITY;
    for (i, line) in layout.lines.iter().enumerate() {
        let y_dist = if ly < line.y {
            line.y - ly
        } else if ly > line.y + line.h {
            ly - (line.y + line.h)
        } else {
            0.0
        };
        let x0 = line.char_x.first().copied().unwrap_or(line.x);
        let x1 = line.char_x.last().copied().unwrap_or(line.x);
        let x_dist = if lx < x0 {
            x0 - lx
        } else if lx > x1 {
            lx - x1
        } else {
            0.0
        };
        // Weight vertical proximity strongly so lines on the right row always win
        let score = y_dist * 4.0 + x_dist;
        if score < best_dist {
            best_dist = score;
            best_line = i;
        }
    }
    let line = &layout.lines[best_line];
    if line.char_x.is_empty() {
        return Some((best_line, 0));
    }
    let mut best_ci = 0usize;
    let mut best_dx = f32::INFINITY;
    for (ci, &cx) in line.char_x.iter().enumerate() {
        let d = (lx - cx).abs();
        if d < best_dx {
            best_dx = d;
            best_ci = ci;
        }
    }
    Some((best_line, best_ci))
}

pub fn point_over_text(layout: &PlateLayout, lx: f32, ly: f32) -> bool {
    layout.lines.iter().any(|l| {
        let x0 = l.char_x.first().copied().unwrap_or(l.x);
        let x1 = l.char_x.last().copied().unwrap_or(l.x);
        lx >= x0 - 2.0 && lx <= x1 + 2.0 && ly >= l.y - 2.0 && ly <= l.y + l.h + 2.0
    })
}

pub fn word_bounds(text: &str, ci: usize) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return (0, 0);
    }
    let idx = ci.min(chars.len() - 1);
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '-' || c == '\'';
    let target = is_word(chars[idx]);
    let mut start = idx;
    while start > 0 && is_word(chars[start - 1]) == target {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < chars.len() && is_word(chars[end]) == target {
        end += 1;
    }
    (start, end)
}

pub fn hit_link(layout: &PlateLayout, lx: f32, ly: f32) -> Option<String> {
    // Check smallest matching link box first (more specific than outer container links)
    layout
        .links
        .iter()
        .filter(|l| lx >= l.x - 1.0 && lx <= l.x + l.w + 1.0 && ly >= l.y - 1.0 && ly <= l.y + l.h + 1.0)
        .min_by(|a, b| (a.w * a.h).partial_cmp(&(b.w * b.h)).unwrap_or(std::cmp::Ordering::Equal))
        .map(|l| l.href.clone())
}

pub fn hit_image(layout: &PlateLayout, lx: f32, ly: f32) -> Option<usize> {
    layout
        .images
        .iter()
        .enumerate()
        .filter(|(_, img)| lx >= img.x && lx <= img.x + img.w && ly >= img.y && ly <= img.y + img.h)
        .min_by(|(_, a), (_, b)| (a.w * a.h).partial_cmp(&(b.w * b.h)).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(i, _)| i)
}

pub fn selected_text(layout: &PlateLayout, range: ((usize, usize), (usize, usize))) -> String {
    let ((l0, c0), (l1, c1)) = range;
    let mut out = Vec::new();
    for li in l0..=l1.min(layout.lines.len().saturating_sub(1)) {
        let line = &layout.lines[li];
        let chars: Vec<char> = line.text.chars().collect();
        let a = if li == l0 { c0.min(chars.len()) } else { 0 };
        let b = if li == l1 { c1.min(chars.len()) } else { chars.len() };
        if b > a {
            let seg: String = chars[a..b].iter().collect();
            out.push(seg);
        }
    }
    out.join("\n")
}

pub fn selection_rects(layout: &PlateLayout, range: ((usize, usize), (usize, usize))) -> Vec<[f32; 4]> {
    let ((l0, c0), (l1, c1)) = range;
    let mut rects = Vec::new();
    for li in l0..=l1.min(layout.lines.len().saturating_sub(1)) {
        let line = &layout.lines[li];
        if line.char_x.len() < 2 {
            continue;
        }
        let max_c = line.char_x.len() - 1;
        let a = if li == l0 { c0.min(max_c) } else { 0 };
        let b = if li == l1 { c1.min(max_c) } else { max_c };
        if b > a {
            let x0 = line.char_x[a];
            let x1 = line.char_x[b];
            if x1 > x0 + 0.5 {
                rects.push([x0, line.y - 1.0, x1 - x0, line.h + 2.0]);
            }
        }
    }
    rects
}

pub fn suggested_image_filename(img: &PlateImage) -> String {
    let from_url = img
        .src
        .split('?')
        .next()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .unwrap_or("");
    let clean: String = from_url
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    if clean.len() >= 3 && clean.contains('.') {
        return clean;
    }
    if !img.alt.is_empty() {
        let slug: String = img
            .alt
            .chars()
            .take(36)
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
            .collect();
        let slug = slug.trim_matches('-');
        if !slug.is_empty() {
            return format!("{slug}.png");
        }
    }
    "email-image.png".into()
}

pub fn open_url_safe(url: &str) {
    if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

/// Interactive Blitz HTML plate widget used identically in both full Reader and Inbox Peek.
pub fn plate_surface(
    s: &State,
    key_prefix: &str,
    msg_id: &str,
    plate: &CachedPlate,
    draw_w: f32,
    aink: Color,
    th: Th,
) -> El {
    let scale = draw_w / plate.logical_w.max(1.0);
    let inv_scale = 1.0 / scale.max(0.01);
    let draw_h = plate.logical_h * scale;
    let is_this = s.plate_sel.msg_id == msg_id;

    let cursor = if is_this && s.plate_sel.hover_link.is_some() {
        Cursor::Pointer
    } else if is_this && s.plate_sel.hover_text {
        Cursor::Text
    } else {
        Cursor::Default
    };

    let mid_drag = msg_id.to_string();
    let mid_move = msg_id.to_string();
    let mid_ctx = msg_id.to_string();
    let target_w = plate.logical_w.round() as u32;

    let mut container = el()
        .key(format!("{key_prefix}-{msg_id}"))
        .size(draw_w, draw_h)
        .cursor(cursor);

    let mut slice_y = 0.0f32;
    for (px, sh_logical) in &plate.slices {
        let sh = sh_logical * scale;
        container = container.child(el().absolute(0.0, slice_y).size(draw_w, sh).pixels(px));
        slice_y += sh;
    }

    container = container
        .on_pointer_move_local(move |st: &mut State, pt: PointerEvent, _| {
            if st.plate_sel.dragging {
                return;
            }
            let lx = pt.x * inv_scale;
            let ly = pt.y * inv_scale;
            if let Some(p) = st.get_plate(&mid_move, target_w) {
                let link = hit_link(&p.layout, lx, ly);
                let img = hit_image(&p.layout, lx, ly);
                let over_txt = point_over_text(&p.layout, lx, ly);
                if st.plate_sel.msg_id != mid_move {
                    st.plate_sel.hover_link = link;
                    st.plate_sel.hover_image = img;
                    st.plate_sel.hover_text = over_txt;
                    // Only change msg_id on hover if there is no active selection elsewhere
                    if st.plate_sel.anchor.is_none() && st.plate_sel.selected_image.is_none() {
                        st.plate_sel.msg_id = mid_move.clone();
                    }
                } else {
                    st.plate_sel.hover_link = link;
                    st.plate_sel.hover_image = img;
                    st.plate_sel.hover_text = over_txt;
                }
            }
        })
        .on_drag(move |st: &mut State, drag: &mut Drag, _| {
            let lx = drag.x * inv_scale;
            let ly = drag.y * inv_scale;
            let Some(layout) = st.get_plate(&mid_drag, target_w).map(|p| p.layout.clone()) else {
                return;
            };
            match drag.phase {
                Phase::Down => {
                    st.plate_sel.context_menu = None;
                    st.plate_sel.msg_id = mid_drag.clone();
                    st.plate_sel.dragging = true;
                    st.plate_sel.drag_moved = false;
                    st.plate_sel.selected_image = None;
                    if drag.clicks >= 3 {
                        if let Some((li, _)) = hit_text_pos(&layout, lx, ly) {
                            let len = layout.lines[li].text.chars().count();
                            st.plate_sel.anchor = Some((li, 0));
                            st.plate_sel.focus = Some((li, len));
                            st.plate_sel.drag_moved = true;
                        }
                    } else if drag.clicks == 2 {
                        if let Some((li, ci)) = hit_text_pos(&layout, lx, ly) {
                            let (a, b) = word_bounds(&layout.lines[li].text, ci);
                            st.plate_sel.anchor = Some((li, a));
                            st.plate_sel.focus = Some((li, b));
                            st.plate_sel.drag_moved = true;
                        }
                    } else {
                        let pos = hit_text_pos(&layout, lx, ly);
                        st.plate_sel.anchor = pos;
                        st.plate_sel.focus = pos;
                    }
                }
                Phase::Move => {
                    if drag.dx.abs() + drag.dy.abs() > 4.0 {
                        st.plate_sel.drag_moved = true;
                    }
                    if st.plate_sel.drag_moved && drag.clicks == 1 {
                        if let Some(pos) = hit_text_pos(&layout, lx, ly) {
                            st.plate_sel.focus = Some(pos);
                        }
                    }
                }
                Phase::Up => {
                    st.plate_sel.dragging = false;
                    if !st.plate_sel.drag_moved && drag.clicks == 1 {
                        // Clean single click: clear empty caret, handle link or image selection
                        st.plate_sel.anchor = None;
                        st.plate_sel.focus = None;
                        if let Some(href) = hit_link(&layout, lx, ly) {
                            open_url_safe(&href);
                            let short = href.chars().take(48).collect::<String>();
                            st.show_toast(format!("Opened {short}"), 2.0);
                        } else if let Some(img_idx) = hit_image(&layout, lx, ly) {
                            st.plate_sel.selected_image = Some(img_idx);
                        }
                    }
                }
            }
        })
        .on_secondary_press_local(move |st: &mut State, pt: PointerEvent, _| {
            let lx = pt.x * inv_scale;
            let ly = pt.y * inv_scale;
            let Some(layout) = st.get_plate(&mid_ctx, target_w).map(|p| p.layout.clone()) else {
                return;
            };
            let sel_txt = if st.plate_sel.msg_id == mid_ctx {
                st.plate_sel
                    .ordered_range()
                    .map(|r| selected_text(&layout, r))
                    .filter(|t| !t.trim().is_empty())
            } else {
                None
            };
            let link = hit_link(&layout, lx, ly);
            let image = hit_image(&layout, lx, ly).and_then(|i| {
                st.plate_sel.msg_id = mid_ctx.clone();
                st.plate_sel.selected_image = Some(i);
                layout.images.get(i).cloned()
            });
            st.plate_sel.context_menu = Some(PlateContextMenu {
                x: pt.window_x,
                y: pt.window_y,
                msg_id: mid_ctx.clone(),
                selected_text: sel_txt,
                link,
                image,
            });
        });

    // 1. Subtle hover outline on images so users immediately discover they can select/right-click images
    if is_this {
        if let Some(hi) = s.plate_sel.hover_image {
            if s.plate_sel.selected_image != Some(hi) {
                if let Some(img) = plate.layout.images.get(hi) {
                    container = container.child(
                        el()
                            .absolute(img.x * scale, img.y * scale)
                            .size((img.w * scale).max(8.0), (img.h * scale).max(8.0))
                            .radius(4.0)
                            .border(1.0, aink.alpha(0.35)),
                    );
                }
            }
        }
    }

    // 2. Character-accurate text selection highlight rectangles + floating Copy / Quote action pill
    if is_this {
        if let Some(range) = s.plate_sel.ordered_range() {
            let rects = selection_rects(&plate.layout, range);
            let mut top_rect: Option<[f32; 4]> = None;
            for r in &rects {
                if top_rect.is_none() {
                    top_rect = Some(*r);
                }
                container = container.child(
                    el()
                        .absolute(r[0] * scale, r[1] * scale)
                        .size(r[2] * scale, r[3] * scale)
                        .radius(2.5)
                        .fill(aink.alpha(0.24)),
                );
            }
            if !s.plate_sel.dragging {
                if let Some(tr) = top_rect {
                    let copied_txt = selected_text(&plate.layout, range);
                    if !copied_txt.trim().is_empty() {
                        let px = (tr[0] * scale).clamp(4.0, (draw_w - 152.0).max(4.0));
                        let py = (tr[1] * scale - 34.0).max(4.0);
                        let t_copy = copied_txt.clone();
                        let t_quote = copied_txt;
                        container = container.child(
                            row()
                                .absolute(px, py)
                                .h(28.0)
                                .px(4.0)
                                .gap(2.0)
                                .radius(8.0)
                                .items_center()
                                .fill(th.ink)
                                .shadow(3.0, 12.0, th.shadow.alpha(0.30))
                                .child(
                                    row()
                                        .h(22.0)
                                        .px(8.0)
                                        .gap(5.0)
                                        .radius(6.0)
                                        .items_center()
                                        .hover_fill(th.sheet.alpha(0.14))
                                        .on_press_tx(move |st: &mut State, tx| {
                                            tx.copy(t_copy.clone());
                                            st.show_toast("Copied text", 1.5);
                                        })
                                        .child(icon(ico!("copy"), 12.0, th.sheet))
                                        .child(text("Copy").font(sans(11.5, 500.0, 14.0)).color(th.sheet)),
                                )
                                .child(el().w(1.0).h(12.0).fill(th.sheet.alpha(0.22)))
                                .child(
                                    row()
                                        .h(22.0)
                                        .px(8.0)
                                        .gap(5.0)
                                        .radius(6.0)
                                        .items_center()
                                        .hover_fill(th.sheet.alpha(0.14))
                                        .on_press_tx(move |st: &mut State, tx| {
                                            st.quote_into_reply(&t_quote, tx);
                                        })
                                        .child(icon(ico!("quotes"), 12.0, th.sheet))
                                        .child(text("Quote").font(sans(11.5, 500.0, 14.0)).color(th.sheet)),
                                ),
                        );
                    }
                }
            }
        }
    }

    // 3. Selected image ring + tasteful Copy / Save floating pill
    if is_this {
        if let Some(si) = s.plate_sel.selected_image {
            if let Some(img) = plate.layout.images.get(si).cloned() {
                let ix = img.x * scale;
                let iy = img.y * scale;
                let iw = (img.w * scale).max(16.0);
                let ih = (img.h * scale).max(16.0);
                let src_copy = img.src.clone();
                let src_save = img.src.clone();
                let save_name = suggested_image_filename(&img);
                let pill_x = (ix + iw - 126.0).clamp(4.0, (draw_w - 130.0).max(4.0));
                let pill_y = if iy >= 34.0 { iy - 32.0 } else { iy + 6.0 };

                container = container
                    .child(
                        el()
                            .absolute(ix, iy)
                            .size(iw, ih)
                            .radius(4.0)
                            .fill(aink.alpha(0.06))
                            .border(2.0, aink.alpha(0.88)),
                    )
                    .child(
                        row()
                            .absolute(pill_x, pill_y)
                            .h(28.0)
                            .px(4.0)
                            .gap(2.0)
                            .radius(8.0)
                            .items_center()
                            .fill(th.ink)
                            .shadow(3.0, 12.0, th.shadow.alpha(0.32))
                            .child(
                                row()
                                    .h(22.0)
                                    .px(8.0)
                                    .gap(5.0)
                                    .radius(6.0)
                                    .items_center()
                                    .hover_fill(th.sheet.alpha(0.14))
                                    .on_press(move |st: &mut State| {
                                        if let Some(c) = &st.client {
                                            c.send(Cmd::CopyImageAsset { url: src_copy.clone() });
                                        }
                                    })
                                    .child(icon(ico!("copy"), 12.0, th.sheet))
                                    .child(text("Copy").font(sans(11.5, 500.0, 14.0)).color(th.sheet)),
                            )
                            .child(el().w(1.0).h(12.0).fill(th.sheet.alpha(0.22)))
                            .child(
                                row()
                                    .h(22.0)
                                    .px(8.0)
                                    .gap(5.0)
                                    .radius(6.0)
                                    .items_center()
                                    .hover_fill(th.sheet.alpha(0.14))
                                    .on_press_tx(move |_st: &mut State, tx| {
                                        let url = src_save.clone();
                                        let opts = FileDialogOptions {
                                            title: "Save image".into(),
                                            file_name: Some(save_name.clone()),
                                            ..Default::default()
                                        };
                                        tx.save_file(opts, move |st: &mut State, res, _| {
                                            if let Ok(Some(dest)) = res {
                                                if let Some(c) = &st.client {
                                                    c.send(Cmd::SaveImageAsset {
                                                        url: url.clone(),
                                                        dest,
                                                    });
                                                }
                                            }
                                        });
                                    })
                                    .child(icon(ico!("download"), 12.0, th.sheet))
                                    .child(text("Save").font(sans(11.5, 500.0, 14.0)).color(th.sheet)),
                            ),
                    );
            }
        }
    }

    container
}

/// Quiet frosted URL status hint shown at the bottom-left when hovering a link inside an HTML plate.
pub fn hover_link_pill(s: &State, th: Th) -> Option<El> {
    let (url, claims) = match (&s.plate_sel.hover_link, &s.prose_hover) {
        (Some(u), _) => (u.as_str(), None),
        (None, Some((u, c))) => (u.as_str(), c.as_deref()),
        _ => return None,
    };
    if s.screen == Screen::Compose || s.screen == Screen::Settings {
        return None;
    }
    let clean = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.strip_prefix("mailto:"))
        .unwrap_or(url);
    // The host is what tells you where a link goes; it is set darker than the rest.
    let host_len = clean.find(['/', '?', '#']).unwrap_or(clean.len());
    let mut pill = row()
        .absolute(s.rail_width() + 18.0, (s.win_h - 38.0).max(20.0))
        .h(24.0)
        .px(10.0)
        .gap(6.0)
        .radius(7.0)
        .items_center()
        .fill(th.sheet.alpha(0.95))
        .border(1.0, th.edge)
        .shadow(2.0, 8.0, th.shadow.alpha(0.18));
    if let Some(said) = claims {
        pill = pill.child(
            text(format!("says {said}, goes to"))
                .font(crate::theme::serif_i(12.5, 400.0, 16.0))
                .color(th.ink2)
                .nowrap(),
        );
    } else {
        pill = pill.child(icon(ico!("link"), 12.0, th.ink3));
    }
    Some(
        pill.child(
            rune::rich(clean.to_string(), vec![rune::Span::new(0, host_len).weight(600.0).color(th.ink)])
                .font(crate::theme::sans(12.0, 400.0, 16.0))
                .color(th.ink3)
                .max_w(560.0)
                .truncate_middle(),
        ),
    )
}

/// Right-click context menu overlay for HTML plates (text, links, images, select all).
pub fn plate_context_menu_overlay(s: &State, th: Th) -> Option<El> {
    let menu = s.plate_sel.context_menu.as_ref()?.clone();
    let mw = 216.0;
    let mx = menu.x.clamp(12.0, (s.win_w - mw - 12.0).max(12.0));
    let my = menu.y.clamp(12.0, (s.win_h - 240.0).max(12.0));

    let item = |svg: &str, label: &'static str, shortcut: &'static str| {
        let mut r = row()
            .h(30.0)
            .px(10.0)
            .gap(9.0)
            .radius(7.0)
            .items_center()
            .hover_fill(th.wash)
            .child(icon(svg, 14.0, th.ink2))
            .child(text(label).font(sans(12.5, 450.0, 16.0)).color(th.ink).grow(1.0));
        if !shortcut.is_empty() {
            r = r.child(text(crate::keys::show_key(shortcut)).font(mono(10.5, 400.0, 14.0)).color(th.ink3));
        }
        r
    };

    let mut card = col()
        .absolute(mx, my)
        .w(mw)
        .padding(5.0)
        .gap(1.0)
        .radius(11.0)
        .fill(th.sheet)
        .border(1.0, th.edge)
        .shadow(6.0, 24.0, th.shadow.alpha(if th.dark { 0.55 } else { 0.16 }));

    let mut has_above = false;

    if let Some(txt) = menu.selected_text {
        let t1 = txt.clone();
        let t2 = txt;
        card = card
            .child(item(ico!("copy"), "Copy text", "Ctrl C").on_press_tx(move |st: &mut State, tx| {
                tx.copy(t1.clone());
                st.plate_sel.context_menu = None;
                st.show_toast("Copied text", 1.5);
            }))
            .child(item(ico!("quotes"), "Quote in reply", "").on_press_tx(move |st: &mut State, tx| {
                st.plate_sel.context_menu = None;
                st.quote_into_reply(&t2, tx);
            }));
        has_above = true;
    }

    if let Some(href) = menu.link {
        if has_above {
            card = card.child(el().mx(6.0).my(3.0).h(1.0).fill(th.line));
        }
        let h1 = href.clone();
        let h2 = href;
        card = card
            .child(item(ico!("link"), "Open link", "").on_press(move |st: &mut State| {
                open_url_safe(&h1);
                st.plate_sel.context_menu = None;
                st.show_toast("Opened link", 1.6);
            }))
            .child(item(ico!("copy"), "Copy link", "").on_press_tx(move |st: &mut State, tx| {
                tx.copy(h2.clone());
                st.plate_sel.context_menu = None;
                st.show_toast("Copied link", 1.5);
            }));
        has_above = true;
    }

    if let Some(img) = menu.image {
        if has_above {
            card = card.child(el().mx(6.0).my(3.0).h(1.0).fill(th.line));
        }
        let src_copy = img.src.clone();
        let src_save = img.src.clone();
        let src_url = img.src.clone();
        let fname = suggested_image_filename(&img);
        card = card
            .child(item(ico!("image"), "Copy image", "").on_press(move |st: &mut State| {
                st.plate_sel.context_menu = None;
                if let Some(c) = &st.client {
                    c.send(Cmd::CopyImageAsset { url: src_copy.clone() });
                }
            }))
            .child(item(ico!("download"), "Save image…", "").on_press_tx(move |st: &mut State, tx| {
                st.plate_sel.context_menu = None;
                let url = src_save.clone();
                let opts = FileDialogOptions {
                    title: "Save image".into(),
                    file_name: Some(fname.clone()),
                    ..Default::default()
                };
                tx.save_file(opts, move |st: &mut State, res, _| {
                    if let Ok(Some(dest)) = res {
                        if let Some(c) = &st.client {
                            c.send(Cmd::SaveImageAsset {
                                url: url.clone(),
                                dest,
                            });
                        }
                    }
                });
            }))
            .child(item(ico!("link"), "Copy image URL", "").on_press_tx(move |st: &mut State, tx| {
                tx.copy(src_url.clone());
                st.plate_sel.context_menu = None;
                st.show_toast("Copied image URL", 1.5);
            }));
        has_above = true;
    }

    if has_above {
        card = card.child(el().mx(6.0).my(3.0).h(1.0).fill(th.line));
    }

    let mid_all = menu.msg_id;
    card = card.child(item(ico!("file-text"), "Select all text", "Ctrl A").on_press(move |st: &mut State| {
        st.plate_sel.context_menu = None;
        st.select_all_plate_text(&mid_all);
    }));

    Some(
        el()
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .on_press(|st: &mut State| st.plate_sel.context_menu = None)
            .child(card),
    )
}
