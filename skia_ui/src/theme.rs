use skia_safe::{
    font::Edging, paint::{Cap, Join}, Canvas, Color, Font, FontMgr, FontStyle, Paint, PaintStyle,
    PathBuilder, Point, RRect, Rect, Typeface,
};

pub mod palette {
    use skia_safe::Color;

    // Achromatic obsidian ramp inspired by minimalist dark UI (#0a0b0d..#26272a, #1e1f22 dividers, #fff ink)
    // with TochkaProduct terracotta (#D97757) preserved for chart/brand signature moments.
    pub const BG_DEEP: Color = Color::from_rgb(10, 11, 13);
    pub const BG_CANVAS: Color = Color::from_rgb(10, 11, 13);
    pub const BG_INNER: Color = Color::from_rgb(18, 19, 21);
    pub const BG_CARD: Color = Color::from_rgb(22, 23, 25);
    pub const BG_ROW_ALT: Color = Color::from_rgb(15, 16, 18);
    pub const BG_RAISED: Color = Color::from_rgb(27, 28, 30);
    pub const BG_HOVER: Color = Color::from_rgb(38, 39, 42);
    pub const BG_SELECTED: Color = Color::from_rgb(32, 33, 37);

    pub const HAIRLINE: Color = Color::from_rgb(30, 31, 34);
    pub const HAIRLINE_STRONG: Color = Color::from_argb(51, 255, 255, 255);
    pub const HIGHLIGHT_TOP: Color = Color::from_argb(18, 255, 255, 255);
    pub const HIGHLIGHT_BTN: Color = Color::from_argb(24, 255, 255, 255);

    pub const ACCENT: Color = Color::from_rgb(217, 119, 87);
    pub const ACCENT_HOVER: Color = Color::from_rgb(227, 135, 104);
    pub const ACCENT_BG: Color = Color::from_rgb(38, 28, 24);
    pub const ACCENT_BORDER: Color = Color::from_argb(145, 217, 119, 87);
    pub const TEXT_ON_ACCENT: Color = Color::from_rgb(10, 11, 13);

    pub const POSITIVE: Color = Color::from_rgb(148, 190, 168);
    pub const POSITIVE_DIM: Color = Color::from_argb(210, 148, 190, 168);
    pub const POSITIVE_TINT: Color = Color::from_argb(20, 148, 190, 168);
    pub const POSITIVE_HALO: Color = Color::from_argb(36, 148, 190, 168);
    pub const NEGATIVE: Color = Color::from_rgb(229, 118, 122);
    pub const NEGATIVE_DIM: Color = Color::from_argb(210, 229, 118, 122);
    pub const NEGATIVE_TINT: Color = Color::from_argb(20, 229, 118, 122);
    pub const NEGATIVE_HALO: Color = Color::from_argb(36, 229, 118, 122);
    pub const NEGATIVE_BG: Color = Color::from_rgb(44, 23, 25);
    pub const NEGATIVE_BORDER: Color = Color::from_argb(136, 229, 118, 122);
    pub const NEGATIVE_TEXT: Color = Color::from_rgb(242, 184, 186);

    pub const FAV_GOLD: Color = Color::from_rgb(224, 178, 92);
    pub const FAV_BG: Color = Color::from_rgb(40, 34, 21);
    pub const FAV_BORDER: Color = Color::from_argb(126, 224, 178, 92);

    pub const TEXT_PRIMARY: Color = Color::from_rgb(255, 255, 255);
    pub const TEXT_SECONDARY: Color = Color::from_rgb(138, 140, 145);
    pub const TEXT_MUTED: Color = Color::from_rgb(126, 128, 133);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontKind {
    Ui,
    Semi,
    Mono,
}

pub struct Fonts {
    tf_ui: Typeface,
    tf_semi: Typeface,
    tf_mono: Typeface,
}

impl Fonts {
    pub fn load() -> Self {
        let fm = FontMgr::new();
        let tf_ui = fm
            .match_family_style("Segoe UI", FontStyle::normal())
            .or_else(|| fm.legacy_make_typeface(None, FontStyle::normal()))
            .expect("system UI font");
        let tf_semi = fm
            .match_family_style("Segoe UI Semibold", FontStyle::normal())
            .or_else(|| fm.match_family_style("Segoe UI", FontStyle::bold()))
            .unwrap_or_else(|| tf_ui.clone());
        let tf_mono = fm
            .match_family_style("Cascadia Mono", FontStyle::normal())
            .or_else(|| fm.match_family_style("Consolas", FontStyle::normal()))
            .unwrap_or_else(|| tf_ui.clone());
        Self {
            tf_ui,
            tf_semi,
            tf_mono,
        }
    }

    pub fn font(&self, kind: FontKind, size: f32) -> Font {
        let tf = match kind {
            FontKind::Ui => self.tf_ui.clone(),
            FontKind::Semi => self.tf_semi.clone(),
            FontKind::Mono => self.tf_mono.clone(),
        };
        let mut f = Font::from_typeface(tf, size);
        f.set_subpixel(true);
        f.set_edging(Edging::SubpixelAntiAlias);
        f
    }

    pub fn measure(&self, kind: FontKind, size: f32, text: &str) -> f32 {
        let f = self.font(kind, size);
        let (w, _) = f.measure_str(text, None);
        w
    }

    pub fn truncate(&self, kind: FontKind, size: f32, text: &str, max_w: f32) -> String {
        if max_w <= 6.0 {
            return String::new();
        }
        let f = self.font(kind, size);
        if f.measure_str(text, None).0 <= max_w {
            return text.to_string();
        }
        let ell = "…";
        let ell_w = f.measure_str(ell, None).0;
        if ell_w >= max_w {
            return String::new();
        }
        let mut out = String::new();
        for ch in text.chars() {
            out.push(ch);
            if f.measure_str(&out, None).0 + ell_w > max_w {
                out.pop();
                break;
            }
        }
        out.push('…');
        out
    }

    /// Vertical baseline offset to center a single line of text inside `[top, top + height]`.
    pub fn center_baseline(&self, kind: FontKind, size: f32, top: f32, height: f32) -> f32 {
        let f = self.font(kind, size);
        let (_, m) = f.metrics();
        top + height * 0.5 - (m.ascent + m.descent) * 0.5
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Search,
    Sliders,
    Star,
    StarFilled,
    VolumeOn,
    VolumeOff,
    Play,
    Stop,
    Refresh,
    Copy,
    Pin,
    ExternalLink,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    ChevronDown,
    ChevronsLeft,
    ChevronsRight,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    Close,
    Check,
    Crosshair,
    FolderOpen,
    Trash,
    Plus,
    Edit,
    Box,
    Shield,
}

pub fn draw_brand_mark_animated(c: &Canvas, x: f32, y: f32, size: f32, t: f32) {
    let ease = |p: f32| {
        let q = 1.0 - p.clamp(0.0, 1.0);
        1.0 - q * q * q
    };
    let s = size / 24.0;
    let mut p = Paint::default();
    p.set_anti_alias(true);
    p.set_color(palette::TEXT_PRIMARY);
    for (i, (rx, ry, rw, rh)) in [
        (2.5, 14.5, 4.4, 6.5),
        (9.8, 11.0, 4.4, 10.0),
        (17.1, 7.5, 4.4, 13.5),
    ]
    .into_iter()
    .enumerate()
    {
        let start = i as f32 * 0.12;
        let bp = ease((t - start) / 0.48);
        let cur_h = rh * bp;
        let bottom = ry + rh;
        if cur_h > 0.2 {
            let r = Rect::from_xywh(x + rx * s, y + (bottom - cur_h) * s, rw * s, cur_h * s);
            c.draw_rrect(RRect::new_rect_xy(r, 0.5 * s, 0.5 * s), &p);
        }
    }
    let dp = ease((t - 0.40) / 0.55);
    if dp > 0.01 {
        let alpha = (dp * 255.0).round().clamp(0.0, 255.0) as u8;
        p.set_color(Color::from_argb(
            alpha,
            palette::ACCENT.r(),
            palette::ACCENT.g(),
            palette::ACCENT.b(),
        ));
        let dy = (1.0 - dp) * -4.0;
        let dr = (2.2 * (0.45 + 0.55 * dp)) * s;
        c.draw_circle(Point::new(x + 19.3 * s, y + (3.6 + dy) * s), dr, &p);
    }
}

pub fn draw_icon(c: &Canvas, icon: Icon, cx: f32, cy: f32, size: f32, color: Color) {
    let s = size / 24.0;
    let ox = cx - size * 0.5;
    let oy = cy - size * 0.5;
    let pt = |px: f32, py: f32| Point::new(ox + px * s, oy + py * s);

    let mut sp = Paint::default();
    sp.set_anti_alias(true);
    sp.set_color(color);
    sp.set_style(PaintStyle::Stroke);
    sp.set_stroke_width((1.6_f32 * size / 14.0).clamp(1.2, 2.0));
    sp.set_stroke_cap(Cap::Round);
    sp.set_stroke_join(Join::Round);

    let mut fp = Paint::default();
    fp.set_anti_alias(true);
    fp.set_color(color);
    fp.set_style(PaintStyle::Fill);

    match icon {
        Icon::Search => {
            c.draw_circle(pt(11.0, 11.0), 7.0 * s, &sp);
            c.draw_line(pt(20.0, 20.0), pt(16.2, 16.2), &sp);
        }
        Icon::Sliders => {
            c.draw_line(pt(3.0, 6.0), pt(21.0, 6.0), &sp);
            c.draw_line(pt(3.0, 12.0), pt(21.0, 12.0), &sp);
            c.draw_line(pt(3.0, 18.0), pt(21.0, 18.0), &sp);
            c.draw_circle(pt(8.0, 6.0), 2.2 * s, &fp);
            c.draw_circle(pt(16.0, 12.0), 2.2 * s, &fp);
            c.draw_circle(pt(10.0, 18.0), 2.2 * s, &fp);
        }
        Icon::Star | Icon::StarFilled => {
            let mut pb = PathBuilder::new();
            let r_outer = 9.2 * s;
            let r_inner = 4.2 * s;
            for i in 0..10 {
                let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { r_outer } else { r_inner };
                let p = Point::new(cx + angle.cos() * r, cy + angle.sin() * r);
                if i == 0 {
                    pb.move_to(p);
                } else {
                    pb.line_to(p);
                }
            }
            pb.close();
            let path = pb.detach();
            if icon == Icon::StarFilled {
                c.draw_path(&path, &fp);
            } else {
                c.draw_path(&path, &sp);
            }
        }
        Icon::VolumeOn | Icon::VolumeOff => {
            let mut pb = PathBuilder::new();
            pb.move_to(pt(11.0, 5.0));
            pb.line_to(pt(6.0, 9.0));
            pb.line_to(pt(2.5, 9.0));
            pb.line_to(pt(2.5, 15.0));
            pb.line_to(pt(6.0, 15.0));
            pb.line_to(pt(11.0, 19.0));
            pb.close();
            c.draw_path(&pb.detach(), &sp);
            if icon == Icon::VolumeOn {
                let mut w1 = PathBuilder::new();
                w1.move_to(pt(15.2, 8.8));
                w1.quad_to(pt(17.6, 12.0), pt(15.2, 15.2));
                c.draw_path(&w1.detach(), &sp);
                let mut w2 = PathBuilder::new();
                w2.move_to(pt(18.5, 6.2));
                w2.quad_to(pt(22.2, 12.0), pt(18.5, 17.8));
                c.draw_path(&w2.detach(), &sp);
            } else {
                c.draw_line(pt(16.0, 9.0), pt(21.0, 15.0), &sp);
                c.draw_line(pt(21.0, 9.0), pt(16.0, 15.0), &sp);
            }
        }
        Icon::Play => {
            let mut pb = PathBuilder::new();
            pb.move_to(pt(6.0, 4.5));
            pb.line_to(pt(19.5, 12.0));
            pb.line_to(pt(6.0, 19.5));
            pb.close();
            c.draw_path(&pb.detach(), &fp);
        }
        Icon::Stop => {
            let r = Rect::from_xywh(ox + 5.5 * s, oy + 5.5 * s, 13.0 * s, 13.0 * s);
            c.draw_rrect(RRect::new_rect_xy(r, 2.0 * s, 2.0 * s), &fp);
        }
        Icon::Refresh => {
            let rect = Rect::from_xywh(ox + 4.0 * s, oy + 4.0 * s, 16.0 * s, 16.0 * s);
            let mut pb = PathBuilder::new();
            pb.add_arc(rect, 150.0, 290.0);
            c.draw_path(&pb.detach(), &sp);
            let mut arr = PathBuilder::new();
            arr.move_to(pt(3.5, 4.0));
            arr.line_to(pt(3.5, 9.5));
            arr.line_to(pt(9.0, 9.5));
            c.draw_path(&arr.detach(), &sp);
        }
        Icon::Copy => {
            let back = Rect::from_xywh(ox + 4.0 * s, oy + 4.0 * s, 11.0 * s, 11.0 * s);
            let mut pb = PathBuilder::new();
            pb.move_to(pt(8.0, 4.0));
            pb.line_to(pt(4.0, 4.0));
            pb.line_to(pt(4.0, 15.0));
            let _ = back;
            c.draw_path(&pb.detach(), &sp);
            let front = Rect::from_xywh(ox + 8.5 * s, oy + 8.5 * s, 11.5 * s, 11.5 * s);
            c.draw_rrect(RRect::new_rect_xy(front, 2.0 * s, 2.0 * s), &sp);
        }
        Icon::Pin => {
            c.draw_line(pt(12.0, 16.0), pt(12.0, 21.5), &sp);
            let mut pb = PathBuilder::new();
            pb.move_to(pt(6.0, 16.0));
            pb.line_to(pt(18.0, 16.0));
            pb.line_to(pt(15.5, 11.5));
            pb.line_to(pt(15.5, 4.5));
            pb.line_to(pt(8.5, 4.5));
            pb.line_to(pt(8.5, 11.5));
            pb.close();
            c.draw_path(&pb.detach(), &sp);
        }
        Icon::ExternalLink => {
            let mut pb = PathBuilder::new();
            pb.move_to(pt(14.0, 4.0));
            pb.line_to(pt(20.0, 4.0));
            pb.line_to(pt(20.0, 10.0));
            c.draw_path(&pb.detach(), &sp);
            c.draw_line(pt(10.0, 14.0), pt(20.0, 4.0), &sp);
            let mut b = PathBuilder::new();
            b.move_to(pt(18.0, 13.0));
            b.line_to(pt(18.0, 19.0));
            b.line_to(pt(5.0, 19.0));
            b.line_to(pt(5.0, 6.0));
            b.line_to(pt(11.0, 6.0));
            c.draw_path(&b.detach(), &sp);
        }
        Icon::ChevronLeft => {
            let mut pb = PathBuilder::new();
            pb.move_to(pt(15.0, 6.0));
            pb.line_to(pt(9.0, 12.0));
            pb.line_to(pt(15.0, 18.0));
            c.draw_path(&pb.detach(), &sp);
        }
        Icon::ChevronRight => {
            let mut pb = PathBuilder::new();
            pb.move_to(pt(9.0, 6.0));
            pb.line_to(pt(15.0, 12.0));
            pb.line_to(pt(9.0, 18.0));
            c.draw_path(&pb.detach(), &sp);
        }
        Icon::ChevronUp => {
            let mut pb = PathBuilder::new();
            pb.move_to(pt(6.0, 15.0));
            pb.line_to(pt(12.0, 9.0));
            pb.line_to(pt(18.0, 15.0));
            c.draw_path(&pb.detach(), &sp);
        }
        Icon::ChevronDown => {
            let mut pb = PathBuilder::new();
            pb.move_to(pt(6.0, 9.0));
            pb.line_to(pt(12.0, 15.0));
            pb.line_to(pt(18.0, 9.0));
            c.draw_path(&pb.detach(), &sp);
        }
        Icon::ChevronsLeft => {
            for dx in [0.0, 6.0] {
                let mut pb = PathBuilder::new();
                pb.move_to(pt(11.5 + dx, 6.5));
                pb.line_to(pt(6.0 + dx, 12.0));
                pb.line_to(pt(11.5 + dx, 17.5));
                c.draw_path(&pb.detach(), &sp);
            }
        }
        Icon::ChevronsRight => {
            for dx in [0.0, 6.0] {
                let mut pb = PathBuilder::new();
                pb.move_to(pt(6.5 + dx, 6.5));
                pb.line_to(pt(12.0 + dx, 12.0));
                pb.line_to(pt(6.5 + dx, 17.5));
                c.draw_path(&pb.detach(), &sp);
            }
        }
        Icon::ArrowUp => {
            c.draw_line(pt(12.0, 19.0), pt(12.0, 5.0), &sp);
            let mut pb = PathBuilder::new();
            pb.move_to(pt(6.0, 11.0));
            pb.line_to(pt(12.0, 5.0));
            pb.line_to(pt(18.0, 11.0));
            c.draw_path(&pb.detach(), &sp);
        }
        Icon::ArrowDown => {
            c.draw_line(pt(12.0, 5.0), pt(12.0, 19.0), &sp);
            let mut pb = PathBuilder::new();
            pb.move_to(pt(6.0, 13.0));
            pb.line_to(pt(12.0, 19.0));
            pb.line_to(pt(18.0, 13.0));
            c.draw_path(&pb.detach(), &sp);
        }
        Icon::ArrowLeft => {
            c.draw_line(pt(19.0, 12.0), pt(5.0, 12.0), &sp);
            let mut pb = PathBuilder::new();
            pb.move_to(pt(11.0, 6.0));
            pb.line_to(pt(5.0, 12.0));
            pb.line_to(pt(11.0, 18.0));
            c.draw_path(&pb.detach(), &sp);
        }
        Icon::Close => {
            c.draw_line(pt(6.0, 6.0), pt(18.0, 18.0), &sp);
            c.draw_line(pt(18.0, 6.0), pt(6.0, 18.0), &sp);
        }
        Icon::Check => {
            let mut pb = PathBuilder::new();
            pb.move_to(pt(4.5, 12.5));
            pb.line_to(pt(9.5, 17.5));
            pb.line_to(pt(19.5, 6.5));
            c.draw_path(&pb.detach(), &sp);
        }
        Icon::Crosshair => {
            c.draw_circle(pt(12.0, 12.0), 7.5 * s, &sp);
            c.draw_line(pt(12.0, 2.0), pt(12.0, 6.5), &sp);
            c.draw_line(pt(12.0, 17.5), pt(12.0, 22.0), &sp);
            c.draw_line(pt(2.0, 12.0), pt(6.5, 12.0), &sp);
            c.draw_line(pt(17.5, 12.0), pt(22.0, 12.0), &sp);
            c.draw_circle(pt(12.0, 12.0), 1.4 * s, &fp);
        }
        Icon::FolderOpen => {
            let mut pb = PathBuilder::new();
            pb.move_to(pt(3.0, 8.0));
            pb.line_to(pt(3.0, 18.5));
            pb.line_to(pt(21.0, 18.5));
            pb.line_to(pt(21.0, 8.5));
            pb.line_to(pt(12.0, 8.5));
            pb.line_to(pt(10.0, 5.5));
            pb.line_to(pt(3.0, 5.5));
            pb.close();
            c.draw_path(&pb.detach(), &sp);
        }
        Icon::Trash => {
            c.draw_line(pt(4.0, 6.5), pt(20.0, 6.5), &sp);
            c.draw_line(pt(9.0, 6.5), pt(9.0, 4.0), &sp);
            c.draw_line(pt(9.0, 4.0), pt(15.0, 4.0), &sp);
            c.draw_line(pt(15.0, 4.0), pt(15.0, 6.5), &sp);
            let mut pb = PathBuilder::new();
            pb.move_to(pt(6.5, 6.5));
            pb.line_to(pt(7.5, 20.0));
            pb.line_to(pt(16.5, 20.0));
            pb.line_to(pt(17.5, 6.5));
            c.draw_path(&pb.detach(), &sp);
        }
        Icon::Plus => {
            c.draw_line(pt(12.0, 5.0), pt(12.0, 19.0), &sp);
            c.draw_line(pt(5.0, 12.0), pt(19.0, 12.0), &sp);
        }
        Icon::Edit => {
            let mut pb = PathBuilder::new();
            pb.move_to(pt(16.5, 3.5));
            pb.line_to(pt(20.5, 7.5));
            pb.line_to(pt(8.0, 20.0));
            pb.line_to(pt(4.0, 20.0));
            pb.line_to(pt(4.0, 16.0));
            pb.close();
            c.draw_path(&pb.detach(), &sp);
        }
        Icon::Box => {
            let mut pb = PathBuilder::new();
            pb.move_to(pt(12.0, 3.0));
            pb.line_to(pt(20.5, 7.5));
            pb.line_to(pt(20.5, 16.5));
            pb.line_to(pt(12.0, 21.0));
            pb.line_to(pt(3.5, 16.5));
            pb.line_to(pt(3.5, 7.5));
            pb.close();
            c.draw_path(&pb.detach(), &sp);
            c.draw_line(pt(3.5, 7.5), pt(12.0, 12.0), &sp);
            c.draw_line(pt(20.5, 7.5), pt(12.0, 12.0), &sp);
            c.draw_line(pt(12.0, 12.0), pt(12.0, 21.0), &sp);
        }
        Icon::Shield => {
            let mut pb = PathBuilder::new();
            pb.move_to(pt(12.0, 3.0));
            pb.line_to(pt(20.0, 6.2));
            pb.line_to(pt(20.0, 12.2));
            pb.quad_to(pt(20.0, 17.6), pt(12.0, 21.2));
            pb.quad_to(pt(4.0, 17.6), pt(4.0, 12.2));
            pb.line_to(pt(4.0, 6.2));
            pb.close();
            c.draw_path(&pb.detach(), &sp);
        }
    }
}
