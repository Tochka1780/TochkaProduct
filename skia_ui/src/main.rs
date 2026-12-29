#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code, unused_imports, unused_variables, clippy::too_many_arguments)]

mod builds;
mod crosshair;
mod theme;
mod tools;
mod tools_ui;
mod ui;
mod updater;

use arboard::Clipboard;
use skia_safe::{
    gradient, surfaces, Canvas, Color, Color4f, ColorType, ImageInfo, Paint, PaintStyle,
    PathBuilder, PathEffect, Point, RRect, Rect, TileMode,
};
use softbuffer::{Context, Surface as SoftSurface};
use std::num::NonZeroU32;
use std::rc::Rc;
use theme::{draw_brand_mark_animated, draw_icon, palette, FontKind, Fonts, Icon};
use ui::{
    button_width, card, contains, draw_button, draw_checkbox, draw_dropdown,
    draw_dropdown_colored, draw_overlays, draw_scrollbar, draw_slider, draw_text,
    draw_text_input, draw_text_right, draw_text_right_trunc, draw_text_trunc, ease_out_cubic,
    exp_lerp, fill_rect, fill_rrect, hash_id, hash_id2, hline, panel, soft_shadow, stroke_rrect,
    BtnStyle, CursorHint, InputState, KeyEvent, OpenContextMenu,
};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Window, WindowId, WindowLevel};

include!("backend.rs");

#[derive(Debug, Clone, Copy)]
enum UserEvent {
    Wake,
}

fn catmull_rom_smooth(pts: &[Point], steps_per_seg: usize) -> Vec<Point> {
    if pts.len() < 3 || steps_per_seg <= 1 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity((pts.len() - 1) * steps_per_seg + 1);
    let last = pts.len() - 1;
    for i in 0..last {
        let p0 = if i == 0 { pts[0] } else { pts[i - 1] };
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = if i + 2 <= last { pts[i + 2] } else { pts[last] };
        for s in 0..steps_per_seg {
            let t = s as f32 / steps_per_seg as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let x = 0.5
                * ((2.0 * p1.x)
                    + (-p0.x + p2.x) * t
                    + (2.0 * p0.x - 5.0 * p1.x + 4.0 * p2.x - p3.x) * t2
                    + (-p0.x + 3.0 * p1.x - 3.0 * p2.x + p3.x) * t3);
            let y = 0.5
                * ((2.0 * p1.y)
                    + (-p0.y + p2.y) * t
                    + (2.0 * p0.y - 5.0 * p1.y + 4.0 * p2.y - p3.y) * t2
                    + (-p0.y + 3.0 * p1.y - 3.0 * p2.y + p3.y) * t3);
            out.push(Point::new(x, y));
        }
    }
    out.push(pts[last]);
    out
}

fn draw_price_chart(
    c: &Canvas,
    fonts: &Fonts,
    inp: &mut InputState,
    rect: Rect,
    lot: &Lot,
    period: ChartPeriod,
    reveal: f32,
) {
    let series = generate_price_series(lot, period);
    let min_val = series.iter().map(|(_, v)| *v).min().unwrap_or(0);
    let max_val = series.iter().map(|(_, v)| *v).max().unwrap_or(100);
    let buyout_unit = f64_to_i64(lot_effective_unit_price(lot));

    // Summary row above plot
    let mut sx = rect.left;
    for (txt, col) in [
        (format!("Мин {}", format_num(min_val)), palette::TEXT_MUTED),
        (format!("Макс {}", format_num(max_val)), palette::TEXT_MUTED),
        (
            format!("Выкуп {}", format_num(buyout_unit)),
            palette::TEXT_SECONDARY,
        ),
    ] {
        draw_text(c, fonts, &txt, sx, rect.top, 16.0, FontKind::Mono, 12.0, col);
        sx += fonts.measure(FontKind::Mono, 12.0, &txt) + 16.0;
    }

    let outer = Rect::from_xywh(
        rect.left,
        rect.top + 24.0,
        rect.width(),
        (rect.height() - 24.0).max(120.0),
    );
    panel(c, outer, 8.0, palette::BG_INNER, palette::HAIRLINE);
    if series.len() < 2 {
        return;
    }

    let plot = Rect::from_ltrb(
        outer.left + 54.0,
        outer.top + 16.0,
        outer.right - 16.0,
        outer.bottom - 28.0,
    );
    if plot.width() <= 10.0 || plot.height() <= 10.0 {
        return;
    }

    let s_min = min_val as f64;
    let s_max = max_val as f64;
    let span = (s_max - s_min).max(1.0);
    let bu_f = buyout_unit as f64;
    let show_ref = bu_f > 0.0 && bu_f >= s_min - span * 0.6 && bu_f <= s_max + span * 0.6;
    let scale = create_axis_scale(
        if show_ref { s_min.min(bu_f) } else { s_min },
        if show_ref { s_max.max(bu_f) } else { s_max },
    );
    let y_min = scale.min;
    let y_max = if scale.max > y_min {
        scale.max
    } else {
        y_min + 1.0
    };

    // Grid & Y labels
    for i in 0..=scale.intervals {
        let frac = i as f32 / scale.intervals as f32;
        let y = plot.top + frac * plot.height();
        hline(c, plot.left, plot.right, y, palette::HAIRLINE);
        let val = (scale.max - scale.step * f64::from(i as u32)).max(0.0);
        draw_text_right(
            c,
            fonts,
            &format_axis_step(val, scale.step),
            plot.left - 8.0,
            y - 8.0,
            16.0,
            FontKind::Mono,
            11.0,
            palette::TEXT_MUTED,
        );
    }

    // X labels
    for idx in [0usize, series.len() / 2, series.len() - 1] {
        let frac = idx as f32 / (series.len() - 1) as f32;
        let x = plot.left + frac * plot.width();
        let lbl = &series[idx].0;
        let lw = fonts.measure(FontKind::Mono, 11.0, lbl);
        let lx = if idx == 0 {
            x
        } else if idx == series.len() - 1 {
            x - lw
        } else {
            x - lw * 0.5
        };
        draw_text(
            c,
            fonts,
            lbl,
            lx,
            plot.bottom + 6.0,
            16.0,
            FontKind::Mono,
            11.0,
            palette::TEXT_MUTED,
        );
    }

    let pts: Vec<Point> = series
        .iter()
        .enumerate()
        .map(|(i, (_, v))| {
            let tx = i as f32 / (series.len() - 1) as f32;
            let ty = ((*v as f64 - y_min) / (y_max - y_min)).clamp(0.0, 1.0) as f32;
            Point::new(
                plot.left + tx * plot.width(),
                plot.bottom - ty * plot.height(),
            )
        })
        .collect();

    let smooth: Vec<Point> = catmull_rom_smooth(&pts, 6)
        .into_iter()
        .map(|pt| Point::new(pt.x, pt.y.clamp(plot.top, plot.bottom)))
        .collect();

    let reveal = reveal.clamp(0.0, 1.0);
    let rev_x = plot.left + plot.width() * reveal;
    let animating = reveal < 0.999;

    if animating {
        c.save();
        c.clip_rect(
            Rect::from_ltrb(plot.left - 2.0, plot.top - 10.0, rev_x + 2.0, plot.bottom + 2.0),
            None,
            true,
        );
    }

    // Terracotta gradient area under smooth curve
    if let (Some(&first), Some(&last)) = (smooth.first(), smooth.last()) {
        let mut area = PathBuilder::new();
        area.move_to(Point::new(first.x, plot.bottom));
        for pt in &smooth {
            area.line_to(*pt);
        }
        area.line_to(Point::new(last.x, plot.bottom));
        area.close();

        let colors = [
            Color4f::from(Color::from_argb(54, 217, 119, 87)),
            Color4f::from(Color::from_argb(0, 217, 119, 87)),
        ];
        let grad = gradient::Gradient::new(
            gradient::Colors::new_evenly_spaced(&colors, TileMode::Clamp, None),
            gradient::Interpolation::default(),
        );
        if let Some(sh) = gradient::shaders::linear_gradient(
            (Point::new(0.0, plot.top), Point::new(0.0, plot.bottom)),
            &grad,
            None,
        ) {
            let mut ap = Paint::default();
            ap.set_anti_alias(true);
            ap.set_shader(sh);
            c.draw_path(&area.detach(), &ap);
        }
    }

    // Dashed buyout reference line (drawn behind curve)
    let buyout_ref_y = if show_ref {
        let ty = ((bu_f - y_min) / (y_max - y_min)).clamp(0.0, 1.0) as f32;
        let ref_y = plot.bottom - ty * plot.height();
        let mut dp = Paint::default();
        dp.set_anti_alias(false);
        dp.set_style(PaintStyle::Stroke);
        dp.set_stroke_width(1.0);
        dp.set_color(Color::from_argb(104, 236, 234, 228));
        dp.set_path_effect(PathEffect::dash(&[4.0, 4.0], 0.0));
        c.draw_line(Point::new(plot.left, ref_y), Point::new(plot.right, ref_y), &dp);
        Some(ref_y)
    } else {
        None
    };

    // Smooth terracotta line
    let mut lp = PathBuilder::new();
    for (i, pt) in smooth.iter().enumerate() {
        if i == 0 {
            lp.move_to(*pt);
        } else {
            lp.line_to(*pt);
        }
    }
    let mut line_paint = Paint::default();
    line_paint.set_anti_alias(true);
    line_paint.set_style(PaintStyle::Stroke);
    line_paint.set_stroke_width(2.0);
    line_paint.set_color(palette::ACCENT);
    c.draw_path(&lp.detach(), &line_paint);

    if animating {
        c.restore();
        // Leading dot riding the curve as it draws left-to-right
        let lead = smooth
            .iter()
            .copied()
            .min_by(|a, b| (a.x - rev_x).abs().total_cmp(&(b.x - rev_x).abs()));
        if let Some(tip_pt) = lead {
            let mut dp = Paint::default();
            dp.set_anti_alias(true);
            dp.set_color(Color::from_argb(56, 217, 119, 87));
            c.draw_circle(tip_pt, 8.5, &dp);
            dp.set_color(palette::BG_INNER);
            c.draw_circle(tip_pt, 5.0, &dp);
            dp.set_color(palette::ACCENT);
            c.draw_circle(tip_pt, 3.5, &dp);
        }
    } else if let Some(&last_pt) = pts.last() {
        // End dot + subtle halo ring
        let mut dp = Paint::default();
        dp.set_anti_alias(true);
        dp.set_color(Color::from_argb(46, 217, 119, 87));
        c.draw_circle(last_pt, 8.0, &dp);
        dp.set_color(palette::BG_INNER);
        c.draw_circle(last_pt, 5.0, &dp);
        dp.set_color(palette::ACCENT);
        c.draw_circle(last_pt, 3.5, &dp);
    }

    // Buyout pill label drawn on top of curve so the line never cuts through it
    if let Some(ref_y) = buyout_ref_y {
        let pill_alpha = ((reveal - 0.55) / 0.45).clamp(0.0, 1.0);
        if pill_alpha > 0.02 {
            let badge_txt = "выкуп";
            let bw = fonts.measure(FontKind::Mono, 11.0, badge_txt) + 12.0;
            let bh = 18.0;
            let left_sample = pts
                .iter()
                .take(3)
                .map(|p| (p.y - ref_y).abs())
                .fold(f32::INFINITY, f32::min);
            let right_sample = pts
                .iter()
                .rev()
                .take(3)
                .map(|p| (p.y - ref_y).abs())
                .fold(f32::INFINITY, f32::min);
            let bx = if right_sample > left_sample + 8.0 {
                plot.right - bw - 10.0
            } else {
                plot.left + 6.0
            };
            let nearby_avg = if bx > plot.center_x() {
                let s = &pts[pts.len().saturating_sub(3)..];
                s.iter().map(|p| p.y).sum::<f32>() / s.len().max(1) as f32
            } else {
                let s = &pts[..pts.len().min(3)];
                s.iter().map(|p| p.y).sum::<f32>() / s.len().max(1) as f32
            };
            let place_below = nearby_avg < ref_y && ref_y + bh + 4.0 <= plot.bottom;
            let by = if place_below {
                ref_y + 4.0
            } else {
                (ref_y - bh - 4.0).clamp(plot.top + 2.0, (plot.bottom - bh).max(plot.top + 2.0))
            };
            let br = Rect::from_xywh(bx, by, bw, bh);
            let use_layer = pill_alpha < 0.995;
            if use_layer {
                c.save_layer_alpha_f(Some(br.with_outset((4.0, 4.0))), pill_alpha);
            }
            panel(c, br, 4.0, palette::BG_CARD, palette::HAIRLINE_STRONG);
            draw_text(
                c,
                fonts,
                badge_txt,
                br.left + 6.0,
                br.top,
                br.height(),
                FontKind::Mono,
                11.0,
                palette::TEXT_SECONDARY,
            );
            if use_layer {
                c.restore();
            }
        }
    }

    // Hover crosshair & tooltip
    if inp.hovered(plot) {
        let rel_x = ((inp.mouse_pos.x - plot.left) / plot.width()).clamp(0.0, 1.0);
        let idx = (rel_x * (pts.len() - 1) as f32).round() as usize;
        let idx = idx.min(pts.len() - 1);
        let pt = pts[idx];
        let (ref lbl, price_val) = series[idx];
        let delta = price_val.saturating_sub(buyout_unit);

        let mut cp = Paint::default();
        cp.set_color(Color::from_argb(72, 236, 234, 228));
        cp.set_stroke_width(1.0);
        c.draw_line(Point::new(pt.x, plot.top), Point::new(pt.x, plot.bottom), &cp);
        cp.set_anti_alias(true);
        cp.set_color(palette::BG_INNER);
        c.draw_circle(pt, 6.0, &cp);
        cp.set_color(palette::ACCENT);
        c.draw_circle(pt, 4.0, &cp);

        let tw = 152.0;
        let th = 64.0;
        let tx = if pt.x + 12.0 + tw <= outer.right - 8.0 {
            pt.x + 12.0
        } else {
            (pt.x - tw - 12.0).max(outer.left + 8.0)
        };
        let ty = (pt.y - th - 8.0).max(outer.top + 8.0);
        let tip = Rect::from_xywh(tx, ty, tw, th);
        soft_shadow(c, tip, 8.0, 10.0, 4.0, 115);
        panel(c, tip, 8.0, palette::BG_RAISED, palette::HAIRLINE_STRONG);
        hline(c, tip.left + 8.0, tip.right - 8.0, tip.top + 1.0, palette::HIGHLIGHT_TOP);
        draw_text(
            c,
            fonts,
            lbl,
            tip.left + 12.0,
            tip.top + 8.0,
            14.0,
            FontKind::Mono,
            11.0,
            palette::TEXT_MUTED,
        );
        draw_text(
            c,
            fonts,
            &format_num(price_val),
            tip.left + 12.0,
            tip.top + 24.0,
            16.0,
            FontKind::Mono,
            13.0,
            palette::TEXT_PRIMARY,
        );
        draw_text(
            c,
            fonts,
            &format!("{} к выкупу", format_signed(delta)),
            tip.left + 12.0,
            tip.top + 42.0,
            14.0,
            FontKind::Mono,
            11.0,
            if delta >= 0 {
                palette::POSITIVE
            } else {
                palette::NEGATIVE
            },
        );
    }
}

struct TochkaSkiaApp {
    state: AppState,
    fonts: Fonts,
    inp: InputState,
    wake: WakeHandle,
    window: Option<Rc<Window>>,
    soft_surface: Option<SoftSurface<Rc<Window>, Rc<Window>>>,
    clipboard: Option<Clipboard>,
    modifiers: ModifiersState,
    last_cursor: CursorIcon,
    // Animation state (strictly finite, zero-idle-CPU)
    boot_at: Instant,
    last_frame: Instant,
    nav_anim_x: f32,
    nav_anim_w: f32,
    nav_anim_init: bool,
    last_tab: NavTab,
    tab_changed_at: Instant,
    last_selected_fp: Option<String>,
    details_changed_at: Instant,
    last_chart_key: Option<(String, ChartPeriod)>,
    chart_anim_start: Instant,
    sel_bar_y: f32,
    sel_bar_init: bool,
    filter_h_anim: f32,
    copy_flash: Option<(String, Instant)>,
    // Custom crosshair overlay
    crosshair_cfg: crosshair::CrosshairConfig,
    crosshair_overlay: crosshair::OverlayWindow,
    crosshair_img: Option<skia_safe::Image>,
    crosshair_loaded_path: String,
    crosshair_err: Option<String>,
    crosshair_preview_bg: u8,
    crosshair_preset_name: String,
    crosshair_synced: bool,
    crosshair_save_pending: bool,
    // Builds calculator (EXBO stalzone-database)
    builds: builds::BuildsState,
    builds_buff_show_all: bool,
    tools: tools::ToolsState,
    updater: updater::UpdaterState,
}

impl TochkaSkiaApp {
    fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        let now = Instant::now();
        let wake: WakeHandle = Arc::new(move || {
            let _ = proxy.send_event(UserEvent::Wake);
        });
        let ch_path = config_path().with_file_name("crosshair.json");
        let ch_cfg = crosshair::load_crosshair_config(&ch_path);
        let (ch_img, ch_loaded, ch_err) = if !ch_cfg.params.image_path.trim().is_empty() {
            match crosshair::load_custom_image(&ch_cfg.params.image_path) {
                Ok(img) => (Some(img), ch_cfg.params.image_path.clone(), None),
                Err(e) => (None, ch_cfg.params.image_path.clone(), Some(e)),
            }
        } else {
            (None, String::new(), None)
        };
        Self {
            state: AppState::new(),
            fonts: Fonts::load(),
            inp: InputState::default(),
            wake: wake.clone(),
            window: None,
            soft_surface: None,
            clipboard: Clipboard::new().ok(),
            modifiers: ModifiersState::empty(),
            last_cursor: CursorIcon::Default,
            boot_at: now,
            last_frame: now,
            nav_anim_x: 0.0,
            nav_anim_w: 0.0,
            nav_anim_init: false,
            last_tab: NavTab::Lots,
            tab_changed_at: now - Duration::from_secs(1),
            last_selected_fp: None,
            details_changed_at: now - Duration::from_secs(1),
            last_chart_key: None,
            chart_anim_start: now - Duration::from_secs(1),
            sel_bar_y: 0.0,
            sel_bar_init: false,
            filter_h_anim: 84.0,
            copy_flash: None,
            crosshair_cfg: ch_cfg,
            crosshair_overlay: crosshair::OverlayWindow::default(),
            crosshair_img: ch_img,
            crosshair_loaded_path: ch_loaded,
            crosshair_err: ch_err,
            crosshair_preview_bg: 0,
            crosshair_preset_name: String::new(),
            crosshair_synced: false,
            crosshair_save_pending: false,
            builds: {
                let base_dir = config_path()
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("."));
                builds::BuildsState::init(&base_dir)
            },
            builds_buff_show_all: false,
            tools: {
                let base_dir = config_path()
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("."));
                tools::ToolsState::init(&base_dir)
            },
            updater: updater::UpdaterState::init(wake.clone()),
        }
    }

    fn draw_update_banner(&mut self, c: &Canvas, w: f32, top_y: f32) -> f32 {
        if self.updater.dismissed {
            return 0.0;
        }
        let status = self.updater.status.clone();
        if matches!(status, updater::UpdateStatus::Idle) {
            return 0.0;
        }

        let bar_h = 40.0;
        let bar = Rect::from_xywh(16.0, top_y + 8.0, w - 32.0, bar_h);
        panel(c, bar, 10.0, palette::BG_INNER, palette::HAIRLINE_STRONG);

        match status {
            updater::UpdateStatus::Available(info) => {
                let mb = info.size as f64 / (1024.0 * 1024.0);
                let msg = if mb > 0.1 {
                    format!("Доступно обновление v{} ({mb:.1} МБ)", info.version)
                } else {
                    format!("Доступно обновление v{}", info.version)
                };
                draw_text(
                    c,
                    &self.fonts,
                    &msg,
                    bar.left + 14.0,
                    bar.top,
                    bar_h,
                    FontKind::Semi,
                    13.0,
                    palette::TEXT_PRIMARY,
                );
                let close_r = Rect::from_xywh(bar.right - 34.0, bar.top + 6.0, 28.0, 28.0);
                if draw_button(
                    c,
                    &self.fonts,
                    &mut self.inp,
                    close_r,
                    Some(Icon::Close),
                    "",
                    BtnStyle::Ghost,
                    true,
                ) {
                    self.updater.dismissed = true;
                }
                let btn_w = button_width(&self.fonts, None, "Обновить", 96.0);
                let btn_r = Rect::from_xywh(close_r.left - 8.0 - btn_w, bar.top + 6.0, btn_w, 28.0);
                if draw_button(
                    c,
                    &self.fonts,
                    &mut self.inp,
                    btn_r,
                    None,
                    "Обновить",
                    BtnStyle::Accent,
                    true,
                ) {
                    self.updater.start_download(info);
                }
            }
            updater::UpdateStatus::Downloading { done, total, .. } => {
                let pct = if total > 0 {
                    (done as f64 / total as f64 * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                };
                let msg = format!(
                    "Загрузка обновления: {:.1} / {:.1} МБ ({pct:.0}%)",
                    done as f64 / (1024.0 * 1024.0),
                    total as f64 / (1024.0 * 1024.0),
                );
                draw_text(
                    c,
                    &self.fonts,
                    &msg,
                    bar.left + 14.0,
                    bar.top,
                    bar_h,
                    FontKind::Semi,
                    13.0,
                    palette::TEXT_PRIMARY,
                );
                // Progress track on right side
                let track = Rect::from_xywh(bar.right - 216.0, bar.center_y() - 3.0, 200.0, 6.0);
                fill_rrect(c, track, 3.0, palette::BG_HOVER);
                let fw = (track.width() * (pct as f32 / 100.0)).max(4.0);
                fill_rrect(
                    c,
                    Rect::from_xywh(track.left, track.top, fw, track.height()),
                    3.0,
                    palette::TEXT_PRIMARY,
                );
                self.inp.needs_anim_frame = true;
            }
            updater::UpdateStatus::Error { info, message } => {
                draw_text_trunc(
                    c,
                    &self.fonts,
                    &message,
                    bar.left + 14.0,
                    bar.top,
                    bar_h,
                    (bar.width() - 160.0).max(120.0),
                    FontKind::Ui,
                    12.5,
                    palette::NEGATIVE_TEXT,
                );
                let close_r = Rect::from_xywh(bar.right - 34.0, bar.top + 6.0, 28.0, 28.0);
                if draw_button(
                    c,
                    &self.fonts,
                    &mut self.inp,
                    close_r,
                    Some(Icon::Close),
                    "",
                    BtnStyle::Ghost,
                    true,
                ) {
                    self.updater.dismissed = true;
                }
                let btn_w = button_width(&self.fonts, None, "Повторить", 96.0);
                let btn_r = Rect::from_xywh(close_r.left - 8.0 - btn_w, bar.top + 6.0, btn_w, 28.0);
                if draw_button(
                    c,
                    &self.fonts,
                    &mut self.inp,
                    btn_r,
                    None,
                    "Повторить",
                    BtnStyle::Default,
                    true,
                ) {
                    self.updater.start_download(info);
                }
            }
            updater::UpdateStatus::Idle => {}
        }

        bar_h + 8.0
    }

    fn reload_crosshair_image(&mut self, path: &str) {
        let trimmed = path.trim().to_string();
        self.crosshair_loaded_path = trimmed.clone();
        if trimmed.is_empty() {
            self.crosshair_img = None;
            self.crosshair_err = None;
            return;
        }
        match crosshair::load_custom_image(&trimmed) {
            Ok(img) => {
                self.crosshair_img = Some(img);
                self.crosshair_err = None;
                self.crosshair_cfg.recent_images.retain(|p| p != &trimmed);
                self.crosshair_cfg.recent_images.insert(0, trimmed);
                self.crosshair_cfg.recent_images.truncate(6);
            }
            Err(e) => {
                self.crosshair_img = None;
                self.crosshair_err = Some(e);
            }
        }
    }

    fn save_and_sync_crosshair(&mut self) {
        self.crosshair_overlay
            .update(&self.crosshair_cfg, self.crosshair_img.as_ref());
        self.crosshair_synced = true;
        if self.inp.active_slider.is_some() && self.inp.mouse_down {
            self.crosshair_save_pending = true;
        } else {
            let ch_path = config_path().with_file_name("crosshair.json");
            crosshair::save_crosshair_config(&ch_path, &self.crosshair_cfg);
            self.crosshair_save_pending = false;
        }
    }

    fn sync_control_flow(&self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let mut wake_at: Option<Instant> = None;
        let mut push_wake = |t: Instant| {
            wake_at = Some(match wake_at {
                Some(prev) => prev.min(t),
                None => t,
            });
        };
        if self.inp.needs_anim_frame {
            push_wake(now + Duration::from_millis(16));
        }
        for t in &self.state.toasts {
            let out_start = t.expires_at.checked_sub(Duration::from_millis(240)).unwrap_or(t.expires_at);
            if out_start > now {
                push_wake(out_start);
            } else if t.expires_at > now {
                push_wake(now + Duration::from_millis(16));
            }
        }
        if let Some((_, exp)) = &self.copy_flash {
            if *exp > now {
                push_wake(*exp);
            }
        }
        if let Some(t) = wake_at {
            event_loop.set_control_flow(ControlFlow::WaitUntil(t));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn drain_background(&mut self) {
        self.state.poll_extra_msgs();
        if !self.state.catalog_requested {
            self.state.catalog_requested = true;
            if self.state.cfg.mode.eq_ignore_ascii_case("aigex")
                || self.state.cfg.mode.eq_ignore_ascii_case("exbo")
                || self.state.cfg.mode.eq_ignore_ascii_case("railway")
            {
                self.state.load_catalog(self.wake.clone());
            }
            if !self.state.emission_loading {
                self.state.emission_loading = true;
                self.state.emission_status = "Запрос к EXBO API".into();
                self.state.spawn_extra(self.wake.clone(), |agent, cfg| {
                    ExboExtraMsg::Emission(fetch_exbo_emission(agent, cfg))
                });
            }
            if !self.state.clans_loading {
                self.state.clans_loading = true;
                self.state.clans_status = "Загрузка кланов RU".into();
                self.state.spawn_extra(self.wake.clone(), |agent, cfg| {
                    ExboExtraMsg::Clans(fetch_exbo_clans_all(agent, cfg))
                });
            }
            if self.state.config_error.is_none() {
                self.state.start_polling(self.wake.clone());
            }
        }

        let mut categories_updated = false;
        let mut pending_cat = Vec::new();
        if let Some(rx) = &self.state.catalog_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    PollMsg::CategoriesLoaded(cats) => {
                        if !cats.is_empty() {
                            self.state.categories = cats;
                            categories_updated = true;
                        }
                    }
                    PollMsg::CatalogLoaded(items, meta) => pending_cat.push((items, meta)),
                    PollMsg::Status(s) => {
                        if self.state.config_error.is_none() {
                            self.state.status = s;
                        }
                    }
                    PollMsg::NewLot(_) | PollMsg::ScanProgress { .. } => {}
                }
            }
        }
        for (items, meta) in pending_cat {
            self.state.apply_catalog(items, meta, true);
        }
        if categories_updated {
            self.state.update_attribute_visibility();
            self.state.sync_aigex_query(false);
        }

        let mut batch_new = 0usize;
        let mut new_lots = Vec::new();
        let mut poll_cat = Vec::new();
        if let Some(rx) = &self.state.rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    PollMsg::NewLot(lot) => new_lots.push(lot),
                    PollMsg::ScanProgress { text, scanned } => {
                        self.state.scanned_items += scanned;
                        if self.state.config_error.is_none() {
                            self.state.status = text;
                        }
                    }
                    PollMsg::Status(s) => {
                        if self.state.config_error.is_none() {
                            self.state.status = s;
                        }
                    }
                    PollMsg::CatalogLoaded(items, meta) => poll_cat.push((items, meta)),
                    PollMsg::CategoriesLoaded(_) => {}
                }
            }
        }
        for (items, meta) in poll_cat {
            self.state.apply_catalog(items, meta, false);
        }
        for mut lot in new_lots {
            self.state.enrich_lot_from_catalog(&mut lot);
            if lot.updated_at.is_empty() {
                lot.updated_at = format_utc_hms();
            }
            if lot.profit > 0 {
                if self.state.toasts.len() >= 3 {
                    self.state.toasts.remove(0);
                }
                let now = Instant::now();
                self.state.toasts.push(Toast {
                    lot: lot.clone(),
                    created_at: now,
                    expires_at: now
                        + Duration::from_secs(self.state.cfg.toast_duration_sec.max(1)),
                });
                batch_new += 1;
            }
            self.state.lots.push(lot);
            self.state.found_lots += 1;
            if self.state.lots.len() > 2500 {
                self.state.lots.sort_by(|a, b| b.profit.cmp(&a.profit));
                self.state.lots.truncate(2000);
            }
        }
        if batch_new > 0 && self.state.cfg.sound_enabled {
            play_beep();
        }
        let now = Instant::now();
        self.state.toasts.retain(|t| t.expires_at > now);
        self.builds.poll_msgs();
        self.tools.poll_msgs();
    }

    fn render_frame(&mut self) {
        self.drain_background();
        if !self.crosshair_synced && self.crosshair_cfg.enabled {
            self.crosshair_overlay
                .update(&self.crosshair_cfg, self.crosshair_img.as_ref());
            self.crosshair_synced = true;
        }

        let Some(win) = self.window.clone() else {
            return;
        };
        let Some(mut surf) = self.soft_surface.take() else {
            return;
        };
        let phys = win.inner_size();
        if phys.width == 0 || phys.height == 0 {
            self.soft_surface = Some(surf);
            return;
        }
        let (Some(pw), Some(ph)) = (NonZeroU32::new(phys.width), NonZeroU32::new(phys.height))
        else {
            self.soft_surface = Some(surf);
            return;
        };
        let dpr = win.scale_factor() as f32;
        let w = phys.width as f32 / dpr;
        let h = phys.height as f32 / dpr;

        let _ = surf.resize(pw, ph);
        let mut buffer = match surf.buffer_mut() {
            Ok(b) => b,
            Err(_) => {
                self.soft_surface = Some(surf);
                return;
            }
        };
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(buffer.as_mut_ptr() as *mut u8, buffer.len() * 4)
        };
        let info = ImageInfo::new(
            (phys.width as i32, phys.height as i32),
            ColorType::BGRA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let Some(mut skia_surf) =
            surfaces::wrap_pixels(&info, pixels, phys.width as usize * 4, None)
        else {
            drop(buffer);
            self.soft_surface = Some(surf);
            return;
        };
        let c = skia_surf.canvas();
        c.save();
        c.scale((dpr, dpr));
        c.clear(palette::BG_CANVAS);

        let now = Instant::now();
        let dt = now.saturating_duration_since(self.last_frame).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame = now;
        self.inp.frame_now = now;
        self.inp.dt = dt;
        self.inp.begin_frame();
        if self.copy_flash.as_ref().is_some_and(|(_, exp)| *exp <= now) {
            self.copy_flash = None;
        }
        self.inp.shift_held = self.modifiers.shift_key();
        self.inp.ctrl_held = self.modifiers.control_key();

        let mut toggle_aot = false;
        let mut reload_catalog = false;
        let mut catalog_add: Option<String> = None;
        let mut catalog_remove: Option<String> = None;

        // ---------- TOP NAV ----------
        let nav_h = 56.0;
        self.draw_top_nav(c, w, nav_h, &mut toggle_aot);

        // ---------- UPDATE BANNER ----------
        self.updater.poll();
        let update_h = self.draw_update_banner(c, w, nav_h);

        // ---------- STATUS BAR ----------
        let status_h = 32.0;
        self.draw_status_bar(c, w, h - status_h, status_h);

        // ---------- CENTRAL CONTENT (subtle fade + rise on tab switch) ----------
        if self.state.active_tab != self.last_tab {
            self.last_tab = self.state.active_tab;
            self.tab_changed_at = now;
        }
        let tab_p = ease_out_cubic(now.saturating_duration_since(self.tab_changed_at).as_secs_f32() / 0.20);
        if tab_p < 0.999 {
            self.inp.needs_anim_frame = true;
        }
        let content = Rect::from_ltrb(16.0, nav_h + update_h + 12.0, w - 16.0, h - status_h - 12.0);
        let tab_layer = tab_p < 0.995;
        if tab_layer {
            c.save_layer_alpha_f(Some(content.with_outset((12.0, 16.0))), tab_p);
            c.translate((0.0, (1.0 - tab_p) * 8.0));
        }
        match self.state.active_tab {
            NavTab::Lots => {
                self.draw_lots_workspace(
                    c,
                    content,
                    &mut catalog_add,
                    &mut catalog_remove,
                    &mut reload_catalog,
                );
            }
            tab => {
                card(c, content, 12.0, palette::BG_CARD, palette::HAIRLINE);
                let inner = content.with_inset((16.0, 16.0));
                draw_text(
                    c,
                    &self.fonts,
                    tab.label(),
                    inner.left,
                    inner.top,
                    32.0,
                    FontKind::Semi,
                    22.0,
                    palette::TEXT_PRIMARY,
                );
                let back_w = button_width(&self.fonts, Some(Icon::ArrowLeft), "К лотам", 96.0);
                let back_rect = Rect::from_xywh(inner.right - back_w, inner.top, back_w, 32.0);
                if draw_button(
                    c,
                    &self.fonts,
                    &mut self.inp,
                    back_rect,
                    Some(Icon::ArrowLeft),
                    "К лотам",
                    BtnStyle::Default,
                    true,
                ) {
                    self.state.active_tab = NavTab::Lots;
                }
                hline(c, inner.left, inner.right, inner.top + 44.0, palette::HAIRLINE);
                let body = Rect::from_ltrb(inner.left, inner.top + 56.0, inner.right, inner.bottom);
                match tab {
                    NavTab::Emission => self.draw_emission_tab(c, body),
                    NavTab::Clans => self.draw_clans_tab(c, body),
                    NavTab::Profile => self.draw_profile_tab(c, body),
                    NavTab::Accounting => self.draw_accounting_tab(c, body),
                    NavTab::Tools => {
                        self.draw_tools_tab(c, body, &mut catalog_add, &mut catalog_remove, &mut reload_catalog)
                    }
                    NavTab::Crosshair => self.draw_crosshair_tab(c, body),
                    NavTab::Builds => self.draw_builds_tab(c, body),
                    _ => {
                        let badge = Rect::from_xywh(body.center_x() - 22.0, body.center_y() - 56.0, 44.0, 44.0);
                        panel(c, badge, 10.0, palette::BG_RAISED, palette::HAIRLINE);
                        draw_icon(c, Icon::Sliders, badge.center_x(), badge.center_y(), 18.0, palette::TEXT_MUTED);
                        let msg = format!("Раздел «{}» в разработке", tab.label());
                        let mw = self.fonts.measure(FontKind::Semi, 14.0, &msg);
                        draw_text(
                            c,
                            &self.fonts,
                            &msg,
                            body.center_x() - mw * 0.5,
                            badge.bottom + 14.0,
                            22.0,
                            FontKind::Semi,
                            14.0,
                            palette::TEXT_PRIMARY,
                        );
                        let sub = "Мониторинг аукциона доступен во вкладке «Лоты»";
                        let sw = self.fonts.measure(FontKind::Ui, 13.0, sub);
                        draw_text(
                            c,
                            &self.fonts,
                            sub,
                            body.center_x() - sw * 0.5,
                            badge.bottom + 40.0,
                            20.0,
                            FontKind::Ui,
                            13.0,
                            palette::TEXT_MUTED,
                        );
                    }
                }
            }
        }
        if tab_layer {
            c.restore();
        }

        // ---------- TOASTS ----------
        self.draw_toasts(c, w, h - status_h);

        // ---------- BUILDS MODAL PICKER ----------
        let in_builds = self.state.active_tab == NavTab::Builds
            || (self.state.active_tab == NavTab::Tools
                && self.tools.active == tools::ToolSection::Builds);
        if in_builds && self.builds.picker.is_some() {
            self.draw_build_picker_overlay(c, w, h);
        }

        // ---------- OVERLAYS (Dropdowns / Menus / Tooltips) ----------
        draw_overlays(c, &self.fonts, &mut self.inp, w, h);

        c.restore();
        drop(skia_surf);
        let _ = buffer.present();
        self.soft_surface = Some(surf);

        // Post-frame actions
        if toggle_aot {
            self.state.always_on_top = !self.state.always_on_top;
            win.set_window_level(if self.state.always_on_top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            });
        }
        if reload_catalog {
            self.state.load_catalog(self.wake.clone());
        }
        if let Some(id) = catalog_add {
            if !self.state.cfg.watch_items.contains(&id) {
                self.state.cfg.watch_items.push(id);
                self.state.sync_watch_items();
                self.state.persist_config();
            }
        }
        if let Some(id) = catalog_remove {
            self.state.cfg.watch_items.retain(|x| x != &id);
            self.state.sync_watch_items();
            self.state.persist_config();
        }
        if let Some(text) = self.inp.pending_copy.take() {
            if let Some(cb) = self.clipboard.as_mut() {
                let _ = cb.set_text(text.clone());
            }
            self.copy_flash = Some((text, now + Duration::from_millis(1100)));
        }
        let target_cursor = match self.inp.cursor_hint {
            CursorHint::Default => CursorIcon::Default,
            CursorHint::Pointer => CursorIcon::Pointer,
            CursorHint::Text => CursorIcon::Text,
        };
        if target_cursor != self.last_cursor {
            win.set_cursor(target_cursor);
            self.last_cursor = target_cursor;
        }
        self.inp.end_frame();
    }

    fn draw_top_nav(&mut self, c: &Canvas, w: f32, nav_h: f32, toggle_aot: &mut bool) {
        fill_rect(c, Rect::from_xywh(0.0, 0.0, w, nav_h), palette::BG_DEEP);
        hline(c, 0.0, w, nav_h - 1.0, palette::HAIRLINE);

        let boot_t = (self.inp.frame_now.saturating_duration_since(self.boot_at).as_secs_f32() / 0.45).clamp(0.0, 1.0);
        if boot_t < 0.999 {
            self.inp.needs_anim_frame = true;
        }
        draw_brand_mark_animated(c, 16.0, (nav_h - 20.0) * 0.5, 20.0, boot_t);
        draw_text(
            c,
            &self.fonts,
            "TochkaProduct",
            44.0,
            0.0,
            nav_h,
            FontKind::Semi,
            16.0,
            palette::TEXT_PRIMARY,
        );

        let tabs = [
            NavTab::Lots,
            NavTab::Emission,
            NavTab::Clans,
            NavTab::Profile,
            NavTab::Accounting,
            NavTab::Tools,
            NavTab::Crosshair,
        ];
        let mut tx = 44.0 + self.fonts.measure(FontKind::Semi, 16.0, "TochkaProduct") + 28.0;
        let mut tab_rects: Vec<(NavTab, Rect)> = Vec::with_capacity(tabs.len());
        let mut target_x = tx;
        let mut target_w = 56.0;
        for tab in tabs {
            let tw = button_width(&self.fonts, None, tab.label(), 56.0);
            let r = Rect::from_xywh(tx, 12.0, tw, 32.0);
            if self.state.active_tab == tab {
                target_x = r.left;
                target_w = r.width();
            }
            tab_rects.push((tab, r));
            tx += tw + 4.0;
        }

        // Smooth sliding active nav pill & terracotta underline
        if !self.nav_anim_init {
            self.nav_anim_x = target_x;
            self.nav_anim_w = target_w;
            self.nav_anim_init = true;
        } else {
            let dx = (target_x - self.nav_anim_x).abs();
            let dw = (target_w - self.nav_anim_w).abs();
            if dx > 0.25 || dw > 0.25 {
                self.nav_anim_x = exp_lerp(self.nav_anim_x, target_x, 20.0, self.inp.dt);
                self.nav_anim_w = exp_lerp(self.nav_anim_w, target_w, 20.0, self.inp.dt);
                self.inp.needs_anim_frame = true;
            } else {
                self.nav_anim_x = target_x;
                self.nav_anim_w = target_w;
            }
        }
        let pill = Rect::from_xywh(self.nav_anim_x, 12.0, self.nav_anim_w, 32.0);
        panel(c, pill, 8.0, palette::BG_RAISED, palette::HAIRLINE_STRONG);
        hline(c, pill.left + 8.0, pill.right - 8.0, pill.top + 1.0, palette::HIGHLIGHT_BTN);
        let uw = 16.0_f32.min(pill.width() * 0.4);
        fill_rrect(
            c,
            Rect::from_xywh(pill.center_x() - uw * 0.5, pill.bottom - 2.0, uw, 2.0),
            1.0,
            palette::ACCENT,
        );

        for (tab, r) in tab_rects {
            let active = self.state.active_tab == tab;
            if draw_button(
                c,
                &self.fonts,
                &mut self.inp,
                r,
                None,
                tab.label(),
                if active {
                    BtnStyle::NavActive
                } else {
                    BtnStyle::NavInactive
                },
                true,
            ) {
                self.state.active_tab = tab;
            }
        }

        let pin_icon = if self.state.always_on_top {
            Icon::Pin
        } else {
            Icon::ExternalLink
        };
        let pin_w = button_width(&self.fonts, Some(pin_icon), "Поверх окон", 116.0);
        let pin_r = Rect::from_xywh(w - 16.0 - pin_w, 12.0, pin_w, 32.0);
        if draw_button(
            c,
            &self.fonts,
            &mut self.inp,
            pin_r,
            Some(pin_icon),
            "Поверх окон",
            if self.state.always_on_top {
                BtnStyle::Active
            } else {
                BtnStyle::Default
            },
            true,
        ) {
            *toggle_aot = true;
        }
        draw_text_right(
            c,
            &self.fonts,
            "RU",
            pin_r.left - 12.0,
            0.0,
            nav_h,
            FontKind::Mono,
            12.0,
            palette::TEXT_MUTED,
        );
    }

    fn draw_status_bar(&self, c: &Canvas, w: f32, y: f32, h: f32) {
        fill_rect(c, Rect::from_xywh(0.0, y, w, h), palette::BG_DEEP);
        hline(c, 0.0, w, y, palette::HAIRLINE);
        let active = self.state.running.load(Ordering::SeqCst);
        let dot_col = if active {
            palette::POSITIVE
        } else {
            palette::TEXT_MUTED
        };
        let mut p = Paint::default();
        p.set_anti_alias(true);
        p.set_color(dot_col);
        c.draw_circle(Point::new(20.0, y + h * 0.5), 3.0, &p);

        let st_lbl = if active { "Онлайн" } else { "Ожидание" };
        draw_text(c, &self.fonts, st_lbl, 30.0, y, h, FontKind::Semi, 12.0, dot_col);
        let sx = 30.0 + self.fonts.measure(FontKind::Semi, 12.0, st_lbl) + 8.0;
        draw_text(c, &self.fonts, "·", sx, y, h, FontKind::Ui, 12.0, palette::TEXT_MUTED);

        let mode_disp = if self.state.cfg.mode.eq_ignore_ascii_case("aigex") {
            "Tochka"
        } else {
            self.state.cfg.mode.as_str()
        };
        let right_txt = format!(
            "Режим {mode_disp} · Каталог {} · Скан {} · Лотов {}",
            format_num(self.state.catalog_len as i64),
            format_num(self.state.scanned_items as i64),
            format_num(self.state.found_lots as i64)
        );
        let rw = self.fonts.measure(FontKind::Mono, 12.0, &right_txt);
        draw_text(
            c,
            &self.fonts,
            &right_txt,
            w - 16.0 - rw,
            y,
            h,
            FontKind::Mono,
            12.0,
            palette::TEXT_MUTED,
        );
        let max_msg_w = (w - 16.0 - rw - sx - 24.0).max(60.0);
        draw_text_trunc(
            c,
            &self.fonts,
            &self.state.status,
            sx + 10.0,
            y,
            h,
            max_msg_w,
            FontKind::Ui,
            12.0,
            palette::TEXT_SECONDARY,
        );
    }

    fn draw_lots_workspace(
        &mut self,
        c: &Canvas,
        area: Rect,
        catalog_add: &mut Option<String>,
        catalog_remove: &mut Option<String>,
        reload_catalog: &mut bool,
    ) {
        let mut filter_h = 84.0;
        if self.state.show_extra_filters {
            filter_h += 76.0;
        }
        if self.state.show_extra_filters
            && self.state.show_catalog_drawer
            && !self.state.catalog.is_empty()
        {
            filter_h += 140.0;
        }
        if self.state.config_error.is_some() {
            filter_h += 24.0;
        }

        let target_filter_h = filter_h;
        if (self.filter_h_anim - target_filter_h).abs() > 0.5 {
            self.filter_h_anim = exp_lerp(self.filter_h_anim, target_filter_h, 20.0, self.inp.dt);
            if (self.filter_h_anim - target_filter_h).abs() <= 0.5 {
                self.filter_h_anim = target_filter_h;
            } else {
                self.inp.needs_anim_frame = true;
            }
        } else {
            self.filter_h_anim = target_filter_h;
        }

        let filter_rect = Rect::from_xywh(area.left, area.top, area.width(), self.filter_h_anim);
        let animating_filter = (self.filter_h_anim - target_filter_h).abs() > 0.5;
        if animating_filter {
            c.save();
            c.clip_rect(filter_rect.with_outset((0.0, 2.0)), None, true);
        }
        self.draw_filter_card(c, filter_rect, catalog_add, catalog_remove, reload_catalog);
        if animating_filter {
            c.restore();
        }

        let panels_top = filter_rect.bottom + 12.0;
        let panels_h = (area.bottom - panels_top).max(220.0);
        let gap = 12.0;
        let right_w = (area.width() * 0.30).clamp(380.0, 520.0);
        let left_w = (area.width() - right_w - gap).max(400.0);

        let left_rect = Rect::from_xywh(area.left, panels_top, left_w, panels_h);
        let right_rect = Rect::from_xywh(area.left + left_w + gap, panels_top, right_w, panels_h);

        // Filter & sort lots
        let upgrade_lvls = if self.state.show_upgrade_filter {
            upgrade_range(&self.state.upgrade_min_input, &self.state.upgrade_max_input)
        } else {
            Vec::new()
        };
        let active_path = self.state.active_kind_path().map(ToString::to_string);
        let cat_label = self.state.selected_category_label();
        let mut filtered: Vec<Lot> = self
            .state
            .lots
            .iter()
            .filter(|lot| {
                (!self.state.only_favorites || self.state.cfg.watch_items.contains(&lot.item_id))
                    && passes_ui_filters(
                        lot,
                        &self.state.item_search,
                        "Все",
                        &self.state.qty_filter,
                        &self.state.cfg.filters,
                    )
                    && passes_tree_and_attr_filters(
                        lot,
                        active_path.as_deref(),
                        &cat_label,
                        self.state.quality_filter,
                        &upgrade_lvls,
                    )
            })
            .cloned()
            .collect();
        sort_lots_multi(&mut filtered, &self.state.sort_keys);

        let total_pages = filtered.len().div_ceil(PAGE_SIZE).max(1);
        if self.state.current_page >= total_pages {
            self.state.current_page = total_pages - 1;
        }
        let start = self.state.current_page * PAGE_SIZE;
        let end = (start + PAGE_SIZE).min(filtered.len());
        let page_slice = &filtered[start..end];

        self.draw_lots_card(c, left_rect, &filtered, page_slice, total_pages);
        self.draw_details_card(c, right_rect);
    }

    fn draw_filter_card(
        &mut self,
        c: &Canvas,
        rect: Rect,
        catalog_add: &mut Option<String>,
        catalog_remove: &mut Option<String>,
        reload_catalog: &mut bool,
    ) {
        card(c, rect, 12.0, palette::BG_CARD, palette::HAIRLINE);
        let inner = rect.with_inset((16.0, 14.0));
        let lbl_y = inner.top;
        let ctrl_y = inner.top + 20.0;
        let ctrl_h = 32.0;

        let mut filters_changed = false;
        let mut restart_mode = false;

        // Right-aligned actions first so search field gets remaining space cleanly
        let is_running = self.state.running.load(Ordering::SeqCst);
        let start_w = 92.0;
        let reset_w = button_width(&self.fonts, Some(Icon::Refresh), "Сбросить", 92.0);
        let more_w = button_width(&self.fonts, Some(Icon::Sliders), "Фильтры", 92.0);
        let sound_lbl = if self.state.cfg.sound_enabled {
            "Звук"
        } else {
            "Тихо"
        };
        let sound_w = button_width(&self.fonts, Some(Icon::VolumeOn), sound_lbl, 72.0);
        let fav_w = button_width(&self.fonts, Some(Icon::Star), "Избранное", 104.0);

        let mut rx = inner.right;
        let start_r = Rect::from_xywh(rx - start_w, ctrl_y, start_w, ctrl_h);
        rx = start_r.left - 8.0;
        let reset_r = Rect::from_xywh(rx - reset_w, ctrl_y, reset_w, ctrl_h);
        rx = reset_r.left - 8.0;
        let more_r = Rect::from_xywh(rx - more_w, ctrl_y, more_w, ctrl_h);
        rx = more_r.left - 8.0;
        let sound_r = Rect::from_xywh(rx - sound_w, ctrl_y, sound_w, ctrl_h);
        rx = sound_r.left - 8.0;
        let fav_r = Rect::from_xywh(rx - fav_w, ctrl_y, fav_w, ctrl_h);

        if draw_button(
            c,
            &self.fonts,
            &mut self.inp,
            start_r,
            Some(if is_running { Icon::Stop } else { Icon::Play }),
            if is_running { "Стоп" } else { "Старт" },
            if is_running {
                BtnStyle::Danger
            } else {
                BtnStyle::Accent
            },
            true,
        ) {
            if is_running {
                self.state.stop_polling();
            } else {
                self.state.start_polling(self.wake.clone());
            }
        }
        if draw_button(
            c,
            &self.fonts,
            &mut self.inp,
            reset_r,
            Some(Icon::Refresh),
            "Сбросить",
            BtnStyle::Default,
            true,
        ) {
            self.state.item_search.clear();
            self.state.selected_category_path = None;
            self.state.selected_subgroup_path = None;
            self.state.quality_filter = QualityFilter::All;
            self.state.upgrade_min_input.clear();
            self.state.upgrade_max_input.clear();
            self.state.qty_filter = "Все".into();
            self.state.min_profit_input.clear();
            self.state.max_buyout_input.clear();
            self.state.min_buyout_input.clear();
            self.state.min_liquidity_input.clear();
            self.state.max_liquidity_input.clear();
            self.state.only_favorites = false;
            self.state.current_page = 0;
            self.state.update_attribute_visibility();
            filters_changed = true;
        }
        if draw_button(
            c,
            &self.fonts,
            &mut self.inp,
            more_r,
            Some(if self.state.show_extra_filters {
                Icon::ChevronUp
            } else {
                Icon::Sliders
            }),
            "Фильтры",
            if self.state.show_extra_filters {
                BtnStyle::Active
            } else {
                BtnStyle::Default
            },
            true,
        ) {
            self.state.show_extra_filters = !self.state.show_extra_filters;
        }
        if draw_button(
            c,
            &self.fonts,
            &mut self.inp,
            sound_r,
            Some(if self.state.cfg.sound_enabled {
                Icon::VolumeOn
            } else {
                Icon::VolumeOff
            }),
            sound_lbl,
            BtnStyle::Default,
            true,
        ) {
            self.state.cfg.sound_enabled = !self.state.cfg.sound_enabled;
            self.state.persist_config();
        }
        if draw_button(
            c,
            &self.fonts,
            &mut self.inp,
            fav_r,
            Some(if self.state.only_favorites {
                Icon::StarFilled
            } else {
                Icon::Star
            }),
            "Избранное",
            if self.state.only_favorites {
                BtnStyle::Gold
            } else {
                BtnStyle::Default
            },
            true,
        ) {
            self.state.only_favorites = !self.state.only_favorites;
            self.state.current_page = 0;
        }

        // Left fields
        let left_avail = (fav_r.left - 16.0 - inner.left).max(420.0);
        let roomy = left_avail >= 920.0;
        let cat_w = if roomy { 160.0 } else { 136.0 };
        let sub_w = if roomy { 168.0 } else { 140.0 };
        let qual_w = if self.state.show_quality_filter {
            if roomy { 148.0 } else { 132.0 }
        } else {
            0.0
        };
        let mode_w = if roomy { 104.0 } else { 92.0 };
        let fixed_w = cat_w
            + sub_w
            + qual_w
            + mode_w
            + 12.0 * (if self.state.show_quality_filter { 4.0 } else { 3.0 });
        let search_w = (left_avail - fixed_w).clamp(150.0, 620.0);

        let mut x = inner.left;
        draw_text(
            c,
            &self.fonts,
            "Поиск",
            x,
            lbl_y,
            16.0,
            FontKind::Ui,
            12.0,
            palette::TEXT_MUTED,
        );
        let (ch, _) = draw_text_input(
            c,
            &self.fonts,
            &mut self.inp,
            hash_id("lot_search"),
            Rect::from_xywh(x, ctrl_y, search_w, ctrl_h),
            &mut self.state.item_search,
            "Название предмета",
            Some(Icon::Search),
            false,
            false,
            false,
        );
        if ch {
            self.state.current_page = 0;
            self.state.sync_aigex_query(true);
        }
        x += search_w + 12.0;

        // Category dropdown
        draw_text(
            c,
            &self.fonts,
            "Категория",
            x,
            lbl_y,
            16.0,
            FontKind::Ui,
            12.0,
            palette::TEXT_MUTED,
        );
        let mut cat_opts = vec![("".into(), "Все".into())];
        for cat in &self.state.categories {
            cat_opts.push((cat.path.clone(), cat.label.clone()));
        }
        let cat_lbl = self.state.selected_category_label();
        let cat_val = self
            .state
            .selected_category_path
            .clone()
            .unwrap_or_default();
        if let Some(new_cat) = draw_dropdown(
            c,
            &self.fonts,
            &mut self.inp,
            hash_id("dd_cat"),
            Rect::from_xywh(x, ctrl_y, cat_w, ctrl_h),
            &cat_lbl,
            &cat_val,
            cat_opts,
            true,
        ) {
            self.state.selected_category_path = if new_cat.is_empty() {
                None
            } else {
                Some(new_cat)
            };
            self.state.selected_subgroup_path = None;
            self.state.current_page = 0;
            self.state.update_attribute_visibility();
            self.state.sync_aigex_query(true);
        }
        x += cat_w + 12.0;

        // Subgroup dropdown
        draw_text(
            c,
            &self.fonts,
            "Подгруппа",
            x,
            lbl_y,
            16.0,
            FontKind::Ui,
            12.0,
            palette::TEXT_MUTED,
        );
        let subs = self.state.current_subgroup_options();
        let mut sub_opts = vec![("".into(), "Все".into())];
        for s in &subs {
            sub_opts.push((s.path.clone(), s.label.clone()));
        }
        let sub_lbl = self.state.selected_subgroup_label();
        let sub_val = self
            .state
            .selected_subgroup_path
            .clone()
            .unwrap_or_default();
        if let Some(new_sub) = draw_dropdown(
            c,
            &self.fonts,
            &mut self.inp,
            hash_id("dd_sub"),
            Rect::from_xywh(x, ctrl_y, sub_w, ctrl_h),
            &sub_lbl,
            &sub_val,
            sub_opts,
            !subs.is_empty(),
        ) {
            self.state.selected_subgroup_path = if new_sub.is_empty() {
                None
            } else {
                Some(new_sub)
            };
            self.state.current_page = 0;
            self.state.update_attribute_visibility();
            self.state.sync_aigex_query(true);
        }
        x += sub_w + 12.0;

        // Quality dropdown
        if self.state.show_quality_filter {
            draw_text(
                c,
                &self.fonts,
                "Качество",
                x,
                lbl_y,
                16.0,
                FontKind::Ui,
                12.0,
                palette::TEXT_MUTED,
            );
            let q_opts: Vec<(String, String)> = QualityFilter::options()
                .iter()
                .map(|q| (q.label().to_string(), q.label().to_string()))
                .collect();
            let q_lbl = self.state.quality_filter.label();
            if let Some(new_q) = draw_dropdown(
                c,
                &self.fonts,
                &mut self.inp,
                hash_id("dd_qual"),
                Rect::from_xywh(x, ctrl_y, qual_w, ctrl_h),
                q_lbl,
                q_lbl,
                q_opts,
                true,
            ) {
                if let Some(&qf) = QualityFilter::options().iter().find(|q| q.label() == new_q) {
                    self.state.quality_filter = qf;
                    self.state.current_page = 0;
                    self.state.sync_aigex_query(true);
                }
            }
            x += qual_w + 12.0;
        }

        // Mode dropdown
        draw_text(
            c,
            &self.fonts,
            "Режим",
            x,
            lbl_y,
            16.0,
            FontKind::Ui,
            12.0,
            palette::TEXT_MUTED,
        );
        let mode_lbl = if self.state.cfg.mode.eq_ignore_ascii_case("aigex") {
            "Tochka"
        } else {
            self.state.cfg.mode.as_str()
        };
        let mode_opts = vec![("exbo".into(), "exbo".into())];
        if let Some(new_m) = draw_dropdown(
            c,
            &self.fonts,
            &mut self.inp,
            hash_id("dd_mode"),
            Rect::from_xywh(x, ctrl_y, mode_w, ctrl_h),
            mode_lbl,
            &self.state.cfg.mode.clone(),
            mode_opts,
            true,
        ) {
            self.state.cfg.mode = new_m;
            self.state.persist_config();
            restart_mode = true;
        }

        // Extra filters row
        if self.state.show_extra_filters {
            let div_y = ctrl_y + ctrl_h + 12.0;
            hline(c, inner.left, inner.right, div_y, palette::HAIRLINE);
            let ry_lbl = div_y + 10.0;
            let ry_ctrl = ry_lbl + 20.0;
            let mut ex = inner.left;

            // Qty
            draw_text(c, &self.fonts, "Кол-во", ex, ry_lbl, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
            let qty_opts = ["Все", "1", "10", "50"]
                .iter()
                .map(|s| (s.to_string(), s.to_string()))
                .collect();
            let qv = self.state.qty_filter.clone();
            if let Some(nq) = draw_dropdown(
                c,
                &self.fonts,
                &mut self.inp,
                hash_id("dd_qty"),
                Rect::from_xywh(ex, ry_ctrl, 82.0, ctrl_h),
                &qv,
                &qv,
                qty_opts,
                true,
            ) {
                self.state.qty_filter = nq;
                self.state.current_page = 0;
            }
            ex += 94.0;

            if self.state.show_upgrade_filter {
                draw_text(c, &self.fonts, "Заточка от", ex, ry_lbl, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
                if draw_text_input(
                    c, &self.fonts, &mut self.inp, hash_id("upg_min"),
                    Rect::from_xywh(ex, ry_ctrl, 76.0, ctrl_h),
                    &mut self.state.upgrade_min_input, "0", None, true, false, false,
                ).0 {
                    self.state.current_page = 0;
                    self.state.sync_aigex_query(true);
                }
                ex += 88.0;
                draw_text(c, &self.fonts, "Заточка до", ex, ry_lbl, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
                if draw_text_input(
                    c, &self.fonts, &mut self.inp, hash_id("upg_max"),
                    Rect::from_xywh(ex, ry_ctrl, 76.0, ctrl_h),
                    &mut self.state.upgrade_max_input, "15", None, true, false, false,
                ).0 {
                    self.state.current_page = 0;
                    self.state.sync_aigex_query(true);
                }
                ex += 88.0;
            }

            let fields: [(&str, &str, f32, &str, &mut String); 6] = [
                ("Прибыль от", "min_p", 104.0, "мин", &mut self.state.min_profit_input),
                ("Выкуп от", "min_b", 104.0, "мин", &mut self.state.min_buyout_input),
                ("Выкуп до", "max_b", 104.0, "макс", &mut self.state.max_buyout_input),
                ("Сделок/д от", "min_l", 92.0, "мин", &mut self.state.min_liquidity_input),
                ("Сделок/д до", "max_l", 92.0, "макс", &mut self.state.max_liquidity_input),
                ("Интервал, с", "poll_s", 80.0, "5", &mut self.state.poll_interval_input),
            ];
            for (lbl, id_s, fw, hint, val) in fields {
                if ex + fw > inner.right {
                    break;
                }
                draw_text(c, &self.fonts, lbl, ex, ry_lbl, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
                if draw_text_input(
                    c, &self.fonts, &mut self.inp, hash_id(id_s),
                    Rect::from_xywh(ex, ry_ctrl, fw, ctrl_h),
                    val, hint, None, true, false, false,
                ).0 {
                    filters_changed = true;
                    if id_s != "poll_s" {
                        self.state.current_page = 0;
                    }
                }
                ex += fw + 12.0;
            }

            if !self.state.catalog.is_empty() && ex + 150.0 <= inner.right {
                draw_text(c, &self.fonts, "Каталог", ex, ry_lbl, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
                let cl = format!(
                    "{} предм. · {} отсл.",
                    format_num(self.state.catalog.len() as i64),
                    format_num(self.state.cfg.watch_items.len() as i64)
                );
                let cw = button_width(&self.fonts, None, &cl, 136.0);
                if draw_button(
                    c, &self.fonts, &mut self.inp,
                    Rect::from_xywh(ex, ry_ctrl, cw, ctrl_h),
                    None, &cl,
                    if self.state.show_catalog_drawer { BtnStyle::Active } else { BtnStyle::Default },
                    true,
                ) {
                    self.state.show_catalog_drawer = !self.state.show_catalog_drawer;
                }
            }

            if self.state.show_catalog_drawer && !self.state.catalog.is_empty() {
                let cbox = Rect::from_ltrb(inner.left, ry_ctrl + ctrl_h + 12.0, inner.right, inner.bottom);
                self.draw_catalog_box(c, cbox, catalog_add, catalog_remove, reload_catalog);
            }
        }

        if let Some(err) = &self.state.config_error {
            draw_text_trunc(
                c, &self.fonts, err, inner.left, inner.bottom - 18.0, 18.0, inner.width(),
                FontKind::Ui, 12.0, palette::NEGATIVE,
            );
        }

        if filters_changed {
            self.state.sync_filters_from_inputs();
            self.state.sync_aigex_query(true);
            self.state.persist_config();
        }
        if restart_mode {
            self.state.catalog_requested = false;
            if self.state.running.load(Ordering::SeqCst) {
                self.state.stop_polling();
                self.state.start_polling(self.wake.clone());
            }
        }
    }

    fn draw_catalog_box(
        &mut self,
        c: &Canvas,
        rect: Rect,
        catalog_add: &mut Option<String>,
        catalog_remove: &mut Option<String>,
        reload_catalog: &mut bool,
    ) {
        panel(c, rect, 8.0, palette::BG_INNER, palette::HAIRLINE);
        let inner = rect.with_inset((12.0, 10.0));
        draw_text(
            c, &self.fonts, "База предметов и отслеживаемые",
            inner.left, inner.top, 32.0, FontKind::Semi, 13.0, palette::TEXT_PRIMARY,
        );
        let sx = inner.left + 236.0;
        draw_text_input(
            c, &self.fonts, &mut self.inp, hash_id("cat_search"),
            Rect::from_xywh(sx, inner.top, 220.0, 32.0),
            &mut self.state.catalog_search, "Поиск в каталоге", Some(Icon::Search), false, false, false,
        );
        draw_text_input(
            c, &self.fonts, &mut self.inp, hash_id("watch_filter"),
            Rect::from_xywh(sx + 232.0, inner.top, 180.0, 32.0),
            &mut self.state.watch_filter, "Фильтр отслеживаемых", None, false, false, false,
        );
        let rw = button_width(&self.fonts, Some(Icon::Refresh), "Обновить", 96.0);
        if draw_button(
            c, &self.fonts, &mut self.inp,
            Rect::from_xywh(inner.right - rw, inner.top, rw, 32.0),
            Some(Icon::Refresh), "Обновить", BtnStyle::Default, true,
        ) {
            *reload_catalog = true;
        }

        let q = self.state.catalog_search.trim().to_lowercase();
        let mut cy = inner.top + 42.0;
        if q.chars().count() >= 2 && cy + 28.0 < inner.bottom {
            let matches: Vec<(String, String)> = self
                .state
                .catalog
                .iter()
                .filter(|(id, n)| n.to_lowercase().contains(&q) || id.to_lowercase().contains(&q))
                .take(8)
                .cloned()
                .collect();
            let list_r = Rect::from_ltrb(inner.left, cy, inner.right, (inner.bottom - 34.0).max(cy + 28.0));
            let content_h = matches.len() as f32 * 28.0;
            let scroll = self.inp.register_scroll(hash_id("cat_results"), list_r, content_h);
            c.save();
            c.clip_rect(list_r, None, true);
            for (i, (id, name)) in matches.iter().enumerate() {
                let ry = list_r.top + i as f32 * 28.0 - scroll;
                if ry + 28.0 < list_r.top || ry > list_r.bottom {
                    continue;
                }
                draw_text_trunc(
                    c, &self.fonts, name, list_r.left, ry, 28.0, (list_r.width() - 220.0).max(100.0),
                    FontKind::Ui, 13.0, palette::TEXT_PRIMARY,
                );
                draw_text(
                    c, &self.fonts, id, list_r.right - 200.0, ry, 28.0,
                    FontKind::Mono, 12.0, palette::TEXT_MUTED,
                );
                if !self.state.cfg.watch_items.contains(id) {
                    if draw_button(
                        c, &self.fonts, &mut self.inp,
                        Rect::from_xywh(list_r.right - 92.0, ry + 2.0, 84.0, 24.0),
                        None, "Добавить", BtnStyle::Default, true,
                    ) {
                        *catalog_add = Some(id.clone());
                    }
                }
            }
            draw_scrollbar(c, list_r, scroll, content_h);
            c.restore();
            cy = list_r.bottom + 6.0;
        }

        // Watch item chips
        if !self.state.cfg.watch_items.is_empty() && inner.bottom - 28.0 >= inner.top + 38.0 {
            let chip_y = (inner.bottom - 28.0).max(cy);
            let wq = self.state.watch_filter.trim().to_lowercase();
            let mut cx = inner.left;
            for id in self
                .state
                .cfg
                .watch_items
                .iter()
                .filter(|id| {
                    wq.is_empty()
                        || id.to_lowercase().contains(&wq)
                        || self
                            .state
                            .catalog_names
                            .get(*id)
                            .map(|n| n.to_lowercase().contains(&wq))
                            .unwrap_or(false)
                })
                .take(24)
            {
                let title = self
                    .state
                    .catalog_names
                    .get(id)
                    .map(|n| n.as_str())
                    .unwrap_or(id);
                let cw = button_width(&self.fonts, Some(Icon::Close), title, 64.0).min(180.0);
                if cx + cw > inner.right {
                    break;
                }
                if draw_button(
                    c, &self.fonts, &mut self.inp,
                    Rect::from_xywh(cx, chip_y, cw, 26.0),
                    Some(Icon::Close), title, BtnStyle::Default, true,
                ) {
                    *catalog_remove = Some(id.clone());
                }
                cx += cw + 8.0;
            }
        }
    }

    fn draw_lots_card(
        &mut self,
        c: &Canvas,
        rect: Rect,
        filtered: &[Lot],
        page_slice: &[Lot],
        total_pages: usize,
    ) {
        card(c, rect, 12.0, palette::BG_CARD, palette::HAIRLINE);
        let inner = rect.with_inset((16.0, 16.0));
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let freshness = self
            .state
            .lots
            .iter()
            .filter_map(|l| l.updated_iso.as_deref().and_then(parse_iso_unix_secs))
            .max()
            .map(|ts| format!("обновлено {}", format_age_from_unix(ts, now_unix)));

        // Header row with measured count chip
        let title_str = "Лоты";
        draw_text(
            c, &self.fonts, title_str, inner.left, inner.top, 24.0,
            FontKind::Semi, 18.0, palette::TEXT_PRIMARY,
        );
        let cnt = if filtered.len() == self.state.lots.len() {
            format_num(self.state.lots.len() as i64)
        } else {
            format!(
                "{} из {}",
                format_num(filtered.len() as i64),
                format_num(self.state.lots.len() as i64)
            )
        };
        let cnt_x = inner.left + self.fonts.measure(FontKind::Semi, 18.0, title_str) + 12.0;
        let cnt_w = self.fonts.measure(FontKind::Mono, 12.0, &cnt) + 14.0;
        let cnt_r = Rect::from_xywh(cnt_x, inner.top + 2.0, cnt_w, 20.0);
        panel(c, cnt_r, 6.0, palette::BG_INNER, palette::HAIRLINE);
        draw_text(
            c, &self.fonts, &cnt, cnt_r.left + 7.0, cnt_r.top, cnt_r.height(),
            FontKind::Mono, 12.0, palette::TEXT_MUTED,
        );
        if let Some(f) = freshness {
            draw_text_right(
                c, &self.fonts, &f, inner.right, inner.top, 24.0,
                FontKind::Mono, 12.0, palette::TEXT_MUTED,
            );
        }

        // Table container (reserve 40px at bottom for pagination)
        let tbl = Rect::from_ltrb(inner.left, inner.top + 36.0, inner.right, inner.bottom - 40.0);
        panel(c, tbl, 8.0, palette::BG_INNER, palette::HAIRLINE);

        let cols = compute_lot_cols(tbl.width() - 2.0);
        let hdr_r = Rect::from_xywh(tbl.left + 1.0, tbl.top + 1.0, tbl.width() - 2.0, 36.0);
        fill_rrect(c, hdr_r, 7.0, palette::BG_CARD);
        // Square off bottom of header strip
        fill_rect(
            c,
            Rect::from_xywh(hdr_r.left, hdr_r.bottom - 8.0, hdr_r.width(), 8.0),
            palette::BG_CARD,
        );
        hline(c, tbl.left + 1.0, tbl.right - 1.0, hdr_r.bottom, palette::HAIRLINE);

        let defs = [
            (0usize, SortColumn::Name, "Предмет", false),
            (1, SortColumn::Amount, "Кол-во", true),
            (2, SortColumn::Buyout, "Выкуп", true),
            (3, SortColumn::UnitPrice, "За 1 шт", true),
            (4, SortColumn::Target, "Цель", true),
            (5, SortColumn::Profit, "Прибыль", true),
            (6, SortColumn::Liquidity, "Сделок/д", true),
            (7, SortColumn::UnitsPerDay, "Шт/д", true),
            (8, SortColumn::Updated, "Обновлено", true),
        ];
        let name_x_off = TABLE_PAD_X + TABLE_STAR_SLOT_W + 4.0;
        let multi = self.state.sort_keys.len() > 1;
        let mut clicked_sort: Option<(SortColumn, bool)> = None;

        for (i, col_id, title, right) in defs {
            let (ox, cw) = cols[i];
            let mut cr = Rect::from_xywh(hdr_r.left + ox, hdr_r.top, cw, hdr_r.height());
            if i == 0 {
                cr.left = (hdr_r.left + name_x_off).min(cr.right);
            }
            let hov = self.inp.hovered(cr);
            if hov {
                self.inp.cursor_hint = CursorHint::Pointer;
            }
            let sort_pos = self.state.sort_keys.iter().position(|&(k, _)| k == col_id);
            let txt_col = if sort_pos.is_some() {
                palette::TEXT_PRIMARY
            } else if hov {
                palette::TEXT_SECONDARY
            } else {
                palette::TEXT_MUTED
            };
            let kind = if sort_pos.is_some() {
                FontKind::Semi
            } else {
                FontKind::Ui
            };
            if right {
                let mut text_right = cr.right;
                if let Some(pos) = sort_pos {
                    let asc = self.state.sort_keys[pos].1;
                    if multi {
                        let rtxt = (pos + 1).to_string();
                        draw_text_right(
                            c, &self.fonts, &rtxt, text_right, cr.top, cr.height(),
                            FontKind::Mono, 11.0, palette::ACCENT,
                        );
                        text_right -= 10.0;
                    }
                    draw_icon(
                        c,
                        if asc { Icon::ArrowUp } else { Icon::ArrowDown },
                        text_right - 6.0,
                        cr.center_y(),
                        12.0,
                        palette::ACCENT,
                    );
                    text_right -= 16.0;
                }
                draw_text_right_trunc(
                    c, &self.fonts, title, text_right, cr.top, cr.height(),
                    (text_right - cr.left).max(10.0), kind, 12.0, txt_col,
                );
            } else {
                draw_text_trunc(
                    c, &self.fonts, title, cr.left, cr.top, cr.height(), cr.width(),
                    kind, 12.0, txt_col,
                );
                if let Some(pos) = sort_pos {
                    let asc = self.state.sort_keys[pos].1;
                    let ax = cr.left + self.fonts.measure(kind, 12.0, title) + 10.0;
                    draw_icon(
                        c,
                        if asc { Icon::ArrowUp } else { Icon::ArrowDown },
                        ax,
                        cr.center_y(),
                        12.0,
                        palette::ACCENT,
                    );
                }
            }
            if self.inp.right_clicked(cr) {
                clicked_sort = Some((col_id, true));
            } else if self.inp.clicked(cr) {
                clicked_sort = Some((col_id, self.inp.shift_held));
            }
        }

        if let Some((col, is_multi)) = clicked_sort {
            if is_multi {
                if let Some(pos) = self.state.sort_keys.iter().position(|&(k, _)| k == col) {
                    let asc = self.state.sort_keys[pos].1;
                    if asc == col.default_asc() {
                        self.state.sort_keys[pos].1 = !asc;
                    } else if self.state.sort_keys.len() > 1 {
                        self.state.sort_keys.remove(pos);
                    } else {
                        self.state.sort_keys[pos].1 = !asc;
                    }
                } else {
                    self.state.sort_keys.push((col, col.default_asc()));
                }
            } else if self.state.sort_keys.len() == 1 && self.state.sort_keys[0].0 == col {
                self.state.sort_keys[0].1 = !self.state.sort_keys[0].1;
            } else {
                self.state.sort_keys = vec![(col, col.default_asc())];
            }
            self.state.current_page = 0;
        }

        // Scrollable rows
        let body = Rect::from_ltrb(tbl.left + 1.0, hdr_r.bottom + 1.0, tbl.right - 1.0, tbl.bottom - 1.0);
        let row_h = 48.0;
        let content_h = page_slice.len() as f32 * row_h;
        let scroll = self.inp.register_scroll(hash_id("lots_rows"), body, content_h);

        c.save();
        c.clip_rect(body, None, true);
        if page_slice.is_empty() {
            let badge = Rect::from_xywh(body.center_x() - 22.0, body.center_y() - 52.0, 44.0, 44.0);
            panel(c, badge, 10.0, palette::BG_RAISED, palette::HAIRLINE);
            draw_icon(c, Icon::Search, badge.center_x(), badge.center_y(), 18.0, palette::TEXT_MUTED);
            let t = "Лотов пока нет";
            let tw = self.fonts.measure(FontKind::Semi, 14.0, t);
            draw_text(
                c, &self.fonts, t, body.center_x() - tw * 0.5, badge.bottom + 14.0, 22.0,
                FontKind::Semi, 14.0, palette::TEXT_PRIMARY,
            );
            let hint = if self.state.scanned_items > 0 {
                format!(
                    "Проверено {} — ослабьте фильтры или нажмите «Сбросить»",
                    format_num(self.state.scanned_items as i64)
                )
            } else {
                "Нажмите «Старт», чтобы начать мониторинг".to_string()
            };
            let hw = self.fonts.measure(FontKind::Ui, 13.0, &hint);
            draw_text(
                c, &self.fonts, &hint, body.center_x() - hw * 0.5, badge.bottom + 40.0, 20.0,
                FontKind::Ui, 13.0, palette::TEXT_MUTED,
            );
        } else {
            let selected_fp = self.state.selected_lot.as_ref().map(lot_fingerprint);
            let mut sel_row_y: Option<f32> = None;
            let mut toggle_watch: Option<String> = None;
            let mut newly_sel: Option<Lot> = None;

            for (idx, lot) in page_slice.iter().enumerate() {
                let ry = body.top + idx as f32 * row_h - scroll;
                let fp = lot_fingerprint(lot);
                let is_sel = selected_fp.as_deref() == Some(fp.as_str());
                if is_sel {
                    sel_row_y = Some(idx as f32 * row_h);
                }
                if ry + row_h < body.top || ry > body.bottom {
                    continue;
                }
                let rr = Rect::from_xywh(body.left, ry, body.width(), row_h);
                let is_watch = self.state.cfg.watch_items.contains(&lot.item_id);

                let star_r = Rect::from_xywh(rr.left + TABLE_PAD_X, ry, TABLE_STAR_SLOT_W, row_h);
                let click_r = Rect::from_ltrb(star_r.right, ry, rr.right, rr.bottom);
                let star_hov = self.inp.hovered(star_r) && contains(body, self.inp.mouse_pos);
                let row_hov = self.inp.hovered(click_r) && contains(body, self.inp.mouse_pos);
                if star_hov || row_hov {
                    self.inp.cursor_hint = CursorHint::Pointer;
                }

                let bg = if is_sel {
                    palette::BG_SELECTED
                } else if row_hov || star_hov {
                    palette::BG_HOVER
                } else {
                    palette::BG_INNER
                };
                fill_rect(c, rr, bg);
                hline(c, rr.left, rr.right, rr.bottom - 1.0, palette::HAIRLINE);

                let star_col = if is_watch {
                    palette::FAV_GOLD
                } else if star_hov {
                    palette::TEXT_SECONDARY
                } else {
                    palette::TEXT_MUTED
                };
                draw_icon(
                    c,
                    if is_watch { Icon::StarFilled } else { Icon::Star },
                    star_r.center_x(),
                    star_r.center_y(),
                    14.0,
                    star_col,
                );
                if star_hov && self.inp.mouse_clicked {
                    toggle_watch = Some(lot.item_id.clone());
                    self.inp.consume_click();
                } else if row_hov && self.inp.mouse_clicked {
                    newly_sel = Some(lot.clone());
                    self.inp.consume_click();
                }

                // Col 0: Name + meta
                let (_, nw) = cols[0];
                let name = if lot.item_name.is_empty() {
                    &lot.item_id
                } else {
                    &lot.item_name
                };
                let nx = rr.left + name_x_off;
                let max_nw = (cols[0].0 + nw - name_x_off).max(40.0);
                let ncol = if is_sel {
                    palette::TEXT_PRIMARY
                } else {
                    quality_color(lot.quality)
                };
                draw_text_trunc(
                    c, &self.fonts, name, nx, ry + 6.0, 18.0, max_nw,
                    FontKind::Semi, 13.0, ncol,
                );
                let meta = lot_meta_text(lot);
                if let Some(ql) = real_quality_label(lot) {
                    let qw = self.fonts.measure(FontKind::Ui, 12.0, &ql);
                    draw_text(
                        c, &self.fonts, &ql, nx, ry + 27.0, 16.0,
                        FontKind::Ui, 12.0, quality_color(lot.quality),
                    );
                    draw_text_trunc(
                        c, &self.fonts, &format!(" · {meta}"), nx + qw, ry + 27.0, 16.0,
                        (max_nw - qw).max(0.0), FontKind::Ui, 12.0, palette::TEXT_MUTED,
                    );
                } else {
                    draw_text_trunc(
                        c, &self.fonts, &meta, nx, ry + 27.0, 16.0, max_nw,
                        FontKind::Ui, 12.0, palette::TEXT_MUTED,
                    );
                }

                // Numeric cols
                let unit_f = lot_effective_unit_price(lot);
                let unit_col = entry_price_color(Some(unit_f), lot.median_price);
                let target_s = lot.target_sell_price.map(format_num).unwrap_or_else(|| "—".into());
                let p_col = if lot.profit >= 0 {
                    palette::POSITIVE
                } else {
                    palette::NEGATIVE
                };
                let liq_s = lot
                    .sold_per_day
                    .map(format_f64_n1)
                    .unwrap_or_else(|| {
                        if lot.liquidity > 0 {
                            format_f64_n1(f64::from(lot.liquidity))
                        } else {
                            "—".into()
                        }
                    });
                let upd_s = lot
                    .units_sold_per_day
                    .map(format_f64_n1)
                    .or_else(|| lot.units_per_day.map(|u| format_f64_n1(f64::from(u))))
                    .unwrap_or_else(|| "—".into());
                let age_s = format_age_from_iso(lot.updated_iso.as_deref(), &lot.updated_at, now_unix);

                let num_cell = |col_i: usize, txt: &str, col: Color| {
                    let (ox, cw) = cols[col_i];
                    draw_text_right_trunc(
                        c, &self.fonts, txt, rr.left + ox + cw, ry, row_h, cw,
                        FontKind::Mono, 13.0, col,
                    );
                };
                num_cell(1, &format_num(i64::from(lot.amount)), palette::TEXT_SECONDARY);
                num_cell(2, &format_num(lot.buyout_price), palette::TEXT_PRIMARY);
                num_cell(3, &format_num(f64_to_i64(unit_f)), unit_col);
                num_cell(
                    4,
                    &target_s,
                    if lot.target_sell_price.is_some() {
                        palette::TEXT_SECONDARY
                    } else {
                        palette::TEXT_MUTED
                    },
                );
                let (pox, pcw) = cols[5];
                let pct_col = if lot.profit >= 0 {
                    palette::POSITIVE_DIM
                } else {
                    palette::NEGATIVE_DIM
                };
                draw_text_right_trunc(
                    c, &self.fonts, &format_signed(lot.profit), rr.left + pox + pcw, ry + 6.0, 18.0,
                    pcw, FontKind::Mono, 13.0, p_col,
                );
                draw_text_right_trunc(
                    c, &self.fonts, &format_pct_parens(lot_profit_pct_value(lot)),
                    rr.left + pox + pcw, ry + 27.0, 16.0, pcw, FontKind::Mono, 12.0, pct_col,
                );
                num_cell(6, &liq_s, if liq_s == "—" { palette::TEXT_MUTED } else { palette::TEXT_SECONDARY });
                num_cell(7, &upd_s, if upd_s == "—" { palette::TEXT_MUTED } else { palette::TEXT_SECONDARY });
                num_cell(8, &age_s, palette::TEXT_MUTED);
            }

            if let Some(target_sy) = sel_row_y {
                if !self.sel_bar_init {
                    self.sel_bar_y = target_sy;
                    self.sel_bar_init = true;
                } else if (target_sy - self.sel_bar_y).abs() > 0.35 {
                    self.sel_bar_y = exp_lerp(self.sel_bar_y, target_sy, 22.0, self.inp.dt);
                    if (target_sy - self.sel_bar_y).abs() <= 0.35 {
                        self.sel_bar_y = target_sy;
                    } else {
                        self.inp.needs_anim_frame = true;
                    }
                } else {
                    self.sel_bar_y = target_sy;
                }
                let bar_top = body.top + self.sel_bar_y - scroll + 6.0;
                fill_rrect(
                    c,
                    Rect::from_xywh(body.left + 1.0, bar_top, 2.5, row_h - 12.0),
                    1.25,
                    palette::ACCENT,
                );
            } else {
                self.sel_bar_init = false;
            }

            if let Some(id) = toggle_watch {
                if self.state.cfg.watch_items.contains(&id) {
                    self.state.cfg.watch_items.retain(|x| x != &id);
                } else {
                    self.state.cfg.watch_items.push(id);
                }
                self.state.sync_watch_items();
                self.state.persist_config();
            }
            if let Some(lot) = newly_sel {
                self.state.selected_lot = Some(lot);
            }
        }
        draw_scrollbar(c, body, scroll, content_h);
        c.restore();

        // Pagination footer
        let py = inner.bottom - 28.0;
        let s_idx = if filtered.is_empty() {
            0
        } else {
            self.state.current_page * PAGE_SIZE + 1
        };
        let e_idx = (self.state.current_page * PAGE_SIZE + page_slice.len()).min(filtered.len());
        draw_text(
            c, &self.fonts,
            &format!("{s_idx}–{e_idx} из {}", format_num(filtered.len() as i64)),
            inner.left, py, 28.0, FontKind::Mono, 12.0, palette::TEXT_MUTED,
        );

        let has_next = !filtered.is_empty() && self.state.current_page + 1 < total_pages;
        let has_prev = !filtered.is_empty() && self.state.current_page > 0;
        let mut px = inner.right;
        if draw_button(c, &self.fonts, &mut self.inp, Rect::from_xywh(px - 28.0, py, 28.0, 28.0), Some(Icon::ChevronsRight), "", BtnStyle::Default, has_next) {
            self.state.current_page = total_pages - 1;
        }
        px -= 32.0;
        if draw_button(c, &self.fonts, &mut self.inp, Rect::from_xywh(px - 28.0, py, 28.0, 28.0), Some(Icon::ChevronRight), "", BtnStyle::Default, has_next) {
            self.state.current_page = (self.state.current_page + 1).min(total_pages - 1);
        }
        px -= 32.0;
        let pg_txt = if filtered.is_empty() {
            "0 / 0".into()
        } else {
            format!("{} / {total_pages}", self.state.current_page + 1)
        };
        let pg_w = (self.fonts.measure(FontKind::Mono, 12.0, &pg_txt) + 24.0).max(60.0);
        let pg_r = Rect::from_xywh(px - pg_w, py, pg_w, 28.0);
        panel(c, pg_r, 6.0, palette::BG_INNER, palette::HAIRLINE);
        draw_text(
            c, &self.fonts, &pg_txt, pg_r.left + 12.0, py, 28.0, FontKind::Mono, 12.0, palette::TEXT_PRIMARY,
        );
        px -= pg_w + 4.0;
        if draw_button(c, &self.fonts, &mut self.inp, Rect::from_xywh(px - 28.0, py, 28.0, 28.0), Some(Icon::ChevronLeft), "", BtnStyle::Default, has_prev) {
            self.state.current_page = self.state.current_page.saturating_sub(1);
        }
        px -= 32.0;
        if draw_button(c, &self.fonts, &mut self.inp, Rect::from_xywh(px - 28.0, py, 28.0, 28.0), Some(Icon::ChevronsLeft), "", BtnStyle::Default, has_prev) {
            self.state.current_page = 0;
        }
    }

    fn draw_details_card(&mut self, c: &Canvas, rect: Rect) {
        card(c, rect, 12.0, palette::BG_CARD, palette::HAIRLINE);
        let inner = rect.with_inset((16.0, 16.0));
        let Some(lot) = self.state.selected_lot.clone() else {
            let badge = Rect::from_xywh(inner.center_x() - 22.0, inner.center_y() - 52.0, 44.0, 44.0);
            panel(c, badge, 10.0, palette::BG_RAISED, palette::HAIRLINE);
            draw_icon(c, Icon::Sliders, badge.center_x(), badge.center_y(), 18.0, palette::TEXT_MUTED);
            let t = "Выберите лот";
            draw_text(
                c, &self.fonts, t, inner.center_x() - self.fonts.measure(FontKind::Semi, 14.0, t) * 0.5,
                badge.bottom + 14.0, 22.0, FontKind::Semi, 14.0, palette::TEXT_PRIMARY,
            );
            let sub = "Кликните по строке слева для расчёта 5%";
            draw_text(
                c, &self.fonts, sub, inner.center_x() - self.fonts.measure(FontKind::Ui, 13.0, sub) * 0.5,
                badge.bottom + 40.0, 20.0, FontKind::Ui, 13.0, palette::TEXT_MUTED,
            );
            return;
        };

        let cur_fp = lot_fingerprint(&lot);
        if self.last_selected_fp.as_deref() != Some(cur_fp.as_str()) {
            self.last_selected_fp = Some(cur_fp.clone());
            self.details_changed_at = self.inp.frame_now;
        }
        let det_p = ease_out_cubic(
            self.inp.frame_now.saturating_duration_since(self.details_changed_at).as_secs_f32() / 0.18,
        );
        if det_p < 0.999 {
            self.inp.needs_anim_frame = true;
        }
        let det_layer = det_p < 0.995;
        if det_layer {
            c.save_layer_alpha_f(Some(inner.with_outset((6.0, 10.0))), det_p);
            c.translate((0.0, (1.0 - det_p) * 6.0));
        }

        let name = if lot.item_name.is_empty() {
            &lot.item_id
        } else {
            &lot.item_name
        };
        let is_watch = self.state.cfg.watch_items.contains(&lot.item_id);
        draw_text_trunc(
            c, &self.fonts, name, inner.left, inner.top, 26.0, inner.width() - 68.0,
            FontKind::Semi, 18.0, palette::TEXT_PRIMARY,
        );
        let star_r = Rect::from_xywh(inner.right - 60.0, inner.top, 28.0, 28.0);
        if draw_button(
            c, &self.fonts, &mut self.inp, star_r,
            Some(if is_watch { Icon::StarFilled } else { Icon::Star }), "",
            if is_watch { BtnStyle::Gold } else { BtnStyle::Ghost }, true,
        ) {
            if is_watch {
                self.state.cfg.watch_items.retain(|x| x != &lot.item_id);
            } else {
                self.state.cfg.watch_items.push(lot.item_id.clone());
            }
            self.state.sync_watch_items();
            self.state.persist_config();
        }
        if self.inp.hovered(star_r) {
            self.inp.tooltip = Some(if is_watch {
                "Убрать из избранного".into()
            } else {
                "Добавить в избранное".into()
            });
        }
        let copy_r = Rect::from_xywh(inner.right - 28.0, inner.top, 28.0, 28.0);
        let name_copied = self.copy_flash.as_ref().is_some_and(|(s, exp)| s == name && *exp > self.inp.frame_now);
        if draw_button(
            c, &self.fonts, &mut self.inp, copy_r,
            Some(if name_copied { Icon::Check } else { Icon::Copy }), "",
            if name_copied { BtnStyle::Active } else { BtnStyle::Ghost }, true,
        ) {
            self.inp.pending_copy = Some(name.to_string());
        }
        if self.inp.hovered(copy_r) {
            self.inp.tooltip = Some(if name_copied {
                "Скопировано".into()
            } else {
                format!("Скопировать название ({})", lot.item_id)
            });
        }

        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let age_s = format_age_from_iso(lot.updated_iso.as_deref(), &lot.updated_at, now_unix);
        let meta = lot_meta_text(&lot);
        let real_ql = real_quality_label(&lot);
        let sub = if let Some(ref ql) = real_ql {
            format!("{meta} · {ql} · {age_s}")
        } else {
            format!("{meta} · {age_s}")
        };
        let mut sub_x = inner.left;
        if real_ql.is_some() {
            let mut dp = Paint::default();
            dp.set_anti_alias(true);
            dp.set_color(quality_color(lot.quality));
            c.draw_circle(Point::new(sub_x + 3.5, inner.top + 36.0), 3.0, &dp);
            sub_x += 12.0;
        }
        draw_text_trunc(
            c, &self.fonts, &sub, sub_x, inner.top + 28.0, 16.0, (inner.right - sub_x).max(40.0),
            FontKind::Ui, 12.0, palette::TEXT_MUTED,
        );

        let st = lot_details_settlement(&lot);
        let net_profit = st.net_revenue.saturating_sub(lot.buyout_price);
        let p_col = if net_profit >= 0 {
            palette::POSITIVE
        } else {
            palette::NEGATIVE
        };
        let liq_s = lot
            .sold_per_day
            .map(format_f64_n1)
            .unwrap_or_else(|| format_f64_n1(f64::from(lot.liquidity)));
        let target_s = lot.target_sell_price.map(format_num).unwrap_or_else(|| "—".into());

        // 2-tier KPI panel with subtle semantic profit tint
        let kpi = Rect::from_xywh(inner.left, inner.top + 56.0, inner.width(), 124.0);
        panel(c, kpi, 8.0, palette::BG_INNER, palette::HAIRLINE);
        let hero_band = Rect::from_xywh(kpi.left + 1.0, kpi.top + 1.0, kpi.width() - 2.0, 67.0);
        let band_tint = if net_profit >= 0 {
            palette::POSITIVE_TINT
        } else {
            palette::NEGATIVE_TINT
        };
        fill_rrect(c, hero_band, 7.0, band_tint);
        fill_rect(c, Rect::from_xywh(hero_band.left, hero_band.bottom - 8.0, hero_band.width(), 8.0), band_tint);
        hline(c, kpi.left + 8.0, kpi.right - 8.0, kpi.top + 1.0, palette::HIGHLIGHT_TOP);
        draw_text(
            c, &self.fonts, "Чистая прибыль после 5%", kpi.left + 16.0, kpi.top + 12.0, 16.0,
            FontKind::Ui, 12.0, palette::TEXT_MUTED,
        );
        let prof_txt = format_signed(net_profit);
        draw_text(
            c, &self.fonts, &prof_txt, kpi.left + 16.0, kpi.top + 32.0, 28.0,
            FontKind::Mono, 24.0, p_col,
        );
        let pct_x = kpi.left + 16.0 + self.fonts.measure(FontKind::Mono, 24.0, &prof_txt) + 10.0;
        draw_text(
            c, &self.fonts, &format_pct_parens(lot_profit_pct_value(&lot)),
            pct_x, kpi.top + 40.0, 18.0, FontKind::Mono, 13.0, p_col,
        );
        hline(c, kpi.left + 16.0, kpi.right - 16.0, kpi.top + 68.0, palette::HAIRLINE);

        let col_w = (kpi.width() - 32.0) / 4.0;
        for (i, (lbl, val)) in [
            ("Выкуп", format_num(lot.buyout_price)),
            ("Цель", target_s),
            ("Сделок/д", liq_s),
            ("Кол-во", format!("×{}", lot.amount)),
        ]
        .into_iter()
        .enumerate()
        {
            let cx = kpi.left + 16.0 + i as f32 * col_w;
            draw_text(c, &self.fonts, lbl, cx, kpi.top + 78.0, 14.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
            draw_text_trunc(
                c, &self.fonts, &val, cx, kpi.top + 96.0, 18.0, col_w - 6.0,
                FontKind::Mono, 13.0, palette::TEXT_PRIMARY,
            );
        }

        // Commission breakdown panel
        let fee = Rect::from_xywh(inner.left, kpi.bottom + 12.0, inner.width(), 120.0);
        panel(c, fee, 8.0, palette::BG_INNER, palette::HAIRLINE);
        draw_text(
            c, &self.fonts, "Расчёт комиссии аукциона 5%", fee.left + 16.0, fee.top + 12.0, 16.0,
            FontKind::Ui, 12.0, palette::TEXT_MUTED,
        );
        draw_text(c, &self.fonts, "Цена продажи", fee.left + 16.0, fee.top + 36.0, 18.0, FontKind::Ui, 13.0, palette::TEXT_SECONDARY);
        draw_text_right(c, &self.fonts, &format_num(st.sale_price), fee.right - 16.0, fee.top + 36.0, 18.0, FontKind::Mono, 13.0, palette::TEXT_PRIMARY);
        draw_text(c, &self.fonts, "Комиссия 5%", fee.left + 16.0, fee.top + 58.0, 18.0, FontKind::Ui, 13.0, palette::TEXT_SECONDARY);
        draw_text_right(c, &self.fonts, &format!("-{}", format_num(st.fee)), fee.right - 16.0, fee.top + 58.0, 18.0, FontKind::Mono, 13.0, palette::NEGATIVE);
        hline(c, fee.left + 16.0, fee.right - 16.0, fee.top + 82.0, palette::HAIRLINE);
        draw_text(c, &self.fonts, "К получению", fee.left + 16.0, fee.top + 90.0, 20.0, FontKind::Semi, 13.0, palette::TEXT_PRIMARY);
        draw_text_right(c, &self.fonts, &format_num(st.net_revenue), fee.right - 16.0, fee.top + 90.0, 20.0, FontKind::Mono, 14.0, palette::POSITIVE);

        // Segmented period selector
        let seg_y = fee.bottom + 16.0;
        let seg = Rect::from_xywh(inner.left, seg_y, 4.0 * 44.0 + 4.0 * 3.0 + 8.0, 32.0);
        panel(c, seg, 8.0, palette::BG_INNER, palette::HAIRLINE);
        for (i, period) in [ChartPeriod::H24, ChartPeriod::D7, ChartPeriod::D30, ChartPeriod::D90]
            .into_iter()
            .enumerate()
        {
            let pr = Rect::from_xywh(seg.left + 4.0 + i as f32 * 48.0, seg.top + 4.0, 44.0, 24.0);
            if draw_button(
                c, &self.fonts, &mut self.inp, pr, None, period.label(),
                if self.state.chart_period == period { BtnStyle::SegActive } else { BtnStyle::SegInactive },
                true,
            ) {
                self.state.chart_period = period;
            }
        }
        draw_text_right_trunc(
            c, &self.fonts, self.state.chart_period.subtitle(),
            inner.right, seg_y, 32.0, (inner.right - seg.right - 12.0).max(40.0),
            FontKind::Ui, 12.0, palette::TEXT_MUTED,
        );

        let chart_top = seg.bottom + 12.0;
        let avail_h = (inner.bottom - chart_top).max(160.0);
        let chart_h = (inner.width() * 0.54).clamp(200.0, 268.0).min(avail_h);
        let chart_key = (cur_fp, self.state.chart_period);
        if self.last_chart_key.as_ref() != Some(&chart_key) {
            self.last_chart_key = Some(chart_key);
            self.chart_anim_start = self.inp.frame_now;
        }
        let chart_reveal = ease_out_cubic(
            self.inp.frame_now.saturating_duration_since(self.chart_anim_start).as_secs_f32() / 0.36,
        );
        if chart_reveal < 0.999 {
            self.inp.needs_anim_frame = true;
        }
        let chart_r = Rect::from_xywh(inner.left, chart_top, inner.width(), chart_h);
        draw_price_chart(c, &self.fonts, &mut self.inp, chart_r, &lot, self.state.chart_period, chart_reveal);

        // Calm real-data lot metrics card below the capped chart when space permits
        let info_top = chart_r.bottom + 14.0;
        let has_upg = lot.upgrade_level.map(|u| u > 0).unwrap_or(false);
        let mut rows_meta: Vec<(&str, String, Color)> = Vec::with_capacity(6);
        let unit_f = lot_effective_unit_price(&lot);
        let unit_col = entry_price_color(Some(unit_f), lot.median_price);
        rows_meta.push(("Цена за 1 шт", format_num(f64_to_i64(unit_f)), unit_col));
        let target_unit_s = lot
            .target_sell_price
            .filter(|&t| t > 0)
            .map(|t| format_num(f64_to_i64(t as f64 / f64::from(lot.amount.max(1)))))
            .unwrap_or_else(|| "—".into());
        rows_meta.push((
            "Цель за 1 шт",
            target_unit_s.clone(),
            if target_unit_s == "—" {
                palette::TEXT_MUTED
            } else {
                palette::TEXT_PRIMARY
            },
        ));
        let unit_profit = f64_to_i64(net_profit as f64 / f64::from(lot.amount.max(1)));
        rows_meta.push(("Прибыль за 1 шт", format_signed(unit_profit), p_col));
        if let Some(med) = lot.median_price.filter(|m| m.is_finite() && *m > 0.0) {
            let diff_pct = ((unit_f - med) / med) * 100.0;
            let sign = if diff_pct > 0.0 { "+" } else { "" };
            let txt = format!(
                "{} ({sign}{:.1}%)",
                format_num(f64_to_i64(med)),
                diff_pct
            )
            .replace('.', ",");
            let mc = if unit_f <= med {
                palette::POSITIVE
            } else {
                palette::FAV_GOLD
            };
            rows_meta.push(("Медиана рынка", txt, mc));
        } else {
            rows_meta.push(("Медиана рынка", "—".into(), palette::TEXT_MUTED));
        }
        let units_day_s = lot
            .units_sold_per_day
            .map(format_f64_n1)
            .or_else(|| lot.units_per_day.map(|u| format_f64_n1(f64::from(u))))
            .unwrap_or_else(|| "—".into());
        rows_meta.push((
            "Штук продано / д",
            units_day_s.clone(),
            if units_day_s == "—" {
                palette::TEXT_MUTED
            } else {
                palette::TEXT_PRIMARY
            },
        ));
        if has_upg {
            if let Some(u) = lot.upgrade_level {
                rows_meta.push(("Заточка", format!("+{u}"), palette::ACCENT));
            }
        }

        let card_h = 38.0 + rows_meta.len() as f32 * 24.0 + 34.0;
        if inner.bottom - info_top >= card_h {
            let ir = Rect::from_xywh(inner.left, info_top, inner.width(), card_h);
            panel(c, ir, 8.0, palette::BG_INNER, palette::HAIRLINE);
            draw_text(
                c, &self.fonts, "Параметры лота", ir.left + 16.0, ir.top + 12.0, 16.0,
                FontKind::Ui, 12.0, palette::TEXT_MUTED,
            );
            for (idx, (lbl, val, vcol)) in rows_meta.iter().enumerate() {
                let ry = ir.top + 36.0 + idx as f32 * 24.0;
                draw_text(
                    c, &self.fonts, lbl, ir.left + 16.0, ry, 20.0,
                    FontKind::Ui, 13.0, palette::TEXT_SECONDARY,
                );
                draw_text_right(
                    c, &self.fonts, val, ir.right - 16.0, ry, 20.0,
                    FontKind::Mono, 13.0, *vcol,
                );
            }
            let foot_y = ir.bottom - 34.0;
            hline(c, ir.left + 16.0, ir.right - 16.0, foot_y, palette::HAIRLINE);
            draw_text(
                c, &self.fonts, "Код предмета", ir.left + 16.0, foot_y + 7.0, 20.0,
                FontKind::Ui, 12.0, palette::TEXT_MUTED,
            );
            let id_copy_r = Rect::from_xywh(ir.right - 40.0, foot_y + 5.0, 24.0, 24.0);
            draw_text_right(
                c, &self.fonts, &lot.item_id, id_copy_r.left - 4.0, foot_y + 7.0, 20.0,
                FontKind::Mono, 12.0, palette::TEXT_SECONDARY,
            );
            let id_copied = self.copy_flash.as_ref().is_some_and(|(s, exp)| s == &lot.item_id && *exp > self.inp.frame_now);
            if draw_button(
                c, &self.fonts, &mut self.inp, id_copy_r,
                Some(if id_copied { Icon::Check } else { Icon::Copy }), "",
                if id_copied { BtnStyle::Active } else { BtnStyle::Ghost }, true,
            ) {
                self.inp.pending_copy = Some(lot.item_id.clone());
            }
            if self.inp.hovered(id_copy_r) {
                self.inp.tooltip = Some(if id_copied {
                    "Скопировано".into()
                } else {
                    "Скопировать код предмета".into()
                });
            }
        }
        if det_layer {
            c.restore();
        }
    }

    fn draw_emission_tab(&mut self, c: &Canvas, body: Rect) {
        let btn_lbl = if self.state.emission_loading { "Обновление" } else { "Обновить" };
        let bw = button_width(&self.fonts, Some(Icon::Refresh), btn_lbl, 112.0);
        if draw_button(
            c, &self.fonts, &mut self.inp,
            Rect::from_xywh(body.left, body.top, bw, 32.0),
            Some(Icon::Refresh), btn_lbl, BtnStyle::Accent, !self.state.emission_loading,
        ) {
            self.state.emission_loading = true;
            self.state.emission_status = "Запрос к EXBO API".into();
            self.state.spawn_extra(self.wake.clone(), |agent, cfg| {
                ExboExtraMsg::Emission(fetch_exbo_emission(agent, cfg))
            });
        }
        draw_text(
            c, &self.fonts, &self.state.emission_status, body.left + bw + 12.0, body.top, 32.0,
            FontKind::Ui, 13.0, palette::TEXT_MUTED,
        );

        let Some(em) = self.state.emission_data.clone() else { return };
        let max_w = body.width().min(920.0);
        let active = em.current_start.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);
        let now_s = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let s_ts = em.previous_start.as_deref().and_then(parse_iso_unix);
        let e_ts = em.previous_end.as_deref().and_then(parse_iso_unix);

        let st_col = if active { palette::NEGATIVE } else { palette::POSITIVE };
        let halo_col = if active { palette::NEGATIVE_HALO } else { palette::POSITIVE_HALO };
        let hero = Rect::from_xywh(body.left, body.top + 48.0, max_w, 108.0);
        panel(c, hero, 8.0, palette::BG_INNER, palette::HAIRLINE);
        hline(c, hero.left + 8.0, hero.right - 8.0, hero.top + 1.0, palette::HIGHLIGHT_TOP);
        let mut dp = Paint::default();
        dp.set_anti_alias(true);
        dp.set_color(halo_col);
        c.draw_circle(Point::new(hero.left + 26.0, hero.top + 32.0), 10.0, &dp);
        dp.set_color(st_col);
        c.draw_circle(Point::new(hero.left + 26.0, hero.top + 32.0), 5.0, &dp);
        draw_text(
            c, &self.fonts, if active { "Идёт выброс" } else { "Выброса сейчас нет" },
            hero.left + 42.0, hero.top + 20.0, 24.0, FontKind::Semi, 18.0, st_col,
        );
        draw_text(
            c, &self.fonts,
            if active { "Время начала по МСК" } else { "Прошло с последнего выброса" },
            hero.left + 20.0, hero.top + 52.0, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED,
        );
        let metric = if active {
            em.current_start.as_deref().map(|s| format!("{} МСК", format_iso_local(s))).unwrap_or_else(|| "—".into())
        } else if let Some(et) = e_ts {
            format_duration_ru((now_s - et).max(0))
        } else {
            "—".into()
        };
        draw_text(
            c, &self.fonts, &metric, hero.left + 20.0, hero.top + 70.0, 28.0,
            FontKind::Mono, 24.0, palette::TEXT_PRIMARY,
        );

        draw_text(c, &self.fonts, "Последний выброс", body.left, hero.bottom + 20.0, 20.0, FontKind::Semi, 14.0, palette::TEXT_SECONDARY);
        let start_fmt = em.previous_start.as_deref().map(|s| format!("{} МСК", format_iso_local(s))).unwrap_or_else(|| "—".into());
        let end_fmt = em.previous_end.as_deref().map(|s| format!("{} МСК", format_iso_local(s))).unwrap_or_else(|| "—".into());
        let dur_fmt = match (s_ts, e_ts) {
            (Some(s), Some(e)) if e >= s => format_duration_ru(e - s),
            _ => "—".into(),
        };
        let gap = 12.0;
        let cw = (max_w - gap * 2.0) / 3.0;
        for (i, (lbl, val, col)) in [
            ("Начало", start_fmt, palette::TEXT_PRIMARY),
            ("Окончание", end_fmt, palette::TEXT_PRIMARY),
            ("Длительность", dur_fmt, palette::ACCENT),
        ]
        .into_iter()
        .enumerate()
        {
            let cr = Rect::from_xywh(body.left + i as f32 * (cw + gap), hero.bottom + 48.0, cw, 68.0);
            panel(c, cr, 8.0, palette::BG_INNER, palette::HAIRLINE);
            draw_text(c, &self.fonts, lbl, cr.left + 16.0, cr.top + 12.0, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
            draw_text_trunc(c, &self.fonts, &val, cr.left + 16.0, cr.top + 32.0, 24.0, cw - 32.0, FontKind::Mono, 18.0, col);
        }
    }

    fn draw_clans_tab(&mut self, c: &Canvas, body: Rect) {
        let lbl = if self.state.clans_loading { "Загрузка" } else { "Загрузить кланы" };
        let bw = button_width(&self.fonts, Some(Icon::Refresh), lbl, 136.0);
        if draw_button(
            c, &self.fonts, &mut self.inp,
            Rect::from_xywh(body.left, body.top, bw, 32.0),
            Some(Icon::Refresh), lbl, BtnStyle::Accent, !self.state.clans_loading,
        ) {
            self.state.clans_loading = true;
            self.state.clans_status = "Загрузка кланов RU".into();
            self.state.spawn_extra(self.wake.clone(), |agent, cfg| {
                ExboExtraMsg::Clans(fetch_exbo_clans_all(agent, cfg))
            });
        }
        draw_text(c, &self.fonts, &self.state.clans_status, body.left + bw + 12.0, body.top, 32.0, FontKind::Ui, 13.0, palette::TEXT_MUTED);

        let ry = body.top + 44.0;
        draw_text(c, &self.fonts, "Поиск клана", body.left, ry, 32.0, FontKind::Ui, 13.0, palette::TEXT_SECONDARY);
        let (_, submit) = draw_text_input(
            c, &self.fonts, &mut self.inp, hash_id("clan_id"),
            Rect::from_xywh(body.left + 92.0, ry, 240.0, 32.0),
            &mut self.state.clan_id_input, "UUID, название или тег", None, false, false, false,
        );
        let open_clicked = draw_button(
            c, &self.fonts, &mut self.inp,
            Rect::from_xywh(body.left + 340.0, ry, 92.0, 32.0),
            None, if self.state.clan_info_loading { "Загрузка" } else { "Открыть" },
            BtnStyle::Default, !self.state.clan_info_loading,
        );
        if (open_clicked || submit) && !self.state.clan_info_loading {
            let raw = self.state.clan_id_input.trim().to_string();
            let resolved = self
                .state
                .clans_data
                .as_ref()
                .and_then(|cd| {
                    let q = raw.to_lowercase();
                    cd.data
                        .iter()
                        .find(|cl| cl.id.eq_ignore_ascii_case(&raw) || cl.name.to_lowercase() == q || cl.tag.to_lowercase() == q)
                        .map(|cl| cl.id.clone())
                })
                .unwrap_or(raw);
            self.state.clan_info_loading = true;
            self.state.clan_info_status = "Запрос данных клана".into();
            self.state.spawn_extra(self.wake.clone(), move |agent, cfg| {
                ExboExtraMsg::ClanInfo(fetch_exbo_clan_info(agent, cfg, &resolved))
            });
        }
        draw_text(c, &self.fonts, &self.state.clan_info_status, body.left + 444.0, ry, 32.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);

        let mut list_top = ry + 48.0;
        if let Some(info) = &self.state.clan_info {
            let card = Rect::from_xywh(body.left, list_top, body.width().min(720.0), 140.0);
            panel(c, card, 8.0, palette::BG_INNER, palette::HAIRLINE);
            draw_text_trunc(
                c, &self.fonts, &format!("[{}] {}", info.tag, info.name),
                card.left + 16.0, card.top + 14.0, 24.0, card.width() - 32.0,
                FontKind::Semi, 18.0, palette::TEXT_PRIMARY,
            );
            for (i, (k, v, mono)) in [
                ("Лидер", info.leader.as_deref().unwrap_or("—").to_string(), false),
                ("Альянс", info.alliance.as_deref().unwrap_or("—").to_string(), false),
                ("Уровень", info.level.map(|v| format_num(i64::from(v))).unwrap_or_else(|| "—".into()), true),
                ("Участников", info.member_count.map(|v| format_num(i64::from(v))).unwrap_or_else(|| "—".into()), true),
            ]
            .into_iter()
            .enumerate()
            {
                let y = card.top + 48.0 + i as f32 * 20.0;
                draw_text(c, &self.fonts, k, card.left + 16.0, y, 18.0, FontKind::Ui, 13.0, palette::TEXT_SECONDARY);
                draw_text_right(
                    c, &self.fonts, &v, card.right - 16.0, y, 18.0,
                    if mono { FontKind::Mono } else { FontKind::Ui }, 13.0, palette::TEXT_PRIMARY,
                );
            }
            list_top = card.bottom + 16.0;
        }

        let mut clicked_id: Option<String> = None;
        if let Some(cd) = &self.state.clans_data {
            if let Some(total) = cd.total_clans {
                draw_text(
                    c, &self.fonts, &format!("Всего кланов в регионе: {}", format_num(total)),
                    body.left, list_top, 18.0, FontKind::Mono, 12.0, palette::TEXT_MUTED,
                );
                list_top += 24.0;
            }
            let list_r = Rect::from_ltrb(body.left, list_top, body.right, body.bottom);
            panel(c, list_r, 8.0, palette::BG_INNER, palette::HAIRLINE);
            let inner = list_r.with_inset((1.0, 1.0));
            let row_h = 44.0;
            let content_h = cd.data.len() as f32 * row_h;
            let scroll = self.inp.register_scroll(hash_id("clans_list"), inner, content_h);
            c.save();
            c.clip_rect(inner, None, true);
            for (i, clan) in cd.data.iter().enumerate() {
                let ry = inner.top + i as f32 * row_h - scroll;
                if ry + row_h < inner.top || ry > inner.bottom {
                    continue;
                }
                if i % 2 == 1 {
                    fill_rect(c, Rect::from_xywh(inner.left, ry, inner.width(), row_h), palette::BG_ROW_ALT);
                }
                hline(c, inner.left, inner.right, ry + row_h - 1.0, palette::HAIRLINE);
                let tag = format!("[{}]", clan.tag);
                draw_text(c, &self.fonts, &tag, inner.left + 16.0, ry, row_h, FontKind::Mono, 13.0, palette::TEXT_MUTED);
                let tw = self.fonts.measure(FontKind::Mono, 13.0, &tag) + 12.0;
                draw_text_trunc(
                    c, &self.fonts, &clan.name, inner.left + 16.0 + tw, ry, row_h,
                    (inner.width() - tw - 240.0).max(80.0), FontKind::Semi, 13.0, palette::TEXT_PRIMARY,
                );
                let meta = format!("ур. {} · {} уч.", clan.level.unwrap_or(0), clan.member_count.unwrap_or(0));
                draw_text_right(c, &self.fonts, &meta, inner.right - 108.0, ry, row_h, FontKind::Mono, 12.0, palette::TEXT_SECONDARY);
                if draw_button(
                    c, &self.fonts, &mut self.inp,
                    Rect::from_xywh(inner.right - 92.0, ry + 8.0, 76.0, 28.0),
                    None, "Детали", BtnStyle::Default, !self.state.clan_info_loading,
                ) {
                    clicked_id = Some(clan.id.clone());
                }
            }
            draw_scrollbar(c, inner, scroll, content_h);
            c.restore();
        }
        if let Some(id) = clicked_id {
            self.state.clan_id_input = id.clone();
            self.state.clan_info_loading = true;
            self.state.clan_info_status = "Запрос данных клана".into();
            self.state.spawn_extra(self.wake.clone(), move |agent, cfg| {
                ExboExtraMsg::ClanInfo(fetch_exbo_clan_info(agent, cfg, &id))
            });
        }
    }

    fn draw_profile_tab(&mut self, c: &Canvas, body: Rect) {
        draw_text(c, &self.fonts, "Никнейм", body.left, body.top, 32.0, FontKind::Ui, 13.0, palette::TEXT_SECONDARY);
        let (_, submit) = draw_text_input(
            c, &self.fonts, &mut self.inp, hash_id("player_name"),
            Rect::from_xywh(body.left + 68.0, body.top, 240.0, 32.0),
            &mut self.state.player_name_input, "Имя игрока", None, false, false, false,
        );
        let clicked = draw_button(
            c, &self.fonts, &mut self.inp,
            Rect::from_xywh(body.left + 316.0, body.top, 92.0, 32.0),
            Some(Icon::Search), if self.state.player_loading { "Поиск" } else { "Найти" },
            BtnStyle::Accent, !self.state.player_loading,
        );
        if (clicked || submit) && !self.state.player_loading {
            let name = self.state.player_name_input.clone();
            self.state.player_loading = true;
            self.state.player_status = "Запрос профиля игрока".into();
            self.state.spawn_extra(self.wake.clone(), move |agent, cfg| {
                ExboExtraMsg::PlayerProfile(fetch_exbo_player_profile(agent, cfg, &name))
            });
        }
        draw_text(c, &self.fonts, &self.state.player_status, body.left + 420.0, body.top, 32.0, FontKind::Ui, 13.0, palette::TEXT_MUTED);

        let Some(p) = self.state.player_profile.clone() else { return };
        let max_w = body.width().min(1320.0);
        let hdr = Rect::from_xywh(body.left, body.top + 48.0, max_w, 120.0);
        panel(c, hdr, 8.0, palette::BG_INNER, palette::HAIRLINE);
        draw_text(c, &self.fonts, &p.username, hdr.left + 20.0, hdr.top + 16.0, 30.0, FontKind::Semi, 24.0, palette::TEXT_PRIMARY);
        let mut bx = hdr.left + 20.0 + self.fonts.measure(FontKind::Semi, 24.0, &p.username) + 12.0;
        if let Some(clan) = &p.clan {
            if let Some(cm) = &clan.member {
                if !cm.rank.trim().is_empty() {
                    let rw = self.fonts.measure(FontKind::Ui, 12.0, &cm.rank) + 16.0;
                    let br = Rect::from_xywh(bx, hdr.top + 19.0, rw, 24.0);
                    panel(c, br, 6.0, palette::BG_RAISED, palette::HAIRLINE_STRONG);
                    draw_text(c, &self.fonts, &cm.rank, br.left + 8.0, br.top, br.height(), FontKind::Ui, 12.0, palette::TEXT_SECONDARY);
                    bx += rw + 8.0;
                }
            }
            if let Some(ci) = &clan.info {
                let txt = format!("[{}] {}", ci.tag, ci.name);
                let rw = self.fonts.measure(FontKind::Ui, 12.0, &txt) + 16.0;
                let br = Rect::from_xywh(bx, hdr.top + 19.0, rw, 24.0);
                panel(c, br, 6.0, palette::BG_RAISED, palette::HAIRLINE);
                draw_text(c, &self.fonts, &txt, br.left + 8.0, br.top, br.height(), FontKind::Ui, 12.0, palette::TEXT_PRIMARY);
            }
        }
        hline(c, hdr.left + 20.0, hdr.right - 20.0, hdr.top + 56.0, palette::HAIRLINE);
        let meta_y = hdr.top + 68.0;
        let uuid_s = short_uuid(&p.uuid);
        draw_text(c, &self.fonts, "UUID", hdr.left + 20.0, meta_y, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
        draw_text(c, &self.fonts, &uuid_s, hdr.left + 20.0, meta_y + 18.0, 20.0, FontKind::Mono, 13.0, palette::TEXT_SECONDARY);
        let cx = hdr.left + 20.0 + self.fonts.measure(FontKind::Mono, 13.0, &uuid_s) + 6.0;
        if draw_button(c, &self.fonts, &mut self.inp, Rect::from_xywh(cx, meta_y + 16.0, 24.0, 24.0), Some(Icon::Copy), "", BtnStyle::Ghost, true) {
            self.inp.pending_copy = Some(p.uuid.clone());
        }
        let mut mx = hdr.left + 20.0 + self.fonts.measure(FontKind::Mono, 13.0, &uuid_s) + 46.0;
        mx = mx.max(hdr.left + 200.0);
        let login_s = p.last_login.as_deref().map(format_iso_local).unwrap_or_else(|| "—".into());
        for (k, v, mono) in [
            ("Альянс", p.alliance.as_deref().unwrap_or("—").to_string(), false),
            ("Статус", p.status.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("—").to_string(), false),
            ("Последний вход", login_s, true),
        ] {
            if mx + 120.0 > hdr.right - 16.0 {
                break;
            }
            let kw = self.fonts.measure(FontKind::Ui, 12.0, k);
            let vw = self.fonts.measure(if mono { FontKind::Mono } else { FontKind::Semi }, 13.0, &v);
            draw_text(c, &self.fonts, k, mx, meta_y, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
            draw_text_trunc(
                c, &self.fonts, &v, mx, meta_y + 18.0, 20.0, (hdr.right - 16.0 - mx).max(60.0),
                if mono { FontKind::Mono } else { FontKind::Semi }, 13.0, palette::TEXT_PRIMARY,
            );
            mx += kw.max(vw).max(120.0) + 32.0;
        }

        if !p.stats.is_empty() {
            let st_top = hdr.bottom + 20.0;
            draw_text(c, &self.fonts, "Статистика", body.left, st_top, 20.0, FontKind::Semi, 14.0, palette::TEXT_SECONDARY);
            draw_text(
                c, &self.fonts, &format!("{} метрик", format_num(p.stats.len() as i64)),
                body.left + 88.0, st_top, 20.0, FontKind::Mono, 12.0, palette::TEXT_MUTED,
            );
            let grid = Rect::from_ltrb(body.left, st_top + 28.0, body.left + max_w, body.bottom);
            let cols = ((max_w / 240.0).floor() as usize).clamp(2, 4);
            let gap = 12.0;
            let cw = (max_w - gap * (cols as f32 - 1.0)) / cols as f32;
            let rows = p.stats.len().div_ceil(cols);
            let ch = 68.0;
            let content_h = rows as f32 * (ch + gap);
            let scroll = self.inp.register_scroll(hash_id("prof_stats"), grid, content_h);
            c.save();
            c.clip_rect(grid, None, true);
            for (idx, st) in p.stats.iter().enumerate() {
                let r = idx / cols;
                let col = idx % cols;
                let ry = grid.top + r as f32 * (ch + gap) - scroll;
                if ry + ch < grid.top || ry > grid.bottom {
                    continue;
                }
                let cr = Rect::from_xywh(grid.left + col as f32 * (cw + gap), ry, cw, ch);
                panel(c, cr, 8.0, palette::BG_INNER, palette::HAIRLINE);
                draw_text_trunc(
                    c, &self.fonts, stat_key_ru(&st.id), cr.left + 16.0, cr.top + 12.0, 16.0,
                    cw - 32.0, FontKind::Ui, 12.0, palette::TEXT_MUTED,
                );
                let vc = if is_accent_stat(&st.id) { palette::ACCENT } else { palette::TEXT_PRIMARY };
                draw_text_trunc(
                    c, &self.fonts, &format_stat_value(&st.value), cr.left + 16.0, cr.top + 32.0, 24.0,
                    cw - 32.0, FontKind::Mono, 18.0, vc,
                );
            }
            draw_scrollbar(c, grid, scroll, content_h);
            c.restore();
        }
    }

    fn draw_accounting_tab(&mut self, c: &Canvas, body: Rect) {
        let mut dirty = false;
        let q = self.state.acc_search.trim().to_lowercase();
        let filtered: Vec<usize> = self
            .state
            .acc_entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                let is_closed = e.closed || parse_money_input(&e.sell_total).map(|v| v > 0).unwrap_or(false);
                let mf = match self.state.acc_filter {
                    AccountingFilter::Open => !is_closed,
                    AccountingFilter::Closed => is_closed,
                    AccountingFilter::All => true,
                    AccountingFilter::Favorites => e.favorite,
                };
                mf && (q.is_empty() || e.item_name.to_lowercase().contains(&q) || e.comment.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect();

        let (mut sum_buy, mut sum_rev, mut closed_buy, mut sum_profit) = (0i64, 0i64, 0i64, 0i64);
        for &idx in &filtered {
            let e = &self.state.acc_entries[idx];
            let b_opt = parse_money_input(&e.buy_total).filter(|v| *v >= 0);
            let s_opt = parse_money_input(&e.sell_total).filter(|v| *v > 0);
            if let Some(b) = b_opt {
                sum_buy = sum_buy.saturating_add(b);
            }
            if let Some(s) = s_opt {
                let g = if e.fee_5pct { (s as f64 * 0.95).round() as i64 } else { s };
                sum_rev = sum_rev.saturating_add(g);
                if let Some(b) = b_opt {
                    closed_buy = closed_buy.saturating_add(b);
                    sum_profit = sum_profit.saturating_add(g.saturating_sub(b));
                }
            }
        }
        let roi_s = if closed_buy > 0 {
            format!("{:.1}%", (sum_profit as f64 / closed_buy as f64) * 100.0).replace('.', ",")
        } else {
            "—".into()
        };
        let p_col = if sum_profit > 0 {
            palette::POSITIVE
        } else if sum_profit < 0 {
            palette::NEGATIVE
        } else {
            palette::TEXT_PRIMARY
        };

        // 4-card summary strip with top specular edge and semantic tint on profit
        let gap = 12.0;
        let sw = (body.width() - gap * 3.0) / 4.0;
        for (i, (lbl, val, col)) in [
            ("Покупки", format_num(sum_buy), palette::TEXT_PRIMARY),
            ("Выручка после 5%", format_num(sum_rev), palette::TEXT_PRIMARY),
            ("Чистая прибыль", format_signed(sum_profit), p_col),
            ("ROI по закрытым", roi_s, p_col),
        ]
        .into_iter()
        .enumerate()
        {
            let sr = Rect::from_xywh(body.left + i as f32 * (sw + gap), body.top, sw, 68.0);
            let bg = if i == 2 && sum_profit > 0 {
                palette::POSITIVE_TINT
            } else if i == 2 && sum_profit < 0 {
                palette::NEGATIVE_TINT
            } else {
                palette::BG_INNER
            };
            panel(c, sr, 8.0, palette::BG_INNER, palette::HAIRLINE);
            if i == 2 && sum_profit != 0 {
                fill_rrect(c, sr.with_inset((1.0, 1.0)), 7.0, bg);
            }
            hline(c, sr.left + 8.0, sr.right - 8.0, sr.top + 1.0, palette::HIGHLIGHT_TOP);
            draw_text(c, &self.fonts, lbl, sr.left + 16.0, sr.top + 12.0, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
            draw_text_trunc(c, &self.fonts, &val, sr.left + 16.0, sr.top + 32.0, 24.0, sw - 32.0, FontKind::Mono, 18.0, col);
        }

        // Toolbar
        let tb_y = body.top + 80.0;
        if draw_button(
            c, &self.fonts, &mut self.inp,
            Rect::from_xywh(body.left, tb_y, 96.0, 32.0),
            None, "Добавить", BtnStyle::Accent, true,
        ) {
            self.state.acc_show_add = !self.state.acc_show_add;
            self.state.acc_show_help = false;
        }
        let search_w = (body.width() - 560.0).clamp(160.0, 340.0);
        if draw_text_input(
            c, &self.fonts, &mut self.inp, hash_id("acc_search"),
            Rect::from_xywh(body.left + 104.0, tb_y, search_w, 32.0),
            &mut self.state.acc_search, "Поиск", Some(Icon::Search), false, false, false,
        ).0 {
            self.state.acc_page = 0;
        }

        let help_w = button_width(&self.fonts, None, "Справка", 80.0);
        if draw_button(
            c, &self.fonts, &mut self.inp,
            Rect::from_xywh(body.right - help_w, tb_y, help_w, 32.0),
            None, "Справка",
            if self.state.acc_show_help { BtnStyle::Active } else { BtnStyle::Default },
            true,
        ) {
            self.state.acc_show_help = !self.state.acc_show_help;
            self.state.acc_show_add = false;
        }

        let seg_items = [
            (AccountingFilter::Open, "Открытые", None, 80.0),
            (AccountingFilter::Closed, "Закрытые", None, 80.0),
            (AccountingFilter::All, "Все", None, 52.0),
            (
                AccountingFilter::Favorites,
                "Избранное",
                Some(if self.state.acc_filter == AccountingFilter::Favorites { Icon::StarFilled } else { Icon::Star }),
                104.0,
            ),
        ];
        let seg_w: f32 = seg_items.iter().map(|i| i.3).sum::<f32>() + 12.0 + 8.0;
        let seg_r = Rect::from_xywh(body.right - help_w - 8.0 - seg_w, tb_y, seg_w, 32.0);
        panel(c, seg_r, 8.0, palette::BG_INNER, palette::HAIRLINE);
        let mut sx = seg_r.left + 4.0;
        for (flt, lbl, ic, iw) in seg_items {
            if draw_button(
                c, &self.fonts, &mut self.inp,
                Rect::from_xywh(sx, seg_r.top + 4.0, iw, 24.0),
                ic, lbl,
                if self.state.acc_filter == flt { BtnStyle::SegActive } else { BtnStyle::SegInactive },
                true,
            ) {
                self.state.acc_filter = flt;
                self.state.acc_page = 0;
            }
            sx += iw + 4.0;
        }

        let mut next_y = tb_y + 44.0;
        if self.state.acc_show_add {
            let add_r = Rect::from_xywh(body.left, next_y, body.width(), 56.0);
            panel(c, add_r, 8.0, palette::BG_INNER, palette::ACCENT_BORDER);
            let ay = add_r.top + 12.0;
            let mut ax = add_r.left + 12.0;
            draw_text_input(c, &self.fonts, &mut self.inp, hash_id("an_name"), Rect::from_xywh(ax, ay, 210.0, 32.0), &mut self.state.acc_new_name, "Название предмета", None, false, false, false);
            ax += 218.0;
            draw_text_input(c, &self.fonts, &mut self.inp, hash_id("an_comm"), Rect::from_xywh(ax, ay, 170.0, 32.0), &mut self.state.acc_new_comment, "Комментарий", None, false, false, false);
            ax += 178.0;
            draw_text_input(c, &self.fonts, &mut self.inp, hash_id("an_qty"), Rect::from_xywh(ax, ay, 56.0, 32.0), &mut self.state.acc_new_qty, "Шт", None, true, false, true);
            ax += 64.0;
            draw_text_input(c, &self.fonts, &mut self.inp, hash_id("an_buy"), Rect::from_xywh(ax, ay, 100.0, 32.0), &mut self.state.acc_new_buy, "Покупка", None, true, false, true);
            ax += 108.0;
            draw_text_input(c, &self.fonts, &mut self.inp, hash_id("an_sell"), Rect::from_xywh(ax, ay, 100.0, 32.0), &mut self.state.acc_new_sell, "Продажа", None, true, false, true);
            ax += 108.0;
            draw_checkbox(c, &mut self.inp, Rect::from_xywh(ax, ay, 24.0, 32.0), &mut self.state.acc_new_fee);
            draw_text(c, &self.fonts, "5%", ax + 24.0, ay, 32.0, FontKind::Mono, 12.0, palette::TEXT_SECONDARY);
            ax += 52.0;
            if draw_button(c, &self.fonts, &mut self.inp, Rect::from_xywh(ax, ay, 92.0, 32.0), None, "Сохранить", BtnStyle::Accent, true) {
                let name = self.state.acc_new_name.trim().to_string();
                if !name.is_empty() {
                    let (date, time) = current_msk_date_time();
                    let closed = parse_money_input(&self.state.acc_new_sell).map(|v| v > 0).unwrap_or(false);
                    let id = self.state.acc_next_id;
                    self.state.acc_next_id += 1;
                    self.state.acc_entries.insert(0, AccountingEntry {
                        id, date, time, item_name: name,
                        comment: self.state.acc_new_comment.trim().to_string(),
                        qty: if self.state.acc_new_qty.trim().is_empty() { "1".into() } else { self.state.acc_new_qty.trim().to_string() },
                        buy_total: self.state.acc_new_buy.trim().to_string(),
                        sell_total: self.state.acc_new_sell.trim().to_string(),
                        fee_5pct: self.state.acc_new_fee,
                        favorite: false, closed,
                    });
                    self.state.acc_new_name.clear();
                    self.state.acc_new_comment.clear();
                    self.state.acc_new_qty = "1".into();
                    self.state.acc_new_buy.clear();
                    self.state.acc_new_sell.clear();
                    self.state.acc_show_add = false;
                    self.state.acc_page = 0;
                    dirty = true;
                }
            }
            if draw_button(c, &self.fonts, &mut self.inp, Rect::from_xywh(ax + 100.0, ay, 80.0, 32.0), None, "Отмена", BtnStyle::Default, true) {
                self.state.acc_show_add = false;
            }
            next_y = add_r.bottom + 12.0;
        } else if self.state.acc_show_help {
            let hr = Rect::from_xywh(body.left, next_y, body.width(), 88.0);
            panel(c, hr, 8.0, palette::BG_INNER, palette::HAIRLINE);
            for (i, line) in [
                "Данные сохраняются автоматически в accounting.json",
                "Заполните поле «Продажа», чтобы рассчитать выручку, прибыль и ROI (флаг 5% = × 0,95)",
                "Ctrl+клик по двум строкам с одинаковым предметом объединит их; ПКМ — избранное / закрыть / удалить",
            ]
            .into_iter()
            .enumerate()
            {
                draw_text(c, &self.fonts, line, hr.left + 16.0, hr.top + 14.0 + i as f32 * 20.0, 18.0, FontKind::Ui, 13.0, palette::TEXT_SECONDARY);
            }
            next_y = hr.bottom + 12.0;
        }

        // Table
        let tbl = Rect::from_ltrb(body.left, next_y, body.right, body.bottom);
        panel(c, tbl, 8.0, palette::BG_INNER, palette::HAIRLINE);

        let col_date = 86.0;
        let col_name = 190.0;
        let col_qty = 48.0;
        let col_buy = 92.0;
        let col_unit = 82.0;
        let col_sell = 92.0;
        let col_get = 88.0;
        let col_diff = 88.0;
        let col_pct = 62.0;
        let col_fee = 36.0;
        let cg = 8.0;
        let fixed = col_date + col_name + col_qty + col_buy + col_unit + col_sell + col_get + col_diff + col_pct + col_fee + cg * 10.0 + 24.0;
        let col_comm = (tbl.width() - fixed).max(120.0);

        let hdr_r = Rect::from_xywh(tbl.left + 1.0, tbl.top + 1.0, tbl.width() - 2.0, 34.0);
        fill_rrect(c, hdr_r, 7.0, palette::BG_CARD);
        fill_rect(c, Rect::from_xywh(hdr_r.left, hdr_r.bottom - 8.0, hdr_r.width(), 8.0), palette::BG_CARD);
        hline(c, tbl.left + 1.0, tbl.right - 1.0, hdr_r.bottom, palette::HAIRLINE);

        let mut hx = hdr_r.left + 12.0;
        for (lbl, cw, right) in [
            ("Дата", col_date, false), ("Предмет", col_name, false), ("Комментарий", col_comm, false),
            ("Шт", col_qty, true), ("Покупка", col_buy, true), ("За шт", col_unit, true),
            ("Продажа", col_sell, true), ("Получу", col_get, true), ("Прибыль", col_diff, true),
            ("ROI", col_pct, true), ("5%", col_fee, true),
        ] {
            if right {
                draw_text_right(c, &self.fonts, lbl, hx + cw, hdr_r.top, hdr_r.height(), FontKind::Ui, 12.0, palette::TEXT_MUTED);
            } else {
                draw_text(c, &self.fonts, lbl, hx, hdr_r.top, hdr_r.height(), FontKind::Ui, 12.0, palette::TEXT_MUTED);
            }
            hx += cw + cg;
        }

        let page_size = 25usize;
        let total_pages = filtered.len().max(1).div_ceil(page_size);
        if self.state.acc_page >= total_pages {
            self.state.acc_page = total_pages - 1;
        }
        let p_start = self.state.acc_page * page_size;
        let p_end = (p_start + page_size).min(filtered.len());
        let page_idxs: Vec<usize> = filtered[p_start..p_end].to_vec();

        let footer_h = 44.0;
        let rows_r = Rect::from_ltrb(tbl.left + 1.0, hdr_r.bottom + 1.0, tbl.right - 1.0, tbl.bottom - footer_h);
        let row_h = 48.0;
        let content_h = page_idxs.len() as f32 * row_h;
        let scroll = self.inp.register_scroll(hash_id("acc_rows"), rows_r, content_h);

        let mut to_delete: Option<usize> = None;
        let mut merge_click: Option<(usize, u64)> = None;

        c.save();
        c.clip_rect(rows_r, None, true);
        if page_idxs.is_empty() {
            let t = "Записей пока нет";
            draw_text(c, &self.fonts, t, rows_r.center_x() - self.fonts.measure(FontKind::Semi, 14.0, t) * 0.5, rows_r.top + 60.0, 22.0, FontKind::Semi, 14.0, palette::TEXT_PRIMARY);
            let sub = "Нажмите «Добавить», чтобы внести первую сделку";
            draw_text(c, &self.fonts, sub, rows_r.center_x() - self.fonts.measure(FontKind::Ui, 13.0, sub) * 0.5, rows_r.top + 86.0, 20.0, FontKind::Ui, 13.0, palette::TEXT_MUTED);
        }

        for (ri, idx) in page_idxs.into_iter().enumerate() {
            let ry = rows_r.top + ri as f32 * row_h - scroll;
            if ry + row_h < rows_r.top || ry > rows_r.bottom {
                continue;
            }
            let rr = Rect::from_xywh(rows_r.left, ry, rows_r.width(), row_h);
            let is_merge = self.state.acc_merge_selected == Some(self.state.acc_entries[idx].id);
            let bg = if is_merge {
                palette::BG_SELECTED
            } else if ri % 2 == 1 {
                palette::BG_ROW_ALT
            } else {
                palette::BG_INNER
            };
            fill_rect(c, rr, bg);
            hline(c, rr.left, rr.right, rr.bottom - 1.0, palette::HAIRLINE);
            if is_merge {
                fill_rect(c, Rect::from_xywh(rr.left, rr.top, 2.0, row_h), palette::ACCENT);
            }

            if self.inp.right_clicked(rr) {
                let fav_lbl = if self.state.acc_entries[idx].favorite { "Убрать из избранного" } else { "В избранное" };
                let cls_lbl = if self.state.acc_entries[idx].closed { "Открыть заново" } else { "Отметить закрытым" };
                self.inp.open_menu = Some(OpenContextMenu {
                    id: hash_id2("acc_menu", idx),
                    pos: self.inp.mouse_pos,
                    items: vec![
                        ("fav".into(), fav_lbl.into()),
                        ("close".into(), cls_lbl.into()),
                        ("del".into(), "Удалить запись".into()),
                    ],
                    opened_at: self.inp.frame_now,
                    last_popup_rect: None,
                });
            }
            if let Some((mid, act)) = self.inp.menu_result.clone() {
                if mid == hash_id2("acc_menu", idx) {
                    self.inp.menu_result = None;
                    match act.as_str() {
                        "fav" => { self.state.acc_entries[idx].favorite = !self.state.acc_entries[idx].favorite; dirty = true; }
                        "close" => { self.state.acc_entries[idx].closed = !self.state.acc_entries[idx].closed; dirty = true; }
                        "del" => { to_delete = Some(idx); }
                        _ => {}
                    }
                }
            }

            let entry = &mut self.state.acc_entries[idx];
            let mut rx = rr.left + 12.0;

            // Date/Time stacked
            draw_text(c, &self.fonts, &entry.date, rx, ry + 7.0, 16.0, FontKind::Mono, 12.0, palette::TEXT_SECONDARY);
            draw_text(c, &self.fonts, &entry.time, rx, ry + 25.0, 16.0, FontKind::Mono, 12.0, palette::TEXT_MUTED);
            rx += col_date + cg;

            // Star + Name + Copy
            let star_r = Rect::from_xywh(rx, ry + 12.0, 22.0, 24.0);
            if draw_button(
                c, &self.fonts, &mut self.inp, star_r,
                Some(if entry.favorite { Icon::StarFilled } else { Icon::Star }), "",
                if entry.favorite { BtnStyle::Gold } else { BtnStyle::Ghost }, true,
            ) {
                entry.favorite = !entry.favorite;
                dirty = true;
            }
            let nr = Rect::from_xywh(rx + 26.0, ry + 8.0, col_name - 52.0, 32.0);
            draw_text_trunc(c, &self.fonts, &entry.item_name, nr.left, nr.top, nr.height(), nr.width(), FontKind::Semi, 13.0, palette::TEXT_PRIMARY);
            if self.inp.ctrl_held && self.inp.clicked(nr) {
                merge_click = Some((idx, entry.id));
            }
            if draw_button(c, &self.fonts, &mut self.inp, Rect::from_xywh(rx + col_name - 24.0, ry + 12.0, 24.0, 24.0), Some(Icon::Copy), "", BtnStyle::Ghost, true) {
                self.inp.pending_copy = Some(entry.item_name.clone());
            }
            rx += col_name + cg;

            // Comment
            if draw_text_input(
                c, &self.fonts, &mut self.inp, hash_id2("ac_c", entry.id as usize),
                Rect::from_xywh(rx, ry + 10.0, col_comm, 28.0),
                &mut entry.comment, "Комментарий", None, false, true, false,
            ).0 { dirty = true; }
            rx += col_comm + cg;

            // Qty
            if draw_text_input(
                c, &self.fonts, &mut self.inp, hash_id2("ac_q", entry.id as usize),
                Rect::from_xywh(rx, ry + 10.0, col_qty, 28.0),
                &mut entry.qty, "1", None, true, true, true,
            ).0 { dirty = true; }
            rx += col_qty + cg;

            // Buy
            if draw_text_input(
                c, &self.fonts, &mut self.inp, hash_id2("ac_b", entry.id as usize),
                Rect::from_xywh(rx, ry + 10.0, col_buy, 28.0),
                &mut entry.buy_total, "—", None, true, true, true,
            ).0 { dirty = true; }
            rx += col_buy + cg;

            let qty_v = parse_money_input(&entry.qty).unwrap_or(1).max(1);
            let buy_o = parse_money_input(&entry.buy_total).filter(|v| *v >= 0);
            let sell_o = parse_money_input(&entry.sell_total).filter(|v| *v > 0);
            let unit_s = buy_o.map(|b| format_num(b / qty_v)).unwrap_or_else(|| "—".into());
            draw_text_right(c, &self.fonts, &unit_s, rx + col_unit, ry, row_h, FontKind::Mono, 12.0, palette::TEXT_MUTED);
            rx += col_unit + cg;

            // Sell
            if draw_text_input(
                c, &self.fonts, &mut self.inp, hash_id2("ac_s", entry.id as usize),
                Rect::from_xywh(rx, ry + 10.0, col_sell, 28.0),
                &mut entry.sell_total, "—", None, true, true, true,
            ).0 { dirty = true; }
            rx += col_sell + cg;

            let get_o = sell_o.map(|s| if entry.fee_5pct { (s as f64 * 0.95).round() as i64 } else { s });
            draw_text_right(c, &self.fonts, &get_o.map(format_num).unwrap_or_else(|| "—".into()), rx + col_get, ry, row_h, FontKind::Mono, 13.0, palette::TEXT_SECONDARY);
            rx += col_get + cg;

            let diff_o = match (get_o, buy_o) { (Some(g), Some(b)) => Some(g.saturating_sub(b)), _ => None };
            let (ds, dc) = match diff_o {
                Some(d) if d > 0 => (format_signed(d), palette::POSITIVE),
                Some(d) if d < 0 => (format_num(d), palette::NEGATIVE),
                Some(_) => ("0".into(), palette::TEXT_SECONDARY),
                None => ("—".into(), palette::TEXT_MUTED),
            };
            draw_text_right(c, &self.fonts, &ds, rx + col_diff, ry, row_h, FontKind::Mono, 13.0, dc);
            rx += col_diff + cg;

            let (ps, pc) = match (diff_o, buy_o) {
                (Some(d), Some(b)) if b > 0 => {
                    let pct = (d as f64 / b as f64) * 100.0;
                    (format!("{pct:.1}%").replace('.', ","), if pct > 0.0 { palette::POSITIVE } else if pct < 0.0 { palette::NEGATIVE } else { palette::TEXT_SECONDARY })
                }
                _ => ("—".into(), palette::TEXT_MUTED),
            };
            draw_text_right(c, &self.fonts, &ps, rx + col_pct, ry, row_h, FontKind::Mono, 12.0, pc);
            rx += col_pct + cg;

            if draw_checkbox(c, &mut self.inp, Rect::from_xywh(rx, ry, col_fee, row_h), &mut entry.fee_5pct) {
                dirty = true;
            }
        }
        draw_scrollbar(c, rows_r, scroll, content_h);
        c.restore();

        // Footer
        let ft = Rect::from_ltrb(tbl.left + 1.0, tbl.bottom - footer_h, tbl.right - 1.0, tbl.bottom - 1.0);
        fill_rrect(c, ft, 7.0, palette::BG_CARD);
        fill_rect(c, Rect::from_xywh(ft.left, ft.top, ft.width(), 8.0), palette::BG_CARD);
        hline(c, ft.left, ft.right, ft.top, palette::HAIRLINE);
        draw_text(
            c, &self.fonts,
            &format!("Всего {} · Ctrl+клик объединяет одинаковые предметы", format_num(filtered.len() as i64)),
            ft.left + 12.0, ft.top, ft.height(), FontKind::Mono, 12.0, palette::TEXT_MUTED,
        );
        let mut px = ft.right - 12.0;
        if draw_button(c, &self.fonts, &mut self.inp, Rect::from_xywh(px - 28.0, ft.top + 8.0, 28.0, 28.0), Some(Icon::ChevronRight), "", BtnStyle::Default, self.state.acc_page + 1 < total_pages) {
            self.state.acc_page += 1;
        }
        px -= 32.0;
        let ptxt = format!("{} / {total_pages}", self.state.acc_page + 1);
        let pw = (self.fonts.measure(FontKind::Mono, 12.0, &ptxt) + 24.0).max(56.0);
        panel(c, Rect::from_xywh(px - pw, ft.top + 8.0, pw, 28.0), 6.0, palette::BG_INNER, palette::HAIRLINE);
        draw_text(c, &self.fonts, &ptxt, px - pw + 12.0, ft.top + 8.0, 28.0, FontKind::Mono, 12.0, palette::TEXT_PRIMARY);
        px -= pw + 4.0;
        if draw_button(c, &self.fonts, &mut self.inp, Rect::from_xywh(px - 28.0, ft.top + 8.0, 28.0, 28.0), Some(Icon::ChevronLeft), "", BtnStyle::Default, self.state.acc_page > 0) {
            self.state.acc_page = self.state.acc_page.saturating_sub(1);
        }

        // Merge logic
        if let Some((clicked_idx, clicked_id)) = merge_click {
            if let Some(prev_id) = self.state.acc_merge_selected {
                if prev_id != clicked_id {
                    if let Some(prev_idx) = self.state.acc_entries.iter().position(|e| e.id == prev_id) {
                        let (keep, drop_idx) = if prev_idx < clicked_idx { (prev_idx, clicked_idx) } else { (clicked_idx, prev_idx) };
                        let n1 = self.state.acc_entries[keep].item_name.trim().to_lowercase();
                        let n2 = self.state.acc_entries[drop_idx].item_name.trim().to_lowercase();
                        if !n1.is_empty() && n1 == n2 {
                            let q1 = parse_money_input(&self.state.acc_entries[keep].qty).unwrap_or(1).max(1);
                            let q2 = parse_money_input(&self.state.acc_entries[drop_idx].qty).unwrap_or(1).max(1);
                            let b_sum = parse_money_input(&self.state.acc_entries[keep].buy_total).unwrap_or(0)
                                .saturating_add(parse_money_input(&self.state.acc_entries[drop_idx].buy_total).unwrap_or(0));
                            let s_sum = parse_money_input(&self.state.acc_entries[keep].sell_total).unwrap_or(0)
                                .saturating_add(parse_money_input(&self.state.acc_entries[drop_idx].sell_total).unwrap_or(0));
                            let df = self.state.acc_entries[drop_idx].favorite;
                            let dc = self.state.acc_entries[drop_idx].closed;
                            let dm = self.state.acc_entries[drop_idx].comment.trim().to_string();
                            let k = &mut self.state.acc_entries[keep];
                            k.qty = q1.saturating_add(q2).to_string();
                            k.buy_total = if b_sum > 0 { b_sum.to_string() } else { String::new() };
                            k.sell_total = if s_sum > 0 { s_sum.to_string() } else { String::new() };
                            k.favorite |= df;
                            k.closed = (k.closed && dc) || s_sum > 0;
                            if !dm.is_empty() {
                                if k.comment.trim().is_empty() { k.comment = dm; } else { k.comment.push_str(&format!("; {dm}")); }
                            }
                            self.state.acc_entries.remove(drop_idx);
                            dirty = true;
                        }
                    }
                }
                self.state.acc_merge_selected = None;
            } else {
                self.state.acc_merge_selected = Some(clicked_id);
            }
        }
        if let Some(idx) = to_delete {
            if idx < self.state.acc_entries.len() {
                if self.state.acc_merge_selected == Some(self.state.acc_entries[idx].id) {
                    self.state.acc_merge_selected = None;
                }
                self.state.acc_entries.remove(idx);
                dirty = true;
            }
        }
        if dirty {
            save_accounting(&self.state.acc_entries);
        }
    }

    fn draw_tools_tab(
        &mut self,
        c: &Canvas,
        body: Rect,
        catalog_add: &mut Option<String>,
        catalog_remove: &mut Option<String>,
        reload_catalog: &mut bool,
    ) {
        let side_w = 248.0_f32.min(body.width() * 0.28);
        let side_r = Rect::from_xywh(body.left, body.top, side_w, body.height());
        let main_r = Rect::from_ltrb(side_r.right + 16.0, body.top, body.right, body.bottom);
        let wake = self.wake.clone();
        tools_ui::draw_tools_sidebar(c, &self.fonts, &mut self.inp, &mut self.tools, side_r, &wake);
        match self.tools.active {
            tools::ToolSection::Builds => self.draw_builds_tab(c, main_r),
            tools::ToolSection::Catalog => {
                draw_text(
                    c, &self.fonts, "Управление каталогом и отслеживаемыми предметами",
                    main_r.left, main_r.top, 22.0, FontKind::Ui, 14.0, palette::TEXT_SECONDARY,
                );
                if self.state.catalog.is_empty() {
                    draw_text(
                        c, &self.fonts, "Каталог пока не загружен",
                        main_r.left, main_r.top + 36.0, 32.0, FontKind::Ui, 13.0, palette::TEXT_MUTED,
                    );
                    let bw = button_width(&self.fonts, Some(Icon::Refresh), "Загрузить каталог", 148.0);
                    if draw_button(
                        c, &self.fonts, &mut self.inp,
                        Rect::from_xywh(main_r.left + 190.0, main_r.top + 36.0, bw, 32.0),
                        Some(Icon::Refresh), "Загрузить каталог", BtnStyle::Default, true,
                    ) {
                        *reload_catalog = true;
                    }
                } else {
                    let box_r = Rect::from_ltrb(main_r.left, main_r.top + 32.0, main_r.right, main_r.bottom.min(main_r.top + 420.0));
                    self.draw_catalog_box(c, box_r, catalog_add, catalog_remove, reload_catalog);
                }
            }
            _ => tools_ui::draw_tool_panel(
                c, &self.fonts, &mut self.inp, &mut self.tools, &self.builds, main_r, &wake,
            ),
        }
    }

    fn draw_crosshair_tab(&mut self, c: &Canvas, body: Rect) {
        let mut dirty = false;
        let gap = 16.0;
        let left_w = (body.width() * 0.45).clamp(360.0, 560.0);
        let right_w = (body.width() - left_w - gap).max(320.0);
        let left_r = Rect::from_xywh(body.left, body.top, left_w, body.height());
        let right_r = Rect::from_xywh(left_r.right + gap, body.top, right_w, body.height());

        // ---------- LEFT COLUMN ----------
        // 1. Master status + toggle card
        let status_r = Rect::from_xywh(left_r.left, left_r.top, left_r.width(), 76.0);
        panel(c, status_r, 8.0, palette::BG_INNER, palette::HAIRLINE);
        hline(c, status_r.left + 8.0, status_r.right - 8.0, status_r.top + 1.0, palette::HIGHLIGHT_TOP);
        let active = self.crosshair_cfg.enabled;
        let st_col = if active { palette::POSITIVE } else { palette::TEXT_MUTED };
        let mut dp = Paint::default();
        dp.set_anti_alias(true);
        if active {
            dp.set_color(palette::POSITIVE_HALO);
            c.draw_circle(Point::new(status_r.left + 26.0, status_r.top + 28.0), 10.0, &dp);
        }
        dp.set_color(st_col);
        c.draw_circle(Point::new(status_r.left + 26.0, status_r.top + 28.0), 4.5, &dp);
        draw_text(
            c, &self.fonts,
            if active { "Оверлей активен" } else { "Оверлей выключен" },
            status_r.left + 42.0, status_r.top + 16.0, 24.0,
            FontKind::Semi, 16.0, if active { palette::TEXT_PRIMARY } else { palette::TEXT_SECONDARY },
        );
        draw_text_trunc(
            c, &self.fonts, "Поверх всех окон · клики проходят сквозь",
            status_r.left + 20.0, status_r.top + 44.0, 18.0, status_r.width() - 170.0,
            FontKind::Ui, 12.0, palette::TEXT_MUTED,
        );
        let tog_lbl = if active { "Выключить" } else { "Включить" };
        let tog_w = button_width(&self.fonts, Some(Icon::Crosshair), tog_lbl, 118.0);
        let tog_r = Rect::from_xywh(status_r.right - 16.0 - tog_w, status_r.top + 22.0, tog_w, 32.0);
        if draw_button(
            c, &self.fonts, &mut self.inp, tog_r,
            Some(Icon::Crosshair), tog_lbl,
            if active { BtnStyle::Danger } else { BtnStyle::Accent }, true,
        ) {
            self.crosshair_cfg.enabled = !self.crosshair_cfg.enabled;
            dirty = true;
        }

        // 2. Live Preview card with background switcher
        let prev_top = status_r.bottom + 12.0;
        let prev_h = (left_r.bottom - prev_top - 220.0).clamp(220.0, 320.0);
        let prev_r = Rect::from_xywh(left_r.left, prev_top, left_r.width(), prev_h);
        panel(c, prev_r, 8.0, palette::BG_INNER, palette::HAIRLINE);
        draw_text(
            c, &self.fonts, "Предпросмотр",
            prev_r.left + 16.0, prev_r.top + 10.0, 24.0,
            FontKind::Semi, 13.0, palette::TEXT_PRIMARY,
        );
        let bg_modes = [(0u8, "Тёмный", 58.0), (1, "Светлый", 64.0), (2, "Сетка", 54.0), (3, "Среда", 54.0)];
        let bg_seg_w: f32 = bg_modes.iter().map(|i| i.2).sum::<f32>() + 12.0 + 8.0;
        let bg_seg = Rect::from_xywh(prev_r.right - 12.0 - bg_seg_w, prev_r.top + 8.0, bg_seg_w, 28.0);
        panel(c, bg_seg, 6.0, palette::BG_DEEP, palette::HAIRLINE);
        let mut bx = bg_seg.left + 4.0;
        for (idx, lbl, bw) in bg_modes {
            if draw_button(
                c, &self.fonts, &mut self.inp,
                Rect::from_xywh(bx, bg_seg.top + 3.0, bw, 22.0),
                None, lbl,
                if self.crosshair_preview_bg == idx { BtnStyle::SegActive } else { BtnStyle::SegInactive },
                true,
            ) {
                self.crosshair_preview_bg = idx;
            }
            bx += bw + 4.0;
        }

        let stage = Rect::from_ltrb(prev_r.left + 12.0, prev_r.top + 44.0, prev_r.right - 12.0, prev_r.bottom - 12.0);
        c.save();
        c.clip_rrect(RRect::new_rect_xy(stage, 6.0, 6.0), None, true);
        match self.crosshair_preview_bg {
            0 => fill_rect(c, stage, palette::BG_DEEP),
            1 => fill_rect(c, stage, Color::from_rgb(218, 215, 207)),
            2 => {
                let tile = 16.0;
                let cols = (stage.width() / tile).ceil() as i32;
                let rows = (stage.height() / tile).ceil() as i32;
                for r in 0..rows {
                    for col in 0..cols {
                        let col_fill = if (r + col) % 2 == 0 {
                            Color::from_rgb(28, 28, 26)
                        } else {
                            Color::from_rgb(40, 40, 37)
                        };
                        fill_rect(
                            c,
                            Rect::from_xywh(stage.left + col as f32 * tile, stage.top + r as f32 * tile, tile, tile),
                            col_fill,
                        );
                    }
                }
            }
            _ => {
                let colors = [
                    Color4f::from(Color::from_rgb(154, 174, 188)),
                    Color4f::from(Color::from_rgb(108, 120, 114)),
                    Color4f::from(Color::from_rgb(56, 62, 54)),
                    Color4f::from(Color::from_rgb(32, 30, 27)),
                ];
                let pos = [0.0_f32, 0.45, 0.62, 1.0];
                let grad = gradient::Gradient::new(
                    gradient::Colors::new(&colors, Some(&pos), TileMode::Clamp, None),
                    gradient::Interpolation::default(),
                );
                if let Some(sh) = gradient::shaders::linear_gradient(
                    (Point::new(0.0, stage.top), Point::new(0.0, stage.bottom)),
                    &grad,
                    None,
                ) {
                    let mut gp = Paint::default();
                    gp.set_shader(sh);
                    c.draw_rect(stage, &gp);
                }
            }
        }
        crosshair::draw_crosshair(
            c,
            &self.crosshair_cfg.params,
            stage.center_x(),
            stage.center_y(),
            self.crosshair_img.as_ref(),
        );
        if self.crosshair_cfg.params.style == crosshair::CrosshairStyle::CustomImage && self.crosshair_img.is_none() {
            let msg = "Выберите PNG / JPG справа";
            let mw = self.fonts.measure(FontKind::Ui, 12.0, msg);
            let fg = if self.crosshair_preview_bg == 1 { Color::from_rgb(40, 40, 38) } else { palette::TEXT_MUTED };
            draw_text(c, &self.fonts, msg, stage.center_x() - mw * 0.5, stage.center_y() - 10.0, 20.0, FontKind::Ui, 12.0, fg);
        }
        let (sw, sh) = crosshair::primary_screen_size();
        let ox = self.crosshair_cfg.params.offset_x;
        let oy = self.crosshair_cfg.params.offset_y;
        let badge_txt = format!("{sw}×{sh} · {ox:+}, {oy:+}");
        let bw = self.fonts.measure(FontKind::Mono, 11.0, &badge_txt) + 12.0;
        let br = Rect::from_xywh(stage.right - bw - 8.0, stage.bottom - 24.0, bw, 18.0);
        panel(c, br, 4.0, Color::from_argb(190, 20, 20, 19), palette::HAIRLINE);
        draw_text(c, &self.fonts, &badge_txt, br.left + 6.0, br.top, br.height(), FontKind::Mono, 11.0, palette::TEXT_SECONDARY);
        c.restore();
        stroke_rrect(c, stage, 6.0, palette::HAIRLINE, 1.0);

        // 3. Quick style presets (2x3 grid)
        let style_y = prev_r.bottom + 14.0;
        draw_text(c, &self.fonts, "Форма прицела", left_r.left, style_y, 18.0, FontKind::Semi, 13.0, palette::TEXT_SECONDARY);
        let st_gap = 8.0;
        let st_w = (left_r.width() - st_gap * 2.0) / 3.0;
        for (i, st) in crosshair::CrosshairStyle::all().iter().enumerate() {
            let col = i % 3;
            let row = i / 3;
            let sr = Rect::from_xywh(
                left_r.left + col as f32 * (st_w + st_gap),
                style_y + 24.0 + row as f32 * 36.0,
                st_w,
                30.0,
            );
            let is_cur = self.crosshair_cfg.params.style == *st;
            if draw_button(
                c, &self.fonts, &mut self.inp, sr, None, st.label(),
                if is_cur { BtnStyle::Active } else { BtnStyle::Default }, true,
            ) {
                self.crosshair_cfg.params.style = *st;
                dirty = true;
            }
        }

        // 4. Saved user presets
        let pre_top = style_y + 24.0 + 72.0 + 10.0;
        if left_r.bottom - pre_top >= 88.0 {
            draw_text(c, &self.fonts, "Мои пресеты", left_r.left, pre_top, 18.0, FontKind::Semi, 13.0, palette::TEXT_SECONDARY);
            let row_y = pre_top + 22.0;
            let save_w = 96.0;
            let (_, submit_pre) = draw_text_input(
                c, &self.fonts, &mut self.inp, hash_id("ch_preset_name"),
                Rect::from_xywh(left_r.left, row_y, left_r.width() - save_w - 8.0, 30.0),
                &mut self.crosshair_preset_name, "Название пресета", None, false, false, false,
            );
            let save_clicked = draw_button(
                c, &self.fonts, &mut self.inp,
                Rect::from_xywh(left_r.right - save_w, row_y, save_w, 30.0),
                None, "Сохранить", BtnStyle::Default, true,
            );
            if save_clicked || submit_pre {
                let nm = self.crosshair_preset_name.trim().to_string();
                let final_name = if nm.is_empty() {
                    format!("Пресет {}", self.crosshair_cfg.saved_presets.len() + 1)
                } else {
                    nm
                };
                self.crosshair_cfg.saved_presets.retain(|p| p.name != final_name);
                self.crosshair_cfg.saved_presets.insert(0, crosshair::SavedCrosshairPreset {
                    name: final_name,
                    params: self.crosshair_cfg.params.clone(),
                });
                self.crosshair_preset_name.clear();
                dirty = true;
            }

            let list_r = Rect::from_ltrb(left_r.left, row_y + 38.0, left_r.right, left_r.bottom);
            if list_r.height() >= 30.0 {
                panel(c, list_r, 8.0, palette::BG_INNER, palette::HAIRLINE);
                let inner_l = list_r.with_inset((6.0, 6.0));
                if self.crosshair_cfg.saved_presets.is_empty() {
                    draw_text(
                        c, &self.fonts, "Сохранённых пресетов пока нет",
                        inner_l.left + 8.0, inner_l.top, inner_l.height().min(28.0),
                        FontKind::Ui, 12.0, palette::TEXT_MUTED,
                    );
                } else {
                    let pr_h = 30.0;
                    let content_h = self.crosshair_cfg.saved_presets.len() as f32 * (pr_h + 4.0);
                    let scroll = self.inp.register_scroll(hash_id("ch_presets"), inner_l, content_h);
                    let mut apply_idx: Option<usize> = None;
                    let mut del_idx: Option<usize> = None;
                    c.save();
                    c.clip_rect(inner_l, None, true);
                    for (i, pr) in self.crosshair_cfg.saved_presets.iter().enumerate() {
                        let py = inner_l.top + i as f32 * (pr_h + 4.0) - scroll;
                        if py + pr_h < inner_l.top || py > inner_l.bottom {
                            continue;
                        }
                        let btn_r = Rect::from_xywh(inner_l.left, py, inner_l.width() - 32.0, pr_h);
                        let is_match = self.crosshair_cfg.params == pr.params;
                        if draw_button(
                            c, &self.fonts, &mut self.inp, btn_r, None, &pr.name,
                            if is_match { BtnStyle::Active } else { BtnStyle::Default }, true,
                        ) {
                            apply_idx = Some(i);
                        }
                        let dr = Rect::from_xywh(inner_l.right - 28.0, py, 28.0, pr_h);
                        if draw_button(c, &self.fonts, &mut self.inp, dr, Some(Icon::Trash), "", BtnStyle::Ghost, true) {
                            del_idx = Some(i);
                        }
                    }
                    draw_scrollbar(c, inner_l, scroll, content_h);
                    c.restore();
                    if let Some(i) = apply_idx {
                        let new_params = self.crosshair_cfg.saved_presets[i].params.clone();
                        let reload = new_params.image_path != self.crosshair_loaded_path;
                        let pth = new_params.image_path.clone();
                        self.crosshair_cfg.params = new_params;
                        if reload {
                            self.reload_crosshair_image(&pth);
                        }
                        dirty = true;
                    }
                    if let Some(i) = del_idx {
                        self.crosshair_cfg.saved_presets.remove(i);
                        dirty = true;
                    }
                }
            }
        }

        // ---------- RIGHT COLUMN (scrollable settings panel) ----------
        panel(c, right_r, 8.0, palette::BG_INNER, palette::HAIRLINE);
        let pad = 20.0;
        let scroll_area = right_r.with_inset((1.0, 1.0));
        let est_h = if self.crosshair_cfg.params.style == crosshair::CrosshairStyle::CustomImage {
            620.0
        } else {
            700.0
        };
        let scroll = self.inp.register_scroll(hash_id("ch_controls"), scroll_area, est_h);
        c.save();
        c.clip_rect(scroll_area, None, true);

        let lx = right_r.left + pad;
        let lw = (right_r.width() - pad * 2.0).max(200.0);
        let mut cy = right_r.top + 18.0 - scroll;

        if self.crosshair_cfg.params.style == crosshair::CrosshairStyle::CustomImage {
            draw_text(c, &self.fonts, "Своё изображение (PNG, JPG, WebP, BMP)", lx, cy, 20.0, FontKind::Semi, 14.0, palette::TEXT_PRIMARY);
            cy += 28.0;
            let browse_w = button_width(&self.fonts, Some(Icon::FolderOpen), "Выбрать…", 112.0);
            let clear_w = 32.0;
            let inp_w = (lw - browse_w - clear_w - 16.0).max(120.0);
            let (ch_p, sub_p) = draw_text_input(
                c, &self.fonts, &mut self.inp, hash_id("ch_img_path"),
                Rect::from_xywh(lx, cy, inp_w, 32.0),
                &mut self.crosshair_cfg.params.image_path, "Путь к файлу прицела", None, false, false, false,
            );
            if ch_p || sub_p {
                let pth = self.crosshair_cfg.params.image_path.clone();
                if pth.trim().is_empty() || std::path::Path::new(pth.trim()).exists() {
                    self.reload_crosshair_image(&pth);
                }
                dirty = true;
            }
            if draw_button(
                c, &self.fonts, &mut self.inp,
                Rect::from_xywh(lx + inp_w + 8.0, cy, browse_w, 32.0),
                Some(Icon::FolderOpen), "Выбрать…", BtnStyle::Accent, true,
            ) {
                if let Some(picked) = crosshair::pick_image_file() {
                    self.crosshair_cfg.params.image_path = picked.clone();
                    self.reload_crosshair_image(&picked);
                    dirty = true;
                }
                self.inp.mouse_down = false;
                self.inp.mouse_clicked = false;
                self.inp.active_slider = None;
            }
            if draw_button(
                c, &self.fonts, &mut self.inp,
                Rect::from_xywh(lx + inp_w + browse_w + 16.0, cy, clear_w, 32.0),
                Some(Icon::Close), "", BtnStyle::Default, true,
            ) {
                self.crosshair_cfg.params.image_path.clear();
                self.reload_crosshair_image("");
                dirty = true;
            }
            cy += 40.0;
            if let Some(err) = &self.crosshair_err {
                draw_text_trunc(c, &self.fonts, err, lx, cy, 18.0, lw, FontKind::Ui, 12.0, palette::NEGATIVE);
                cy += 22.0;
            } else if let Some(img) = &self.crosshair_img {
                let meta = format!("Загружено: {}×{} px", img.width(), img.height());
                draw_text(c, &self.fonts, &meta, lx, cy, 18.0, FontKind::Mono, 12.0, palette::POSITIVE);
                cy += 22.0;
            }
            let sz_lbl = format!("{:.0} px", self.crosshair_cfg.params.image_size);
            if draw_slider(
                c, &self.fonts, &mut self.inp, hash_id("ch_img_sz"),
                Rect::from_xywh(lx, cy, lw, 42.0),
                "Размер изображения", &mut self.crosshair_cfg.params.image_size,
                12.0, 240.0, 1.0, &sz_lbl,
            ) {
                dirty = true;
            }
            cy += 52.0;

            if !self.crosshair_cfg.recent_images.is_empty() {
                draw_text(c, &self.fonts, "Недавние файлы", lx, cy, 18.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
                cy += 22.0;
                let mut pick_recent: Option<String> = None;
                let mut del_recent: Option<usize> = None;
                for (i, path) in self.crosshair_cfg.recent_images.iter().enumerate() {
                    let fname = std::path::Path::new(path)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(path);
                    let is_cur = self.crosshair_cfg.params.image_path == *path;
                    if draw_button(
                        c, &self.fonts, &mut self.inp,
                        Rect::from_xywh(lx, cy, lw - 34.0, 28.0),
                        None, fname, if is_cur { BtnStyle::Active } else { BtnStyle::Default }, true,
                    ) {
                        pick_recent = Some(path.clone());
                    }
                    if draw_button(
                        c, &self.fonts, &mut self.inp,
                        Rect::from_xywh(lx + lw - 28.0, cy, 28.0, 28.0),
                        Some(Icon::Close), "", BtnStyle::Ghost, true,
                    ) {
                        del_recent = Some(i);
                    }
                    cy += 34.0;
                }
                if let Some(p) = pick_recent {
                    self.crosshair_cfg.params.image_path = p.clone();
                    self.reload_crosshair_image(&p);
                    dirty = true;
                }
                if let Some(i) = del_recent {
                    self.crosshair_cfg.recent_images.remove(i);
                    dirty = true;
                }
                cy += 8.0;
            }
        } else {
            // Color swatches + HEX
            draw_text(c, &self.fonts, "Цвет прицела", lx, cy, 20.0, FontKind::Semi, 14.0, palette::TEXT_PRIMARY);
            cy += 28.0;
            let mut sx = lx;
            for (hex, label) in crosshair::SWATCH_HEXES {
                let col = crosshair::parse_hex_color(hex).unwrap_or(palette::POSITIVE);
                let sr = Rect::from_xywh(sx, cy, 28.0, 28.0);
                let is_sel = self.crosshair_cfg.params.color_hex.eq_ignore_ascii_case(hex);
                let hov = self.inp.hovered(sr);
                if hov {
                    self.inp.cursor_hint = CursorHint::Pointer;
                    self.inp.tooltip = Some((*label).into());
                }
                let center = Point::new(sr.center_x(), sr.center_y());
                if is_sel || hov {
                    let mut rp = Paint::default();
                    rp.set_anti_alias(true);
                    rp.set_style(PaintStyle::Stroke);
                    rp.set_stroke_width(2.0);
                    rp.set_color(if is_sel { palette::TEXT_PRIMARY } else { palette::HAIRLINE_STRONG });
                    c.draw_circle(center, 13.0, &rp);
                }
                let mut fp = Paint::default();
                fp.set_anti_alias(true);
                fp.set_color(col);
                c.draw_circle(center, 9.5, &fp);
                if self.inp.clicked(sr) {
                    self.crosshair_cfg.params.color_hex = (*hex).to_string();
                    dirty = true;
                }
                sx += 34.0;
            }
            let hex_x = (sx + 10.0).min(lx + lw - 104.0);
            if hex_x + 104.0 <= lx + lw {
                let (h_ch, _) = draw_text_input(
                    c, &self.fonts, &mut self.inp, hash_id("ch_color_hex"),
                    Rect::from_xywh(hex_x, cy - 2.0, 104.0, 32.0),
                    &mut self.crosshair_cfg.params.color_hex, "#6FCF97", None, true, false, false,
                );
                if h_ch && crosshair::parse_hex_color(&self.crosshair_cfg.params.color_hex).is_some() {
                    dirty = true;
                }
            }
            cy += 42.0;
            hline(c, lx, lx + lw, cy, palette::HAIRLINE);
            cy += 16.0;

            draw_text(c, &self.fonts, "Геометрия", lx, cy, 20.0, FontKind::Semi, 14.0, palette::TEXT_PRIMARY);
            cy += 28.0;

            let st = self.crosshair_cfg.params.style;
            if st == crosshair::CrosshairStyle::Circle {
                let rl = format!("{:.0} px", self.crosshair_cfg.params.circle_radius);
                if draw_slider(
                    c, &self.fonts, &mut self.inp, hash_id("ch_radius"),
                    Rect::from_xywh(lx, cy, lw, 42.0),
                    "Радиус круга", &mut self.crosshair_cfg.params.circle_radius,
                    4.0, 48.0, 1.0, &rl,
                ) {
                    dirty = true;
                }
                cy += 50.0;
            } else if st != crosshair::CrosshairStyle::Dot {
                let ll = format!("{:.0} px", self.crosshair_cfg.params.length);
                if draw_slider(
                    c, &self.fonts, &mut self.inp, hash_id("ch_len"),
                    Rect::from_xywh(lx, cy, lw, 42.0),
                    "Длина лучей", &mut self.crosshair_cfg.params.length,
                    2.0, 36.0, 1.0, &ll,
                ) {
                    dirty = true;
                }
                cy += 50.0;
            }

            if st != crosshair::CrosshairStyle::Dot {
                let tl = format!("{:.1} px", self.crosshair_cfg.params.thickness);
                if draw_slider(
                    c, &self.fonts, &mut self.inp, hash_id("ch_thick"),
                    Rect::from_xywh(lx, cy, lw, 42.0),
                    "Толщина линий", &mut self.crosshair_cfg.params.thickness,
                    1.0, 8.0, 0.5, &tl,
                ) {
                    dirty = true;
                }
                cy += 50.0;
            }

            if matches!(st, crosshair::CrosshairStyle::Cross | crosshair::CrosshairStyle::CrossDot | crosshair::CrosshairStyle::TShape) {
                let gl = format!("{:.0} px", self.crosshair_cfg.params.gap);
                if draw_slider(
                    c, &self.fonts, &mut self.inp, hash_id("ch_gap"),
                    Rect::from_xywh(lx, cy, lw, 42.0),
                    "Зазор в центре", &mut self.crosshair_cfg.params.gap,
                    0.0, 24.0, 1.0, &gl,
                ) {
                    dirty = true;
                }
                cy += 50.0;
            }

            if matches!(st, crosshair::CrosshairStyle::Cross | crosshair::CrosshairStyle::Circle | crosshair::CrosshairStyle::TShape) {
                if draw_checkbox(c, &mut self.inp, Rect::from_xywh(lx, cy, 24.0, 24.0), &mut self.crosshair_cfg.params.center_dot) {
                    dirty = true;
                }
                draw_text(c, &self.fonts, "Точка в центре", lx + 28.0, cy, 24.0, FontKind::Ui, 13.0, palette::TEXT_SECONDARY);
                cy += 32.0;
            }
            if st == crosshair::CrosshairStyle::Dot || st == crosshair::CrosshairStyle::CrossDot || self.crosshair_cfg.params.center_dot {
                let dl = format!("{:.1} px", self.crosshair_cfg.params.dot_size);
                if draw_slider(
                    c, &self.fonts, &mut self.inp, hash_id("ch_dot"),
                    Rect::from_xywh(lx, cy, lw, 42.0),
                    "Размер точки", &mut self.crosshair_cfg.params.dot_size,
                    1.0, 8.0, 0.5, &dl,
                ) {
                    dirty = true;
                }
                cy += 50.0;
            }

            if draw_checkbox(c, &mut self.inp, Rect::from_xywh(lx, cy, 24.0, 24.0), &mut self.crosshair_cfg.params.outline) {
                dirty = true;
            }
            draw_text(c, &self.fonts, "Тёмная обводка (для контраста)", lx + 28.0, cy, 24.0, FontKind::Ui, 13.0, palette::TEXT_SECONDARY);
            cy += 32.0;
            if self.crosshair_cfg.params.outline {
                let ol = format!("{:.1} px", self.crosshair_cfg.params.outline_width);
                if draw_slider(
                    c, &self.fonts, &mut self.inp, hash_id("ch_outline"),
                    Rect::from_xywh(lx, cy, lw, 42.0),
                    "Толщина обводки", &mut self.crosshair_cfg.params.outline_width,
                    0.5, 3.0, 0.5, &ol,
                ) {
                    dirty = true;
                }
                cy += 50.0;
            }
        }

        // Common controls (opacity & screen offset)
        hline(c, lx, lx + lw, cy, palette::HAIRLINE);
        cy += 16.0;
        draw_text(c, &self.fonts, "Позиция и прозрачность", lx, cy, 20.0, FontKind::Semi, 14.0, palette::TEXT_PRIMARY);
        cy += 28.0;

        let op_lbl = format!("{:.0}%", self.crosshair_cfg.params.opacity * 100.0);
        if draw_slider(
            c, &self.fonts, &mut self.inp, hash_id("ch_opacity"),
            Rect::from_xywh(lx, cy, lw, 42.0),
            "Прозрачность", &mut self.crosshair_cfg.params.opacity,
            0.15, 1.0, 0.05, &op_lbl,
        ) {
            dirty = true;
        }
        cy += 50.0;

        let mut ox_f = self.crosshair_cfg.params.offset_x as f32;
        let ox_lbl = format!("{:+} px", self.crosshair_cfg.params.offset_x);
        if draw_slider(
            c, &self.fonts, &mut self.inp, hash_id("ch_ox"),
            Rect::from_xywh(lx, cy, lw, 42.0),
            "Смещение X", &mut ox_f, -300.0, 300.0, 1.0, &ox_lbl,
        ) {
            self.crosshair_cfg.params.offset_x = ox_f.round() as i32;
            dirty = true;
        }
        cy += 50.0;

        let mut oy_f = self.crosshair_cfg.params.offset_y as f32;
        let oy_lbl = format!("{:+} px", self.crosshair_cfg.params.offset_y);
        if draw_slider(
            c, &self.fonts, &mut self.inp, hash_id("ch_oy"),
            Rect::from_xywh(lx, cy, lw, 42.0),
            "Смещение Y", &mut oy_f, -300.0, 300.0, 1.0, &oy_lbl,
        ) {
            self.crosshair_cfg.params.offset_y = oy_f.round() as i32;
            dirty = true;
        }
        cy += 54.0;

        let mut bx_act = lx;
        if self.crosshair_cfg.params.offset_x != 0 || self.crosshair_cfg.params.offset_y != 0 {
            let cw = button_width(&self.fonts, None, "По центру", 96.0);
            if draw_button(
                c, &self.fonts, &mut self.inp,
                Rect::from_xywh(bx_act, cy, cw, 30.0),
                None, "По центру", BtnStyle::Default, true,
            ) {
                self.crosshair_cfg.params.offset_x = 0;
                self.crosshair_cfg.params.offset_y = 0;
                dirty = true;
            }
            bx_act += cw + 8.0;
        }
        let rw = button_width(&self.fonts, Some(Icon::Refresh), "Сбросить параметры", 148.0);
        if draw_button(
            c, &self.fonts, &mut self.inp,
            Rect::from_xywh(bx_act, cy, rw, 30.0),
            Some(Icon::Refresh), "Сбросить параметры", BtnStyle::Default, true,
        ) {
            let saved_path = self.crosshair_cfg.params.image_path.clone();
            let saved_style = self.crosshair_cfg.params.style;
            self.crosshair_cfg.params = crosshair::CrosshairParams::default();
            if saved_style == crosshair::CrosshairStyle::CustomImage {
                self.crosshair_cfg.params.style = crosshair::CrosshairStyle::CustomImage;
                self.crosshair_cfg.params.image_path = saved_path;
            }
            dirty = true;
        }
        cy += 44.0;
        draw_text_trunc(
            c, &self.fonts,
            "В играх включите режим «Оконный» или «Без рамки», чтобы прицел был поверх кадра.",
            lx, cy, 18.0, lw, FontKind::Ui, 12.0, palette::TEXT_MUTED,
        );

        draw_scrollbar(c, scroll_area, scroll, est_h);
        c.restore();

        if dirty {
            self.save_and_sync_crosshair();
        }
    }

    fn draw_builds_tab(&mut self, c: &Canvas, body: Rect) {
        if !self.builds.boot_checked {
            self.builds.boot_checked = true;
            if self.builds.items.is_empty() && !self.builds.loading {
                self.builds.start_load_db(self.wake.clone());
            }
        }
        if !self.builds.extra_boot_checked {
            self.builds.extra_boot_checked = true;
            if self.builds.extra.art_extras.is_empty() && !self.builds.extra_loading {
                self.builds.start_load_extra(self.wake.clone());
            }
        }

        // Block clicks & hover behind modal item picker
        let picker_open = self.builds.picker.is_some();
        let saved_click = self.inp.mouse_clicked;
        let saved_rclick = self.inp.mouse_right_clicked;
        let saved_pos = self.inp.mouse_pos;
        if picker_open {
            self.inp.mouse_clicked = false;
            self.inp.mouse_right_clicked = false;
            self.inp.mouse_pos = Point::new(-1000.0, -1000.0);
        }

        let mut store_dirty = false;
        let mut trigger_reload_db = false;
        let wake = self.wake.clone();

        // ---------- Top controls bar ----------
        let bar_h = 34.0;
        let mut tx = body.left;

        if self.builds.renaming {
            let (_, submit) = draw_text_input(
                c, &self.fonts, &mut self.inp, hash_id("bld_rename_inp"),
                Rect::from_xywh(tx, body.top, 200.0, bar_h),
                &mut self.builds.rename_buf, "Имя сборки", None, false, false, false,
            );
            tx += 208.0;
            let ok_clicked = draw_button(
                c, &self.fonts, &mut self.inp,
                Rect::from_xywh(tx, body.top, 56.0, bar_h),
                None, "ОК", BtnStyle::Accent, true,
            );
            tx += 64.0;
            if ok_clicked || submit {
                let new_n = self.builds.rename_buf.trim().to_string();
                if !new_n.is_empty() {
                    self.builds.active_build_mut().name = new_n;
                    store_dirty = true;
                }
                self.builds.renaming = false;
            }
            if draw_button(
                c, &self.fonts, &mut self.inp,
                Rect::from_xywh(tx, body.top, 76.0, bar_h),
                None, "Отмена", BtnStyle::Default, true,
            ) {
                self.builds.renaming = false;
            }
        } else {
            let active_name = self.builds.active_build().name.clone();
            let dd_opts: Vec<(String, String)> = self
                .builds
                .store
                .builds
                .iter()
                .enumerate()
                .map(|(i, b)| (i.to_string(), b.name.clone()))
                .collect();
            let cur_val = self.builds.store.active_index.to_string();
            if let Some(new_idx_s) = draw_dropdown(
                c, &self.fonts, &mut self.inp, hash_id("bld_dd_sel"),
                Rect::from_xywh(tx, body.top, 196.0, bar_h),
                &active_name, &cur_val, dd_opts, true,
            ) {
                if let Ok(ni) = new_idx_s.parse::<usize>() {
                    if ni < self.builds.store.builds.len() {
                        self.builds.store.active_index = ni;
                        self.builds.sync_artefact_slots();
                        store_dirty = true;
                    }
                }
            }
            tx += 204.0;

            let ren_r = Rect::from_xywh(tx, body.top, 34.0, bar_h);
            if draw_button(c, &self.fonts, &mut self.inp, ren_r, Some(Icon::Edit), "", BtnStyle::Default, true) {
                self.builds.rename_buf = self.builds.active_build().name.clone();
                self.builds.renaming = true;
            }
            if self.inp.hovered(ren_r) {
                self.inp.tooltip = Some("Переименовать сборку".into());
            }
            tx += 42.0;

            let new_w = button_width(&self.fonts, Some(Icon::Plus), "Новая", 92.0);
            if draw_button(
                c, &self.fonts, &mut self.inp,
                Rect::from_xywh(tx, body.top, new_w, bar_h),
                Some(Icon::Plus), "Новая", BtnStyle::Default, true,
            ) {
                let n = self.builds.store.builds.len() + 1;
                self.builds.store.builds.push(builds::UserBuild::new(format!("Сборка {n}")));
                self.builds.store.active_index = self.builds.store.builds.len() - 1;
                store_dirty = true;
            }
            tx += new_w + 8.0;

            let can_del = self.builds.store.builds.len() > 1;
            let del_r = Rect::from_xywh(tx, body.top, 34.0, bar_h);
            if draw_button(c, &self.fonts, &mut self.inp, del_r, Some(Icon::Trash), "", BtnStyle::Ghost, can_del) {
                let idx = self.builds.store.active_index;
                self.builds.store.builds.remove(idx);
                if self.builds.store.active_index >= self.builds.store.builds.len() {
                    self.builds.store.active_index = self.builds.store.builds.len() - 1;
                }
                self.builds.sync_artefact_slots();
                store_dirty = true;
            }
            if can_del && self.inp.hovered(del_r) {
                self.inp.tooltip = Some("Удалить сборку".into());
            }
        }

        // Right side: DB status / progress bar
        if self.builds.loading {
            let pw = 240.0;
            let pr_r = Rect::from_xywh(body.right - pw, body.top + 20.0, pw, 6.0);
            let frac = if self.builds.load_total > 0 {
                (self.builds.load_done as f32 / self.builds.load_total as f32).clamp(0.02, 1.0)
            } else {
                0.08
            };
            fill_rrect(c, pr_r, 3.0, palette::BG_RAISED);
            fill_rrect(c, Rect::from_xywh(pr_r.left, pr_r.top, pr_r.width() * frac, pr_r.height()), 3.0, palette::ACCENT);
            let txt = if self.builds.load_total > 0 {
                format!("Загрузка базы EXBO: {} / {}", self.builds.load_done, self.builds.load_total)
            } else {
                "Подключение к базе EXBO…".into()
            };
            draw_text_right(c, &self.fonts, &txt, body.right, body.top + 1.0, 16.0, FontKind::Mono, 11.0, palette::TEXT_MUTED);
        } else if let Some(err) = self.builds.error.clone() {
            let rw = button_width(&self.fonts, Some(Icon::Refresh), "Повторить", 104.0);
            if draw_button(
                c, &self.fonts, &mut self.inp,
                Rect::from_xywh(body.right - rw, body.top, rw, bar_h),
                Some(Icon::Refresh), "Повторить", BtnStyle::Danger, true,
            ) {
                trigger_reload_db = true;
            }
            draw_text_right_trunc(
                c, &self.fonts, &err, body.right - rw - 12.0, body.top, bar_h,
                340.0, FontKind::Ui, 12.0, palette::NEGATIVE,
            );
        } else {
            let rw = button_width(&self.fonts, Some(Icon::Refresh), "Обновить базу", 124.0);
            if draw_button(
                c, &self.fonts, &mut self.inp,
                Rect::from_xywh(body.right - rw, body.top, rw, bar_h),
                Some(Icon::Refresh), "Обновить базу", BtnStyle::Default, true,
            ) {
                trigger_reload_db = true;
            }
            let st_txt = format!("База EXBO: {} предм.", format_num(self.builds.items.len() as i64));
            draw_text_right(c, &self.fonts, &st_txt, body.right - rw - 12.0, body.top, bar_h, FontKind::Mono, 12.0, palette::TEXT_MUTED);
        }

        // Request icons for equipped items
        let mut need_icons: Vec<String> = Vec::new();
        {
            let b = self.builds.active_build();
            if let Some(id) = &b.container_id { need_icons.push(id.clone()); }
            if let Some(id) = &b.armor_id { need_icons.push(id.clone()); }
            for s in b.artefacts.iter().flatten() { need_icons.push(s.item_id.clone()); }
            for id in b.buffs.iter().flatten() { need_icons.push(id.clone()); }
            if let Some(id) = &b.primary_weapon { need_icons.push(id.clone()); }
            if let Some(id) = &b.secondary_weapon { need_icons.push(id.clone()); }
        }
        for id in need_icons {
            self.builds.ensure_icon(&id, wake.clone());
        }

        // ---------- Scrollable content area ----------
        let content_top = body.top + 48.0;
        let area = Rect::from_ltrb(body.left, content_top, body.right, body.bottom);
        let computed = builds::compute_build_stats(&self.builds);
        let cont_slots = self
            .builds
            .active_build()
            .container_id
            .as_deref()
            .and_then(|id| self.builds.get_item(id))
            .map(|c| c.slots)
            .unwrap_or(0);
        let art_rows = if cont_slots == 0 { 1 } else { cont_slots.div_ceil(4) };
        let art_h_est = if cont_slots == 0 {
            84.0
        } else {
            50.0 + art_rows as f32 * 144.0 + 6.0
        };
        let is_empty_est = self.builds.active_build().is_empty();
        let res_body_h_est = if is_empty_est {
            68.0
        } else if self.builds.result_tab == 0 {
            let hz_h = if computed.raw_hazards.is_empty() { 0.0 } else { 36.0 };
            let grp_h: f32 = computed
                .groups
                .iter()
                .map(|g| 26.0 + g.rows.len().div_ceil(3) as f32 * 26.0 + 8.0)
                .sum();
            106.0 + hz_h + grp_h + 24.0
        } else {
            let count = self.builds.active_build().artefacts.iter().flatten().count();
            54.0 + count.max(1) as f32 * 28.0
        };
        let est_h = 84.0
            + 12.0
            + art_h_est
            + 12.0
            + 92.0
            + 12.0
            + 76.0
            + 12.0
            + 134.0
            + 84.0
            + res_body_h_est
            + 32.0;
        let scroll = self.inp.register_scroll(hash_id("bld_scroll"), area, est_h);

        c.save();
        c.clip_rect(area, None, true);
        let mut cy = area.top - scroll;
        let w = area.width();
        let gap = 12.0;

        // 1. Row: Container / Backpack & Armor
        let half_w = (w - gap) * 0.5;
        let cont_r = Rect::from_xywh(area.left, cy, half_w, 84.0);
        let arm_r = Rect::from_xywh(area.left + half_w + gap, cy, half_w, 84.0);

        let cont_opt = self
            .builds
            .active_build()
            .container_id
            .as_deref()
            .and_then(|id| self.builds.get_item(id))
            .cloned();
        let arm_opt = self
            .builds
            .active_build()
            .armor_id
            .as_deref()
            .and_then(|id| self.builds.get_item(id))
            .cloned();

        // Container card
        {
            let hov = self.inp.hovered(cont_r);
            if hov { self.inp.cursor_hint = CursorHint::Pointer; }
            panel(
                c, cont_r, 10.0,
                if hov { palette::BG_RAISED } else { palette::BG_INNER },
                if cont_opt.is_some() { palette::ACCENT_BORDER } else if hov { palette::HAIRLINE_STRONG } else { palette::HAIRLINE },
            );
            let icon_box = Rect::from_xywh(cont_r.left + 16.0, cont_r.top + 16.0, 52.0, 52.0);
            panel(c, icon_box, 8.0, palette::BG_CARD, palette::HAIRLINE);
            if let Some(ref it) = cont_opt {
                if let Some(img) = self.builds.icons.get(&it.id) {
                    let mut p = Paint::default();
                    p.set_anti_alias(true);
                    c.draw_image_rect(img, None, icon_box.with_inset((4.0, 4.0)), &p);
                } else {
                    draw_icon(c, Icon::Box, icon_box.center_x(), icon_box.center_y(), 20.0, palette::ACCENT);
                }
                draw_text(c, &self.fonts, "Контейнер / рюкзак", cont_r.left + 82.0, cont_r.top + 14.0, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
                draw_text_trunc(
                    c, &self.fonts, &it.name, cont_r.left + 82.0, cont_r.top + 32.0, 22.0,
                    cont_r.width() - 134.0, FontKind::Semi, 15.0, rank_color(&it.color),
                );
                let sub = format!("{} сл. · Вн. защита {:.0}% · Эфф. {:.0}% · {:.1} кг", it.slots, it.inner_protection, it.effectiveness, it.weight).replace('.', ",");
                draw_text_trunc(
                    c, &self.fonts, &sub, cont_r.left + 82.0, cont_r.top + 54.0, 16.0,
                    cont_r.width() - 134.0, FontKind::Mono, 11.0, palette::TEXT_SECONDARY,
                );
                let clr = Rect::from_xywh(cont_r.right - 38.0, cont_r.top + 28.0, 26.0, 26.0);
                let cleared = draw_button(c, &self.fonts, &mut self.inp, clr, Some(Icon::Close), "", BtnStyle::Ghost, true);
                if cleared {
                    self.builds.active_build_mut().container_id = None;
                    self.builds.sync_artefact_slots();
                    store_dirty = true;
                } else if self.inp.clicked(cont_r) {
                    self.builds.picker = Some(builds::PickerKind::Container);
                    self.builds.picker_search.clear();
                    self.inp.focused_input = Some(hash_id("bld_picker_search"));
                }
            } else {
                draw_icon(c, Icon::Box, icon_box.center_x(), icon_box.center_y(), 20.0, palette::TEXT_MUTED);
                draw_text(c, &self.fonts, "Контейнер / рюкзак", cont_r.left + 82.0, cont_r.top + 20.0, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
                draw_text(c, &self.fonts, "Выбрать", cont_r.left + 82.0, cont_r.top + 38.0, 22.0, FontKind::Semi, 15.0, palette::TEXT_PRIMARY);
                if self.inp.clicked(cont_r) {
                    self.builds.picker = Some(builds::PickerKind::Container);
                    self.builds.picker_search.clear();
                    self.inp.focused_input = Some(hash_id("bld_picker_search"));
                }
            }
        }

        // Armor card
        {
            let hov = self.inp.hovered(arm_r);
            if hov { self.inp.cursor_hint = CursorHint::Pointer; }
            panel(
                c, arm_r, 10.0,
                if hov { palette::BG_RAISED } else { palette::BG_INNER },
                if arm_opt.is_some() { palette::ACCENT_BORDER } else if hov { palette::HAIRLINE_STRONG } else { palette::HAIRLINE },
            );
            let icon_box = Rect::from_xywh(arm_r.left + 16.0, arm_r.top + 16.0, 52.0, 52.0);
            panel(c, icon_box, 8.0, palette::BG_CARD, palette::HAIRLINE);
            if let Some(ref it) = arm_opt {
                if let Some(img) = self.builds.icons.get(&it.id) {
                    let mut p = Paint::default();
                    p.set_anti_alias(true);
                    c.draw_image_rect(img, None, icon_box.with_inset((4.0, 4.0)), &p);
                } else {
                    draw_icon(c, Icon::Shield, icon_box.center_x(), icon_box.center_y(), 20.0, palette::ACCENT);
                }
                let arm_lvl = self.builds.active_build().armor_upgrade.clamp(0, 15);
                draw_text(c, &self.fonts, &format!("Броня (+{arm_lvl})"), arm_r.left + 82.0, arm_r.top + 14.0, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
                draw_text_trunc(
                    c, &self.fonts, &it.name, arm_r.left + 82.0, arm_r.top + 32.0, 22.0,
                    (arm_r.width() - 208.0).max(60.0), FontKind::Semi, 15.0, rank_color(&it.color),
                );
                let eff_bullet = builds::armor_bullet_res(&self.builds, it, arm_lvl);
                let sub = format!("Пулест. {:.1} · {} · {:.1} кг", eff_bullet, it.rank_label, it.weight).replace('.', ",");
                draw_text_trunc(
                    c, &self.fonts, &sub, arm_r.left + 82.0, arm_r.top + 54.0, 16.0,
                    (arm_r.width() - 208.0).max(60.0), FontKind::Mono, 11.0, palette::TEXT_SECONDARY,
                );
                let m_arm = Rect::from_xywh(arm_r.right - 116.0, arm_r.top + 30.0, 22.0, 22.0);
                let p_arm = Rect::from_xywh(arm_r.right - 66.0, arm_r.top + 30.0, 22.0, 22.0);
                let clr = Rect::from_xywh(arm_r.right - 34.0, arm_r.top + 28.0, 24.0, 26.0);
                let dec_arm = draw_button(c, &self.fonts, &mut self.inp, m_arm, None, "−", BtnStyle::Default, arm_lvl > 0);
                let inc_arm = draw_button(c, &self.fonts, &mut self.inp, p_arm, None, "+", BtnStyle::Default, arm_lvl < 15);
                let clr_arm = draw_button(c, &self.fonts, &mut self.inp, clr, Some(Icon::Close), "", BtnStyle::Ghost, true);
                let lvl_s = format!("+{arm_lvl}");
                let lw = self.fonts.measure(FontKind::Mono, 11.0, &lvl_s);
                let mid_x = (m_arm.right + p_arm.left) * 0.5;
                draw_text(
                    c, &self.fonts, &lvl_s,
                    mid_x - lw * 0.5, arm_r.top + 30.0, 22.0, FontKind::Mono, 11.0, palette::ACCENT,
                );
                if dec_arm {
                    self.builds.active_build_mut().armor_upgrade = (arm_lvl - 1).max(0);
                    store_dirty = true;
                } else if inc_arm {
                    self.builds.active_build_mut().armor_upgrade = (arm_lvl + 1).min(15);
                    store_dirty = true;
                } else if clr_arm {
                    self.builds.active_build_mut().armor_id = None;
                    self.builds.active_build_mut().armor_upgrade = 0;
                    store_dirty = true;
                } else if self.inp.clicked(Rect::from_ltrb(arm_r.left, arm_r.top, m_arm.left - 4.0, arm_r.bottom)) {
                    self.builds.picker = Some(builds::PickerKind::Armor);
                    self.builds.picker_search.clear();
                    self.inp.focused_input = Some(hash_id("bld_picker_search"));
                }
            } else {
                draw_icon(c, Icon::Shield, icon_box.center_x(), icon_box.center_y(), 20.0, palette::TEXT_MUTED);
                draw_text(c, &self.fonts, "Броня", arm_r.left + 82.0, arm_r.top + 20.0, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
                draw_text(c, &self.fonts, "Выбрать", arm_r.left + 82.0, arm_r.top + 38.0, 22.0, FontKind::Semi, 15.0, palette::TEXT_PRIMARY);
                if self.inp.clicked(arm_r) {
                    self.builds.picker = Some(builds::PickerKind::Armor);
                    self.builds.picker_search.clear();
                    self.inp.focused_input = Some(hash_id("bld_picker_search"));
                }
            }
        }
        cy += 84.0 + gap;

        // 2. Artefacts card
        let art_h = if cont_slots == 0 {
            84.0
        } else {
            50.0 + art_rows as f32 * 144.0 + 6.0
        };
        let art_card = Rect::from_xywh(area.left, cy, w, art_h);
        panel(c, art_card, 10.0, palette::BG_INNER, palette::HAIRLINE);
        draw_text(c, &self.fonts, "Артефакты", art_card.left + 16.0, art_card.top + 14.0, 20.0, FontKind::Semi, 14.0, palette::TEXT_PRIMARY);
        if cont_slots == 0 {
            draw_text(
                c, &self.fonts, "Выберите контейнер или рюкзак, чтобы добавить артефакты.",
                art_card.left + 16.0, art_card.top + 42.0, 20.0, FontKind::Ui, 13.0, palette::TEXT_MUTED,
            );
        } else {
            let filled = self.builds.active_build().artefacts.iter().filter(|s| s.is_some()).count();
            draw_text_right(
                c, &self.fonts, &format!("{filled} / {cont_slots}"),
                art_card.right - 16.0, art_card.top + 14.0, 20.0, FontKind::Mono, 12.0, palette::TEXT_MUTED,
            );
            let cols = cont_slots.clamp(1, 4);
            let sgap = 10.0;
            let sw = (art_card.width() - 32.0 - sgap * (cols as f32 - 1.0)) / cols as f32;
            let sh = 134.0;
            let mut open_slot: Option<usize> = None;
            let mut clear_slot: Option<usize> = None;
            let mut set_q: Option<(usize, i32)> = None;
            let mut set_pct: Option<(usize, f64)> = None;
            let mut step_upg: Option<(usize, i32)> = None;
            let mut toggle_extra: Option<(usize, String)> = None;

            for i in 0..cont_slots {
                let row = i / cols;
                let col = i % cols;
                let sr = Rect::from_xywh(
                    art_card.left + 16.0 + col as f32 * (sw + sgap),
                    art_card.top + 44.0 + row as f32 * (sh + 10.0),
                    sw,
                    sh,
                );
                let slot_opt = self.builds.active_build().artefacts.get(i).and_then(|s| s.clone());
                let hov = self.inp.hovered(sr);
                panel(
                    c, sr, 8.0,
                    if slot_opt.is_some() { palette::BG_CARD } else if hov { palette::BG_RAISED } else { palette::BG_DEEP },
                    if slot_opt.is_some() { palette::HAIRLINE_STRONG } else if hov { palette::ACCENT_BORDER } else { palette::HAIRLINE },
                );
                if let Some(sl) = slot_opt {
                    let it_opt = self.builds.get_item(&sl.item_id).cloned();
                    let ib = Rect::from_xywh(sr.left + 8.0, sr.top + 8.0, 34.0, 34.0);
                    panel(c, ib, 6.0, palette::BG_INNER, palette::HAIRLINE);
                    if let Some(img) = self.builds.icons.get(&sl.item_id) {
                        let mut p = Paint::default();
                        p.set_anti_alias(true);
                        c.draw_image_rect(img, None, ib.with_inset((2.0, 2.0)), &p);
                    }
                    let nm = it_opt.as_ref().map(|it| it.name.as_str()).unwrap_or(&sl.item_id);
                    draw_text_trunc(
                        c, &self.fonts, nm, sr.left + 48.0, sr.top + 10.0, 18.0,
                        (sr.width() - 80.0).max(40.0), FontKind::Semi, 12.0, quality_color(Some(sl.quality)),
                    );
                    let q_lbl = builds::quality_short_label(sl.quality);
                    let clr_r = Rect::from_xywh(sr.right - 28.0, sr.top + 6.0, 22.0, 22.0);
                    if draw_button(c, &self.fonts, &mut self.inp, clr_r, Some(Icon::Close), "", BtnStyle::Ghost, true) {
                        clear_slot = Some(i);
                    }
                    let mut pct_f = if sl.percent > 0.0 { sl.percent as f32 } else { builds::default_percent_for_quality(sl.quality) as f32 };
                    let pct_lbl = format!("{:.0}%", pct_f);
                    if draw_slider(
                        c, &self.fonts, &mut self.inp, hash_id2("bld_art_pct", i),
                        Rect::from_xywh(sr.left + 8.0, sr.top + 42.0, sr.width() - 16.0, 36.0),
                        "Качество", &mut pct_f, 85.0, 190.0, 1.0, &pct_lbl,
                    ) {
                        set_pct = Some((i, pct_f as f64));
                    }
                    let q_btn_w = (sr.width() - 102.0).max(58.0);
                    let q_btn = Rect::from_xywh(sr.left + 8.0, sr.top + 82.0, q_btn_w, 22.0);
                    let q_opts: Vec<(String, String, Color)> = builds::QUALITY_LABELS
                        .iter()
                        .enumerate()
                        .map(|(q, lbl)| (q.to_string(), (*lbl).to_string(), quality_color(Some(q as i32))))
                        .collect();
                    let cur_q_s = sl.quality.to_string();
                    if let Some(new_qs) = draw_dropdown_colored(
                        c, &self.fonts, &mut self.inp, hash_id2("bld_art_q", i),
                        q_btn, q_lbl, &cur_q_s, quality_color(Some(sl.quality)), q_opts, true,
                    ) {
                        if let Ok(nq) = new_qs.parse::<i32>() {
                            set_q = Some((i, nq.clamp(0, 6)));
                        }
                    }
                    let m_btn = Rect::from_xywh(sr.right - 88.0, sr.top + 82.0, 22.0, 22.0);
                    let p_btn = Rect::from_xywh(sr.right - 30.0, sr.top + 82.0, 22.0, 22.0);
                    if draw_button(c, &self.fonts, &mut self.inp, m_btn, None, "−", BtnStyle::Default, sl.upgrade > 0) {
                        step_upg = Some((i, -1));
                    }
                    draw_text_right(
                        c, &self.fonts, &format!("+{}", sl.upgrade),
                        p_btn.left - 4.0, sr.top + 82.0, 22.0, FontKind::Mono, 12.0, palette::ACCENT,
                    );
                    if draw_button(c, &self.fonts, &mut self.inp, p_btn, None, "+", BtnStyle::Default, sl.upgrade < 15) {
                        step_upg = Some((i, 1));
                    }
                    // Additional stats strip (+5 / +10 / +15)
                    let ey = sr.top + 109.0;
                    if let Some(extras) = self.builds.extra.art_extras.get(&sl.item_id) {
                        let max_ex = (sl.upgrade.clamp(0, 15) / 5) as usize;
                        let auto_all = sl.upgrade >= 15 && extras.len() == 3;
                        if max_ex == 0 {
                            draw_text_trunc(
                                c, &self.fonts, "Доп. статы с +5", sr.left + 8.0, ey, 18.0,
                                sr.width() - 16.0, FontKind::Ui, 10.0, palette::TEXT_MUTED,
                            );
                        } else {
                            let mut ex = sr.left + 8.0;
                            let chip_w = ((sr.width() - 16.0 - 8.0) / 3.0).max(38.0);
                            for es in extras.iter().take(3) {
                                let is_on = auto_all || sl.extra_stats.iter().any(|k| k == &es.key);
                                let full_lbl = builds::stat_label_ru(&es.key);
                                let short_lbl = match es.key.rsplit('.').next().unwrap_or("") {
                                    "health_bonus" => "Жив.",
                                    "bullet_dmg_factor" => "ПУ",
                                    "explosion_dmg_factor" => "Взрыв",
                                    "tear_dmg_factor" => "Разрыв",
                                    "stamina_regeneration_bonus" => "В.вын",
                                    "stamina_bonus" => "Вын.",
                                    "regeneration_bonus" => "Рег.",
                                    "heal_efficiency" => "Э.леч",
                                    "speed_modifier" => "Скор.",
                                    "max_weight_bonus" => "Вес",
                                    "bleeding_protection" => "З.кр",
                                    "bleeding_accumulation" => "−Кр",
                                    "radiation_accumulation" => "−Рад",
                                    "biological_accumulation" => "−Био",
                                    "psycho_accumulation" => "−Пси",
                                    "thermal_accumulation" => "−Терм",
                                    "combustion_accumulation" => "−Гор",
                                    _ => full_lbl,
                                };
                                let er = Rect::from_xywh(ex, ey, chip_w, 18.0);
                                let hov_e = self.inp.hovered(er);
                                if hov_e {
                                    self.inp.tooltip = Some(format!(
                                        "{full_lbl} (доп. стат{})",
                                        if auto_all { " · активен на +15" } else { " · клик" }
                                    ));
                                    if !auto_all {
                                        self.inp.cursor_hint = CursorHint::Pointer;
                                    }
                                }
                                panel(
                                    c, er, 4.0,
                                    if is_on { palette::BG_SELECTED } else if hov_e { palette::BG_HOVER } else { palette::BG_DEEP },
                                    if is_on { palette::ACCENT_BORDER } else { palette::HAIRLINE },
                                );
                                let tw = self.fonts.measure(FontKind::Ui, 10.0, short_lbl);
                                draw_text(
                                    c, &self.fonts, short_lbl, er.center_x() - tw * 0.5, er.top, er.height(),
                                    FontKind::Ui, 10.0,
                                    if is_on { palette::ACCENT } else { palette::TEXT_MUTED },
                                );
                                if !auto_all && hov_e && self.inp.mouse_clicked {
                                    toggle_extra = Some((i, es.key.clone()));
                                    self.inp.consume_click();
                                }
                                ex += chip_w + 4.0;
                            }
                        }
                    } else if self.builds.extra_loading {
                        draw_text(c, &self.fonts, "Загрузка доп. статов…", sr.left + 8.0, ey, 18.0, FontKind::Ui, 10.0, palette::TEXT_MUTED);
                    }
                    let head_r = Rect::from_ltrb(sr.left, sr.top, clr_r.left, sr.top + 42.0);
                    if self.inp.clicked(head_r) {
                        open_slot = Some(i);
                    }
                } else {
                    if hov { self.inp.cursor_hint = CursorHint::Pointer; }
                    let lbl = format!("+ Слот {}", i + 1);
                    let lw = self.fonts.measure(FontKind::Ui, 13.0, &lbl);
                    draw_text(c, &self.fonts, &lbl, sr.center_x() - lw * 0.5, sr.center_y() - 10.0, 20.0, FontKind::Ui, 13.0, palette::TEXT_MUTED);
                    if self.inp.clicked(sr) {
                        open_slot = Some(i);
                    }
                }
            }
            if let Some(i) = clear_slot {
                self.builds.active_build_mut().artefacts[i] = None;
                store_dirty = true;
            }
            if let Some((i, nq)) = set_q {
                if let Some(sl) = self.builds.active_build_mut().artefacts[i].as_mut() {
                    sl.quality = nq;
                    sl.percent = builds::default_percent_for_quality(nq);
                    store_dirty = true;
                }
            }
            if let Some((i, np)) = set_pct {
                if let Some(sl) = self.builds.active_build_mut().artefacts[i].as_mut() {
                    sl.percent = np;
                    sl.quality = builds::quality_index_from_percent(np);
                    store_dirty = true;
                }
            }
            if let Some((i, delta)) = step_upg {
                if let Some(sl) = self.builds.active_build_mut().artefacts[i].as_mut() {
                    sl.upgrade = (sl.upgrade + delta).clamp(0, 15);
                    let max_ex = (sl.upgrade / 5) as usize;
                    if sl.extra_stats.len() > max_ex {
                        sl.extra_stats.truncate(max_ex);
                    }
                    store_dirty = true;
                }
            }
            if let Some((i, key)) = toggle_extra {
                if let Some(sl) = self.builds.active_build_mut().artefacts[i].as_mut() {
                    let max_ex = (sl.upgrade.clamp(0, 15) / 5) as usize;
                    if let Some(pos) = sl.extra_stats.iter().position(|k| k == &key) {
                        sl.extra_stats.remove(pos);
                    } else if max_ex > 0 {
                        if sl.extra_stats.len() >= max_ex {
                            sl.extra_stats.remove(0);
                        }
                        sl.extra_stats.push(key);
                    }
                    store_dirty = true;
                }
            }
            if let Some(i) = open_slot {
                self.builds.picker = Some(builds::PickerKind::Artefact(i));
                self.builds.picker_search.clear();
                self.inp.focused_input = Some(hash_id("bld_picker_search"));
            }
        }
        cy += art_h + gap;

        // 3. Buffs card
        let buffs_card = Rect::from_xywh(area.left, cy, w, 92.0);
        panel(c, buffs_card, 10.0, palette::BG_INNER, palette::HAIRLINE);
        draw_text(c, &self.fonts, "Бафы", buffs_card.left + 16.0, buffs_card.top + 14.0, 20.0, FontKind::Semi, 14.0, palette::TEXT_PRIMARY);
        let buff_cnt = self.builds.active_build().buffs.iter().filter(|b| b.is_some()).count();
        draw_text_right(
            c, &self.fonts, &format!("{buff_cnt} из 4"),
            buffs_card.right - 16.0, buffs_card.top + 14.0, 20.0, FontKind::Mono, 12.0, palette::TEXT_MUTED,
        );
        let mut bx = buffs_card.left + 16.0;
        let by = buffs_card.top + 46.0;
        for (i, &grp_lbl) in builds::BUFF_GROUPS.iter().enumerate() {
            let eq_id = self.builds.active_build().buffs[i].clone();
            let eq_name = eq_id
                .as_deref()
                .and_then(|id| self.builds.get_item(id))
                .map(|it| it.name.clone());
            let disp = eq_name.as_deref().unwrap_or(grp_lbl);
            let short_disp = self.fonts.truncate(FontKind::Ui, 13.0, disp, 220.0);
            let bw = button_width(&self.fonts, None, &short_disp, 78.0) + if eq_id.is_some() { 24.0 } else { 0.0 };
            if bx + bw > buffs_card.right - 12.0 {
                break;
            }
            let br = Rect::from_xywh(bx, by, bw, 32.0);
            let active = eq_id.is_some();
            if active {
                panel(c, br, 16.0, palette::BG_SELECTED, palette::ACCENT_BORDER);
                draw_text_trunc(
                    c, &self.fonts, &short_disp, br.left + 12.0, br.top, br.height(),
                    (br.width() - 36.0).max(20.0), FontKind::Semi, 12.0, palette::ACCENT,
                );
                let clr_r = Rect::from_xywh(br.right - 24.0, br.top + 4.0, 20.0, 24.0);
                let cleared = draw_button(c, &self.fonts, &mut self.inp, clr_r, Some(Icon::Close), "", BtnStyle::Ghost, true);
                if cleared {
                    self.builds.active_build_mut().buffs[i] = None;
                    store_dirty = true;
                } else if self.inp.clicked(br) {
                    self.builds.picker = Some(builds::PickerKind::Buff(i));
                    self.builds.picker_search.clear();
                    self.builds_buff_show_all = false;
                    self.inp.focused_input = Some(hash_id("bld_picker_search"));
                }
            } else {
                let hov = self.inp.hovered(br);
                if hov { self.inp.cursor_hint = CursorHint::Pointer; }
                panel(
                    c, br, 16.0,
                    if hov { palette::BG_HOVER } else { palette::BG_RAISED },
                    if hov { palette::HAIRLINE_STRONG } else { palette::HAIRLINE },
                );
                let tw = self.fonts.measure(FontKind::Ui, 12.0, grp_lbl);
                draw_text(
                    c, &self.fonts, grp_lbl, br.center_x() - tw * 0.5, br.top, br.height(),
                    FontKind::Ui, 12.0, palette::TEXT_PRIMARY,
                );
                if self.inp.clicked(br) {
                    self.builds.picker = Some(builds::PickerKind::Buff(i));
                    self.builds.picker_search.clear();
                    self.builds_buff_show_all = false;
                    self.inp.focused_input = Some(hash_id("bld_picker_search"));
                }
            }
            bx += bw + 8.0;
        }
        cy += 92.0 + gap;

        // 3b. Sickness / debuffs strip (exact BuildRules.Sicknesses + BuildCalculator.Sickness)
        let sick_card = Rect::from_xywh(area.left, cy, w, 76.0);
        panel(c, sick_card, 10.0, palette::BG_INNER, palette::HAIRLINE);
        draw_text(c, &self.fonts, "Заражения", sick_card.left + 16.0, sick_card.top + 10.0, 18.0, FontKind::Semi, 13.0, palette::TEXT_PRIMARY);
        let sick_active = self.builds.active_build().sickness.iter().filter(|&&v| v > 0).count();
        if sick_active > 0 {
            let rst_r = Rect::from_xywh(sick_card.right - 84.0, sick_card.top + 8.0, 68.0, 22.0);
            if draw_button(c, &self.fonts, &mut self.inp, rst_r, None, "Сброс", BtnStyle::Ghost, true) {
                self.builds.active_build_mut().sickness = [0; 5];
                store_dirty = true;
            }
        } else {
            draw_text_right(c, &self.fonts, "ЛКМ +1 · ПКМ −1", sick_card.right - 16.0, sick_card.top + 10.0, 18.0, FontKind::Ui, 11.0, palette::TEXT_MUTED);
        }
        let short_sick = ["Радиация", "Термическая", "Био", "Пси", "Холод"];
        let mut sx = sick_card.left + 16.0;
        let sy = sick_card.top + 36.0;
        for (i, &(_, full_lbl, max_lvl)) in builds::SICKNESS_META.iter().enumerate() {
            let cur_lvl = self.builds.active_build().sickness[i];
            let lbl = if cur_lvl > 0 {
                format!("{} {cur_lvl}", short_sick[i])
            } else {
                short_sick[i].to_string()
            };
            let sw = self.fonts.measure(FontKind::Ui, 11.0, &lbl) + 18.0;
            if sx + sw > sick_card.right - 12.0 {
                break;
            }
            let sr = Rect::from_xywh(sx, sy, sw, 26.0);
            let hov = self.inp.hovered(sr);
            if hov {
                self.inp.cursor_hint = CursorHint::Pointer;
                self.inp.tooltip = Some(format!("{full_lbl}: {cur_lvl} / {max_lvl}"));
            }
            panel(
                c, sr, 13.0,
                if cur_lvl > 0 { palette::NEGATIVE_TINT } else if hov { palette::BG_HOVER } else { palette::BG_RAISED },
                if cur_lvl > 0 { palette::NEGATIVE_BORDER } else { palette::HAIRLINE },
            );
            let tw = self.fonts.measure(FontKind::Ui, 11.0, &lbl);
            draw_text(
                c, &self.fonts, &lbl, sr.center_x() - tw * 0.5, sr.top, sr.height(),
                if cur_lvl > 0 { FontKind::Semi } else { FontKind::Ui },
                11.0,
                if cur_lvl > 0 { palette::NEGATIVE } else { palette::TEXT_SECONDARY },
            );
            if hov && self.inp.mouse_clicked {
                self.builds.active_build_mut().sickness[i] = if cur_lvl >= max_lvl { 0 } else { cur_lvl + 1 };
                self.inp.consume_click();
                store_dirty = true;
            } else if hov && self.inp.mouse_right_clicked {
                self.builds.active_build_mut().sickness[i] = if cur_lvl <= 0 { max_lvl } else { cur_lvl - 1 };
                self.inp.mouse_right_clicked = false;
                store_dirty = true;
            }
            sx += sw + 6.0;
        }
        cy += 76.0 + gap;

        // 4. Weapons section (optional)
        draw_text(c, &self.fonts, "Оружие", area.left + 4.0, cy, 20.0, FontKind::Semi, 14.0, palette::TEXT_PRIMARY);
        draw_text_right(c, &self.fonts, "По желанию", area.right - 4.0, cy, 20.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
        cy += 26.0;
        let p_id = self.builds.active_build().primary_weapon.clone();
        let s_id = self.builds.active_build().secondary_weapon.clone();
        let mut draw_wpn_slot = |idx: usize, rect: Rect, label: &str, wpn_id: Option<String>| {
            let it_opt = wpn_id.as_deref().and_then(|id| self.builds.get_item(id)).cloned();
            let hov = self.inp.hovered(rect);
            if hov { self.inp.cursor_hint = CursorHint::Pointer; }
            panel(
                c, rect, 8.0,
                if hov { palette::BG_RAISED } else { palette::BG_INNER },
                if it_opt.is_some() { palette::ACCENT_BORDER } else if hov { palette::HAIRLINE_STRONG } else { palette::HAIRLINE },
            );
            if let Some(it) = it_opt {
                let ib = Rect::from_xywh(rect.left + 10.0, rect.top + 6.0, 44.0, 32.0);
                if let Some(img) = self.builds.icons.get(&it.id) {
                    let mut p = Paint::default();
                    p.set_anti_alias(true);
                    c.draw_image_rect(img, None, ib, &p);
                }
                let x0 = rect.left + 64.0;
                draw_text_trunc(c, &self.fonts, &it.name, x0, rect.top + 6.0, 18.0, rect.width() - 104.0, FontKind::Semi, 13.0, rank_color(&it.color));
                let dmg_s = match (it.dmg_start, it.dmg_end, it.dmg_max_dist) {
                    (Some(a), Some(b), Some(d)) => format!("Урон {a:.1} → {b:.1} · до {d:.0} м · {:.2} кг", it.weight).replace('.', ","),
                    _ => format!("{} · {:.2} кг", it.category_label, it.weight).replace('.', ","),
                };
                draw_text_trunc(c, &self.fonts, &dmg_s, x0, rect.top + 24.0, 16.0, rect.width() - 104.0, FontKind::Mono, 11.0, palette::TEXT_MUTED);
                let clr = Rect::from_xywh(rect.right - 32.0, rect.top + 10.0, 24.0, 24.0);
                let cleared = draw_button(c, &self.fonts, &mut self.inp, clr, Some(Icon::Close), "", BtnStyle::Ghost, true);
                if cleared {
                    if idx == 0 { self.builds.active_build_mut().primary_weapon = None; } else { self.builds.active_build_mut().secondary_weapon = None; }
                    store_dirty = true;
                } else if self.inp.clicked(rect) {
                    self.builds.picker = Some(if idx == 0 { builds::PickerKind::WeaponPrimary } else { builds::PickerKind::WeaponSecondary });
                    self.builds.picker_search.clear();
                    self.inp.focused_input = Some(hash_id("bld_picker_search"));
                }
            } else {
                draw_icon(c, Icon::Plus, rect.left + 20.0, rect.center_y(), 13.0, palette::TEXT_MUTED);
                draw_text(c, &self.fonts, label, rect.left + 34.0, rect.top, rect.height(), FontKind::Ui, 13.0, palette::TEXT_SECONDARY);
                if self.inp.clicked(rect) {
                    self.builds.picker = Some(if idx == 0 { builds::PickerKind::WeaponPrimary } else { builds::PickerKind::WeaponSecondary });
                    self.builds.picker_search.clear();
                    self.inp.focused_input = Some(hash_id("bld_picker_search"));
                }
            }
        };
        draw_wpn_slot(0, Rect::from_xywh(area.left, cy, w, 44.0), "Основное оружие", p_id);
        cy += 52.0;
        draw_wpn_slot(1, Rect::from_xywh(area.left, cy, w, 44.0), "Вторичное оружие", s_id);
        cy += 56.0;

        // 5. Build result card (Общее | Цена + Stack hazard pill)
        let is_empty = self.builds.active_build().is_empty();
        let res_body_h = if is_empty {
            68.0
        } else if self.builds.result_tab == 0 {
            let hz_h = if computed.raw_hazards.is_empty() { 0.0 } else { 36.0 };
            let grp_h: f32 = computed
                .groups
                .iter()
                .map(|g| 26.0 + g.rows.len().div_ceil(3) as f32 * 26.0 + 8.0)
                .sum();
            106.0 + hz_h + grp_h + 24.0
        } else {
            let count = self.builds.active_build().artefacts.iter().flatten().count();
            54.0 + count.max(1) as f32 * 28.0
        };
        let res_r = Rect::from_xywh(area.left, cy, w, 84.0 + res_body_h);
        panel(c, res_r, 10.0, palette::BG_INNER, palette::HAIRLINE);
        draw_text(c, &self.fonts, "Результат сборки", res_r.left + 16.0, res_r.top + 14.0, 20.0, FontKind::Semi, 14.0, palette::TEXT_PRIMARY);

        // Result tabs
        let seg_r = Rect::from_xywh(res_r.left + 16.0, res_r.top + 42.0, 148.0, 30.0);
        panel(c, seg_r, 15.0, palette::BG_DEEP, palette::HAIRLINE);
        if draw_button(
            c, &self.fonts, &mut self.inp,
            Rect::from_xywh(seg_r.left + 3.0, seg_r.top + 3.0, 76.0, 24.0),
            None, "Общее",
            if self.builds.result_tab == 0 { BtnStyle::SegActive } else { BtnStyle::SegInactive }, true,
        ) {
            self.builds.result_tab = 0;
        }
        if draw_button(
            c, &self.fonts, &mut self.inp,
            Rect::from_xywh(seg_r.left + 81.0, seg_r.top + 3.0, 64.0, 24.0),
            None, "Цена",
            if self.builds.result_tab == 1 { BtnStyle::SegActive } else { BtnStyle::SegInactive }, true,
        ) {
            self.builds.result_tab = 1;
        }

        // Exact BuildCalculator warning badge
        let (stack_txt, stack_col) = if is_empty {
            ("Стак —".into(), palette::TEXT_MUTED)
        } else if let Some(first_w) = computed.warnings.first() {
            (first_w.clone(), palette::NEGATIVE)
        } else {
            ("Стак: норма".into(), palette::POSITIVE)
        };
        draw_text_right_trunc(c, &self.fonts, &stack_txt, res_r.right - 16.0, res_r.top + 42.0, 30.0, 380.0, FontKind::Mono, 12.0, stack_col);

        let rb = Rect::from_ltrb(res_r.left + 16.0, res_r.top + 82.0, res_r.right - 16.0, res_r.bottom - 14.0);
        if is_empty {
            panel(c, rb, 8.0, palette::BG_CARD, palette::HAIRLINE);
            draw_text(c, &self.fonts, "Сборка пока пуста", rb.left + 16.0, rb.top + 14.0, 20.0, FontKind::Semi, 13.0, palette::TEXT_PRIMARY);
            draw_text(c, &self.fonts, "Добавьте контейнер или броню — здесь появятся характеристики и цена сборки.", rb.left + 16.0, rb.top + 36.0, 18.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
        } else if self.builds.result_tab == 0 {
            panel(c, rb, 8.0, palette::BG_CARD, palette::HAIRLINE);
            let mut ry = rb.top + 12.0;

            // Exact 4 derived KPI cards from BuildCalculator.cs
            let kw = (rb.width() - 32.0 - 30.0) / 4.0;
            for (i, (lbl, val, col)) in [
                ("Приведёнка (EHP)", format!("{:.1}", computed.ehp).replace('.', ","), palette::ACCENT),
                ("Эфф. лечение", format!("{:.2}", computed.effective_heal).replace('.', ","), palette::POSITIVE),
                ("Разрыв / антистоп", format!("{:.1}%", computed.tear_stop_pct).replace('.', ","), palette::TEXT_PRIMARY),
                ("Скорость", format!("{:+.1}%", computed.speed_total).replace('.', ","), palette::TEXT_PRIMARY),
            ]
            .into_iter()
            .enumerate()
            {
                let kr = Rect::from_xywh(rb.left + 16.0 + i as f32 * (kw + 10.0), ry, kw, 56.0);
                panel(c, kr, 8.0, palette::BG_INNER, palette::HAIRLINE);
                if i == 0 && self.inp.hovered(kr) {
                    self.inp.tooltip = Some(
                        format!(
                            "(100 + {:.2} ПУ) × ({:.2}% жив.) / 100 = {:.2}",
                            computed.bullet_res,
                            100.0 + computed.health_bonus,
                            computed.ehp
                        )
                        .replace('.', ","),
                    );
                }
                draw_text(c, &self.fonts, lbl, kr.left + 12.0, kr.top + 8.0, 14.0, FontKind::Ui, 11.0, palette::TEXT_MUTED);
                draw_text(c, &self.fonts, &val, kr.left + 12.0, kr.top + 26.0, 22.0, FontKind::Mono, 16.0, col);
            }
            ry += 66.0;

            let strip = format!(
                "Вес: {:.2} кг  ·  Вн. защита: {:.0}%  ·  Эффективность: {:.0}%",
                computed.weight, computed.inner_protection, computed.effectiveness
            ).replace('.', ",");
            draw_text(c, &self.fonts, &strip, rb.left + 16.0, ry, 18.0, FontKind::Mono, 11.0, palette::TEXT_MUTED);
            ry += 24.0;

            if !computed.raw_hazards.is_empty() {
                let mut hx = rb.left + 16.0;
                for (_, lbl, raw_v, is_high) in &computed.raw_hazards {
                    let htxt = format!("{lbl}: {raw_v:+.2}").replace('.', ",");
                    let hw = self.fonts.measure(FontKind::Mono, 12.0, &htxt) + 18.0;
                    if hx + hw > rb.right - 16.0 { break; }
                    let hr = Rect::from_xywh(hx, ry, hw, 24.0);
                    panel(
                        c, hr, 6.0,
                        if *is_high { palette::NEGATIVE_TINT } else { palette::POSITIVE_TINT },
                        if *is_high { palette::NEGATIVE_BORDER } else { palette::HAIRLINE },
                    );
                    draw_text(
                        c, &self.fonts, &htxt, hr.left + 9.0, hr.top, hr.height(),
                        FontKind::Mono, 12.0, if *is_high { palette::NEGATIVE } else { palette::POSITIVE },
                    );
                    hx += hw + 8.0;
                }
                ry += 34.0;
            }

            let cols = 3usize;
            let cw = (rb.width() - 32.0 - 24.0) / cols as f32;
            for grp in &computed.groups {
                hline(c, rb.left + 16.0, rb.right - 16.0, ry, palette::HAIRLINE);
                ry += 6.0;
                draw_text(c, &self.fonts, grp.title, rb.left + 16.0, ry, 18.0, FontKind::Semi, 12.0, palette::ACCENT);
                ry += 20.0;
                for (i, (_, lbl, val, is_pct)) in grp.rows.iter().enumerate() {
                    let col = i % cols;
                    let row = i / cols;
                    let sx = rb.left + 16.0 + col as f32 * (cw + 12.0);
                    let sy = ry + row as f32 * 26.0;
                    draw_text_trunc(c, &self.fonts, lbl, sx, sy, 22.0, cw - 78.0, FontKind::Ui, 12.0, palette::TEXT_SECONDARY);
                    let vstr = format_build_stat(*val, *is_pct);
                    draw_text_right(
                        c, &self.fonts, &vstr, sx + cw, sy, 22.0, FontKind::Mono, 12.0,
                        if *val > 0.0 { palette::POSITIVE } else { palette::NEGATIVE },
                    );
                }
                ry += grp.rows.len().div_ceil(cols) as f32 * 26.0 + 8.0;
            }
        } else {
            // Price tab backed by POST aigex.ru/api/v1/builds/quote with live-lot fallback
            self.builds.ensure_quote(wake.clone(), false);
            panel(c, rb, 8.0, palette::BG_CARD, palette::HAIRLINE);
            let mut entries: Vec<(&'static str, String, String, Option<i32>, Option<i32>)> = Vec::new();
            let b = self.builds.active_build();
            for s in b.artefacts.iter().flatten() {
                let n = self.builds.get_item(&s.item_id).map(|i| i.name.clone()).unwrap_or_else(|| s.item_id.clone());
                entries.push((
                    "art",
                    s.item_id.clone(),
                    format!("{n} ({} +{})", builds::quality_short_label(s.quality), s.upgrade),
                    Some(s.quality.clamp(0, 6)),
                    Some(s.upgrade.clamp(0, 15)),
                ));
            }
            if entries.is_empty() {
                draw_text(
                    c, &self.fonts, "В сборке пока нет артефактов.",
                    rb.left + 16.0, rb.top + 14.0, 22.0, FontKind::Ui, 12.0, palette::TEXT_MUTED,
                );
            }
            let cur_sig = builds::build_quote_sig(b);
            let quote_lines = self
                .builds
                .quote
                .as_ref()
                .filter(|_| self.builds.quote_sig == cur_sig)
                .map(|q| q.lines.clone())
                .unwrap_or_default();
            let mut used_q = vec![false; quote_lines.len()];
            let mut total = 0i64;
            let mut priced = 0usize;
            for (i, (role, id, label, req_q, req_upg)) in entries.iter().enumerate() {
                let ry = rb.top + 10.0 + i as f32 * 28.0;
                draw_text_trunc(c, &self.fonts, label, rb.left + 16.0, ry, 24.0, rb.width() - 210.0, FontKind::Ui, 13.0, palette::TEXT_PRIMARY);
                let q_price = quote_lines
                    .iter()
                    .enumerate()
                    .find(|(qi, ln)| !used_q[*qi] && ln.role == *role && ln.item_id == *id)
                    .and_then(|(qi, ln)| {
                        used_q[qi] = true;
                        ln.unit_price
                    });
                let (ptxt, pcol) = if let Some(v) = q_price {
                    total = total.saturating_add(v);
                    priced += 1;
                    (format!("{} ₽", format_num(v)), palette::TEXT_PRIMARY)
                } else if let Some(v) = self.lookup_live_price(id, label, *req_q, *req_upg) {
                    total = total.saturating_add(v);
                    priced += 1;
                    (format!("~{} ₽ (лот)", format_num(v)), palette::TEXT_SECONDARY)
                } else if self.builds.quote_loading {
                    ("загрузка…".into(), palette::TEXT_MUTED)
                } else {
                    ("Нет на аукционе".into(), palette::TEXT_MUTED)
                };
                draw_text_right(c, &self.fonts, &ptxt, rb.right - 16.0, ry, 24.0, FontKind::Mono, 12.0, pcol);
            }
            let foot_y = rb.bottom - 38.0;
            hline(c, rb.left + 16.0, rb.right - 16.0, foot_y, palette::HAIRLINE);
            let foot_msg = if self.builds.quote_loading {
                "Запрос точных цен с aigex.ru…".to_string()
            } else if let Some(err) = &self.builds.quote_error {
                format!("Fallback на лоты ({err})")
            } else {
                format!("Итого ({priced} из {} оценено) · аукцион aigex.ru", entries.len())
            };
            draw_text_trunc(
                c, &self.fonts, &foot_msg,
                rb.left + 16.0, foot_y + 9.0, 22.0, rb.width() - 260.0,
                FontKind::Ui, 12.0, palette::TEXT_MUTED,
            );
            let rw = button_width(&self.fonts, Some(Icon::Refresh), "Обновить", 96.0);
            let ref_r = Rect::from_xywh(rb.right - 16.0 - rw, foot_y + 6.0, rw, 26.0);
            if draw_button(c, &self.fonts, &mut self.inp, ref_r, Some(Icon::Refresh), "Обновить", BtnStyle::Ghost, !self.builds.quote_loading) {
                self.builds.ensure_quote(wake.clone(), true);
            }
            let total_s = if priced > 0 { format!("{} ₽", format_num(total)) } else { "—".into() };
            draw_text_right(
                c, &self.fonts, &total_s,
                ref_r.left - 12.0, foot_y + 9.0, 22.0, FontKind::Mono, 14.0,
                if priced > 0 { palette::ACCENT } else { palette::TEXT_MUTED },
            );
        }

        draw_scrollbar(c, area, scroll, est_h);
        c.restore();

        if picker_open {
            self.inp.mouse_clicked = saved_click;
            self.inp.mouse_right_clicked = saved_rclick;
            self.inp.mouse_pos = saved_pos;
        }
        if store_dirty {
            self.builds.save_store();
        }
        if trigger_reload_db {
            self.builds.start_load_db(wake);
        }
    }

    fn draw_build_picker_overlay(&mut self, c: &Canvas, win_w: f32, win_h: f32) {
        let Some(kind) = self.builds.picker else {
            return;
        };
        // Dim backdrop
        fill_rect(c, Rect::from_xywh(0.0, 0.0, win_w, win_h), Color::from_argb(156, 0, 0, 0));

        let mw = 640.0_f32.min(win_w - 40.0);
        let mh = 560.0_f32.min(win_h - 60.0);
        let mr = Rect::from_xywh((win_w - mw) * 0.5, (win_h - mh) * 0.5, mw, mh);

        soft_shadow(c, mr, 12.0, 18.0, 8.0, 160);
        panel(c, mr, 12.0, palette::BG_CARD, palette::HAIRLINE_STRONG);
        hline(c, mr.left + 12.0, mr.right - 12.0, mr.top + 1.0, palette::HIGHLIGHT_TOP);

        draw_text(c, &self.fonts, kind.title(), mr.left + 20.0, mr.top + 14.0, 26.0, FontKind::Semi, 16.0, palette::TEXT_PRIMARY);
        let close_r = Rect::from_xywh(mr.right - 44.0, mr.top + 12.0, 28.0, 28.0);
        if draw_button(c, &self.fonts, &mut self.inp, close_r, Some(Icon::Close), "", BtnStyle::Ghost, true) {
            self.builds.picker = None;
            return;
        }

        let mut sy = mr.top + 50.0;
        let search_w = if matches!(kind, builds::PickerKind::Buff(_)) { mw - 180.0 } else { mw - 40.0 };
        draw_text_input(
            c, &self.fonts, &mut self.inp, hash_id("bld_picker_search"),
            Rect::from_xywh(mr.left + 20.0, sy, search_w, 32.0),
            &mut self.builds.picker_search, "Поиск по названию…", Some(Icon::Search), false, false, false,
        );
        if matches!(kind, builds::PickerKind::Buff(_)) {
            let lbl = if self.builds_buff_show_all { "Все расходники" } else { "Только группа" };
            if draw_button(
                c, &self.fonts, &mut self.inp,
                Rect::from_xywh(mr.right - 152.0, sy, 132.0, 32.0),
                None, lbl,
                if self.builds_buff_show_all { BtnStyle::Active } else { BtnStyle::Default }, true,
            ) {
                self.builds_buff_show_all = !self.builds_buff_show_all;
            }
        }
        sy += 44.0;

        let q = self.builds.picker_search.trim().to_lowercase();
        let show_all_buffs = self.builds_buff_show_all;
        let mut filtered: Vec<usize> = self
            .builds
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| {
                let kind_ok = match kind {
                    builds::PickerKind::Container => {
                        matches!(it.kind, builds::BuildItemKind::Container | builds::BuildItemKind::Backpack)
                    }
                    builds::PickerKind::Armor => builds::is_real_armor(it),
                    builds::PickerKind::Artefact(_) => it.kind == builds::BuildItemKind::Artefact,
                    builds::PickerKind::Buff(g) => {
                        it.kind == builds::BuildItemKind::Buff
                            && (show_all_buffs || builds::buff_matches_group(it, g))
                    }
                    builds::PickerKind::WeaponPrimary => it.kind == builds::BuildItemKind::WeaponPrimary,
                    builds::PickerKind::WeaponSecondary => it.kind == builds::BuildItemKind::WeaponSecondary,
                };
                kind_ok
                    && (q.is_empty()
                        || it.name.to_lowercase().contains(&q)
                        || it.category_label.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect();
        filtered.sort_by_key(|&i| {
            let it = &self.builds.items[i];
            (builds::rank_sort_order(&it.color, &it.rank_label), it.name.to_lowercase())
        });

        let list_r = Rect::from_ltrb(mr.left + 16.0, sy, mr.right - 16.0, mr.bottom - 16.0);
        panel(c, list_r, 8.0, palette::BG_INNER, palette::HAIRLINE);
        let inner = list_r.with_inset((4.0, 4.0));
        let row_h = 48.0;
        let content_h = filtered.len() as f32 * row_h;
        let scroll = self.inp.register_scroll(hash_id("bld_picker_list"), inner, content_h);

        let mut picked_id: Option<String> = None;
        let mut icons_to_load: Vec<String> = Vec::new();

        c.save();
        c.clip_rect(inner, None, true);
        if filtered.is_empty() {
            let msg = if self.builds.loading {
                "Загрузка базы предметов EXBO…"
            } else if self.builds.items.is_empty() {
                "База пуста — нажмите «Обновить базу»"
            } else {
                "Ничего не найдено"
            };
            let mw_t = self.fonts.measure(FontKind::Ui, 13.0, msg);
            draw_text(c, &self.fonts, msg, inner.center_x() - mw_t * 0.5, inner.center_y() - 10.0, 20.0, FontKind::Ui, 13.0, palette::TEXT_MUTED);
        } else {
            for (ri, item_idx) in filtered.iter().enumerate() {
                let ry = inner.top + ri as f32 * row_h - scroll;
                if ry + row_h < inner.top || ry > inner.bottom {
                    continue;
                }
                let rr = Rect::from_xywh(inner.left, ry, inner.width(), row_h);
                let hov = self.inp.hovered(rr) && contains(inner, self.inp.mouse_pos);
                if hov {
                    self.inp.cursor_hint = CursorHint::Pointer;
                    fill_rrect(c, rr.with_inset((2.0, 1.0)), 6.0, palette::BG_HOVER);
                }
                hline(c, rr.left + 8.0, rr.right - 8.0, rr.bottom - 1.0, palette::HAIRLINE);
                let it = &self.builds.items[*item_idx];
                icons_to_load.push(it.id.clone());

                let ib = Rect::from_xywh(rr.left + 8.0, ry + 6.0, 36.0, 36.0);
                panel(c, ib, 6.0, palette::BG_CARD, palette::HAIRLINE);
                if let Some(img) = self.builds.icons.get(&it.id) {
                    let mut p = Paint::default();
                    p.set_anti_alias(true);
                    c.draw_image_rect(img, None, ib.with_inset((2.0, 2.0)), &p);
                }
                draw_text_trunc(
                    c, &self.fonts, &it.name, rr.left + 54.0, ry + 6.0, 18.0,
                    (rr.width() - 230.0).max(80.0), FontKind::Semi, 13.0, rank_color(&it.color),
                );
                let sub = format!("{} · {} · {:.1} кг", it.category_label, it.rank_label, it.weight).replace('.', ",");
                draw_text_trunc(
                    c, &self.fonts, &sub, rr.left + 54.0, ry + 25.0, 16.0,
                    (rr.width() - 230.0).max(80.0), FontKind::Ui, 11.0, palette::TEXT_MUTED,
                );

                let stat_summary = match it.kind {
                    builds::BuildItemKind::Container | builds::BuildItemKind::Backpack => {
                        format!("{} сл. · {:.0}% / {:.0}%", it.slots, it.inner_protection, it.effectiveness)
                    }
                    builds::BuildItemKind::Armor => {
                        let b = builds::armor_bullet_res(&self.builds, it, 0);
                        format!("Пулест. {:.0}", b)
                    }
                    builds::BuildItemKind::WeaponPrimary | builds::BuildItemKind::WeaponSecondary => {
                        match (it.dmg_start, it.dmg_end) {
                            (Some(a), Some(b)) => format!("{a:.1} → {b:.1}").replace('.', ","),
                            _ => String::new(),
                        }
                    }
                    _ => it
                        .stats
                        .first()
                        .map(|s| format!("{} {}", s.label, format_build_stat(s.value, s.is_percent)))
                        .unwrap_or_default(),
                };
                draw_text_right_trunc(
                    c, &self.fonts, &stat_summary, rr.right - 12.0, ry, row_h, 170.0,
                    FontKind::Mono, 11.0, palette::TEXT_SECONDARY,
                );

                if hov && self.inp.mouse_clicked {
                    picked_id = Some(it.id.clone());
                    self.inp.consume_click();
                }
            }
        }
        draw_scrollbar(c, inner, scroll, content_h);
        c.restore();
        if !contains(inner, self.inp.mouse_pos) {
            self.inp.scroll_delta_y = 0.0;
        }

        let wake = self.wake.clone();
        for id in icons_to_load {
            self.builds.ensure_icon(&id, wake.clone());
        }

        if let Some(id) = picked_id {
            match kind {
                builds::PickerKind::Container => {
                    self.builds.active_build_mut().container_id = Some(id);
                    self.builds.sync_artefact_slots();
                }
                builds::PickerKind::Armor => {
                    self.builds.active_build_mut().armor_id = Some(id);
                }
                builds::PickerKind::Artefact(idx) => {
                    if let Some(slot) = self.builds.active_build_mut().artefacts.get_mut(idx) {
                        *slot = Some(builds::BuildSlotArtefact {
                            item_id: id,
                            quality: 0,
                            percent: 100.0,
                            upgrade: 0,
                            extra_stats: Vec::new(),
                        });
                    }
                }
                builds::PickerKind::Buff(idx) => {
                    self.builds.active_build_mut().buffs[idx] = Some(id);
                }
                builds::PickerKind::WeaponPrimary => {
                    self.builds.active_build_mut().primary_weapon = Some(id);
                }
                builds::PickerKind::WeaponSecondary => {
                    self.builds.active_build_mut().secondary_weapon = Some(id);
                }
            }
            self.builds.save_store();
            self.builds.picker = None;
            return;
        }

        // Click outside modal closes it
        if self.inp.mouse_clicked && !contains(mr, self.inp.mouse_pos) {
            self.builds.picker = None;
            self.inp.consume_click();
        }
    }

    fn lookup_live_price(
        &self,
        item_id: &str,
        display_name: &str,
        req_quality: Option<i32>,
        req_upgrade: Option<i32>,
    ) -> Option<i64> {
        let name_low = display_name
            .split(" (")
            .next()
            .unwrap_or(display_name)
            .trim()
            .to_lowercase();
        let mut best: Option<i64> = None;
        for lot in &self.state.lots {
            let matched = (!item_id.is_empty() && lot.item_id == item_id)
                || (!name_low.is_empty() && lot.item_name.trim().to_lowercase() == name_low);
            if !matched || lot.buyout_price <= 0 {
                continue;
            }
            if let Some(q) = req_quality {
                if lot.quality.unwrap_or(0) != q {
                    continue;
                }
            }
            if let Some(u) = req_upgrade {
                if lot.upgrade_level.unwrap_or(0) != u {
                    continue;
                }
            }
            let unit = lot
                .unit_price
                .filter(|v| *v > 0.0)
                .map(|v| v.round() as i64)
                .unwrap_or_else(|| lot.buyout_price / lot.amount.max(1) as i64);
            if unit > 0 {
                best = Some(match best {
                    Some(prev) => prev.min(unit),
                    None => unit,
                });
            }
        }
        best
    }

    fn draw_toasts(&mut self, c: &Canvas, win_w: f32, bottom_y: f32) {
        let now = self.inp.frame_now;
        let mut ty = bottom_y - 12.0;
        for t in self.state.toasts.iter().rev() {
            let in_p = ease_out_cubic((now.saturating_duration_since(t.created_at).as_secs_f32() / 0.24).clamp(0.0, 1.0));
            let rem = t.expires_at.saturating_duration_since(now).as_secs_f32();
            let out_p = if rem < 0.24 { ease_out_cubic((rem / 0.24).clamp(0.0, 1.0)) } else { 1.0 };
            if in_p < 0.999 || rem < 0.24 {
                self.inp.needs_anim_frame = true;
            }
            let vis = in_p.min(out_p);
            if vis <= 0.01 {
                continue;
            }
            let slide_x = (1.0 - vis) * 32.0;
            let tw = 296.0;
            let th = 56.0;
            let r = Rect::from_xywh(win_w - 16.0 - tw + slide_x, ty - th, tw, th);
            let pcol = if t.lot.profit >= 0 { palette::POSITIVE } else { palette::NEGATIVE };
            let use_layer = vis < 0.995;
            if use_layer {
                c.save_layer_alpha_f(Some(r.with_outset((18.0, 20.0))), vis);
            }
            soft_shadow(c, r, 12.0, 12.0, 5.0, 125);
            panel(c, r, 12.0, palette::BG_CARD, palette::HAIRLINE_STRONG);
            hline(c, r.left + 12.0, r.right - 12.0, r.top + 1.0, palette::HIGHLIGHT_TOP);
            fill_rrect(c, Rect::from_xywh(r.left + 1.0, r.top + 10.0, 2.5, th - 20.0), 1.25, pcol);

            let title = if t.lot.item_name.is_empty() { &t.lot.item_id } else { &t.lot.item_name };
            let prof_s = format_signed(t.lot.profit);
            let pw = self.fonts.measure(FontKind::Mono, 13.0, &prof_s);
            draw_text_trunc(
                c, &self.fonts, &format!("{title} ×{}", t.lot.amount),
                r.left + 14.0, r.top + 10.0, 18.0, (tw - 28.0 - pw - 8.0).max(40.0),
                FontKind::Semi, 13.0, palette::TEXT_PRIMARY,
            );
            draw_text_right(c, &self.fonts, &prof_s, r.right - 12.0, r.top + 10.0, 18.0, FontKind::Mono, 13.0, pcol);
            let meta = match t.lot.sold_per_day {
                Some(spd) if spd > 0.0 => format!("Выкуп {} · {} сделок/д", format_num(t.lot.buyout_price), format_f64_n1(spd)),
                _ => format!("Выкуп {}", format_num(t.lot.buyout_price)),
            };
            draw_text_trunc(c, &self.fonts, &meta, r.left + 14.0, r.top + 30.0, 16.0, tw - 26.0, FontKind::Mono, 12.0, palette::TEXT_MUTED);
            if use_layer {
                c.restore();
            }
            ty -= (th + 8.0) * vis;
        }
    }
}

fn rank_color(c: &str) -> Color {
    match c {
        "RANK_NEWBIE" => Color::from_rgb(0x71, 0xD8, 0x71),
        "RANK_STALKER" => Color::from_rgb(0x77, 0x77, 0xD6),
        "RANK_VETERAN" => Color::from_rgb(0xC1, 0x5E, 0xAE),
        "RANK_MASTER" => Color::from_rgb(0xFF, 0x57, 0x67),
        "RANK_LEGEND" => Color::from_rgb(0xE0, 0xB2, 0x5C),
        _ => palette::TEXT_PRIMARY,
    }
}

fn format_build_stat(val: f64, is_percent: bool) -> String {
    let s = if (val - val.round()).abs() < 0.05 {
        format!("{:+.0}", val)
    } else {
        format!("{:+.2}", val).trim_end_matches('0').trim_end_matches('.').to_string()
    }
    .replace('.', ",");
    if is_percent {
        format!("{s}%")
    } else {
        s
    }
}

fn real_quality_label(lot: &Lot) -> Option<String> {
    if let Some(raw) = lot.quality_label.as_deref() {
        let t = raw.trim();
        if !t.is_empty() && t.to_lowercase() != "без качества" {
            return Some(t.to_string());
        }
    }
    lot.quality.filter(|&q| q >= 0).map(|q| quality_label(Some(q)))
}

fn compute_lot_cols(container_w: f32) -> [(f32, f32); 9] {
    let base_nums = COL_AMOUNT_W
        + COL_PRICE_W
        + COL_UNIT_W
        + COL_TARGET_W
        + COL_PROFIT_W
        + COL_LIQ_W
        + COL_UNITS_DAY_W
        + COL_UPDATED_W;
    let base_fixed = base_nums + COL_GAP * 8.0 + TABLE_PAD_X * 2.0;
    let extra = (container_w - base_fixed - 340.0).max(0.0);
    let gap = COL_GAP + (extra / 30.0).min(20.0);
    let col_pad = (extra / 40.0).min(18.0);
    let amt_pad = (col_pad * 0.6).min(10.0);
    let num_widths = [
        COL_AMOUNT_W + amt_pad,
        COL_PRICE_W + col_pad,
        COL_UNIT_W + col_pad,
        COL_TARGET_W + col_pad,
        COL_PROFIT_W + col_pad,
        COL_LIQ_W + col_pad,
        COL_UNITS_DAY_W + col_pad,
        COL_UPDATED_W + col_pad,
    ];
    let nums_sum: f32 = num_widths.iter().sum();
    let name_w = (container_w - nums_sum - gap * 8.0 - TABLE_PAD_X * 2.0).max(COL_NAME_MIN_W);
    let widths = [
        name_w, num_widths[0], num_widths[1], num_widths[2], num_widths[3],
        num_widths[4], num_widths[5], num_widths[6], num_widths[7],
    ];
    let mut out = [(0.0, 0.0); 9];
    let mut x = TABLE_PAD_X;
    for (i, w) in widths.iter().enumerate() {
        out[i] = (x, *w);
        x += *w + gap;
    }
    out
}

impl ApplicationHandler<UserEvent> for TochkaSkiaApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("TochkaProduct — Skia")
            .with_inner_size(LogicalSize::new(1600.0, 900.0));
        let win = Rc::new(event_loop.create_window(attrs).expect("create window"));
        let ctx = Context::new(win.clone()).expect("softbuffer context");
        let surf = SoftSurface::new(&ctx, win.clone()).expect("softbuffer surface");
        self.window = Some(win);
        self.soft_surface = Some(surf);
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, _event: UserEvent) {
        if let Some(win) = &self.window {
            win.request_redraw();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let dpr = self.window.as_ref().map(|w| w.scale_factor() as f32).unwrap_or(1.0);
        let mut redraw = false;
        match event {
            WindowEvent::CloseRequested => {
                self.crosshair_overlay.hide();
                self.state.stop_polling();
                event_loop.exit();
            }
            WindowEvent::Resized(_) | WindowEvent::RedrawRequested => {
                self.render_frame();
            }
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = m.state();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.inp.mouse_pos = Point::new(position.x as f32 / dpr, position.y as f32 / dpr);
                redraw = true;
            }
            WindowEvent::CursorLeft { .. } => {
                self.inp.mouse_pos = Point::new(-1000.0, -1000.0);
                redraw = true;
            }
            WindowEvent::MouseInput { state, button, .. } => {
                match (button, state) {
                    (MouseButton::Left, ElementState::Pressed) => {
                        self.inp.mouse_down = true;
                        self.inp.mouse_clicked = true;
                        redraw = true;
                    }
                    (MouseButton::Left, ElementState::Released) => {
                        self.inp.mouse_down = false;
                        if self.crosshair_save_pending {
                            let ch_path = config_path().with_file_name("crosshair.json");
                            crosshair::save_crosshair_config(&ch_path, &self.crosshair_cfg);
                            self.crosshair_save_pending = false;
                        }
                        redraw = true;
                    }
                    (MouseButton::Right, ElementState::Pressed) => {
                        self.inp.mouse_right_clicked = true;
                        redraw = true;
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 48.0,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / dpr,
                };
                self.inp.scroll_delta_y += dy;
                redraw = true;
            }
            WindowEvent::KeyboardInput { event: ke, .. } if ke.state == ElementState::Pressed => {
                let ctrl = self.modifiers.control_key();
                if ctrl {
                    if let Key::Character(ref s) = ke.logical_key {
                        match s.to_lowercase().as_str() {
                            "v" => {
                                if let Some(cb) = self.clipboard.as_mut() {
                                    if let Ok(text) = cb.get_text() {
                                        self.inp.keys.push(KeyEvent::Paste(text));
                                    }
                                }
                                redraw = true;
                            }
                            "c" => {
                                self.inp.keys.push(KeyEvent::Copy);
                                redraw = true;
                            }
                            "x" => {
                                self.inp.keys.push(KeyEvent::Cut);
                                redraw = true;
                            }
                            "a" => {
                                self.inp.keys.push(KeyEvent::SelectAll);
                                redraw = true;
                            }
                            _ => {}
                        }
                    }
                } else {
                    match ke.logical_key {
                        Key::Named(NamedKey::Backspace) => {
                            self.inp.keys.push(KeyEvent::Backspace);
                            redraw = true;
                        }
                        Key::Named(NamedKey::Delete) => {
                            self.inp.keys.push(KeyEvent::Delete);
                            redraw = true;
                        }
                        Key::Named(NamedKey::Enter) => {
                            self.inp.keys.push(KeyEvent::Enter);
                            redraw = true;
                        }
                        Key::Named(NamedKey::Escape) => {
                            self.builds.picker = None;
                            self.inp.open_dropdown = None;
                            self.inp.open_menu = None;
                            self.inp.keys.push(KeyEvent::Escape);
                            redraw = true;
                        }
                        Key::Named(NamedKey::Tab) => {
                            self.inp.keys.push(KeyEvent::Tab);
                            redraw = true;
                        }
                        Key::Named(NamedKey::ArrowLeft) => {
                            self.inp.keys.push(KeyEvent::Left);
                            redraw = true;
                        }
                        Key::Named(NamedKey::ArrowRight) => {
                            self.inp.keys.push(KeyEvent::Right);
                            redraw = true;
                        }
                        Key::Named(NamedKey::Home) => {
                            self.inp.keys.push(KeyEvent::Home);
                            redraw = true;
                        }
                        Key::Named(NamedKey::End) => {
                            self.inp.keys.push(KeyEvent::End);
                            redraw = true;
                        }
                        _ => {
                            if let Some(txt) = ke.text {
                                if !txt.is_empty() {
                                    self.inp.keys.push(KeyEvent::Text(txt.to_string()));
                                    redraw = true;
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        if redraw {
            if let Some(win) = &self.window {
                win.request_redraw();
            }
        }
        self.sync_control_flow(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let toast_animating = self.state.toasts.iter().any(|t| {
            t.expires_at <= now || t.expires_at.saturating_duration_since(now) < Duration::from_millis(240)
        });
        let copy_expired = self.copy_flash.as_ref().is_some_and(|(_, exp)| *exp <= now);
        if self.inp.needs_anim_frame || toast_animating || copy_expired {
            if let Some(win) = &self.window {
                win.request_redraw();
            }
        }
        self.sync_control_flow(event_loop);
    }
}

fn main() {
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .expect("event loop");
    let proxy = event_loop.create_proxy();
    let mut app = TochkaSkiaApp::new(proxy);
    event_loop.run_app(&mut app).expect("run app");
}
