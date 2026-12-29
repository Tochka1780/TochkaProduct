use crate::builds::{BuildItemKind, BuildsState, WakeFn};
use crate::theme::{draw_icon, palette, FontKind, Fonts, Icon};
use crate::tools::{
    calculate_upgrade, compatible_ammo, default_ammo, has_burst, module_costs, module_rarity_info,
    module_stat_val, ttk_calculate, ttk_damage_per_shot, upgrade_key_ru, ToolSection, ToolsState,
    TtkZone, ARSENAL_EXCHANGES, ARSENAL_SHOP_10, ARSENAL_SHOP_20, ARTIFACT_ENERGY_LIST,
};
use crate::ui::{
    button_width, draw_button, draw_checkbox, draw_dropdown, draw_scrollbar,
    draw_slider, draw_text, draw_text_input, draw_text_right, draw_text_right_trunc,
    draw_text_trunc, fill_rect, fill_rrect, hash_id, hash_id2, hline, panel,
    BtnStyle, CursorHint, InputState,
};
use skia_safe::{Canvas, Color, Paint, PaintStyle, PathBuilder, Point, Rect};

fn fmt_i64(n: i64) -> String {
    let sign = if n < 0 { "-" } else { "" };
    let mag = if n < 0 {
        (-(n as i128)) as u128
    } else {
        n as u128
    };
    let s = mag.to_string();
    let mut rev = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            rev.push(' ');
        }
        rev.push(ch);
    }
    let out: String = rev.chars().rev().collect();
    format!("{sign}{out}")
}

fn fmt_f(v: f64, decimals: usize) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    format!("{v:.decimals$}").replace('.', ",")
}

fn parse_f64(s: &str) -> f64 {
    s.trim()
        .replace(' ', "")
        .replace(',', ".")
        .parse::<f64>()
        .unwrap_or(0.0)
}

fn parse_hex(hex: &str) -> Color {
    let t = hex.trim_start_matches('#');
    if t.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&t[0..2], 16),
            u8::from_str_radix(&t[2..4], 16),
            u8::from_str_radix(&t[4..6], 16),
        ) {
            return Color::from_rgb(r, g, b);
        }
    }
    palette::TEXT_PRIMARY
}

fn section_icon(sec: ToolSection) -> Icon {
    match sec {
        ToolSection::Builds => Icon::Box,
        ToolSection::Ttk => Icon::Crosshair,
        ToolSection::Modules => Icon::Shield,
        ToolSection::Arsenal => Icon::Shield,
        ToolSection::Upgrade => Icon::ArrowUp,
        ToolSection::Catalog => Icon::Search,
    }
}

pub fn draw_tools_sidebar(
    c: &Canvas,
    fonts: &Fonts,
    inp: &mut InputState,
    tools: &mut ToolsState,
    sidebar_r: Rect,
    wake: &WakeFn,
) {
    panel(c, sidebar_r, 10.0, palette::BG_DEEP, palette::HAIRLINE);
    draw_text(
        c, fonts, "ОСНОВНОЕ",
        sidebar_r.left + 16.0, sidebar_r.top + 14.0, 16.0,
        FontKind::Semi, 11.0, palette::TEXT_MUTED,
    );

    let mut y = sidebar_r.top + 36.0;
    let item_h = 46.0;
    for &sec in ToolSection::all() {
        let ir = Rect::from_xywh(sidebar_r.left + 8.0, y, sidebar_r.width() - 16.0, item_h);
        if ir.bottom > sidebar_r.bottom - 62.0 {
            break;
        }
        let active = tools.active == sec;
        let hov = inp.hovered(ir);
        if hov {
            inp.cursor_hint = CursorHint::Pointer;
        }
        let ht = inp.animate_hover(hash_id2("tool_nav", sec as usize), hov);
        if active {
            panel(c, ir, 8.0, palette::BG_SELECTED, palette::ACCENT_BORDER);
            fill_rrect(c, Rect::from_xywh(ir.left + 1.0, ir.top + 10.0, 2.5, item_h - 20.0), 1.25, palette::ACCENT);
        } else if ht > 0.01 {
            fill_rrect(
                c, ir, 8.0,
                Color::from_argb((ht * 24.0).round() as u8, 236, 234, 228),
            );
        }
        draw_icon(
            c, section_icon(sec),
            ir.left + 22.0, ir.center_y(), 16.0,
            if active { palette::ACCENT } else { palette::TEXT_MUTED },
        );
        draw_text_trunc(
            c, fonts, sec.title(),
            ir.left + 42.0, ir.top + 7.0, 18.0, ir.width() - 50.0,
            FontKind::Semi, 13.0,
            if active { palette::TEXT_PRIMARY } else { palette::TEXT_SECONDARY },
        );
        draw_text_trunc(
            c, fonts, sec.subtitle(),
            ir.left + 42.0, ir.top + 25.0, 14.0, ir.width() - 50.0,
            FontKind::Ui, 11.0, palette::TEXT_MUTED,
        );
        if inp.clicked(ir) {
            tools.active = sec;
            tools.ensure_loaded_for(sec, wake.clone());
        }
        y += item_h + 4.0;
    }

    // Bottom service entry: auction catalog drawer
    let cat_r = Rect::from_xywh(sidebar_r.left + 8.0, sidebar_r.bottom - 52.0, sidebar_r.width() - 16.0, 44.0);
    hline(c, sidebar_r.left + 12.0, sidebar_r.right - 12.0, cat_r.top - 6.0, palette::HAIRLINE);
    let active = tools.active == ToolSection::Catalog;
    let hov = inp.hovered(cat_r);
    if hov { inp.cursor_hint = CursorHint::Pointer; }
    if active {
        panel(c, cat_r, 8.0, palette::BG_SELECTED, palette::ACCENT_BORDER);
    } else if hov {
        fill_rrect(c, cat_r, 8.0, palette::BG_CARD);
    }
    draw_icon(c, Icon::Search, cat_r.left + 22.0, cat_r.center_y(), 15.0, if active { palette::ACCENT } else { palette::TEXT_MUTED });
    draw_text(c, fonts, "Каталог лотов", cat_r.left + 42.0, cat_r.top + 6.0, 18.0, FontKind::Semi, 12.0, palette::TEXT_SECONDARY);
    draw_text(c, fonts, "Отслеживаемые предметы", cat_r.left + 42.0, cat_r.top + 23.0, 14.0, FontKind::Ui, 11.0, palette::TEXT_MUTED);
    if inp.clicked(cat_r) {
        tools.active = ToolSection::Catalog;
    }
}

pub fn draw_tool_panel(
    c: &Canvas,
    fonts: &Fonts,
    inp: &mut InputState,
    tools: &mut ToolsState,
    builds: &BuildsState,
    body: Rect,
    wake: &WakeFn,
) {
    tools.ensure_loaded_for(tools.active, wake.clone());
    match tools.active {
        ToolSection::Upgrade => draw_upgrade(c, fonts, inp, tools, body, wake),
        ToolSection::Arsenal => draw_arsenal(c, fonts, inp, tools, body, wake),
        ToolSection::Modules => draw_modules(c, fonts, inp, tools, body, wake),
        ToolSection::Ttk => draw_ttk(c, fonts, inp, tools, builds, body),
        ToolSection::Builds | ToolSection::Catalog => {}
    }
}

// ---------------- UPGRADE ----------------

fn draw_upgrade(c: &Canvas, fonts: &Fonts, inp: &mut InputState, tools: &mut ToolsState, body: Rect, wake: &WakeFn) {
    draw_text(c, fonts, "Заточка", body.left, body.top, 28.0, FontKind::Semi, 20.0, palette::TEXT_PRIMARY);
    let rw = button_width(fonts, Some(Icon::Refresh), "Цены", 84.0);
    if draw_button(c, fonts, inp, Rect::from_xywh(body.right - rw, body.top, rw, 30.0), Some(Icon::Refresh), "Цены", BtnStyle::Default, !tools.upg_loading) {
        tools.load_upgrade_prices(wake.clone());
    }
    let st_s = if tools.upg_loading {
        "Загрузка цен…".into()
    } else if let Some(err) = &tools.upg_error {
        err.clone()
    } else if tools.upg_loaded {
        format!("Энергия: {} ₽/ед. · Катализатор: {} ₽", fmt_f(tools.upg_energy_price, 2), fmt_i64(tools.upg_catalyst_price.round() as i64))
    } else {
        "Цены не загружены".into()
    };
    draw_text_right_trunc(c, fonts, &st_s, body.right - rw - 12.0, body.top, 30.0, 420.0, FontKind::Mono, 11.0, palette::TEXT_MUTED);

    let bar_y = body.top + 42.0;
    if draw_button(c, fonts, inp, Rect::from_xywh(body.left, bar_y, 136.0, 32.0), None, "Броня / Оружие", if !tools.upg_is_artifact { BtnStyle::Active } else { BtnStyle::Default }, true) {
        tools.upg_is_artifact = false;
    }
    if draw_button(c, fonts, inp, Rect::from_xywh(body.left + 142.0, bar_y, 108.0, 32.0), None, "Артефакт", if tools.upg_is_artifact { BtnStyle::Active } else { BtnStyle::Default }, true) {
        tools.upg_is_artifact = true;
    }

    let mut x = body.left + 266.0;
    let lv_opts: Vec<(String, String)> = (0..=15).map(|i| (i.to_string(), format!("+{i}"))).collect();
    if let Some(s) = draw_dropdown(c, fonts, inp, hash_id("upg_from"), Rect::from_xywh(x, bar_y, 70.0, 32.0), &format!("+{}", tools.upg_from), &tools.upg_from.to_string(), lv_opts[..15].to_vec(), true) {
        if let Ok(v) = s.parse::<i32>() {
            tools.upg_from = v;
            if tools.upg_to <= v { tools.upg_to = (v + 1).min(15); }
        }
    }
    x += 78.0;
    draw_text(c, fonts, "→", x, bar_y, 32.0, FontKind::Ui, 14.0, palette::TEXT_MUTED);
    x += 18.0;
    if let Some(s) = draw_dropdown(c, fonts, inp, hash_id("upg_to"), Rect::from_xywh(x, bar_y, 70.0, 32.0), &format!("+{}", tools.upg_to), &tools.upg_to.to_string(), lv_opts[1..].to_vec(), true) {
        if let Ok(v) = s.parse::<i32>() {
            tools.upg_to = v.max(tools.upg_from + 1).min(15);
        }
    }
    x += 84.0;
    draw_checkbox(c, inp, Rect::from_xywh(x, bar_y, 22.0, 32.0), &mut tools.upg_guarantee);
    draw_text(c, fonts, "Гарант", x + 26.0, bar_y, 32.0, FontKind::Ui, 12.0, palette::TEXT_SECONDARY);
    x += 86.0;

    if tools.upg_is_artifact {
        let a_opts: Vec<(String, String)> = ARTIFACT_ENERGY_LIST.iter().enumerate().map(|(i, (n, _, en))| (i.to_string(), format!("{n} ({en})"))).collect();
        let cur_a = ARTIFACT_ENERGY_LIST[tools.upg_art_idx.min(ARTIFACT_ENERGY_LIST.len() - 1)];
        if let Some(s) = draw_dropdown(c, fonts, inp, hash_id("upg_art"), Rect::from_xywh(x, bar_y, 196.0, 32.0), &format!("{} ({})", cur_a.0, cur_a.2), &tools.upg_art_idx.to_string(), a_opts, true) {
            if let Ok(v) = s.parse::<usize>() { tools.upg_art_idx = v.min(ARTIFACT_ENERGY_LIST.len() - 1); }
        }
        x += 206.0;
        draw_checkbox(c, inp, Rect::from_xywh(x, bar_y, 22.0, 32.0), &mut tools.upg_amplifier);
        draw_text(c, fonts, "Катализатор", x + 26.0, bar_y, 32.0, FontKind::Ui, 12.0, palette::TEXT_SECONDARY);
    } else {
        draw_text(c, fonts, "Цена попытки ₽", x, bar_y, 32.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
        draw_text_input(c, fonts, inp, hash_id("upg_att_cost"), Rect::from_xywh(x + 100.0, bar_y, 90.0, 32.0), &mut tools.upg_attempt_cost, "0", None, true, false, true);
    }

    let base_energy = ARTIFACT_ENERGY_LIST[tools.upg_art_idx.min(ARTIFACT_ENERGY_LIST.len() - 1)].2;
    let calc = calculate_upgrade(
        tools.upg_is_artifact, tools.upg_from, tools.upg_to, tools.upg_guarantee,
        base_energy, tools.upg_energy_price, tools.upg_amplifier, tools.upg_catalyst_price,
        parse_f64(&tools.upg_attempt_cost), &tools.upg_prices_map,
    );

    let kpi_y = bar_y + 48.0;
    let kw = (body.width() - 3.0 * 12.0) / 4.0;
    let cards = [
        ("Попыток (ожид.)", fmt_f(calc.attempts, 1), palette::TEXT_PRIMARY),
        (
            if tools.upg_is_artifact { "Энергия" } else { "Детали" },
            if tools.upg_is_artifact { fmt_i64(calc.energy.round() as i64) } else { fmt_f(calc.parts, 1) },
            palette::TEXT_PRIMARY,
        ),
        (
            if tools.upg_is_artifact { "Поддержки / прочн." } else { "Инструменты" },
            if tools.upg_is_artifact {
                format!("{} · ≥{:.0}%", fmt_f(calc.tools, 1), calc.min_durability.unwrap_or(1.0) * 100.0)
            } else { fmt_f(calc.tools, 1) },
            palette::TEXT_SECONDARY,
        ),
        ("Оценка стоимости", format!("{} ₽", fmt_i64(calc.money.round() as i64)), palette::ACCENT),
    ];
    for (i, (lbl, val, col)) in cards.into_iter().enumerate() {
        let r = Rect::from_xywh(body.left + i as f32 * (kw + 12.0), kpi_y, kw, 68.0);
        panel(c, r, 8.0, palette::BG_INNER, palette::HAIRLINE);
        draw_text(c, fonts, lbl, r.left + 14.0, r.top + 12.0, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
        draw_text_trunc(c, fonts, &val, r.left + 14.0, r.top + 32.0, 24.0, kw - 28.0, FontKind::Mono, 17.0, col);
    }

    let mut tbl_top = kpi_y + 82.0;
    if calc.missing_prices && !tools.upg_is_artifact && !tools.upg_loading {
        draw_text(c, fonts, "Часть рыночных цен на детали или инструменты отсутствует — расчёт выполнен по доступным.", body.left, tbl_top, 18.0, FontKind::Ui, 11.0, palette::TEXT_MUTED);
        tbl_top += 22.0;
    }
    let tbl = Rect::from_ltrb(body.left, tbl_top, body.right, body.bottom);
    panel(c, tbl, 8.0, palette::BG_INNER, palette::HAIRLINE);
    let hdr = Rect::from_xywh(tbl.left + 1.0, tbl.top + 1.0, tbl.width() - 2.0, 32.0);
    fill_rect(c, hdr, palette::BG_CARD);
    hline(c, tbl.left, tbl.right, hdr.bottom, palette::HAIRLINE);
    let cols = [
        (16.0, "Уровень", false), (100.0, "Шанс", true), (200.0, "Попыток", true),
        (330.0, if tools.upg_is_artifact { "Энергия" } else { "Детали" }, true),
        (460.0, if tools.upg_is_artifact { "Поддержки" } else { "Инструменты" }, true),
        (630.0, if tools.upg_is_artifact { "Прочность" } else { "Лучший тип" }, false),
    ];
    for (dx, lbl, _) in cols {
        draw_text(c, fonts, lbl, hdr.left + dx, hdr.top, hdr.height(), FontKind::Ui, 12.0, palette::TEXT_MUTED);
    }
    draw_text_right(c, fonts, "Стоимость", hdr.right - 16.0, hdr.top, hdr.height(), FontKind::Ui, 12.0, palette::TEXT_MUTED);

    let list_r = Rect::from_ltrb(tbl.left + 1.0, hdr.bottom + 1.0, tbl.right - 1.0, tbl.bottom - 1.0);
    let rh = 34.0;
    let content_h = calc.rows.len() as f32 * rh;
    let scroll = inp.register_scroll(hash_id("upg_tbl"), list_r, content_h);
    c.save();
    c.clip_rect(list_r, None, true);
    for (i, r) in calc.rows.iter().enumerate() {
        let ry = list_r.top + i as f32 * rh - scroll;
        if ry + rh < list_r.top || ry > list_r.bottom { continue; }
        if i % 2 == 1 { fill_rect(c, Rect::from_xywh(list_r.left, ry, list_r.width(), rh), palette::BG_ROW_ALT); }
        hline(c, list_r.left, list_r.right, ry + rh - 1.0, palette::HAIRLINE);
        draw_text(c, fonts, &format!("+{}", r.level), list_r.left + 16.0, ry, rh, FontKind::Mono, 13.0, palette::ACCENT);
        draw_text(c, fonts, &format!("{}%", fmt_f(r.chance * 100.0, 2)), list_r.left + 100.0, ry, rh, FontKind::Mono, 12.0, palette::TEXT_SECONDARY);
        draw_text(c, fonts, &fmt_f(r.attempts, 1), list_r.left + 200.0, ry, rh, FontKind::Mono, 12.0, palette::TEXT_PRIMARY);
        draw_text(c, fonts, &if tools.upg_is_artifact { fmt_i64(r.energy.round() as i64) } else { fmt_f(r.parts, 1) }, list_r.left + 330.0, ry, rh, FontKind::Mono, 12.0, palette::TEXT_PRIMARY);
        draw_text(c, fonts, &fmt_f(r.tools, 1), list_r.left + 460.0, ry, rh, FontKind::Mono, 12.0, palette::TEXT_SECONDARY);
        let extra = if tools.upg_is_artifact {
            format!("{:.0}%", r.durability.unwrap_or(1.0) * 100.0)
        } else {
            upgrade_key_ru(r.tool_key).to_string()
        };
        draw_text_trunc(c, fonts, &extra, list_r.left + 630.0, ry, rh, 220.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
        draw_text_right(c, fonts, &format!("{} ₽", fmt_i64(r.money.round() as i64)), list_r.right - 16.0, ry, rh, FontKind::Mono, 13.0, palette::POSITIVE);
    }
    draw_scrollbar(c, list_r, scroll, content_h);
    c.restore();
}

// ---------------- ARSENAL ----------------

fn draw_arsenal(c: &Canvas, fonts: &Fonts, inp: &mut InputState, tools: &mut ToolsState, body: Rect, wake: &WakeFn) {
    draw_text(c, fonts, "Арсенал", body.left, body.top, 28.0, FontKind::Semi, 20.0, palette::TEXT_PRIMARY);
    let rw = button_width(fonts, Some(Icon::Refresh), "Обновить", 100.0);
    if draw_button(c, fonts, inp, Rect::from_xywh(body.right - rw, body.top, rw, 30.0), Some(Icon::Refresh), "Обновить", BtnStyle::Default, !tools.arsenal_loading) {
        tools.load_arsenal(wake.clone());
    }

    let by = body.top + 42.0;
    if draw_button(c, fonts, inp, Rect::from_xywh(body.left, by, 112.0, 32.0), None, "Калькулятор", if !tools.arsenal_is_shop { BtnStyle::Active } else { BtnStyle::Default }, true) {
        tools.arsenal_is_shop = false;
    }
    if draw_button(c, fonts, inp, Rect::from_xywh(body.left + 118.0, by, 92.0, 32.0), None, "Магазин", if tools.arsenal_is_shop { BtnStyle::Active } else { BtnStyle::Default }, true) {
        tools.arsenal_is_shop = true;
    }
    if !tools.arsenal_is_shop {
        draw_text(c, fonts, "Цель реп.", body.left + 226.0, by, 32.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
        draw_text_input(c, fonts, inp, hash_id("ars_tgt"), Rect::from_xywh(body.left + 294.0, by, 96.0, 32.0), &mut tools.arsenal_target, "10000", None, true, false, true);
        let mut px = body.left + 400.0;
        for t in ["10000", "20000", "30000"] {
            if draw_button(c, fonts, inp, Rect::from_xywh(px, by, 68.0, 32.0), None, t, if tools.arsenal_target == t { BtnStyle::Active } else { BtnStyle::Default }, true) {
                tools.arsenal_target = t.into();
            }
            px += 74.0;
        }
    }

    let area = Rect::from_ltrb(body.left, by + 46.0, body.right, body.bottom);
    if tools.arsenal_is_shop {
        let content_h = 540.0;
        let scroll = inp.register_scroll(hash_id("ars_shop"), area, content_h);
        c.save();
        c.clip_rect(area, None, true);
        let mut sy = area.top - scroll;
        draw_text(c, fonts, "Тир 10 000 репутации", area.left, sy, 20.0, FontKind::Semi, 14.0, palette::ACCENT);
        sy += 26.0;
        let cols = 5usize;
        let cw = (area.width() - (cols as f32 - 1.0) * 8.0) / cols as f32;
        for (i, n) in ARSENAL_SHOP_10.iter().enumerate() {
            let r = Rect::from_xywh(area.left + (i % cols) as f32 * (cw + 8.0), sy + (i / cols) as f32 * 34.0, cw, 28.0);
            panel(c, r, 6.0, palette::BG_INNER, palette::HAIRLINE);
            draw_text_trunc(c, fonts, n, r.left + 10.0, r.top, r.height(), cw - 20.0, FontKind::Ui, 12.0, palette::TEXT_PRIMARY);
        }
        sy += (ARSENAL_SHOP_10.len().div_ceil(cols) as f32) * 34.0 + 18.0;
        draw_text(c, fonts, "Тир 20 000 репутации", area.left, sy, 20.0, FontKind::Semi, 14.0, palette::ACCENT);
        sy += 26.0;
        for (i, n) in ARSENAL_SHOP_20.iter().enumerate() {
            let r = Rect::from_xywh(area.left + i as f32 * (cw + 8.0), sy, cw, 28.0);
            panel(c, r, 6.0, palette::BG_INNER, palette::HAIRLINE);
            draw_text_trunc(c, fonts, n, r.left + 10.0, r.top, r.height(), cw - 20.0, FontKind::Ui, 12.0, palette::TEXT_PRIMARY);
        }
        sy += 48.0;
        draw_text(c, fonts, "Обмены 30 000 репутации", area.left, sy, 20.0, FontKind::Semi, 14.0, palette::ACCENT);
        sy += 26.0;
        for (from, to) in ARSENAL_EXCHANGES {
            let r = Rect::from_xywh(area.left, sy, area.width(), 30.0);
            panel(c, r, 6.0, palette::BG_INNER, palette::HAIRLINE);
            draw_text_trunc(c, fonts, from, r.left + 12.0, r.top, r.height(), r.width() * 0.52, FontKind::Ui, 12.0, palette::TEXT_SECONDARY);
            draw_text(c, fonts, "→", r.center_x(), r.top, r.height(), FontKind::Ui, 12.0, palette::ACCENT);
            draw_text_right_trunc(c, fonts, to, r.right - 12.0, r.top, r.height(), r.width() * 0.42, FontKind::Semi, 12.0, palette::TEXT_PRIMARY);
            sy += 36.0;
        }
        draw_scrollbar(c, area, scroll, content_h);
        c.restore();
        return;
    }

    if tools.arsenal_loading {
        draw_text(c, fonts, "Загрузка каталога Арсенала…", area.left, area.top + 12.0, 22.0, FontKind::Ui, 13.0, palette::TEXT_MUTED);
        return;
    }
    if let Some(err) = &tools.arsenal_error {
        draw_text(c, fonts, err, area.left, area.top + 12.0, 22.0, FontKind::Ui, 13.0, palette::NEGATIVE);
        return;
    }
    let Some(cat) = &tools.arsenal else { return };
    let target = parse_f64(&tools.arsenal_target).max(0.0);
    let mut rows: Vec<(String, f64, f64, i32, i32, f64)> = cat
        .items
        .iter()
        .map(|i| {
            let needed = if i.reputation > 0.0 && target > 0.0 { (target / i.reputation).ceil() as i32 } else { 0 };
            let days = match i.limit {
                Some(lim) if lim > 0.0 && needed > 0 => (needed as f64 / lim).ceil() as i32,
                _ => if needed > 0 { 1 } else { 0 },
            };
            let tot = i.current_price * needed as f64;
            (i.display_name(), i.reputation, i.current_price, needed, days, tot)
        })
        .collect();
    let limited_rep: f64 = cat
        .items
        .iter()
        .map(|i| i.limit.unwrap_or(0.0).max(0.0) * i.reputation.max(0.0))
        .sum();
    let cheapest_idx = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.3 > 0 && r.5 > 0.0)
        .min_by(|a, b| a.1 .5.total_cmp(&b.1 .5))
        .map(|(i, _)| i);
    let fastest_idx = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.3 > 0 && r.5 > 0.0)
        .min_by(|a, b| a.1 .4.cmp(&b.1 .4).then_with(|| a.1 .5.total_cmp(&b.1 .5)))
        .map(|(i, _)| i);

    let mut tbl_top = area.top;
    if let (Some(ci), Some(fi)) = (cheapest_idx, fastest_idx) {
        let half_w = (area.width() - 10.0) * 0.5;
        let c_row = &rows[ci];
        let f_row = &rows[fi];
        let cr = Rect::from_xywh(area.left, tbl_top, half_w, 56.0);
        let fr = Rect::from_xywh(area.left + half_w + 10.0, tbl_top, half_w, 56.0);
        panel(c, cr, 8.0, palette::BG_CARD, palette::ACCENT_BORDER);
        draw_text(c, fonts, "Дешевле всего", cr.left + 14.0, cr.top + 8.0, 16.0, FontKind::Ui, 11.0, palette::TEXT_MUTED);
        draw_text_trunc(c, fonts, &c_row.0, cr.left + 14.0, cr.top + 26.0, 20.0, half_w - 170.0, FontKind::Semi, 13.0, palette::TEXT_PRIMARY);
        draw_text_right(c, fonts, &format!("{} ₽ · {} дн.", fmt_i64(c_row.5.round() as i64), c_row.4), cr.right - 14.0, cr.top + 26.0, 20.0, FontKind::Mono, 12.0, palette::POSITIVE);

        panel(c, fr, 8.0, palette::BG_CARD, palette::HAIRLINE);
        draw_text(c, fonts, "Быстрее всего", fr.left + 14.0, fr.top + 8.0, 16.0, FontKind::Ui, 11.0, palette::TEXT_MUTED);
        draw_text_trunc(c, fonts, &f_row.0, fr.left + 14.0, fr.top + 26.0, 20.0, half_w - 170.0, FontKind::Semi, 13.0, palette::TEXT_PRIMARY);
        draw_text_right(c, fonts, &format!("{} дн. · {} ₽", f_row.4, fmt_i64(f_row.5.round() as i64)), fr.right - 14.0, fr.top + 26.0, 20.0, FontKind::Mono, 12.0, palette::ACCENT);
        tbl_top += 66.0;
    }

    rows.sort_by(|a, b| {
        let ord = match tools.arsenal_sort {
            0 => a.1.total_cmp(&b.1),
            1 => a.2.total_cmp(&b.2),
            2 => a.3.cmp(&b.3),
            3 => a.4.cmp(&b.4),
            _ => a.5.total_cmp(&b.5),
        };
        if tools.arsenal_desc { ord.reverse() } else { ord }
    });

    let tbl = Rect::from_ltrb(area.left, tbl_top, area.right, area.bottom - 24.0);
    panel(c, tbl, 8.0, palette::BG_INNER, palette::HAIRLINE);
    let hdr = Rect::from_xywh(tbl.left + 1.0, tbl.top + 1.0, tbl.width() - 2.0, 32.0);
    fill_rect(c, hdr, palette::BG_CARD);
    hline(c, tbl.left, tbl.right, hdr.bottom, palette::HAIRLINE);
    draw_text(c, fonts, "Предмет", hdr.left + 14.0, hdr.top, hdr.height(), FontKind::Ui, 12.0, palette::TEXT_MUTED);
    for (lbl, sk, ox, wc) in [
        ("Итого", 4u8, 16.0, 108.0),
        ("Дней", 3, 140.0, 68.0),
        ("Нужно", 2, 220.0, 74.0),
        ("Цена/шт", 1, 310.0, 96.0),
        ("Репутация", 0, 420.0, 96.0),
    ] {
        let rr = Rect::from_xywh(hdr.right - ox - wc, hdr.top, wc, hdr.height());
        let active = tools.arsenal_sort == sk;
        if inp.hovered(rr) {
            inp.cursor_hint = CursorHint::Pointer;
        }
        let lbl_s = if active { format!("{lbl} {}", if tools.arsenal_desc { "↓" } else { "↑" }) } else { lbl.into() };
        draw_text_right(c, fonts, &lbl_s, rr.right, rr.top, rr.height(), if active { FontKind::Semi } else { FontKind::Ui }, 12.0, if active { palette::ACCENT } else { palette::TEXT_MUTED });
        if inp.clicked(rr) {
            if tools.arsenal_sort == sk { tools.arsenal_desc = !tools.arsenal_desc; } else { tools.arsenal_sort = sk; tools.arsenal_desc = sk == 0; }
        }
    }
    let list_r = Rect::from_ltrb(tbl.left + 1.0, hdr.bottom + 1.0, tbl.right - 1.0, tbl.bottom - 1.0);
    let rh = 34.0;
    let content_h = rows.len() as f32 * rh;
    let scroll = inp.register_scroll(hash_id("ars_list"), list_r, content_h);
    c.save();
    c.clip_rect(list_r, None, true);
    for (i, r) in rows.iter().enumerate() {
        let ry = list_r.top + i as f32 * rh - scroll;
        if ry + rh < list_r.top || ry > list_r.bottom { continue; }
        if i % 2 == 1 { fill_rect(c, Rect::from_xywh(list_r.left, ry, list_r.width(), rh), palette::BG_ROW_ALT); }
        hline(c, list_r.left, list_r.right, ry + rh - 1.0, palette::HAIRLINE);
        draw_text_trunc(c, fonts, &r.0, list_r.left + 14.0, ry, rh, (list_r.width() - 520.0).max(120.0), FontKind::Ui, 12.0, palette::TEXT_PRIMARY);
        draw_text_right(c, fonts, &fmt_i64(r.1.round() as i64), list_r.right - 420.0, ry, rh, FontKind::Mono, 12.0, palette::ACCENT);
        draw_text_right(c, fonts, &fmt_i64(r.2.round() as i64), list_r.right - 310.0, ry, rh, FontKind::Mono, 12.0, palette::TEXT_SECONDARY);
        draw_text_right(c, fonts, &r.3.to_string(), list_r.right - 220.0, ry, rh, FontKind::Mono, 12.0, palette::TEXT_PRIMARY);
        draw_text_right(c, fonts, &format!("{} д.", r.4), list_r.right - 140.0, ry, rh, FontKind::Mono, 12.0, palette::TEXT_MUTED);
        draw_text_right(c, fonts, &format!("{} ₽", fmt_i64(r.5.round() as i64)), list_r.right - 16.0, ry, rh, FontKind::Mono, 12.0, palette::POSITIVE);
    }
    draw_scrollbar(c, list_r, scroll, content_h);
    c.restore();

    let upd = if cat.updated_at.is_empty() { String::new() } else { format!("Обновлено {} · ", cat.updated_at) };
    let foot = format!("{upd}С лимитированных: {} · Осталось: {}", fmt_i64(limited_rep.round() as i64), fmt_i64((target - limited_rep).max(0.0).round() as i64));
    draw_text_trunc(c, fonts, &foot, area.left, tbl.bottom + 6.0, 18.0, area.width(), FontKind::Ui, 11.0, palette::TEXT_MUTED);
}

// ---------------- MODULES ----------------

fn draw_modules(c: &Canvas, fonts: &Fonts, inp: &mut InputState, tools: &mut ToolsState, body: Rect, wake: &WakeFn) {
    draw_text(c, fonts, "Модули", body.left, body.top, 28.0, FontKind::Semi, 20.0, palette::TEXT_PRIMARY);
    let rw = button_width(fonts, Some(Icon::Refresh), "Обновить", 100.0);
    if draw_button(c, fonts, inp, Rect::from_xywh(body.right - rw, body.top, rw, 30.0), Some(Icon::Refresh), "Обновить", BtnStyle::Default, !tools.modules_loading) {
        tools.load_modules(wake.clone());
    }
    draw_text(c, fonts, "Модификаторы автоматически учитываются в калькуляторе TTK", body.left, body.top + 28.0, 18.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
    if tools.modules_loading {
        draw_text(c, fonts, "Загрузка каталога модулей…", body.left, body.top + 58.0, 22.0, FontKind::Ui, 13.0, palette::TEXT_MUTED);
        return;
    }
    if let Some(err) = &tools.modules_error {
        draw_text(c, fonts, err, body.left, body.top + 58.0, 22.0, FontKind::Ui, 13.0, palette::NEGATIVE);
        return;
    }
    let Some(cat) = tools.modules.clone() else { return };

    let g_labels = ["Дополнение", "Отклонение", "Концепт"];
    let gap = 12.0;
    let cw = (body.width() - gap * 2.0) / 3.0;
    let top_y = body.top + 58.0;
    for (gi, grp) in cat.groups.iter().take(3).enumerate() {
        let cr = Rect::from_xywh(body.left + gi as f32 * (cw + gap), top_y, cw, (body.bottom - top_y).min(460.0));
        panel(c, cr, 10.0, palette::BG_INNER, palette::HAIRLINE);
        let q = tools.mod_qualities[gi] as f64;
        let (rlbl, rhex, ridx) = module_rarity_info(&cat, q);
        let rcol = parse_hex(rhex);
        let g_title = grp.lines.get("ru").map(String::as_str).unwrap_or(g_labels[gi]);
        draw_text(c, fonts, g_title, cr.left + 16.0, cr.top + 14.0, 22.0, FontKind::Semi, 15.0, palette::TEXT_PRIMARY);
        draw_text_right(c, fonts, rlbl, cr.right - 16.0, cr.top + 14.0, 22.0, FontKind::Semi, 12.0, rcol);

        let m_opts: Vec<(String, String)> = grp
            .modules
            .iter()
            .enumerate()
            .map(|(i, m)| (i.to_string(), m.lines.get("ru").cloned().unwrap_or_else(|| m.key.clone())))
            .collect();
        let cur_idx = tools.mod_slots[gi].min(grp.modules.len().saturating_sub(1));
        let cur_name = grp.modules.get(cur_idx).and_then(|m| m.lines.get("ru")).map(String::as_str).unwrap_or("—");
        if let Some(ns) = draw_dropdown(
            c, fonts, inp, hash_id2("mod_dd", gi),
            Rect::from_xywh(cr.left + 16.0, cr.top + 46.0, cw - 32.0, 32.0),
            cur_name, &cur_idx.to_string(), m_opts, !grp.modules.is_empty(),
        ) {
            if let Ok(v) = ns.parse::<usize>() { tools.mod_slots[gi] = v; }
        }
        let qlbl = format!("{}%", fmt_f(q, 1));
        draw_slider(
            c, fonts, inp, hash_id2("mod_q", gi),
            Rect::from_xywh(cr.left + 16.0, cr.top + 92.0, cw - 32.0, 42.0),
            "Качество", &mut tools.mod_qualities[gi], 0.0, 200.0, 0.5, &qlbl,
        );
        hline(c, cr.left + 16.0, cr.right - 16.0, cr.top + 146.0, palette::HAIRLINE);
        let mut sy = cr.top + 158.0;
        let cy_foot = cr.bottom - 118.0;
        if let Some(m) = grp.modules.get(cur_idx) {
            for s in &m.stats {
                if sy + 20.0 > cy_foot - 6.0 { break; }
                let v = module_stat_val(s, q);
                let sl = s.lines.get("ru").map(String::as_str).unwrap_or(&s.key);
                draw_text_trunc(c, fonts, sl, cr.left + 16.0, sy, 20.0, cw - 110.0, FontKind::Ui, 12.0, palette::TEXT_SECONDARY);
                draw_text_right(c, fonts, &format!("{v:+.2}").replace('.', ","), cr.right - 16.0, sy, 20.0, FontKind::Mono, 12.0, if v >= 0.0 { palette::POSITIVE } else { palette::NEGATIVE });
                sy += 24.0;
            }
        }
        hline(c, cr.left + 16.0, cr.right - 16.0, cy_foot, palette::HAIRLINE);
        for (i, (lbl, cost)) in module_costs(ridx).into_iter().enumerate() {
            let ry = cy_foot + 10.0 + i as f32 * 24.0;
            draw_text(c, fonts, lbl, cr.left + 16.0, ry, 20.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
            draw_text_right(c, fonts, &fmt_i64(cost), cr.right - 16.0, ry, 20.0, FontKind::Mono, 12.0, palette::TEXT_PRIMARY);
        }
    }
}

// ---------------- TTK ----------------

fn draw_ttk(c: &Canvas, fonts: &Fonts, inp: &mut InputState, tools: &mut ToolsState, builds: &BuildsState, body: Rect) {
    draw_text(c, fonts, "TTK", body.left, body.top, 28.0, FontKind::Semi, 20.0, palette::TEXT_PRIMARY);
    draw_text(c, fonts, "Точная баллистика EXBO + модификаторы модулей и защита цели", body.left, body.top + 28.0, 18.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);

    let weapons: Vec<usize> = builds
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| matches!(i.kind, BuildItemKind::WeaponPrimary | BuildItemKind::WeaponSecondary) && i.dmg_start.is_some())
        .map(|(i, _)| i)
        .collect();
    if weapons.is_empty() {
        draw_text(c, fonts, "Откройте раздел «Сборки», чтобы загрузить базу оружия EXBO.", body.left, body.top + 60.0, 22.0, FontKind::Ui, 13.0, palette::TEXT_MUTED);
        return;
    }

    let cur_w_idx = tools
        .ttk_weapon_id
        .as_deref()
        .and_then(|id| builds.items.iter().position(|it| it.id == id))
        .unwrap_or(weapons[0]);
    let w = &builds.items[cur_w_idx];
    let ammos = compatible_ammo(w, builds);
    let ammo_opt = tools
        .ttk_ammo_id
        .as_deref()
        .and_then(|id| ammos.iter().copied().find(|a| a.id == id))
        .or_else(|| default_ammo(&ammos));

    let top_y = body.top + 56.0;
    draw_text_input(
        c, fonts, inp, hash_id("ttk_srch"),
        Rect::from_xywh(body.left, top_y, 148.0, 32.0),
        &mut tools.ttk_search, "Фильтр оружия…", Some(Icon::Search), false, false, false,
    );
    let wq = tools.ttk_search.trim().to_lowercase();
    let w_opts: Vec<(String, String)> = weapons
        .iter()
        .filter(|&&i| wq.is_empty() || builds.items[i].name.to_lowercase().contains(&wq))
        .map(|&i| (builds.items[i].id.clone(), builds.items[i].name.clone()))
        .collect();
    if let Some(nid) = draw_dropdown(c, fonts, inp, hash_id("ttk_wpn"), Rect::from_xywh(body.left + 156.0, top_y, 232.0, 32.0), &w.name, &w.id, w_opts, true) {
        tools.ttk_weapon_id = Some(nid);
        tools.ttk_ammo_id = None;
    }

    let a_opts: Vec<(String, String)> = ammos.iter().map(|a| (a.id.clone(), a.name.clone())).collect();
    let a_lbl = ammo_opt.map(|a| a.name.as_str()).unwrap_or("Без патрона");
    let a_val = ammo_opt.map(|a| a.id.as_str()).unwrap_or("");
    if let Some(nid) = draw_dropdown(c, fonts, inp, hash_id("ttk_ammo"), Rect::from_xywh(body.left + 396.0, top_y, 180.0, 32.0), a_lbl, a_val, a_opts, !ammos.is_empty()) {
        tools.ttk_ammo_id = Some(nid);
    }

    let mut zx = body.left + 584.0;
    for z in [TtkZone::Head, TtkZone::Body, TtkZone::Limbs] {
        let bw = button_width(fonts, None, z.label(), 68.0);
        if draw_button(c, fonts, inp, Rect::from_xywh(zx, top_y, bw, 32.0), None, z.label(), if tools.ttk_zone == z { BtnStyle::Active } else { BtnStyle::Default }, true) {
            tools.ttk_zone = z;
        }
        zx += bw + 6.0;
    }

    // Target controls
    let ctrl_y = top_y + 44.0;
    let cw = 84.0;
    draw_text(c, fonts, "Пулест.", body.left, ctrl_y, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
    draw_text_input(c, fonts, inp, hash_id("ttk_br"), Rect::from_xywh(body.left, ctrl_y + 18.0, cw, 30.0), &mut tools.ttk_bullet_res, "250", None, true, false, true);
    draw_text(c, fonts, "Живуч. %", body.left + 92.0, ctrl_y, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
    draw_text_input(c, fonts, inp, hash_id("ttk_vit"), Rect::from_xywh(body.left + 92.0, ctrl_y + 18.0, cw, 30.0), &mut tools.ttk_vitality, "10", None, true, false, true);
    draw_text(c, fonts, "Пласт. %", body.left + 184.0, ctrl_y, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
    draw_text_input(c, fonts, inp, hash_id("ttk_pabs"), Rect::from_xywh(body.left + 184.0, ctrl_y + 18.0, 68.0, 30.0), &mut tools.ttk_plate_abs, "0", None, true, false, true);
    draw_text(c, fonts, "Прочн.", body.left + 260.0, ctrl_y, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
    draw_text_input(c, fonts, inp, hash_id("ttk_parm"), Rect::from_xywh(body.left + 260.0, ctrl_y + 18.0, 68.0, 30.0), &mut tools.ttk_plate_armor, "0", None, true, false, true);
    if draw_button(c, fonts, inp, Rect::from_xywh(body.left + 336.0, ctrl_y + 18.0, 144.0, 30.0), Some(Icon::Shield), "Из активной сборки", BtnStyle::Default, true) {
        let cs = crate::builds::compute_build_stats(builds);
        tools.ttk_bullet_res = format!("{:.0}", cs.bullet_res);
        tools.ttk_vitality = format!("{:.1}", cs.health_bonus).replace('.', ",");
    }
    let max_d = w.dmg_max_dist.unwrap_or(100.0).max(20.0) as f32;
    if tools.ttk_dist > max_d { tools.ttk_dist = max_d; }
    let dl = format!("{} м", fmt_f(tools.ttk_dist as f64, 0));
    draw_slider(c, fonts, inp, hash_id("ttk_dist"), Rect::from_xywh(body.left + 492.0, ctrl_y + 2.0, 180.0, 42.0), "Дистанция", &mut tools.ttk_dist, 0.0, max_d, 1.0, &dl);
    let mut lv_f = tools.ttk_level as f32;
    if draw_slider(c, fonts, inp, hash_id("ttk_lv"), Rect::from_xywh(body.left + 684.0, ctrl_y + 2.0, 120.0, 42.0), "Заточка", &mut lv_f, 0.0, 15.0, 1.0, &format!("+{}", tools.ttk_level)) {
        tools.ttk_level = lv_f.round() as i32;
    }
    if has_burst(&w.id) {
        draw_checkbox(c, inp, Rect::from_xywh(body.left + 816.0, ctrl_y + 18.0, 22.0, 30.0), &mut tools.ttk_burst);
        draw_text(c, fonts, "Отсечка", body.left + 842.0, ctrl_y + 18.0, 30.0, FontKind::Ui, 12.0, palette::TEXT_SECONDARY);
    }

    let br = parse_f64(&tools.ttk_bullet_res);
    let vit = parse_f64(&tools.ttk_vitality);
    let plate_abs = Some(parse_f64(&tools.ttk_plate_abs).clamp(0.0, 99.0)).filter(|v| *v > 0.0);
    let plate_arm = parse_f64(&tools.ttk_plate_armor).max(0.0);
    let mods = tools.active_module_damage_mods();
    let (ttk, shots, ehp) = ttk_calculate(
        w, ammo_opt, br, vit, tools.ttk_zone, tools.ttk_dist as f64, tools.ttk_level,
        tools.ttk_burst, plate_abs, plate_arm, mods,
    );
    let dps = ttk_damage_per_shot(w, ammo_opt, tools.ttk_zone, tools.ttk_dist as f64, tools.ttk_level, plate_abs, mods, 1, w.clip_size, 0.0);

    let ky = ctrl_y + 62.0;
    let kw = (body.width() - 3.0 * 12.0) / 4.0;
    for (i, (lbl, val, col)) in [
        ("TTK (время)", format!("{} с", fmt_f(ttk, 2)), palette::ACCENT),
        ("Выстрелов", shots.to_string(), palette::TEXT_PRIMARY),
        ("Урон / выстрел", fmt_f(dps, 1), palette::POSITIVE),
        ("EHP цели", fmt_f(ehp, 1), palette::TEXT_SECONDARY),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::from_xywh(body.left + i as f32 * (kw + 12.0), ky, kw, 72.0);
        panel(c, r, 8.0, palette::BG_INNER, palette::HAIRLINE);
        draw_text(c, fonts, lbl, r.left + 14.0, r.top + 12.0, 16.0, FontKind::Ui, 12.0, palette::TEXT_MUTED);
        draw_text(c, fonts, &val, r.left + 14.0, r.top + 34.0, 26.0, FontKind::Mono, 20.0, col);
    }

    // Falloff Skia curve
    let chart_r = Rect::from_ltrb(body.left, ky + 88.0, body.right, body.bottom.min(ky + 340.0));
    panel(c, chart_r, 10.0, palette::BG_INNER, palette::HAIRLINE);
    draw_text(c, fonts, &format!("Падение урона · {} · темп {:.0} в/м · магазин {}", w.name, w.rate_of_fire, w.clip_size), chart_r.left + 16.0, chart_r.top + 10.0, 18.0, FontKind::Semi, 13.0, palette::TEXT_PRIMARY);
    let plot = Rect::from_ltrb(chart_r.left + 44.0, chart_r.top + 38.0, chart_r.right - 16.0, chart_r.bottom - 26.0);
    if plot.width() > 20.0 && plot.height() > 20.0 {
        let samples = 40usize;
        let max_dmg = (0..=samples).map(|i| ttk_damage_per_shot(w, ammo_opt, tools.ttk_zone, max_d as f64 * i as f64 / samples as f64, tools.ttk_level, plate_abs, mods, 1, w.clip_size, 0.0)).fold(1.0_f64, f64::max) as f32;
        let mut pb = PathBuilder::new();
        for i in 0..=samples {
            let d = max_d as f64 * i as f64 / samples as f64;
            let dmg = ttk_damage_per_shot(w, ammo_opt, tools.ttk_zone, d, tools.ttk_level, plate_abs, mods, 1, w.clip_size, 0.0) as f32;
            let x = plot.left + (i as f32 / samples as f32) * plot.width();
            let y_p = plot.bottom - (dmg / (max_dmg * 1.1)).clamp(0.0, 1.0) * plot.height();
            if i == 0 { pb.move_to(Point::new(x, y_p)); } else { pb.line_to(Point::new(x, y_p)); }
        }
        let mut lp = Paint::default();
        lp.set_anti_alias(true);
        lp.set_style(PaintStyle::Stroke);
        lp.set_stroke_width(2.0);
        lp.set_color(palette::ACCENT);
        c.draw_path(&pb.detach(), &lp);
        let cur_x = plot.left + (tools.ttk_dist / max_d).clamp(0.0, 1.0) * plot.width();
        let mut cp = Paint::default();
        cp.set_color(Color::from_argb(110, 236, 234, 228));
        c.draw_line(Point::new(cur_x, plot.top), Point::new(cur_x, plot.bottom), &cp);
        draw_text(c, fonts, "0 м", plot.left, plot.bottom + 6.0, 14.0, FontKind::Mono, 10.0, palette::TEXT_MUTED);
        draw_text_right(c, fonts, &format!("{max_d:.0} м"), plot.right, plot.bottom + 6.0, 14.0, FontKind::Mono, 10.0, palette::TEXT_MUTED);
    }
}
