use serde::{Deserialize, Serialize};
use skia_safe::{
    surfaces, AlphaType, Canvas, Color, ColorType, Data, Image, ImageInfo, Paint, PaintStyle,
    Point, Rect,
};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CrosshairStyle {
    Cross,
    CrossDot,
    Dot,
    Circle,
    TShape,
    CustomImage,
}

impl CrosshairStyle {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cross => "Крест",
            Self::CrossDot => "Крест + точка",
            Self::Dot => "Точка",
            Self::Circle => "Круг",
            Self::TShape => "T-образный",
            Self::CustomImage => "Свой файл",
        }
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::Cross,
            Self::CrossDot,
            Self::Dot,
            Self::Circle,
            Self::TShape,
            Self::CustomImage,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CrosshairParams {
    #[serde(default = "default_style")]
    pub style: CrosshairStyle,
    #[serde(default = "default_color_hex")]
    pub color_hex: String,
    #[serde(default = "default_length")]
    pub length: f32,
    #[serde(default = "default_thickness")]
    pub thickness: f32,
    #[serde(default = "default_gap")]
    pub gap: f32,
    #[serde(default = "default_true")]
    pub center_dot: bool,
    #[serde(default = "default_dot_size")]
    pub dot_size: f32,
    #[serde(default = "default_circle_radius")]
    pub circle_radius: f32,
    #[serde(default = "default_true")]
    pub outline: bool,
    #[serde(default = "default_outline_width")]
    pub outline_width: f32,
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    #[serde(default)]
    pub offset_x: i32,
    #[serde(default)]
    pub offset_y: i32,
    #[serde(default)]
    pub image_path: String,
    #[serde(default = "default_image_size")]
    pub image_size: f32,
}

impl Default for CrosshairParams {
    fn default() -> Self {
        Self {
            style: default_style(),
            color_hex: default_color_hex(),
            length: default_length(),
            thickness: default_thickness(),
            gap: default_gap(),
            center_dot: true,
            dot_size: default_dot_size(),
            circle_radius: default_circle_radius(),
            outline: true,
            outline_width: default_outline_width(),
            opacity: default_opacity(),
            offset_x: 0,
            offset_y: 0,
            image_path: String::new(),
            image_size: default_image_size(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedCrosshairPreset {
    pub name: String,
    pub params: CrosshairParams,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrosshairConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub params: CrosshairParams,
    #[serde(default)]
    pub saved_presets: Vec<SavedCrosshairPreset>,
    #[serde(default)]
    pub recent_images: Vec<String>,
}

impl Default for CrosshairConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            params: CrosshairParams::default(),
            saved_presets: Vec::new(),
            recent_images: Vec::new(),
        }
    }
}

fn default_style() -> CrosshairStyle {
    CrosshairStyle::CrossDot
}
fn default_color_hex() -> String {
    "#6FCF97".into()
}
fn default_length() -> f32 {
    8.0
}
fn default_thickness() -> f32 {
    2.0
}
fn default_gap() -> f32 {
    4.0
}
fn default_dot_size() -> f32 {
    2.0
}
fn default_circle_radius() -> f32 {
    12.0
}
fn default_outline_width() -> f32 {
    1.0
}
fn default_opacity() -> f32 {
    0.95
}
fn default_image_size() -> f32 {
    40.0
}
fn default_true() -> bool {
    true
}

pub const SWATCH_HEXES: &[(&str, &str)] = &[
    ("#6FCF97", "Зелёный"),
    ("#D97757", "Терракотовый"),
    ("#ECEAE4", "Белый"),
    ("#56CCF2", "Голубой"),
    ("#E0B25C", "Жёлтый"),
    ("#FF5767", "Красный"),
    ("#C15EAE", "Фиолетовый"),
];

pub fn parse_hex_color(s: &str) -> Option<Color> {
    let trimmed = s.trim().trim_start_matches('#');
    if trimmed.len() == 6 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&trimmed[0..2], 16).ok()?;
        let g = u8::from_str_radix(&trimmed[2..4], 16).ok()?;
        let b = u8::from_str_radix(&trimmed[4..6], 16).ok()?;
        return Some(Color::from_rgb(r, g, b));
    }
    if trimmed.len() == 3 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&trimmed[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&trimmed[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&trimmed[2..3], 16).ok()? * 17;
        return Some(Color::from_rgb(r, g, b));
    }
    None
}

pub fn load_crosshair_config(path: &Path) -> CrosshairConfig {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return CrosshairConfig::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_crosshair_config(path: &Path, cfg: &CrosshairConfig) {
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, json.as_bytes()).is_ok() {
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

pub fn load_custom_image(path: &str) -> Result<Image, String> {
    let p = path.trim();
    if p.is_empty() {
        return Err("Путь к файлу не указан".into());
    }
    let bytes = std::fs::read(p).map_err(|e| format!("Не удалось прочитать файл: {e}"))?;
    let data = Data::new_copy(&bytes);
    Image::from_encoded(data).ok_or_else(|| "Неподдерживаемый формат изображения".into())
}

pub fn draw_crosshair(
    c: &Canvas,
    params: &CrosshairParams,
    cx: f32,
    cy: f32,
    custom_img: Option<&Image>,
) {
    let alpha = (params.opacity.clamp(0.05, 1.0) * 255.0).round() as u8;
    if params.style == CrosshairStyle::CustomImage {
        let Some(img) = custom_img else {
            return;
        };
        let iw = img.width().max(1) as f32;
        let ih = img.height().max(1) as f32;
        let target = params.image_size.clamp(8.0, 420.0);
        let scale = target / iw.max(ih);
        let dw = iw * scale;
        let dh = ih * scale;
        let dst = Rect::from_xywh(cx - dw * 0.5, cy - dh * 0.5, dw, dh);
        let mut p = Paint::default();
        p.set_anti_alias(true);
        p.set_alpha(alpha);
        c.draw_image_rect(img, None, dst, &p);
        return;
    }

    let base_col = parse_hex_color(&params.color_hex).unwrap_or(Color::from_rgb(111, 207, 151));
    let main_col = Color::from_argb(alpha, base_col.r(), base_col.g(), base_col.b());
    let out_alpha = ((params.opacity.clamp(0.05, 1.0) * 0.88) * 255.0).round() as u8;
    let out_col = Color::from_argb(out_alpha, 10, 10, 10);

    let th = params.thickness.clamp(1.0, 10.0);
    let len = params.length.clamp(2.0, 64.0);
    let gap = params.gap.clamp(0.0, 48.0);
    let ow = if params.outline {
        params.outline_width.clamp(0.5, 4.0)
    } else {
        0.0
    };
    let dot_r = params.dot_size.clamp(1.0, 10.0) * 0.5;
    let rad = params.circle_radius.clamp(4.0, 96.0);

    // Draw outline pass first, then crisp main color pass
    let draw_pass = |is_outline: bool| {
        let mut p = Paint::default();
        p.set_anti_alias(true);
        p.set_color(if is_outline { out_col } else { main_col });
        let pad = if is_outline { ow } else { 0.0 };

        match params.style {
            CrosshairStyle::Cross | CrosshairStyle::CrossDot | CrosshairStyle::TShape => {
                let half_t = th * 0.5 + pad;
                let extra_end = pad;
                // Left
                c.draw_rect(
                    Rect::from_ltrb(
                        cx - gap - len - extra_end,
                        cy - half_t,
                        cx - gap + extra_end,
                        cy + half_t,
                    ),
                    &p,
                );
                // Right
                c.draw_rect(
                    Rect::from_ltrb(
                        cx + gap - extra_end,
                        cy - half_t,
                        cx + gap + len + extra_end,
                        cy + half_t,
                    ),
                    &p,
                );
                // Bottom
                c.draw_rect(
                    Rect::from_ltrb(
                        cx - half_t,
                        cy + gap - extra_end,
                        cx + half_t,
                        cy + gap + len + extra_end,
                    ),
                    &p,
                );
                // Top (omitted on T-shape)
                if params.style != CrosshairStyle::TShape {
                    c.draw_rect(
                        Rect::from_ltrb(
                            cx - half_t,
                            cy - gap - len - extra_end,
                            cx + half_t,
                            cy - gap + extra_end,
                        ),
                        &p,
                    );
                }
                if params.center_dot || params.style == CrosshairStyle::CrossDot {
                    let r = dot_r + pad;
                    c.draw_circle(Point::new(cx, cy), r, &p);
                }
            }
            CrosshairStyle::Dot => {
                let r = (dot_r.max(1.0) + len * 0.18) + pad;
                c.draw_circle(Point::new(cx, cy), r, &p);
            }
            CrosshairStyle::Circle => {
                let mut sp = p.clone();
                sp.set_style(PaintStyle::Stroke);
                sp.set_stroke_width(th + pad * 2.0);
                c.draw_circle(Point::new(cx, cy), rad, &sp);
                if params.center_dot {
                    c.draw_circle(Point::new(cx, cy), dot_r + pad, &p);
                }
            }
            CrosshairStyle::CustomImage => {}
        }
    };

    if params.outline {
        draw_pass(true);
    }
    draw_pass(false);
}

#[cfg(windows)]
mod win32 {
    use super::*;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_LAYERED: u32 = 0x0008_0000;
    const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
    const WS_EX_TOPMOST: u32 = 0x0000_0008;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

    const SW_HIDE: i32 = 0;
    const HWND_TOPMOST: isize = -1;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_SHOWWINDOW: u32 = 0x0040;
    const SWP_NOSENDCHANGING: u32 = 0x0400;

    const SM_CXSCREEN: i32 = 0;
    const SM_CYSCREEN: i32 = 1;

    const BI_RGB: u32 = 0;
    const DIB_RGB_COLORS: u32 = 0;
    const AC_SRC_OVER: u8 = 0;
    const AC_SRC_ALPHA: u8 = 1;
    const ULW_ALPHA: u32 = 2;

    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct POINT {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SIZE {
        cx: i32,
        cy: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct BLENDFUNCTION {
        blend_op: u8,
        blend_flags: u8,
        source_constant_alpha: u8,
        alpha_format: u8,
    }

    #[repr(C)]
    struct BITMAPINFOHEADER {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    struct BITMAPINFO {
        bmi_header: BITMAPINFOHEADER,
        bmi_colors: [u32; 1],
    }

    #[repr(C)]
    struct WNDCLASSEXW {
        cb_size: u32,
        style: u32,
        lpfn_wnd_proc: extern "system" fn(isize, u32, usize, isize) -> isize,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: isize,
        h_icon: isize,
        h_cursor: isize,
        hbr_background: isize,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
        h_icon_sm: isize,
    }

    #[repr(C)]
    struct OPENFILENAMEW {
        l_struct_size: u32,
        hwnd_owner: isize,
        h_instance: isize,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_cust_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: usize,
        lp_template_name: *const u16,
        pv_reserved: *mut c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassExW(lpwcx: *const WNDCLASSEXW) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: isize,
            menu: isize,
            instance: isize,
            param: *mut c_void,
        ) -> isize;
        fn DestroyWindow(hwnd: isize) -> i32;
        fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
        fn SetWindowPos(
            hwnd: isize,
            hwnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
        fn DefWindowProcW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn UpdateLayeredWindow(
            hwnd: isize,
            hdc_dst: isize,
            ppt_dst: *const POINT,
            psize: *const SIZE,
            hdc_src: isize,
            ppt_src: *const POINT,
            cr_key: u32,
            pblend: *const BLENDFUNCTION,
            dw_flags: u32,
        ) -> i32;
        fn GetDC(hwnd: isize) -> isize;
        fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: isize) -> isize;
        fn DeleteDC(hdc: isize) -> i32;
        fn SelectObject(hdc: isize, obj: isize) -> isize;
        fn DeleteObject(obj: isize) -> i32;
        fn CreateDIBSection(
            hdc: isize,
            pbmi: *const BITMAPINFO,
            usage: u32,
            ppv_bits: *mut *mut c_void,
            h_section: isize,
            offset: u32,
        ) -> isize;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> isize;
    }

    #[link(name = "comdlg32")]
    extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OPENFILENAMEW) -> i32;
    }

    extern "system" fn wnd_proc(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn primary_screen_size() -> (i32, i32) {
        unsafe {
            let w = GetSystemMetrics(SM_CXSCREEN).max(1);
            let h = GetSystemMetrics(SM_CYSCREEN).max(1);
            (w, h)
        }
    }

    pub fn pick_image_file() -> Option<String> {
        let mut buf = vec![0u16; 1024];
        let filter: Vec<u16> = "Изображения (*.png;*.jpg;*.webp;*.bmp)\0*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.gif\0Все файлы (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = to_wide("Выберите изображение прицела");
        let mut ofn = OPENFILENAMEW {
            l_struct_size: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwnd_owner: 0,
            h_instance: 0,
            lpstr_filter: filter.as_ptr(),
            lpstr_custom_filter: null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 1,
            lpstr_file: buf.as_mut_ptr(),
            n_max_file: buf.len() as u32,
            lpstr_file_title: null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: null(),
            lpstr_title: title.as_ptr(),
            flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: null(),
            l_cust_data: 0,
            lpfn_hook: 0,
            lp_template_name: null(),
            pv_reserved: null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };
        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if ok == 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..end]);
        if s.trim().is_empty() {
            None
        } else {
            Some(s)
        }
    }

    pub struct OverlayWindow {
        hwnd: isize,
        class_registered: bool,
    }

    impl Default for OverlayWindow {
        fn default() -> Self {
            Self {
                hwnd: 0,
                class_registered: false,
            }
        }
    }

    impl OverlayWindow {
        fn ensure_created(&mut self) -> bool {
            if self.hwnd != 0 {
                return true;
            }
            unsafe {
                let hinst = GetModuleHandleW(null());
                let cls_name = to_wide("TochkaCrosshairOverlayClass");
                if !self.class_registered {
                    let wc = WNDCLASSEXW {
                        cb_size: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        style: 0,
                        lpfn_wnd_proc: wnd_proc,
                        cb_cls_extra: 0,
                        cb_wnd_extra: 0,
                        h_instance: hinst,
                        h_icon: 0,
                        h_cursor: 0,
                        hbr_background: 0,
                        lpsz_menu_name: null(),
                        lpsz_class_name: cls_name.as_ptr(),
                        h_icon_sm: 0,
                    };
                    let _ = RegisterClassExW(&wc);
                    self.class_registered = true;
                }
                let title = to_wide("TochkaProduct Crosshair");
                let hwnd = CreateWindowExW(
                    WS_EX_LAYERED
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOPMOST
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE,
                    cls_name.as_ptr(),
                    title.as_ptr(),
                    WS_POPUP,
                    0,
                    0,
                    128,
                    128,
                    0,
                    0,
                    hinst,
                    null_mut(),
                );
                if hwnd == 0 {
                    return false;
                }
                self.hwnd = hwnd;
                true
            }
        }

        pub fn hide(&self) {
            if self.hwnd != 0 {
                unsafe {
                    ShowWindow(self.hwnd, SW_HIDE);
                }
            }
        }

        pub fn update(&mut self, cfg: &CrosshairConfig, custom_img: Option<&Image>) {
            if !cfg.enabled {
                self.hide();
                return;
            }
            if !self.ensure_created() {
                return;
            }

            let params = &cfg.params;
            let raw_dim = if params.style == CrosshairStyle::CustomImage {
                params.image_size + 24.0
            } else {
                let reach = (params.length + params.gap + params.thickness + params.outline_width)
                    .max(params.circle_radius + params.thickness + params.outline_width)
                    .max(params.dot_size + params.outline_width);
                reach * 2.0 + 32.0
            };
            let mut win_sz = (raw_dim.ceil() as i32).clamp(128, 512);
            if win_sz % 2 != 0 {
                win_sz += 1;
            }

            let (sw, sh) = primary_screen_size();
            let dst_x = sw / 2 - win_sz / 2 + params.offset_x;
            let dst_y = sh / 2 - win_sz / 2 + params.offset_y;

            unsafe {
                let screen_dc = GetDC(0);
                if screen_dc == 0 {
                    return;
                }
                let mem_dc = CreateCompatibleDC(screen_dc);
                if mem_dc == 0 {
                    ReleaseDC(0, screen_dc);
                    return;
                }
                let bmi = BITMAPINFO {
                    bmi_header: BITMAPINFOHEADER {
                        bi_size: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        bi_width: win_sz,
                        bi_height: -win_sz, // top-down DIB
                        bi_planes: 1,
                        bi_bit_count: 32,
                        bi_compression: BI_RGB,
                        bi_size_image: 0,
                        bi_x_pels_per_meter: 0,
                        bi_y_pels_per_meter: 0,
                        bi_clr_used: 0,
                        bi_clr_important: 0,
                    },
                    bmi_colors: [0],
                };
                let mut bits: *mut c_void = null_mut();
                let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, 0, 0);
                if dib != 0 && !bits.is_null() {
                    let old_obj = SelectObject(mem_dc, dib);
                    let byte_len = (win_sz as usize) * (win_sz as usize) * 4;
                    let slice = std::slice::from_raw_parts_mut(bits as *mut u8, byte_len);
                    slice.fill(0);

                    let info = ImageInfo::new(
                        (win_sz, win_sz),
                        ColorType::BGRA8888,
                        AlphaType::Premul,
                        None,
                    );
                    if let Some(mut surf) =
                        surfaces::wrap_pixels(&info, slice, win_sz as usize * 4, None)
                    {
                        let c = surf.canvas();
                        c.clear(Color::TRANSPARENT);
                        let center = win_sz as f32 * 0.5;
                        draw_crosshair(c, params, center, center, custom_img);
                    }

                    let pt_dst = POINT { x: dst_x, y: dst_y };
                    let sz = SIZE {
                        cx: win_sz,
                        cy: win_sz,
                    };
                    let pt_src = POINT { x: 0, y: 0 };
                    let blend = BLENDFUNCTION {
                        blend_op: AC_SRC_OVER,
                        blend_flags: 0,
                        source_constant_alpha: 255,
                        alpha_format: AC_SRC_ALPHA,
                    };
                    UpdateLayeredWindow(
                        self.hwnd,
                        screen_dc,
                        &pt_dst,
                        &sz,
                        mem_dc,
                        &pt_src,
                        0,
                        &blend,
                        ULW_ALPHA,
                    );
                    SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        dst_x,
                        dst_y,
                        win_sz,
                        win_sz,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSENDCHANGING,
                    );
                    SelectObject(mem_dc, old_obj);
                }
                if dib != 0 {
                    DeleteObject(dib);
                }
                DeleteDC(mem_dc);
                ReleaseDC(0, screen_dc);
            }
        }
    }

    impl Drop for OverlayWindow {
        fn drop(&mut self) {
            if self.hwnd != 0 {
                unsafe {
                    DestroyWindow(self.hwnd);
                }
                self.hwnd = 0;
            }
        }
    }
}

#[cfg(not(windows))]
mod win32 {
    use super::*;
    pub fn primary_screen_size() -> (i32, i32) {
        (1920, 1080)
    }
    pub fn pick_image_file() -> Option<String> {
        None
    }
    #[derive(Default)]
    pub struct OverlayWindow;
    impl OverlayWindow {
        pub fn hide(&self) {}
        pub fn update(&mut self, _cfg: &CrosshairConfig, _custom_img: Option<&Image>) {}
    }
}

pub use win32::{pick_image_file, primary_screen_size, OverlayWindow};
