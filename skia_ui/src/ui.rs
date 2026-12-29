use crate::theme::{draw_icon, palette, FontKind, Fonts, Icon};
use skia_safe::{BlurStyle, Canvas, Color, MaskFilter, Paint, PaintStyle, Point, RRect, Rect};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::time::Instant;

pub fn ease_out_cubic(t: f32) -> f32 {
    let q = 1.0 - t.clamp(0.0, 1.0);
    1.0 - q * q * q
}

pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let k = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * k).round().clamp(0.0, 255.0) as u8
    };
    Color::from_argb(
        mix(a.a(), b.a()),
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
    )
}

pub fn exp_lerp(current: f32, target: f32, speed: f32, dt: f32) -> f32 {
    let factor = 1.0 - (-speed * dt).exp();
    current + (target - current) * factor
}

pub fn hash_id(label: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    label.hash(&mut h);
    h.finish()
}

pub fn hash_id2(a: &str, b: usize) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    a.hash(&mut h);
    b.hash(&mut h);
    h.finish()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorHint {
    Default,
    Pointer,
    Text,
}

#[derive(Clone, Debug)]
pub enum KeyEvent {
    Backspace,
    Delete,
    Enter,
    Escape,
    Tab,
    Left,
    Right,
    Home,
    End,
    Copy,
    Paste(String),
    Cut,
    SelectAll,
    Text(String),
}

#[derive(Clone, Debug)]
pub struct OpenDropdown {
    pub id: u64,
    pub anchor: Rect,
    pub options: Vec<(String, String)>, // (value, label)
    pub colors: Vec<Option<Color>>,
    pub selected: String,
    pub scroll: f32,
    pub scroll_target: f32,
    pub opened_at: Instant,
    pub last_popup_rect: Option<Rect>,
}

#[derive(Clone, Debug)]
pub struct OpenContextMenu {
    pub id: u64,
    pub pos: Point,
    pub items: Vec<(String, String)>, // (action_key, label)
    pub opened_at: Instant,
    pub last_popup_rect: Option<Rect>,
}

pub struct InputState {
    pub mouse_pos: Point,
    pub mouse_down: bool,
    pub mouse_clicked: bool,
    pub mouse_right_clicked: bool,
    pub scroll_delta_y: f32,
    pub shift_held: bool,
    pub ctrl_held: bool,
    pub keys: Vec<KeyEvent>,
    pub focused_input: Option<u64>,
    pub caret_char_idx: usize,
    pub select_all: bool,
    pub scroll_offsets: HashMap<u64, f32>,
    pub scroll_targets: HashMap<u64, f32>,
    pub scroll_areas: Vec<(u64, Rect, f32)>, // (id, rect, max_scroll)
    pub hover_t: HashMap<u64, f32>,
    pub frame_now: Instant,
    pub dt: f32,
    pub needs_anim_frame: bool,
    pub open_dropdown: Option<OpenDropdown>,
    pub dropdown_result: Option<(u64, String)>,
    pub open_menu: Option<OpenContextMenu>,
    pub menu_result: Option<(u64, String)>,
    pub active_slider: Option<u64>,
    pub cursor_hint: CursorHint,
    pub tooltip: Option<String>,
    pub pending_copy: Option<String>,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            mouse_pos: Point::new(-1000.0, -1000.0),
            mouse_down: false,
            mouse_clicked: false,
            mouse_right_clicked: false,
            scroll_delta_y: 0.0,
            shift_held: false,
            ctrl_held: false,
            keys: Vec::new(),
            focused_input: None,
            caret_char_idx: 0,
            select_all: false,
            scroll_offsets: HashMap::new(),
            scroll_targets: HashMap::new(),
            scroll_areas: Vec::new(),
            hover_t: HashMap::new(),
            frame_now: Instant::now(),
            dt: 1.0 / 60.0,
            needs_anim_frame: false,
            open_dropdown: None,
            dropdown_result: None,
            open_menu: None,
            menu_result: None,
            active_slider: None,
            cursor_hint: CursorHint::Default,
            tooltip: None,
            pending_copy: None,
        }
    }
}

impl InputState {
    pub fn begin_frame(&mut self) {
        self.cursor_hint = CursorHint::Default;
        self.tooltip = None;
        self.scroll_areas.clear();
        self.needs_anim_frame = false;
    }

    pub fn animate_hover(&mut self, id: u64, hovered: bool) -> f32 {
        let target = if hovered { 1.0 } else { 0.0 };
        let cur = *self.hover_t.entry(id).or_insert(target);
        if (cur - target).abs() < 0.01 {
            if hovered {
                self.hover_t.insert(id, 1.0);
                1.0
            } else {
                self.hover_t.remove(&id);
                0.0
            }
        } else {
            let next = exp_lerp(cur, target, 18.0, self.dt);
            let done = (next - target).abs() < 0.01;
            if done {
                if hovered {
                    self.hover_t.insert(id, 1.0);
                    1.0
                } else {
                    self.hover_t.remove(&id);
                    0.0
                }
            } else {
                self.hover_t.insert(id, next);
                self.needs_anim_frame = true;
                next
            }
        }
    }

    pub fn end_frame(&mut self) {
        // Apply vertical wheel scrolling smoothly toward inertial scroll target
        if self.scroll_delta_y.abs() > 0.01 {
            // Check dropdown overlay first
            let mut consumed = false;
            if let Some(dd) = self.open_dropdown.as_mut() {
                let row_h = 30.0;
                let max_h = 300.0_f32.min(dd.options.len() as f32 * row_h + 8.0);
                let pop_rect = dd
                    .last_popup_rect
                    .unwrap_or_else(|| dropdown_popup_rect(dd.anchor, max_h));
                if contains(pop_rect, self.mouse_pos) {
                    let max_scroll = (dd.options.len() as f32 * row_h + 8.0 - max_h).max(0.0);
                    dd.scroll_target = (dd.scroll_target - self.scroll_delta_y).clamp(0.0, max_scroll);
                    self.needs_anim_frame = true;
                    consumed = true;
                }
            }
            if !consumed {
                for &(id, rect, max_scroll) in self.scroll_areas.iter().rev() {
                    if contains(rect, self.mouse_pos) && max_scroll > 0.0 {
                        let base = *self.scroll_targets.get(&id).unwrap_or_else(|| {
                            self.scroll_offsets.get(&id).unwrap_or(&0.0)
                        });
                        let next = (base - self.scroll_delta_y).clamp(0.0, max_scroll);
                        self.scroll_targets.insert(id, next);
                        self.needs_anim_frame = true;
                        break;
                    }
                }
            }
        }
        self.mouse_clicked = false;
        self.mouse_right_clicked = false;
        self.scroll_delta_y = 0.0;
        self.keys.clear();
        if !self.mouse_down {
            self.active_slider = None;
        }
    }

    pub fn consume_click(&mut self) {
        self.mouse_clicked = false;
    }

    pub fn overlay_blocks(&self, p: Point) -> bool {
        if let Some(dd) = &self.open_dropdown {
            let max_h = 300.0_f32.min(dd.options.len() as f32 * 30.0 + 8.0);
            let r = dd
                .last_popup_rect
                .unwrap_or_else(|| dropdown_popup_rect(dd.anchor, max_h));
            if contains(r, p) {
                return true;
            }
        }
        if let Some(m) = &self.open_menu {
            let h = m.items.len() as f32 * 30.0 + 8.0;
            let r = m
                .last_popup_rect
                .unwrap_or_else(|| Rect::from_xywh(m.pos.x, m.pos.y, 196.0, h));
            if contains(r, p) {
                return true;
            }
        }
        false
    }

    pub fn hovered(&self, rect: Rect) -> bool {
        contains(rect, self.mouse_pos) && !self.overlay_blocks(self.mouse_pos)
    }

    pub fn clicked(&mut self, rect: Rect) -> bool {
        if self.mouse_clicked && self.hovered(rect) {
            self.mouse_clicked = false;
            true
        } else {
            false
        }
    }

    pub fn right_clicked(&mut self, rect: Rect) -> bool {
        if self.mouse_right_clicked && self.hovered(rect) {
            self.mouse_right_clicked = false;
            true
        } else {
            false
        }
    }

    pub fn register_scroll(&mut self, id: u64, rect: Rect, content_h: f32) -> f32 {
        let max_scroll = (content_h - rect.height()).max(0.0);
        let cur = *self.scroll_offsets.entry(id).or_insert(0.0);
        let target = (*self.scroll_targets.entry(id).or_insert(cur)).clamp(0.0, max_scroll);
        self.scroll_targets.insert(id, target);
        let clamped_cur = cur.clamp(0.0, max_scroll);
        let val = if (target - clamped_cur).abs() > 0.35 {
            let next = exp_lerp(clamped_cur, target, 18.0, self.dt);
            if (target - next).abs() <= 0.35 {
                target
            } else {
                self.needs_anim_frame = true;
                next
            }
        } else {
            target
        };
        self.scroll_offsets.insert(id, val);
        self.scroll_areas.push((id, rect, max_scroll));
        val
    }
}

pub fn contains(r: Rect, p: Point) -> bool {
    p.x >= r.left && p.x <= r.right && p.y >= r.top && p.y <= r.bottom
}

pub fn fill_rect(c: &Canvas, rect: Rect, color: Color) {
    let mut p = Paint::default();
    p.set_anti_alias(false);
    p.set_color(color);
    c.draw_rect(rect, &p);
}

pub fn fill_rrect(c: &Canvas, rect: Rect, radius: f32, color: Color) {
    let mut p = Paint::default();
    p.set_anti_alias(true);
    p.set_color(color);
    c.draw_rrect(RRect::new_rect_xy(rect, radius, radius), &p);
}

pub fn stroke_rrect(c: &Canvas, rect: Rect, radius: f32, color: Color, width: f32) {
    let mut p = Paint::default();
    p.set_anti_alias(true);
    p.set_style(PaintStyle::Stroke);
    p.set_stroke_width(width);
    p.set_color(color);
    let r = rect.with_inset((width * 0.5, width * 0.5));
    c.draw_rrect(RRect::new_rect_xy(r, radius, radius), &p);
}

pub fn soft_shadow(c: &Canvas, rect: Rect, radius: f32, blur: f32, offset_y: f32, alpha: u8) {
    let mut p = Paint::default();
    p.set_anti_alias(true);
    p.set_color(Color::from_argb(alpha, 0, 0, 0));
    if let Some(mf) = MaskFilter::blur(BlurStyle::Normal, blur, false) {
        p.set_mask_filter(mf);
    }
    c.draw_rrect(
        RRect::new_rect_xy(rect.with_offset((0.0, offset_y)), radius, radius),
        &p,
    );
}

pub fn panel(c: &Canvas, rect: Rect, radius: f32, fill: Color, border: Color) {
    fill_rrect(c, rect, radius, fill);
    stroke_rrect(c, rect, radius, border, 1.0);
}

/// Elevated card surface with soft top specular edge for instrument-grade dark-mode depth.
pub fn card(c: &Canvas, rect: Rect, radius: f32, fill: Color, border: Color) {
    soft_shadow(c, rect, radius, 8.0, 2.0, 56);
    fill_rrect(c, rect, radius, fill);
    stroke_rrect(c, rect, radius, border, 1.0);
    hline(
        c,
        rect.left + radius,
        rect.right - radius,
        rect.top + 1.0,
        palette::HIGHLIGHT_TOP,
    );
}

pub fn hline(c: &Canvas, x0: f32, x1: f32, y: f32, color: Color) {
    let mut p = Paint::default();
    p.set_anti_alias(false);
    p.set_color(color);
    p.set_stroke_width(1.0);
    c.draw_line(Point::new(x0, y.round() + 0.5), Point::new(x1, y.round() + 0.5), &p);
}

pub fn draw_text(
    c: &Canvas,
    fonts: &Fonts,
    text: &str,
    x: f32,
    top: f32,
    height: f32,
    kind: FontKind,
    size: f32,
    color: Color,
) {
    let mut p = Paint::default();
    p.set_anti_alias(true);
    p.set_color(color);
    let f = fonts.font(kind, size);
    let by = fonts.center_baseline(kind, size, top, height);
    c.draw_str(text, Point::new(x, by), &f, &p);
}

pub fn draw_text_right(
    c: &Canvas,
    fonts: &Fonts,
    text: &str,
    right: f32,
    top: f32,
    height: f32,
    kind: FontKind,
    size: f32,
    color: Color,
) {
    let w = fonts.measure(kind, size, text);
    draw_text(c, fonts, text, right - w, top, height, kind, size, color);
}

pub fn draw_text_trunc(
    c: &Canvas,
    fonts: &Fonts,
    text: &str,
    x: f32,
    top: f32,
    height: f32,
    max_w: f32,
    kind: FontKind,
    size: f32,
    color: Color,
) {
    let t = fonts.truncate(kind, size, text, max_w);
    draw_text(c, fonts, &t, x, top, height, kind, size, color);
}

pub fn draw_text_right_trunc(
    c: &Canvas,
    fonts: &Fonts,
    text: &str,
    right: f32,
    top: f32,
    height: f32,
    max_w: f32,
    kind: FontKind,
    size: f32,
    color: Color,
) {
    let t = fonts.truncate(kind, size, text, max_w);
    draw_text_right(c, fonts, &t, right, top, height, kind, size, color);
}

pub fn draw_scrollbar(c: &Canvas, track: Rect, scroll: f32, content_h: f32) {
    if content_h <= track.height() + 1.0 {
        return;
    }
    let ratio = (track.height() / content_h).clamp(0.08, 1.0);
    let thumb_h = (track.height() * ratio).max(24.0);
    let max_scroll = (content_h - track.height()).max(1.0);
    let t = (scroll / max_scroll).clamp(0.0, 1.0);
    let ty = track.top + t * (track.height() - thumb_h);
    let thumb = Rect::from_xywh(track.right - 5.0, ty + 2.0, 3.0, (thumb_h - 4.0).max(16.0));
    fill_rrect(c, thumb, 1.5, palette::HAIRLINE_STRONG);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtnStyle {
    Default,
    Active,
    Accent,
    Danger,
    Gold,
    Ghost,
    NavActive,
    NavInactive,
    SegActive,
    SegInactive,
}

pub fn button_width(fonts: &Fonts, icon: Option<Icon>, text: &str, min_w: f32) -> f32 {
    let mut w = 24.0;
    if icon.is_some() {
        w += if text.is_empty() { 0.0 } else { 20.0 };
    }
    if !text.is_empty() {
        w += fonts.measure(FontKind::Ui, 13.0, text);
    }
    w.max(min_w)
}

pub fn draw_button(
    c: &Canvas,
    fonts: &Fonts,
    inp: &mut InputState,
    rect: Rect,
    icon: Option<Icon>,
    text: &str,
    style: BtnStyle,
    enabled: bool,
) -> bool {
    let hov = enabled && inp.hovered(rect);
    if hov {
        inp.cursor_hint = CursorHint::Pointer;
    }
    let btn_key = {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut h);
        (rect.left.round() as i32).hash(&mut h);
        (rect.top.round() as i32).hash(&mut h);
        (rect.width().round() as i32).hash(&mut h);
        h.finish()
    };
    let ht = if enabled { inp.animate_hover(btn_key, hov) } else { 0.0 };
    let (bg, border, fg, icon_fg, radius, kind) = match style {
        BtnStyle::Default => (
            lerp_color(palette::BG_CARD, palette::BG_HOVER, ht),
            lerp_color(palette::HAIRLINE_STRONG, Color::from_argb(102, 255, 255, 255), ht),
            if enabled { palette::TEXT_PRIMARY } else { palette::TEXT_MUTED },
            if enabled { lerp_color(palette::TEXT_SECONDARY, palette::TEXT_PRIMARY, ht) } else { palette::TEXT_MUTED },
            10.0,
            FontKind::Semi,
        ),
        BtnStyle::Active => (
            palette::BG_SELECTED,
            palette::HAIRLINE_STRONG,
            palette::TEXT_PRIMARY,
            palette::TEXT_PRIMARY,
            10.0,
            FontKind::Semi,
        ),
        BtnStyle::Accent => (
            lerp_color(Color::WHITE, Color::from_rgb(232, 234, 236), ht),
            lerp_color(Color::WHITE, Color::from_rgb(232, 234, 236), ht),
            palette::BG_DEEP,
            palette::BG_DEEP,
            10.0,
            FontKind::Semi,
        ),
        BtnStyle::Danger => (
            lerp_color(palette::NEGATIVE_BG, Color::from_rgb(60, 29, 32), ht),
            palette::NEGATIVE_BORDER,
            palette::NEGATIVE_TEXT,
            palette::NEGATIVE_TEXT,
            10.0,
            FontKind::Semi,
        ),
        BtnStyle::Gold => (
            palette::FAV_BG,
            palette::FAV_BORDER,
            palette::FAV_GOLD,
            palette::FAV_GOLD,
            10.0,
            FontKind::Ui,
        ),
        BtnStyle::Ghost => (
            lerp_color(Color::TRANSPARENT, palette::BG_HOVER, ht),
            Color::TRANSPARENT,
            lerp_color(palette::TEXT_MUTED, palette::TEXT_PRIMARY, ht),
            lerp_color(palette::TEXT_MUTED, palette::TEXT_PRIMARY, ht),
            8.0,
            FontKind::Ui,
        ),
        BtnStyle::NavActive => (
            // Sliding pill & accent underline are animated inside draw_top_nav.
            Color::TRANSPARENT,
            Color::TRANSPARENT,
            palette::TEXT_PRIMARY,
            palette::TEXT_PRIMARY,
            8.0,
            FontKind::Semi,
        ),
        BtnStyle::NavInactive => (
            lerp_color(Color::TRANSPARENT, palette::BG_CARD, ht),
            Color::TRANSPARENT,
            lerp_color(palette::TEXT_SECONDARY, palette::TEXT_PRIMARY, ht),
            lerp_color(palette::TEXT_SECONDARY, palette::TEXT_PRIMARY, ht),
            8.0,
            FontKind::Ui,
        ),
        BtnStyle::SegActive => (
            Color::WHITE,
            Color::WHITE,
            palette::BG_DEEP,
            palette::BG_DEEP,
            6.0,
            FontKind::Semi,
        ),
        BtnStyle::SegInactive => (
            lerp_color(Color::TRANSPARENT, palette::BG_CARD, ht),
            Color::TRANSPARENT,
            lerp_color(palette::TEXT_SECONDARY, palette::TEXT_PRIMARY, ht),
            lerp_color(palette::TEXT_SECONDARY, palette::TEXT_PRIMARY, ht),
            6.0,
            FontKind::Ui,
        ),
    };

    if bg.a() > 0 {
        fill_rrect(c, rect, radius, bg);
    }
    if border.a() > 0 {
        stroke_rrect(c, rect, radius, border, 1.0);
    }
    if matches!(
        style,
        BtnStyle::Default | BtnStyle::Active | BtnStyle::Accent | BtnStyle::SegActive
    ) {
        let inset = radius.max(4.0);
        if rect.width() > inset * 2.0 {
            hline(
                c,
                rect.left + inset,
                rect.right - inset,
                rect.top + 1.0,
                if matches!(style, BtnStyle::Accent) {
                    Color::from_argb(56, 255, 255, 255)
                } else {
                    palette::HIGHLIGHT_BTN
                },
            );
        }
    }

    let text_w = if text.is_empty() {
        0.0
    } else {
        fonts.measure(kind, 13.0, text)
    };
    let icon_sz = 14.0;
    let gap = if icon.is_some() && !text.is_empty() { 6.0 } else { 0.0 };
    let total = (if icon.is_some() { icon_sz } else { 0.0 }) + gap + text_w;
    let mut x = rect.left + (rect.width() - total) * 0.5;
    if let Some(ic) = icon {
        draw_icon(c, ic, x + icon_sz * 0.5, rect.center_y(), icon_sz, icon_fg);
        x += icon_sz + gap;
    }
    if !text.is_empty() {
        let fsize = if matches!(style, BtnStyle::SegActive | BtnStyle::SegInactive) {
            12.0
        } else {
            13.0
        };
        let draw_w = fonts.measure(kind, fsize, text);
        let tx = if icon.is_none() {
            rect.left + (rect.width() - draw_w) * 0.5
        } else {
            x
        };
        draw_text(c, fonts, text, tx, rect.top, rect.height(), kind, fsize, fg);
    }
    enabled && inp.clicked(rect)
}

/// Returns `(changed, submitted)`.
pub fn draw_text_input(
    c: &Canvas,
    fonts: &Fonts,
    inp: &mut InputState,
    id: u64,
    rect: Rect,
    value: &mut String,
    hint: &str,
    icon: Option<Icon>,
    mono: bool,
    borderless: bool,
    align_right: bool,
) -> (bool, bool) {
    let show_clear = !borderless && icon == Some(Icon::Search) && !value.is_empty();
    let clear_rect = Rect::from_xywh(rect.right - 24.0, rect.center_y() - 10.0, 20.0, 20.0);
    let mut changed = false;
    let mut submitted = false;
    if show_clear && inp.clicked(clear_rect) {
        value.clear();
        inp.caret_char_idx = 0;
        inp.select_all = false;
        changed = true;
    }

    let hov = inp.hovered(rect);
    if hov {
        inp.cursor_hint = CursorHint::Text;
    }
    if inp.clicked(rect) {
        let was_focused = inp.focused_input == Some(id);
        inp.focused_input = Some(id);
        inp.open_dropdown = None;
        inp.open_menu = None;
        if !was_focused {
            inp.caret_char_idx = value.chars().count();
            inp.select_all = true;
        } else {
            inp.select_all = false;
            inp.caret_char_idx = value.chars().count();
        }
    }

    let focused = inp.focused_input == Some(id);
    if !borderless {
        fill_rrect(c, rect, 8.0, palette::BG_INNER);
        stroke_rrect(
            c,
            rect,
            8.0,
            if focused {
                palette::ACCENT_BORDER
            } else if hov {
                palette::HAIRLINE_STRONG
            } else {
                palette::HAIRLINE
            },
            1.0,
        );
    } else if focused {
        fill_rrect(c, rect, 4.0, palette::BG_RAISED);
        stroke_rrect(c, rect, 4.0, palette::ACCENT_BORDER, 1.0);
    } else if hov {
        fill_rrect(c, rect, 4.0, palette::BG_RAISED);
    }
    if focused {
        let keys = std::mem::take(&mut inp.keys);
        let mut chars: Vec<char> = value.chars().collect();
        inp.caret_char_idx = inp.caret_char_idx.min(chars.len());
        for ev in keys {
            match ev {
                KeyEvent::Backspace => {
                    if inp.select_all {
                        chars.clear();
                        inp.caret_char_idx = 0;
                        inp.select_all = false;
                        changed = true;
                    } else if inp.caret_char_idx > 0 {
                        chars.remove(inp.caret_char_idx - 1);
                        inp.caret_char_idx -= 1;
                        changed = true;
                    }
                }
                KeyEvent::Delete => {
                    if inp.select_all {
                        chars.clear();
                        inp.caret_char_idx = 0;
                        inp.select_all = false;
                        changed = true;
                    } else if inp.caret_char_idx < chars.len() {
                        chars.remove(inp.caret_char_idx);
                        changed = true;
                    }
                }
                KeyEvent::Left => {
                    inp.select_all = false;
                    inp.caret_char_idx = inp.caret_char_idx.saturating_sub(1);
                }
                KeyEvent::Right => {
                    inp.select_all = false;
                    inp.caret_char_idx = (inp.caret_char_idx + 1).min(chars.len());
                }
                KeyEvent::Home => {
                    inp.select_all = false;
                    inp.caret_char_idx = 0;
                }
                KeyEvent::End => {
                    inp.select_all = false;
                    inp.caret_char_idx = chars.len();
                }
                KeyEvent::SelectAll => {
                    inp.select_all = true;
                }
                KeyEvent::Copy => {
                    inp.pending_copy = Some(chars.iter().collect());
                }
                KeyEvent::Cut => {
                    inp.pending_copy = Some(chars.iter().collect());
                    if inp.select_all {
                        chars.clear();
                        inp.caret_char_idx = 0;
                        inp.select_all = false;
                        changed = true;
                    }
                }
                KeyEvent::Paste(s) => {
                    if inp.select_all {
                        chars.clear();
                        inp.caret_char_idx = 0;
                        inp.select_all = false;
                    }
                    let clean: Vec<char> =
                        s.chars().filter(|ch| *ch != '\r' && *ch != '\n').collect();
                    let n = clean.len();
                    for (i, ch) in clean.into_iter().enumerate() {
                        chars.insert(inp.caret_char_idx + i, ch);
                    }
                    inp.caret_char_idx += n;
                    changed = true;
                }
                KeyEvent::Text(s) => {
                    let clean: Vec<char> = s
                        .chars()
                        .filter(|ch| !ch.is_control() && *ch != '\r' && *ch != '\n')
                        .collect();
                    if !clean.is_empty() {
                        if inp.select_all {
                            chars.clear();
                            inp.caret_char_idx = 0;
                            inp.select_all = false;
                        }
                        let n = clean.len();
                        for (i, ch) in clean.into_iter().enumerate() {
                            chars.insert(inp.caret_char_idx + i, ch);
                        }
                        inp.caret_char_idx += n;
                        changed = true;
                    }
                }
                KeyEvent::Enter => {
                    submitted = true;
                    inp.focused_input = None;
                    inp.select_all = false;
                }
                KeyEvent::Escape => {
                    inp.focused_input = None;
                    inp.select_all = false;
                }
                KeyEvent::Tab => {
                    inp.focused_input = None;
                    inp.select_all = false;
                }
            }
        }
        if changed {
            *value = chars.into_iter().collect();
        }
    }

    let pad_l = if icon.is_some() { 30.0 } else if borderless { 4.0 } else { 10.0 };
    let show_clear = !borderless && icon == Some(Icon::Search) && !value.is_empty();
    let pad_r = if show_clear { 26.0 } else if borderless { 4.0 } else { 10.0 };
    if let Some(ic) = icon {
        draw_icon(
            c,
            ic,
            rect.left + 15.0,
            rect.center_y(),
            14.0,
            if focused { palette::TEXT_SECONDARY } else { palette::TEXT_MUTED },
        );
    }
    if show_clear {
        let cr = clear_rect;
        let chov = inp.hovered(cr);
        if chov {
            inp.cursor_hint = CursorHint::Pointer;
            fill_rrect(c, cr, 4.0, palette::BG_HOVER);
        }
        draw_icon(
            c,
            Icon::Close,
            cr.center_x(),
            cr.center_y(),
            12.0,
            if chov { palette::TEXT_PRIMARY } else { palette::TEXT_MUTED },
        );
    }

    let kind = if mono { FontKind::Mono } else { FontKind::Ui };
    let fsize = 13.0;
    let inner_w = (rect.width() - pad_l - pad_r).max(4.0);
    c.save();
    c.clip_rect(
        Rect::from_xywh(rect.left + pad_l, rect.top, inner_w, rect.height()),
        None,
        true,
    );

    if value.is_empty() {
        if align_right {
            draw_text_right(
                c,
                fonts,
                hint,
                rect.right - pad_r,
                rect.top,
                rect.height(),
                kind,
                fsize,
                palette::TEXT_MUTED,
            );
        } else {
            draw_text(
                c,
                fonts,
                hint,
                rect.left + pad_l,
                rect.top,
                rect.height(),
                kind,
                fsize,
                palette::TEXT_MUTED,
            );
        }
        if focused {
            let cx = if align_right {
                rect.right - pad_r - 1.0
            } else {
                rect.left + pad_l + 0.5
            };
            fill_rect(
                c,
                Rect::from_xywh(cx, rect.center_y() - 7.5, 1.5, 15.0),
                palette::ACCENT,
            );
        }
    } else {
        let tw = fonts.measure(kind, fsize, value);
        let scroll_x = if !align_right && tw > inner_w {
            let prefix: String = value.chars().take(inp.caret_char_idx).collect();
            let cw = fonts.measure(kind, fsize, &prefix);
            (cw - inner_w + 4.0).max(0.0)
        } else {
            0.0
        };
        let tx = if align_right {
            rect.right - pad_r - tw
        } else {
            rect.left + pad_l - scroll_x
        };
        if focused && inp.select_all {
            fill_rrect(
                c,
                Rect::from_xywh(tx - 1.0, rect.center_y() - 8.0, tw + 2.0, 16.0),
                2.0,
                palette::ACCENT_BG,
            );
        }
        draw_text(
            c,
            fonts,
            value,
            tx,
            rect.top,
            rect.height(),
            kind,
            fsize,
            palette::TEXT_PRIMARY,
        );
        if focused {
            let prefix: String = value.chars().take(inp.caret_char_idx).collect();
            let cx = tx + fonts.measure(kind, fsize, &prefix);
            fill_rect(
                c,
                Rect::from_xywh(cx, rect.center_y() - 7.5, 1.5, 15.0),
                palette::ACCENT,
            );
        }
    }
    c.restore();
    (changed, submitted)
}

pub fn draw_dropdown(
    c: &Canvas,
    fonts: &Fonts,
    inp: &mut InputState,
    id: u64,
    rect: Rect,
    selected_label: &str,
    selected_value: &str,
    options: Vec<(String, String)>,
    enabled: bool,
) -> Option<String> {
    let is_open = inp.open_dropdown.as_ref().map(|d| d.id == id).unwrap_or(false);
    let hov = enabled && inp.hovered(rect);
    if hov {
        inp.cursor_hint = CursorHint::Pointer;
    }

    fill_rrect(
        c,
        rect,
        8.0,
        if is_open || hov {
            palette::BG_HOVER
        } else {
            palette::BG_RAISED
        },
    );
    stroke_rrect(
        c,
        rect,
        8.0,
        if is_open {
            palette::ACCENT_BORDER
        } else if hov {
            palette::HAIRLINE_STRONG
        } else {
            palette::HAIRLINE
        },
        1.0,
    );

    let text_color = if enabled {
        palette::TEXT_PRIMARY
    } else {
        palette::TEXT_MUTED
    };
    draw_text_trunc(
        c,
        fonts,
        selected_label,
        rect.left + 10.0,
        rect.top,
        rect.height(),
        (rect.width() - 34.0).max(20.0),
        FontKind::Ui,
        13.0,
        text_color,
    );
    draw_icon(
        c,
        if is_open { Icon::ChevronUp } else { Icon::ChevronDown },
        rect.right - 14.0,
        rect.center_y(),
        14.0,
        palette::TEXT_MUTED,
    );

    if enabled && inp.clicked(rect) {
        if is_open {
            inp.open_dropdown = None;
        } else {
            inp.focused_input = None;
            inp.open_menu = None;
            inp.open_dropdown = Some(OpenDropdown {
                id,
                anchor: rect,
                options,
                colors: Vec::new(),
                selected: selected_value.to_string(),
                scroll: 0.0,
                scroll_target: 0.0,
                opened_at: inp.frame_now,
                last_popup_rect: None,
            });
        }
    }

    if let Some((res_id, val)) = inp.dropdown_result.as_ref() {
        if *res_id == id {
            let out = val.clone();
            inp.dropdown_result = None;
            return Some(out);
        }
    }
    None
}

/// Compact dropdown with colored rarity dots and colored option labels.
pub fn draw_dropdown_colored(
    c: &Canvas,
    fonts: &Fonts,
    inp: &mut InputState,
    id: u64,
    rect: Rect,
    selected_label: &str,
    selected_value: &str,
    selected_color: Color,
    options: Vec<(String, String, Color)>,
    enabled: bool,
) -> Option<String> {
    let is_open = inp.open_dropdown.as_ref().map(|d| d.id == id).unwrap_or(false);
    let hov = enabled && inp.hovered(rect);
    if hov {
        inp.cursor_hint = CursorHint::Pointer;
    }
    let radius = (rect.height() * 0.28).clamp(5.0, 8.0);
    fill_rrect(
        c,
        rect,
        radius,
        if is_open || hov {
            palette::BG_HOVER
        } else {
            palette::BG_RAISED
        },
    );
    stroke_rrect(
        c,
        rect,
        radius,
        if is_open {
            palette::ACCENT_BORDER
        } else if hov {
            palette::HAIRLINE_STRONG
        } else {
            palette::HAIRLINE
        },
        1.0,
    );

    let mut dp = Paint::default();
    dp.set_anti_alias(true);
    dp.set_color(selected_color);
    c.draw_circle(Point::new(rect.left + 10.0, rect.center_y()), 3.0, &dp);

    draw_text_trunc(
        c,
        fonts,
        selected_label,
        rect.left + 18.0,
        rect.top,
        rect.height(),
        (rect.width() - 36.0).max(16.0),
        FontKind::Ui,
        12.0,
        if enabled { selected_color } else { palette::TEXT_MUTED },
    );
    draw_icon(
        c,
        if is_open { Icon::ChevronUp } else { Icon::ChevronDown },
        rect.right - 10.0,
        rect.center_y(),
        11.0,
        palette::TEXT_MUTED,
    );

    if enabled && inp.clicked(rect) {
        if is_open {
            inp.open_dropdown = None;
        } else {
            let mut opts = Vec::with_capacity(options.len());
            let mut cols = Vec::with_capacity(options.len());
            for (v, l, col) in options {
                opts.push((v, l));
                cols.push(Some(col));
            }
            inp.focused_input = None;
            inp.open_menu = None;
            inp.open_dropdown = Some(OpenDropdown {
                id,
                anchor: rect,
                options: opts,
                colors: cols,
                selected: selected_value.to_string(),
                scroll: 0.0,
                scroll_target: 0.0,
                opened_at: inp.frame_now,
                last_popup_rect: None,
            });
        }
    }

    if let Some((res_id, val)) = inp.dropdown_result.as_ref() {
        if *res_id == id {
            let out = val.clone();
            inp.dropdown_result = None;
            return Some(out);
        }
    }
    None
}

pub fn draw_checkbox(
    c: &Canvas,
    inp: &mut InputState,
    rect: Rect,
    checked: &mut bool,
) -> bool {
    let box_sz = 16.0;
    let r = Rect::from_xywh(
        rect.center_x() - box_sz * 0.5,
        rect.center_y() - box_sz * 0.5,
        box_sz,
        box_sz,
    );
    let hov = inp.hovered(rect);
    if hov {
        inp.cursor_hint = CursorHint::Pointer;
    }
    fill_rrect(
        c,
        r,
        4.0,
        if *checked {
            palette::ACCENT
        } else if hov {
            palette::BG_HOVER
        } else {
            palette::BG_INNER
        },
    );
    stroke_rrect(
        c,
        r,
        4.0,
        if *checked {
            palette::ACCENT
        } else {
            palette::HAIRLINE_STRONG
        },
        1.0,
    );
    if *checked {
        let mut pb = skia_safe::PathBuilder::new();
        pb.move_to(Point::new(r.left + 3.5, r.top + 8.0));
        pb.line_to(Point::new(r.left + 6.8, r.top + 11.4));
        pb.line_to(Point::new(r.left + 12.6, r.top + 4.8));
        let mut p = Paint::default();
        p.set_anti_alias(true);
        p.set_style(PaintStyle::Stroke);
        p.set_stroke_width(2.0);
        p.set_stroke_cap(skia_safe::paint::Cap::Round);
        p.set_stroke_join(skia_safe::paint::Join::Round);
        p.set_color(palette::TEXT_ON_ACCENT);
        c.draw_path(&pb.detach(), &p);
    }
    if inp.clicked(rect) {
        *checked = !*checked;
        true
    } else {
        false
    }
}

pub fn draw_slider(
    c: &Canvas,
    fonts: &Fonts,
    inp: &mut InputState,
    id: u64,
    rect: Rect,
    label: &str,
    value: &mut f32,
    min_v: f32,
    max_v: f32,
    step: f32,
    fmt: &str,
) -> bool {
    let top_y = rect.top;
    draw_text(
        c,
        fonts,
        label,
        rect.left,
        top_y,
        16.0,
        FontKind::Ui,
        12.0,
        palette::TEXT_SECONDARY,
    );
    draw_text_right(
        c,
        fonts,
        fmt,
        rect.right,
        top_y,
        16.0,
        FontKind::Mono,
        12.0,
        palette::TEXT_PRIMARY,
    );

    let track_r = Rect::from_xywh(rect.left, top_y + 20.0, rect.width(), 20.0);
    let hit_r = track_r.with_outset((6.0, 4.0));
    let hov = inp.hovered(hit_r);
    let dragging = inp.active_slider == Some(id) && inp.mouse_down;
    if hov || dragging {
        inp.cursor_hint = CursorHint::Pointer;
    }

    let mut changed = false;
    if inp.mouse_clicked && hov {
        inp.active_slider = Some(id);
        inp.mouse_clicked = false;
    }
    if inp.active_slider == Some(id) && inp.mouse_down {
        let usable = (track_r.width() - 12.0).max(1.0);
        let rel = ((inp.mouse_pos.x - (track_r.left + 6.0)) / usable).clamp(0.0, 1.0);
        let raw = min_v + rel * (max_v - min_v);
        let snapped = if step > 0.0 {
            ((raw / step).round() * step).clamp(min_v, max_v)
        } else {
            raw.clamp(min_v, max_v)
        };
        if (snapped - *value).abs() > 1e-4 {
            *value = snapped;
            changed = true;
        }
    }

    let t = ((*value - min_v) / (max_v - min_v).max(1e-5)).clamp(0.0, 1.0);
    let cy = track_r.center_y();
    let x0 = track_r.left + 6.0;
    let x1 = track_r.right - 6.0;
    let tx = lerp_f32(x0, x1, t);

    let bar_bg = Rect::from_ltrb(x0, cy - 2.0, x1, cy + 2.0);
    fill_rrect(c, bar_bg, 2.0, palette::BG_RAISED);
    stroke_rrect(c, bar_bg, 2.0, palette::HAIRLINE, 1.0);

    let bar_fg = Rect::from_ltrb(x0, cy - 2.0, tx.max(x0 + 2.0), cy + 2.0);
    fill_rrect(c, bar_fg, 2.0, palette::ACCENT);

    let ht = inp.animate_hover(id, hov || dragging);
    if ht > 0.01 {
        let mut halo = Paint::default();
        halo.set_anti_alias(true);
        halo.set_color(Color::from_argb((ht * 48.0).round() as u8, 217, 119, 87));
        c.draw_circle(Point::new(tx, cy), 10.0, &halo);
    }
    let mut tp = Paint::default();
    tp.set_anti_alias(true);
    tp.set_color(Color::from_argb(120, 0, 0, 0));
    c.draw_circle(Point::new(tx, cy + 1.0), 6.0, &tp);
    tp.set_color(if dragging { palette::ACCENT_HOVER } else { palette::TEXT_PRIMARY });
    c.draw_circle(Point::new(tx, cy), 6.0 + ht * 0.8, &tp);
    tp.set_color(palette::ACCENT);
    c.draw_circle(Point::new(tx, cy), 2.5, &tp);

    changed
}

pub fn dropdown_popup_rect(anchor: Rect, max_h: f32) -> Rect {
    Rect::from_xywh(anchor.left, anchor.bottom + 4.0, anchor.width().max(168.0), max_h)
}

pub fn draw_overlays(c: &Canvas, fonts: &Fonts, inp: &mut InputState, win_w: f32, win_h: f32) {
    // 1. Open dropdown popup
    if let Some(mut dd) = inp.open_dropdown.clone() {
        let row_h = 30.0;
        let content_h = dd.options.len() as f32 * row_h + 8.0;
        let max_h = 300.0_f32.min(content_h);
        if (dd.scroll_target - dd.scroll).abs() > 0.35 {
            dd.scroll = exp_lerp(dd.scroll, dd.scroll_target, 18.0, inp.dt);
            if (dd.scroll_target - dd.scroll).abs() <= 0.35 {
                dd.scroll = dd.scroll_target;
            } else {
                inp.needs_anim_frame = true;
            }
            if let Some(live) = inp.open_dropdown.as_mut() {
                live.scroll = dd.scroll;
            }
        }
        let open_p = ease_out_cubic((inp.frame_now.saturating_duration_since(dd.opened_at).as_secs_f32() / 0.14).clamp(0.0, 1.0));
        if open_p < 0.999 {
            inp.needs_anim_frame = true;
        }
        let mut pop = dropdown_popup_rect(dd.anchor, max_h);
        if pop.right > win_w - 8.0 {
            pop = Rect::from_xywh((win_w - 8.0 - pop.width()).max(8.0), pop.top, pop.width(), pop.height());
        }
        let opened_up = pop.bottom > win_h - 8.0;
        if opened_up {
            pop = Rect::from_xywh(pop.left, (dd.anchor.top - 4.0 - pop.height()).max(8.0), pop.width(), pop.height());
        }
        if let Some(live) = inp.open_dropdown.as_mut() {
            live.last_popup_rect = Some(pop);
        }
        let slide_y = (1.0 - open_p) * (if opened_up { 6.0 } else { -6.0 });

        let use_layer = open_p < 0.995;
        if use_layer {
            c.save_layer_alpha_f(Some(pop.with_outset((24.0, 28.0))), open_p);
            c.translate((0.0, slide_y));
        }

        // Real diffused drop shadow
        soft_shadow(c, pop, 8.0, 12.0, 6.0, 120);
        panel(c, pop, 8.0, palette::BG_CARD, palette::HAIRLINE_STRONG);
        hline(c, pop.left + 8.0, pop.right - 8.0, pop.top + 1.0, palette::HIGHLIGHT_TOP);

        c.save();
        c.clip_rect(pop.with_inset((1.0, 1.0)), None, true);
        let mut y = pop.top + 4.0 - dd.scroll;
        for (idx, (val, lbl)) in dd.options.iter().enumerate() {
            let rr = Rect::from_xywh(pop.left + 4.0, y, pop.width() - 8.0, row_h);
            if rr.bottom >= pop.top && rr.top <= pop.bottom {
                let hov = contains(rr, inp.mouse_pos);
                let sel = val == &dd.selected;
                let opt_col = dd.colors.get(idx).and_then(|c| *c);
                if hov {
                    inp.cursor_hint = CursorHint::Pointer;
                    fill_rrect(c, rr, 6.0, palette::BG_HOVER);
                } else if sel {
                    fill_rrect(c, rr, 6.0, palette::BG_SELECTED);
                }
                let text_x = if let Some(dot_col) = opt_col {
                    let mut dp = Paint::default();
                    dp.set_anti_alias(true);
                    dp.set_color(dot_col);
                    c.draw_circle(Point::new(rr.left + 12.0, rr.center_y()), 3.5, &dp);
                    rr.left + 22.0
                } else {
                    rr.left + 8.0
                };
                let text_col = if let Some(col) = opt_col {
                    col
                } else if sel {
                    palette::ACCENT
                } else {
                    palette::TEXT_PRIMARY
                };
                draw_text_trunc(
                    c,
                    fonts,
                    lbl,
                    text_x,
                    rr.top,
                    rr.height(),
                    (rr.right - text_x - 8.0).max(16.0),
                    if sel { FontKind::Semi } else { FontKind::Ui },
                    13.0,
                    text_col,
                );
                if inp.mouse_clicked && hov {
                    inp.dropdown_result = Some((dd.id, val.clone()));
                    inp.open_dropdown = None;
                    inp.mouse_clicked = false;
                }
            }
            y += row_h;
        }
        draw_scrollbar(c, pop, dd.scroll, content_h);
        c.restore();

        if use_layer {
            c.restore();
        }

        if inp.mouse_clicked && !contains(pop, inp.mouse_pos) && !contains(dd.anchor, inp.mouse_pos) {
            inp.open_dropdown = None;
        }
    }

    // 2. Context menu
    if let Some(m) = inp.open_menu.clone() {
        let open_p = ease_out_cubic((inp.frame_now.saturating_duration_since(m.opened_at).as_secs_f32() / 0.13).clamp(0.0, 1.0));
        if open_p < 0.999 {
            inp.needs_anim_frame = true;
        }
        let row_h = 30.0;
        let w = 196.0;
        let h = m.items.len() as f32 * row_h + 8.0;
        let x = m.pos.x.min(win_w - w - 8.0).max(8.0);
        let y0 = m.pos.y.min(win_h - h - 8.0).max(8.0);
        let pop = Rect::from_xywh(x, y0, w, h);
        if let Some(live) = inp.open_menu.as_mut() {
            live.last_popup_rect = Some(pop);
        }

        let use_layer = open_p < 0.995;
        if use_layer {
            c.save_layer_alpha_f(Some(pop.with_outset((24.0, 28.0))), open_p);
            c.translate((0.0, (1.0 - open_p) * -5.0));
        }

        soft_shadow(c, pop, 8.0, 12.0, 6.0, 125);
        panel(c, pop, 8.0, palette::BG_CARD, palette::HAIRLINE_STRONG);
        hline(c, pop.left + 8.0, pop.right - 8.0, pop.top + 1.0, palette::HIGHLIGHT_TOP);

        let mut y = pop.top + 4.0;
        for (act, lbl) in &m.items {
            let rr = Rect::from_xywh(pop.left + 4.0, y, pop.width() - 8.0, row_h);
            let hov = contains(rr, inp.mouse_pos);
            if hov {
                inp.cursor_hint = CursorHint::Pointer;
                fill_rrect(c, rr, 6.0, palette::BG_HOVER);
            }
            draw_text_trunc(
                c,
                fonts,
                lbl,
                rr.left + 10.0,
                rr.top,
                rr.height(),
                rr.width() - 20.0,
                FontKind::Ui,
                13.0,
                palette::TEXT_PRIMARY,
            );
            if inp.mouse_clicked && hov {
                inp.menu_result = Some((m.id, act.clone()));
                inp.open_menu = None;
                inp.mouse_clicked = false;
            }
            y += row_h;
        }

        if use_layer {
            c.restore();
        }

        if inp.mouse_clicked && !contains(pop, inp.mouse_pos) {
            inp.open_menu = None;
        }
    }

    // 3. Tooltip
    if let Some(tip) = inp.tooltip.clone() {
        let lines: Vec<&str> = tip.lines().collect();
        let max_lw = lines
            .iter()
            .map(|l| fonts.measure(FontKind::Ui, 12.0, l))
            .fold(0.0_f32, f32::max);
        let tw = (max_lw + 20.0).min(360.0);
        let th = lines.len() as f32 * 18.0 + 12.0;
        let tx = if inp.mouse_pos.x + 14.0 + tw > win_w - 8.0 {
            (inp.mouse_pos.x - tw - 10.0).max(8.0)
        } else {
            inp.mouse_pos.x + 14.0
        };
        let ty = if inp.mouse_pos.y + 18.0 + th > win_h - 8.0 {
            (inp.mouse_pos.y - th - 8.0).max(8.0)
        } else {
            inp.mouse_pos.y + 18.0
        };
        let r = Rect::from_xywh(tx, ty, tw, th);
        soft_shadow(c, r, 6.0, 8.0, 4.0, 110);
        panel(c, r, 6.0, palette::BG_RAISED, palette::HAIRLINE_STRONG);
        for (i, line) in lines.iter().enumerate() {
            draw_text_trunc(
                c,
                fonts,
                line,
                r.left + 10.0,
                r.top + 6.0 + i as f32 * 18.0,
                18.0,
                tw - 20.0,
                FontKind::Ui,
                12.0,
                palette::TEXT_PRIMARY,
            );
        }
    }
}
