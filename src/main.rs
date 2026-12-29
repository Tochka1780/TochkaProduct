#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn MessageBeep(u_type: u32) -> i32;
}

fn play_beep() {
    #[cfg(windows)]
    unsafe {
        MessageBeep(0x00000040);
    }
}

const SEEN_MAX_LEN: usize = 50_000;
const PAGE_SIZE: usize = 40;

// Fixed column widths so table header and rows align pixel-for-pixel.
const COL_NAME_MIN_W: f32 = 180.0;
const COL_AMOUNT_W: f32 = 48.0;
const COL_PRICE_W: f32 = 90.0;
const COL_UNIT_W: f32 = 96.0;
const COL_TARGET_W: f32 = 88.0;
const COL_PROFIT_W: f32 = 96.0;
const COL_LIQ_W: f32 = 80.0;
const COL_UNITS_DAY_W: f32 = 64.0;
const COL_UPDATED_W: f32 = 80.0;
const COL_GAP: f32 = 8.0;
const TABLE_PAD_X: f32 = 12.0;
const TABLE_STAR_SLOT_W: f32 = 24.0;

mod icons {
    use eframe::egui;

    pub const BRAND_MARK: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/tochka-mark.svg");
    pub const ARROW_UP: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/arrow-up.svg");
    pub const ARROW_DOWN: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/arrow-down.svg");
    pub const ARROW_LEFT: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/arrow-left.svg");
    pub const CHEVRON_UP: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/chevron-up.svg");
    pub const CHEVRON_LEFT: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/chevron-left.svg");
    pub const CHEVRON_RIGHT: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/chevron-right.svg");
    pub const CHEVRONS_LEFT: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/chevrons-left.svg");
    pub const CHEVRONS_RIGHT: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/chevrons-right.svg");
    pub const STAR: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/star.svg");
    pub const STAR_FILLED: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/star-filled.svg");
    pub const VOLUME_ON: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/volume-2.svg");
    pub const VOLUME_OFF: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/volume-x.svg");
    pub const PLAY: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/play.svg");
    pub const STOP: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/square.svg");
    pub const COPY: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/copy.svg");
    pub const REFRESH: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/rotate-ccw.svg");
    pub const SEARCH: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/search.svg");
    pub const SLIDERS: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/sliders-horizontal.svg");
    pub const PIN: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/pin.svg");
    pub const EXTERNAL_LINK: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/external-link.svg");
    pub const CLOSE: egui::ImageSource<'static> =
        egui::include_image!("../assets/icons/x.svg");
}

mod palette {
    use eframe::egui::Color32;

    // Neutral warm-graphite ramp grounded in the TochkaProduct mark (#1F1F1D, #D97757, #ECEAE4).
    pub const BG_DEEP: Color32 = Color32::from_rgb(18, 18, 17);
    pub const BG_CANVAS: Color32 = Color32::from_rgb(21, 21, 20);
    pub const BG_INNER: Color32 = Color32::from_rgb(24, 24, 23);
    pub const BG_CARD: Color32 = Color32::from_rgb(28, 28, 27);
    pub const BG_ROW_ALT: Color32 = Color32::from_rgb(26, 26, 25);
    pub const BG_RAISED: Color32 = Color32::from_rgb(37, 37, 35);
    pub const BG_HOVER: Color32 = Color32::from_rgb(45, 45, 42);
    pub const BG_SELECTED: Color32 = Color32::from_rgb(41, 35, 32);

    // Hairlines at ~8% and ~14% of primary text (premultiplied for const fn in ecolor 0.29).
    pub const HAIRLINE: Color32 = Color32::from_rgba_premultiplied(19, 18, 18, 20);
    pub const HAIRLINE_STRONG: Color32 = Color32::from_rgba_premultiplied(33, 33, 32, 36);
    pub const HIGHLIGHT_TOP: Color32 = Color32::from_rgba_premultiplied(22, 22, 22, 22);

    // Brand accent (terracotta from aigex-mark.svg).
    pub const ACCENT: Color32 = Color32::from_rgb(217, 119, 87);
    pub const ACCENT_BG: Color32 = Color32::from_rgb(48, 34, 28);
    pub const ACCENT_BORDER: Color32 = Color32::from_rgba_premultiplied(111, 61, 44, 130);
    pub const TEXT_ON_ACCENT: Color32 = Color32::from_rgb(21, 21, 20);

    // Semantic states (toned for dark graphite).
    pub const POSITIVE: Color32 = Color32::from_rgb(111, 207, 151);

    pub const NEGATIVE: Color32 = Color32::from_rgb(224, 111, 108);
    pub const NEGATIVE_BG: Color32 = Color32::from_rgb(52, 27, 27);
    pub const NEGATIVE_BORDER: Color32 = Color32::from_rgba_premultiplied(112, 56, 54, 128);
    pub const NEGATIVE_TEXT: Color32 = Color32::from_rgb(240, 163, 160);

    pub const FAV_GOLD: Color32 = Color32::from_rgb(224, 178, 92);
    pub const FAV_BG: Color32 = Color32::from_rgb(44, 37, 22);
    pub const FAV_BORDER: Color32 = Color32::from_rgba_premultiplied(105, 84, 43, 120);

    // Three text roles (all >= 4.5:1 against BG_CARD and BG_RAISED).
    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(236, 234, 228);
    pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(171, 167, 158);
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(144, 140, 131);
}

fn default_mode() -> String {
    "aigex".into()
}

fn default_region() -> String {
    "ru".into()
}

fn default_poll_interval() -> u64 {
    5
}

fn default_toast_duration() -> u64 {
    8
}

fn default_true() -> bool {
    true
}

fn default_amount() -> i32 {
    1
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Filters {
    #[serde(default)]
    min_profit: Option<i64>,
    #[serde(default)]
    min_buyout: Option<i64>,
    #[serde(default)]
    max_buyout: Option<i64>,
    #[serde(default)]
    min_liquidity: Option<i32>,
    #[serde(default)]
    max_liquidity: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Config {
    #[serde(default = "default_mode")]
    mode: String,
    #[serde(default = "default_region")]
    region: String,
    #[serde(default)]
    client_id: String,
    /// Accepted on deserialization for backward compatibility, never written back to disk.
    #[serde(default, skip_serializing)]
    client_secret: String,
    #[serde(default)]
    exbo_token: String,
    #[serde(default)]
    watch_items: Vec<String>,
    #[serde(default)]
    custom_api_url: String,
    #[serde(default = "default_poll_interval")]
    poll_interval_sec: u64,
    #[serde(default)]
    filters: Filters,
    #[serde(default = "default_true")]
    sound_enabled: bool,
    #[serde(default = "default_toast_duration")]
    toast_duration_sec: u64,
    #[serde(default)]
    blocked_items: Vec<String>,
    #[serde(default)]
    blocked_fingerprints: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: default_mode(),
            region: default_region(),
            client_id: String::new(),
            client_secret: String::new(),
            exbo_token: String::new(),
            watch_items: Vec::new(),
            custom_api_url: String::new(),
            poll_interval_sec: default_poll_interval(),
            filters: Filters {
                min_profit: None,
                min_buyout: None,
                max_buyout: None,
                min_liquidity: None,
                max_liquidity: None,
            },
            sound_enabled: true,
            toast_duration_sec: default_toast_duration(),
            blocked_items: Vec::new(),
            blocked_fingerprints: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Lot {
    item_id: String,
    #[serde(default)]
    item_name: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    kind: String,
    buyout_price: i64,
    #[serde(default)]
    unit_price: Option<f64>,
    #[serde(default)]
    median_price: Option<f64>,
    #[serde(default)]
    profit: i64,
    #[serde(default)]
    profit_pct: Option<f64>,
    #[serde(default)]
    target_sell_price: Option<i64>,
    #[serde(default)]
    net_revenue: Option<i64>,
    #[serde(default)]
    liquidity: i32,
    #[serde(default)]
    sold_per_day: Option<f64>,
    #[serde(default)]
    units_per_day: Option<i32>,
    #[serde(default)]
    units_sold_per_day: Option<f64>,
    #[serde(default)]
    quality: Option<i32>,
    #[serde(default)]
    quality_label: Option<String>,
    #[serde(default)]
    upgrade_level: Option<i32>,
    #[serde(default = "default_amount")]
    amount: i32,
    #[serde(default)]
    fingerprint: String,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    updated_iso: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ExboLotsResponse {
    #[serde(default)]
    lots: Vec<ExboLot>,
}

#[derive(Debug, Default, Deserialize)]
struct ExboLotAdditional {
    #[serde(default)]
    qlt: Option<i32>,
    #[serde(default)]
    ptn: Option<i32>,
}

#[derive(Debug, Deserialize)]
struct ExboLot {
    #[serde(rename = "buyoutPrice", default)]
    buyout_price: i64,
    #[serde(default = "default_amount")]
    amount: i32,
    #[serde(rename = "startTime", default)]
    start_time: String,
    #[serde(default)]
    additional: Option<ExboLotAdditional>,
}

#[derive(Debug, Deserialize)]
struct ExboHistoryResponse {
    #[serde(default)]
    prices: Vec<ExboHistoryEntry>,
}

#[derive(Debug, Deserialize)]
struct ExboHistoryEntry {
    #[serde(default)]
    price: i64,
    #[serde(default = "default_amount")]
    amount: i32,
    #[serde(default)]
    additional: Option<ExboLotAdditional>,
}

#[derive(Debug, Deserialize)]
struct AigexItemOut {
    #[serde(default)]
    item_id: String,
    #[serde(default)]
    name_ru: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    sold_per_day: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct AigexItemListResponse {
    #[serde(default)]
    total: i32,
    #[serde(default)]
    page_size: i32,
    #[serde(default)]
    pages: i32,
    #[serde(default)]
    items: Vec<AigexItemOut>,
}

#[derive(Debug, Deserialize)]
struct AigexLotOut {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    item_id: String,
    #[serde(default)]
    name_ru: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    kind: String,
    #[serde(default = "default_amount")]
    amount: i32,
    #[serde(default)]
    buyout_price: f64,
    #[serde(default)]
    buy_price: Option<f64>,
    #[serde(default)]
    target_sell_price: Option<f64>,
    #[serde(default)]
    net_revenue: Option<f64>,
    #[serde(default)]
    profit: Option<f64>,
    #[serde(default)]
    profit_pct: Option<f64>,
    #[serde(default)]
    median_price: Option<f64>,
    #[serde(default)]
    liquidity: f64,
    #[serde(default)]
    sold_per_day: Option<f64>,
    #[serde(default)]
    units_sold_per_day: Option<f64>,
    #[serde(default)]
    quality: Option<i32>,
    #[serde(default)]
    quality_label: Option<String>,
    #[serde(default)]
    upgrade_level: Option<i32>,
    #[serde(default)]
    fetched_at: String,
    #[serde(default)]
    last_lots_at: String,
}

#[derive(Debug, Deserialize)]
struct AigexLotListResponse {
    #[serde(default)]
    total: i32,
    #[serde(default)]
    page_size: i32,
    #[serde(default)]
    pages: i32,
    #[serde(default)]
    items: Vec<AigexLotOut>,
}

#[derive(Debug, Clone, Deserialize)]
struct AigexCategoryItem {
    #[serde(default)]
    path: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    has_quality: bool,
    #[serde(default)]
    has_upgrade: bool,
    #[allow(dead_code)]
    #[serde(default)]
    has_stacks: bool,
    #[serde(default)]
    children: Vec<AigexCategoryItem>,
}

#[derive(Debug, Deserialize)]
struct AigexCategoryResponse {
    #[serde(default)]
    items: Vec<AigexCategoryItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QualityFilter {
    All,
    NullOnly,
    Exact(i32),
    Min(i32),
}

impl QualityFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "Все",
            Self::NullOnly => "Без качества",
            Self::Exact(0) => "Обычное",
            Self::Exact(1) => "Необычное",
            Self::Exact(2) => "Особое",
            Self::Exact(3) => "Редкое",
            Self::Exact(4) => "Исключительное",
            Self::Exact(5) => "Легендарное",
            Self::Exact(_) => "Качество",
            Self::Min(3) => "≥ Редкое",
            Self::Min(_) => "От качества",
        }
    }

    fn matches(self, actual: Option<i32>) -> bool {
        match self {
            Self::All => true,
            Self::NullOnly => actual.is_none() || actual == Some(-1),
            Self::Exact(q) => actual == Some(q),
            Self::Min(min_q) => actual.map(|q| q >= min_q).unwrap_or(false),
        }
    }

    fn options() -> &'static [Self] {
        &[
            Self::All,
            Self::NullOnly,
            Self::Exact(0),
            Self::Exact(1),
            Self::Exact(2),
            Self::Exact(3),
            Self::Exact(4),
            Self::Exact(5),
            Self::Min(3),
        ]
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
struct AigexServerQuery {
    kind: Option<String>,
    q: Option<String>,
    qualities: Vec<i32>,
    include_null_quality: bool,
    upgrade_levels: Vec<i32>,
    min_profit: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct ExboTokenResponse {
    access_token: String,
}

struct Toast {
    lot: Lot,
    expires_at: Instant,
}

enum PollMsg {
    NewLot(Lot),
    Status(String),
    ScanProgress { text: String, scanned: usize },
    CatalogLoaded(Vec<(String, String)>, HashMap<String, (String, String)>),
    CategoriesLoaded(Vec<AigexCategoryItem>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavTab {
    Lots,
    Emission,
    Clans,
    Profile,
    Buyout,
    Evaluation,
    Accounting,
    Tools,
}

impl NavTab {
    fn label(self) -> &'static str {
        match self {
            Self::Lots => "Лоты",
            Self::Emission => "Выбросы",
            Self::Clans => "Кланы",
            Self::Profile => "Игрок",
            Self::Buyout => "Скупка",
            Self::Evaluation => "Оценка",
            Self::Accounting => "Учёт",
            Self::Tools => "Инструменты",
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
struct ExboEmissionResponse {
    #[serde(rename = "currentStart", default)]
    current_start: Option<String>,
    #[serde(rename = "previousStart", default)]
    previous_start: Option<String>,
    #[serde(rename = "previousEnd", default)]
    previous_end: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct ExboClanItem {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    tag: String,
    #[serde(default)]
    level: Option<i32>,
    #[serde(rename = "memberCount", default)]
    member_count: Option<i32>,
    #[serde(default)]
    leader: Option<String>,
    #[serde(default)]
    alliance: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct ExboClansResponse {
    #[serde(rename = "totalClans", default)]
    total_clans: Option<i64>,
    #[serde(default)]
    data: Vec<ExboClanItem>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct ExboClanInfo {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    tag: String,
    #[serde(default)]
    level: Option<i32>,
    #[serde(rename = "levelPoints", default)]
    level_points: Option<i64>,
    #[serde(rename = "registrationTime", default)]
    registration_time: Option<String>,
    #[serde(default)]
    alliance: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    leader: Option<String>,
    #[serde(rename = "memberCount", default)]
    member_count: Option<i32>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct ExboPlayerStat {
    #[serde(default)]
    id: String,
    #[serde(default)]
    r#type: String,
    #[serde(default)]
    value: serde_json::Value,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct ExboPlayerProfile {
    #[serde(default)]
    username: String,
    #[serde(default)]
    uuid: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    alliance: Option<String>,
    #[serde(rename = "lastLogin", default)]
    last_login: Option<String>,
    #[serde(rename = "displayedAchievements", default)]
    displayed_achievements: Vec<String>,
    #[serde(default)]
    clan: Option<ExboPlayerClanRef>,
    #[serde(default)]
    stats: Vec<ExboPlayerStat>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct ExboPlayerClanRef {
    #[serde(default)]
    info: Option<ExboClanItem>,
    #[serde(default)]
    member: Option<ExboPlayerClanMember>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct ExboPlayerClanMember {
    #[serde(default)]
    name: String,
    #[serde(default)]
    rank: String,
    #[serde(rename = "joinTime", default)]
    join_time: Option<String>,
}

enum ExboExtraMsg {
    Emission(Result<ExboEmissionResponse, String>),
    Clans(Result<ExboClansResponse, String>),
    ClanInfo(Result<ExboClanInfo, String>),
    PlayerProfile(Result<ExboPlayerProfile, String>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AccountingEntry {
    id: u64,
    date: String,
    time: String,
    item_name: String,
    #[serde(default)]
    comment: String,
    #[serde(default = "default_acc_qty")]
    qty: String,
    #[serde(default)]
    buy_total: String,
    #[serde(default)]
    sell_total: String,
    #[serde(default = "default_true")]
    fee_5pct: bool,
    #[serde(default)]
    favorite: bool,
    #[serde(default)]
    closed: bool,
}

fn default_acc_qty() -> String {
    "1".into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AccountingFilter {
    Open,
    Closed,
    All,
    Favorites,
}

fn accounting_path() -> PathBuf {
    config_path().with_file_name("accounting.json")
}

fn load_accounting() -> Vec<AccountingEntry> {
    let path = accounting_path();
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    match serde_json::from_str::<Vec<AccountingEntry>>(&text) {
        Ok(entries) => entries,
        Err(_) => {
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let backup = path.with_file_name(format!("accounting.broken-{ts}.json"));
            let _ = fs::copy(&path, &backup);
            Vec::new()
        }
    }
}

fn atomic_write(path: &std::path::Path, content: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, content)?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path)
}

fn save_accounting(entries: &[AccountingEntry]) {
    let path = accounting_path();
    if let Ok(json) = serde_json::to_string_pretty(entries) {
        let _ = atomic_write(&path, json.as_bytes());
    }
}

fn current_msk_date_time() -> (String, String) {
    let now_utc = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let ts = now_utc + 3 * 3600;
    let days = ts.div_euclid(86400);
    let secs_of_day = ts.rem_euclid(86400);
    let hh = secs_of_day / 3600;
    let mm = (secs_of_day % 3600) / 60;
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (
        format!("{year:04}-{m:02}-{d:02}"),
        format!("{hh:02}:{mm:02}"),
    )
}

fn format_date_group_ru(ymd: &str) -> String {
    let s = ymd.trim();
    if let Some(prefix) = s.get(0..10) {
        let b = prefix.as_bytes();
        if b[4] == b'-' && b[7] == b'-' {
            if let (Ok(y), Ok(m), Ok(d)) = (
                prefix.get(0..4).unwrap_or("").parse::<i64>(),
                prefix.get(5..7).unwrap_or("").parse::<i64>(),
                prefix.get(8..10).unwrap_or("").parse::<i64>(),
            ) {
                if (1..=12).contains(&m) && (1..=31).contains(&d) {
                    let month_name = match m {
                        1 => "Января",
                        2 => "Февраля",
                        3 => "Марта",
                        4 => "Апреля",
                        5 => "Мая",
                        6 => "Июня",
                        7 => "Июля",
                        8 => "Августа",
                        9 => "Сентября",
                        10 => "Октября",
                        11 => "Ноября",
                        12 => "Декабря",
                        _ => "",
                    };
                    let days = days_from_civil(y, m, d);
                    let wday = (days + 4).rem_euclid(7); // 0=Sun..6=Sat
                    let wday_name = match wday {
                        0 => "Вс",
                        1 => "Пн",
                        2 => "Вт",
                        3 => "Ср",
                        4 => "Чт",
                        5 => "Пт",
                        6 => "Сб",
                        _ => "",
                    };
                    return format!("{wday_name}, {d} {month_name}");
                }
            }
        }
    }
    s.to_string()
}

fn parse_money_input(s: &str) -> Option<i64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    let no_spaces: String = trimmed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{a0}')
        .collect();
    if no_spaces.is_empty() || no_spaces == "-" {
        return None;
    }
    // Keep only digits, a single optional leading '-', and decimal separator
    let normalized = no_spaces.replace(',', ".");
    if let Ok(i) = normalized.parse::<i64>() {
        return Some(i);
    }
    if let Ok(f) = normalized.parse::<f64>() {
        if f.is_finite() && f >= (i64::MIN / 2) as f64 && f <= (i64::MAX / 2) as f64 {
            return Some(f.round() as i64);
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChartPeriod {
    H24,
    D7,
    D30,
    D90,
}

impl ChartPeriod {
    fn label(self) -> &'static str {
        match self {
            Self::H24 => "24ч",
            Self::D7 => "7д",
            Self::D30 => "30д",
            Self::D90 => "90д",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::H24 => "Оценка цены · 24ч · по часам",
            Self::D7 => "Оценка цены · 7д · по дням",
            Self::D30 => "Оценка цены · 30д · по дням",
            Self::D90 => "Оценка цены · 90д · по дням",
        }
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn build_http_agent(timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .max_idle_connections(512)
        .max_idle_connections_per_host(512)
        .timeout(Duration::from_secs(timeout_secs))
        .build()
}

fn lot_fingerprint(lot: &Lot) -> String {
    if !lot.fingerprint.is_empty() {
        lot.fingerprint.clone()
    } else {
        format!("{}:{}:{}", lot.item_id, lot.buyout_price, lot.amount)
    }
}

fn extract_hms_or_default(iso: &str) -> String {
    if let Some(t_pos) = iso.find('T') {
        if let Some(hms) = iso.get(t_pos + 1..t_pos + 9) {
            let b = hms.as_bytes();
            if b[0].is_ascii_digit()
                && b[1].is_ascii_digit()
                && b[2] == b':'
                && b[3].is_ascii_digit()
                && b[4].is_ascii_digit()
                && b[5] == b':'
                && b[6].is_ascii_digit()
                && b[7].is_ascii_digit()
            {
                return hms.to_string();
            }
        }
    }
    format_utc_hms()
}

fn format_utc_hms() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let day_secs = secs % 86_400;
    let h = day_secs / 3600;
    let m = (day_secs % 3600) / 60;
    let s = day_secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + i64::from(m <= 2);
    (y, m as u32, d as u32)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn format_utc_iso(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let day_secs = unix_secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    let hh = day_secs / 3600;
    let mm = (day_secs % 3600) / 60;
    let ss = day_secs % 60;
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

/// Parses an ISO-8601 timestamp (e.g. `2026-12-14T15:56:15.313421Z`, `+03:00`, `+0300`, `+03`) into UTC Unix seconds.
fn parse_iso_unix_secs(iso: &str) -> Option<i64> {
    let s = iso.trim();
    let head = s.get(0..19)?;
    let b = head.as_bytes();
    if b[4] != b'-'
        || b[7] != b'-'
        || (b[10] != b'T' && b[10] != b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let y: i64 = head.get(0..4)?.parse().ok()?;
    let mo: i64 = head.get(5..7)?.parse().ok()?;
    let d: i64 = head.get(8..10)?.parse().ok()?;
    let hh: i64 = head.get(11..13)?.parse().ok()?;
    let mm: i64 = head.get(14..16)?.parse().ok()?;
    let ss: i64 = head.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 59 {
        return None;
    }

    let mut tz_offset_secs: i64 = 0;
    if let Some(tail) = s.get(19..) {
        if let Some(pos) = tail.find(['+', '-']) {
            let sign = if tail.as_bytes()[pos] == b'-' { -1 } else { 1 };
            if let Some(off) = tail.get(pos + 1..) {
                if let (Some(oh_s), Some(om_s)) = (off.get(0..2), off.get(3..5)) {
                    if off.as_bytes().get(2) == Some(&b':') {
                        if let (Ok(oh), Ok(om)) = (oh_s.parse::<i64>(), om_s.parse::<i64>()) {
                            if oh <= 23 && om <= 59 {
                                tz_offset_secs = sign * (oh * 3600 + om * 60);
                            }
                        }
                    } else if let (Some(oh_s), Some(om_s)) = (off.get(0..2), off.get(2..4)) {
                        if let (Ok(oh), Ok(om)) = (oh_s.parse::<i64>(), om_s.parse::<i64>()) {
                            if oh <= 23 && om <= 59 {
                                tz_offset_secs = sign * (oh * 3600 + om * 60);
                            }
                        }
                    }
                } else if let Some(oh_s) = off.get(0..2) {
                    if let Ok(oh) = oh_s.parse::<i64>() {
                        if oh <= 23 {
                            tz_offset_secs = sign * (oh * 3600);
                        }
                    }
                }
            }
        }
    }

    let days = days_from_civil(y, mo, d);
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss - tz_offset_secs)
}

/// Port of `OverlayLotRow.FormatAge(DateTime? value)`.
fn format_age_from_unix(ts_unix: i64, now_unix: i64) -> String {
    let elapsed = (now_unix - ts_unix).max(0);
    if elapsed < 60 {
        format!("{elapsed}с назад")
    } else if elapsed < 3600 {
        format!("{}м назад", elapsed / 60)
    } else if elapsed < 86_400 {
        format!("{}ч назад", elapsed / 3600)
    } else {
        let (y, m, d) = civil_from_days(ts_unix.div_euclid(86_400));
        format!("{d:02}.{m:02}.{y:04}")
    }
}

fn format_age_from_iso(iso: Option<&str>, fallback: &str, now_unix: i64) -> String {
    if let Some(raw) = iso {
        if let Some(ts) = parse_iso_unix_secs(raw) {
            return format_age_from_unix(ts, now_unix);
        }
    }
    if fallback.trim().is_empty() {
        "—".into()
    } else {
        fallback.to_string()
    }
}

fn config_path() -> PathBuf {
    let local = PathBuf::from("config.json");
    if local.exists() {
        return local;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let beside_exe = dir.join("config.json");
            if beside_exe.exists() {
                return beside_exe;
            }
            if let Some(proj) = dir.parent().and_then(|p| p.parent()) {
                let in_proj = proj.join("config.json");
                if in_proj.exists() {
                    return in_proj;
                }
            }
            return beside_exe;
        }
    }
    local
}

/// Loads config. On a parse error the broken file is backed up and the error
/// is returned together with defaults so the caller can avoid overwriting it.
fn load_config() -> (Config, Option<String>) {
    let path = config_path();
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(_) => return (Config::default(), None),
    };
    match serde_json::from_str(&raw) {
        Ok(cfg) => (cfg, None),
        Err(e) => {
            let backup = path.with_extension("json.bak");
            let _ = fs::write(&backup, &raw);
            (
                Config::default(),
                Some(format!(
                    "config.json не прочитан ({e}). Бэкап: {}. Сохранение настроек отключено.",
                    backup.display()
                )),
            )
        }
    }
}

fn save_config(cfg: &Config) {
    if let Ok(mut value) = serde_json::to_value(cfg) {
        if !cfg.client_secret.trim().is_empty() {
            if let Some(map) = value.as_object_mut() {
                map.insert(
                    "client_secret".into(),
                    serde_json::Value::String(cfg.client_secret.clone()),
                );
            }
        }
        if let Ok(json) = serde_json::to_string_pretty(&value) {
            let _ = atomic_write(&config_path(), json.as_bytes());
        }
    }
}

fn total_pages_from(total: i32, page_size: i32, pages: i32) -> i32 {
    if pages > 0 {
        pages
    } else if total > 0 && page_size > 0 {
        let t = i64::from(total);
        let ps = i64::from(page_size);
        ((t + ps - 1) / ps).min(i64::from(i32::MAX)) as i32
    } else {
        1
    }
}

fn looks_like_auth_error(s: &str) -> bool {
    let lower = s.to_lowercase();
    lower.contains("401")
        || lower.contains("403")
        || lower.contains("unauthorized")
        || lower.contains("invalid_token")
        || lower.contains("invalid token")
}

fn passes_filters(lot: &Lot, f: &Filters) -> bool {
    if lot.buyout_price <= 0 {
        return false;
    }
    if let Some(min_p) = f.min_profit {
        if lot.profit < min_p {
            return false;
        }
    }
    if let Some(min_b) = f.min_buyout {
        if lot.buyout_price < min_b {
            return false;
        }
    }
    if let Some(max_b) = f.max_buyout {
        if lot.buyout_price > max_b {
            return false;
        }
    }
    if let Some(min_l) = f.min_liquidity {
        let liq = lot
            .sold_per_day
            .filter(|v| v.is_finite())
            .unwrap_or_else(|| f64::from(lot.liquidity));
        if liq < f64::from(min_l) {
            return false;
        }
    }
    if let Some(max_l) = f.max_liquidity {
        let liq = lot
            .sold_per_day
            .filter(|v| v.is_finite())
            .unwrap_or_else(|| f64::from(lot.liquidity));
        if liq > f64::from(max_l) {
            return false;
        }
    }
    true
}

fn url_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn kind_path_matches(actual: &str, selected_path: &str) -> bool {
    let a = actual.trim().to_lowercase();
    let s = selected_path.trim().to_lowercase();
    if s.is_empty() {
        return true;
    }
    a == s || a.starts_with(&format!("{s}/"))
}

fn passes_ui_filters(
    lot: &Lot,
    search: &str,
    category: &str,
    qty_filter: &str,
    filters: &Filters,
) -> bool {
    if !passes_filters(lot, filters) {
        return false;
    }
    let display_name = if lot.item_name.is_empty() {
        lot.item_id.as_str()
    } else {
        lot.item_name.as_str()
    };
    let kind_or_cat = if lot.kind.is_empty() {
        lot.category.as_str()
    } else {
        lot.kind.as_str()
    };
    if !category_matches(category, display_name, &lot.item_id, kind_or_cat) {
        return false;
    }
    let q = search.trim().to_lowercase();
    if !q.is_empty()
        && !display_name.to_lowercase().contains(&q)
        && !lot.item_id.to_lowercase().contains(&q)
    {
        return false;
    }
    match qty_filter.trim() {
        "1" => lot.amount >= 1,
        "10" => lot.amount >= 10,
        "50" => lot.amount >= 50,
        _ => true,
    }
}

fn passes_tree_and_attr_filters(
    lot: &Lot,
    selected_kind_path: Option<&str>,
    selected_category_label: &str,
    quality_filter: QualityFilter,
    upgrade_levels: &[i32],
) -> bool {
    if let Some(path) = selected_kind_path.map(str::trim).filter(|s| !s.is_empty()) {
        let has_kind = !lot.kind.trim().is_empty();
        let has_cat = !lot.category.trim().is_empty();
        if has_kind || has_cat {
            let matched = (has_kind && kind_path_matches(&lot.kind, path))
                || (has_cat && kind_path_matches(&lot.category, path));
            if !matched {
                return false;
            }
        } else {
            let display_name = if lot.item_name.is_empty() {
                lot.item_id.as_str()
            } else {
                lot.item_name.as_str()
            };
            if !category_matches(selected_category_label, display_name, &lot.item_id, "") {
                return false;
            }
        }
    }
    if !quality_filter.matches(lot.quality) {
        return false;
    }
    if !upgrade_levels.is_empty() {
        match lot.upgrade_level {
            Some(lvl) if upgrade_levels.contains(&lvl) => {}
            _ => return false,
        }
    }
    true
}

/// Bounded FIFO set of seen lot fingerprints to prevent unbounded memory growth.
struct SeenSet {
    max_len: usize,
    order: VecDeque<String>,
    set: HashSet<String>,
}

impl SeenSet {
    fn new(max_len: usize) -> Self {
        Self {
            max_len: max_len.max(1),
            order: VecDeque::new(),
            set: HashSet::new(),
        }
    }

    /// Inserts `key`. Returns `true` if it was not already present.
    fn insert(&mut self, key: String) -> bool {
        if self.set.contains(&key) {
            return false;
        }
        while self.order.len() >= self.max_len {
            if let Some(oldest) = self.order.pop_front() {
                self.set.remove(&oldest);
            }
        }
        self.set.insert(key.clone());
        self.order.push_back(key);
        true
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.set.len()
    }
}

fn fetch_demo_lots() -> Vec<Lot> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    // Derive the seed from the same 15s bucket as the fingerprint, otherwise
    // prices change every second and every poll produces "new" lots.
    let bucket = now / 15;
    let seed = (bucket % 97) as i64;
    let updated_at = format_utc_hms();
    let updated_iso = format_utc_iso(now);
    let samples = [
        (
            "y1q9",
            "Осколок",
            "artefact/thermal",
            4,
            "Исключительный",
            180_000 + seed * 200,
            245_000,
            85.4,
        ),
        (
            "4l9v",
            "Атом",
            "artefact/biochemical",
            3,
            "Редкий",
            420_000 + seed * 300,
            510_000,
            62.0,
        ),
        (
            "j3k2",
            "Бусы",
            "artefact/gravity",
            1,
            "Необычный",
            95_000 + seed * 100,
            145_000,
            91.2,
        ),
    ];
    samples
        .iter()
        .map(|(id, name, kind, q, q_label, buy, sell, liq)| {
            let settlement = auction_fee_settlement(Some(*sell as f64), None);
            let net_rev = settlement.map(|s| s.net_revenue).unwrap_or(*sell);
            let profit = net_rev.saturating_sub(*buy);
            let profit_pct = (*buy > 0).then(|| (profit as f64 / *buy as f64) * 100.0);
            Lot {
                item_id: (*id).into(),
                item_name: (*name).into(),
                category: (*kind).into(),
                kind: (*kind).into(),
                buyout_price: *buy,
                unit_price: Some(*buy as f64),
                median_price: Some(*sell as f64),
                profit,
                profit_pct,
                target_sell_price: Some(*sell),
                net_revenue: Some(net_rev),
                liquidity: f64_to_i32(*liq),
                sold_per_day: Some(*liq),
                units_per_day: Some(f64_to_i32(*liq * 3.0)),
                units_sold_per_day: Some(*liq * 3.0),
                quality: Some(*q),
                quality_label: Some((*q_label).into()),
                upgrade_level: None,
                amount: 1,
                fingerprint: format!("{id}:{buy}:{bucket}"),
                updated_at: updated_at.clone(),
                updated_iso: Some(updated_iso.clone()),
            }
        })
        .collect()
}

fn normalize_exbo_attr_key(additional: Option<&ExboLotAdditional>) -> (Option<i32>, Option<i32>) {
    let Some(a) = additional else {
        return (None, None);
    };
    let qlt = a.qlt.filter(|&v| v >= 0);
    // In EXBO API, +0 items either omit `ptn` or pass 0.
    let ptn = a.ptn.filter(|&v| v > 0);
    (qlt, ptn)
}

fn compute_trimmed_stats(mut unit_prices: Vec<i64>, total_amount: i32) -> (i64, i32) {
    if unit_prices.is_empty() {
        return (0, 0);
    }
    unit_prices.sort_unstable();
    let n = unit_prices.len();
    let raw_median = if n % 2 == 1 {
        unit_prices[n / 2]
    } else {
        let sum = i128::from(unit_prices[n / 2 - 1]) + i128::from(unit_prices[n / 2]);
        f64_to_i64(sum as f64 / 2.0)
    };
    // Отсекаем аномальные выбросы (ниже 30% и выше 300% от медианы).
    let low = i128::from(raw_median) * 3 / 10;
    let high = i128::from(raw_median) * 3;
    let filtered: Vec<i64> = unit_prices
        .into_iter()
        .filter(|&p| i128::from(p) >= low && i128::from(p) <= high)
        .collect();
    let market_unit_price = if filtered.is_empty() {
        raw_median
    } else {
        let sum: i128 = filtered.iter().map(|&p| i128::from(p)).sum();
        (sum / filtered.len() as i128) as i64
    };
    (market_unit_price, total_amount)
}

type ExboAttrKey = (Option<i32>, Option<i32>);
type ExboAttrStatsMap = HashMap<ExboAttrKey, (i64, i32)>;

fn fetch_exbo_history_stats(
    agent: &ureq::Agent,
    region: &str,
    item_id: &str,
    token: &str,
) -> Result<ExboAttrStatsMap, String> {
    let url = format!(
        "https://eapi.stalcraft.net/{}/auction/{}/history?limit=200&additional=true",
        url_encode_component(region),
        url_encode_component(item_id),
    );
    let mut last_err = String::new();
    let mut resp_opt: Option<ExboHistoryResponse> = None;
    for attempt in 1..=2 {
        match agent
            .get(&url)
            .set("Authorization", &format!("Bearer {token}"))
            .set("User-Agent", "TochkaProduct/0.1")
            .call()
        {
            Ok(r) => match r.into_json::<ExboHistoryResponse>() {
                Ok(parsed) => {
                    resp_opt = Some(parsed);
                    break;
                }
                Err(e) => last_err = e.to_string(),
            },
            Err(e) => {
                last_err = e.to_string();
                if last_err.contains("429") {
                    set_exbo_global_cooldown(Duration::from_secs(2));
                }
                if looks_like_auth_error(&last_err) || attempt == 2 {
                    break;
                }
                thread::sleep(Duration::from_millis(if last_err.contains("429") { 2000 } else { 500 }));
            }
        }
    }
    let resp = resp_opt.ok_or(last_err)?;

    let mut grouped: HashMap<ExboAttrKey, (Vec<i64>, i32)> = HashMap::new();
    for entry in resp.prices {
        if entry.price > 0 && entry.amount > 0 {
            let unit = f64_to_i64(entry.price as f64 / f64::from(entry.amount)).max(1);
            let attr_key = normalize_exbo_attr_key(entry.additional.as_ref());
            let bucket = grouped.entry(attr_key).or_insert_with(|| (Vec::new(), 0));
            bucket.0.push(unit);
            bucket.1 = bucket.1.saturating_add(entry.amount);
        }
    }
    let stats = grouped
        .into_iter()
        .map(|(attr_key, (prices, amt))| (attr_key, compute_trimmed_stats(prices, amt)))
        .collect();
    Ok(stats)
}

fn resolve_exbo_token(agent: &ureq::Agent, cfg: &Config) -> Result<String, String> {
    let direct = env_non_empty("EXBO_TOKEN").unwrap_or_else(|| cfg.exbo_token.trim().to_string());
    if !direct.is_empty() {
        return Ok(direct);
    }
    let cid = env_non_empty("EXBO_CLIENT_ID").unwrap_or_else(|| cfg.client_id.trim().to_string());
    let csec = env_non_empty("EXBO_CLIENT_SECRET")
        .unwrap_or_else(|| cfg.client_secret.trim().to_string());
    if cid.is_empty() || csec.is_empty() {
        return Err(
            "Укажите exbo_token или client_id + client_secret в config.json или через переменные окружения EXBO_TOKEN, EXBO_CLIENT_ID, EXBO_CLIENT_SECRET"
                .into(),
        );
    }
    let resp: ExboTokenResponse = agent
        .post("https://exbo.net/oauth/token")
        .set("User-Agent", "TochkaProduct/0.1")
        .send_form(&[
            ("client_id", cid.as_str()),
            ("client_secret", csec.as_str()),
            ("grant_type", "client_credentials"),
        ])
        .map_err(|e| format!("Ошибка OAuth EXBO: {e}"))?
        .into_json()
        .map_err(|e| format!("Ошибка ответа OAuth EXBO: {e}"))?;
    if resp.access_token.trim().is_empty() {
        return Err("OAuth EXBO вернул пустой access_token".into());
    }
    Ok(resp.access_token)
}

static EXBO_GLOBAL_COOLDOWN_UNTIL_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

fn exbo_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn set_exbo_global_cooldown(dur: Duration) {
    let target = exbo_now_ms().saturating_add(dur.as_millis() as u64);
    let _ = EXBO_GLOBAL_COOLDOWN_UNTIL_MS.try_update(
        Ordering::SeqCst,
        Ordering::SeqCst,
        |cur| if target > cur { Some(target) } else { None },
    );
}

fn exbo_global_cooldown_remaining() -> Option<Duration> {
    let until = EXBO_GLOBAL_COOLDOWN_UNTIL_MS.load(Ordering::Relaxed);
    let now = exbo_now_ms();
    if until > now {
        Some(Duration::from_millis(until - now))
    } else {
        None
    }
}

const DEFAULT_RAILWAY_URL: &str = "https://scanner-production-b45a9539.up.railway.app";

fn railway_base_url(cfg: &Config) -> Option<String> {
    if !cfg.mode.eq_ignore_ascii_case("railway") {
        return None;
    }
    let raw = cfg.custom_api_url.trim().trim_end_matches('/');
    let base = raw.strip_suffix("/api/lots").unwrap_or(raw).trim_end_matches('/');
    if base.is_empty() {
        Some(DEFAULT_RAILWAY_URL.to_string())
    } else {
        Some(base.to_string())
    }
}

fn build_railway_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .build()
}

#[derive(Debug, Deserialize)]
struct RailwayCatalogItem {
    #[serde(default)]
    item_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    category: String,
}

#[derive(Debug, Deserialize)]
struct RailwaySnapshotCatalog {
    #[serde(default)]
    catalog: Vec<RailwayCatalogItem>,
}

fn fetch_railway_catalog(
    agent: &ureq::Agent,
    base: &str,
) -> Result<(Vec<(String, String)>, HashMap<String, (String, String)>), String> {
    let url = format!("{base}/api/snapshot");
    let snap: RailwaySnapshotCatalog = agent
        .get(&url)
        .set("User-Agent", "TochkaProduct/0.1")
        .call()
        .map_err(|e| format!("Ошибка каталога (Railway): {e}"))?
        .into_json()
        .map_err(|e| format!("Ошибка разбора каталога (Railway): {e}"))?;
    let mut items = Vec::with_capacity(snap.catalog.len());
    let mut meta = HashMap::with_capacity(snap.catalog.len());
    for it in snap.catalog {
        if it.item_id.trim().is_empty() {
            continue;
        }
        let label = if it.name.trim().is_empty() {
            it.item_id.clone()
        } else {
            it.name.clone()
        };
        meta.insert(it.item_id.clone(), (it.category, it.kind));
        items.push((it.item_id, label));
    }
    Ok((items, meta))
}

fn fetch_exbo_emission(agent: &ureq::Agent, cfg: &Config) -> Result<ExboEmissionResponse, String> {
    if let Some(base) = railway_base_url(cfg) {
        let url = format!("{base}/api/emission");
        return build_railway_agent()
            .get(&url)
            .set("User-Agent", "TochkaProduct/0.1")
            .call()
            .map_err(|e| format!("Ошибка запроса выбросов (Railway): {e}"))?
            .into_json()
            .map_err(|e| format!("Ошибка разбора выбросов (Railway): {e}"));
    }
    let token = resolve_exbo_token(agent, cfg)?;
    let region = cfg.region.trim().to_ascii_lowercase();
    let url = format!(
        "https://eapi.stalcraft.net/{}/emission",
        url_encode_component(&region)
    );
    exbo_get_json_retry(agent, &url, &token, "Ошибка запроса выбросов")
}

fn exbo_get_json_retry<T: serde::de::DeserializeOwned>(
    agent: &ureq::Agent,
    url: &str,
    token: &str,
    err_prefix: &str,
) -> Result<T, String> {
    let mut last_err = String::new();
    for attempt in 1..=5 {
        match agent
            .get(url)
            .set("Authorization", &format!("Bearer {token}"))
            .set("User-Agent", "TochkaProduct/0.1")
            .call()
        {
            Ok(resp) => {
                return resp
                    .into_json::<T>()
                    .map_err(|e| format!("{err_prefix}: ошибка разбора JSON: {e}"));
            }
            Err(ureq::Error::Status(code, resp)) => {
                let retry_after_secs = resp
                    .header("retry-after")
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .map(|s| s.clamp(1, 15));
                let body = resp.into_string().unwrap_or_default();
                let short = body.chars().take(160).collect::<String>();
                if (code == 429 || code >= 500) && attempt < 5 {
                    let wait = retry_after_secs.unwrap_or_else(|| {
                        if code == 429 {
                            (attempt as u64) * 2
                        } else {
                            1
                        }
                    });
                    if code == 429 {
                        set_exbo_global_cooldown(Duration::from_secs(wait));
                    }
                    std::thread::sleep(Duration::from_secs(wait));
                    last_err = format!("{err_prefix}: HTTP {code} {short}");
                    continue;
                }
                return Err(format!("{err_prefix}: HTTP {code} {short}"));
            }
            Err(e) => {
                last_err = format!("{err_prefix}: {e}");
                if attempt < 3 {
                    std::thread::sleep(Duration::from_millis(800 * attempt as u64));
                } else {
                    break;
                }
            }
        }
    }
    Err(last_err)
}

fn fetch_exbo_clans_all(agent: &ureq::Agent, cfg: &Config) -> Result<ExboClansResponse, String> {
    if let Some(base) = railway_base_url(cfg) {
        let url = format!("{base}/api/clans");
        return build_railway_agent()
            .get(&url)
            .set("User-Agent", "TochkaProduct/0.1")
            .call()
            .map_err(|e| format!("Ошибка запроса кланов (Railway): {e}"))?
            .into_json()
            .map_err(|e| format!("Ошибка разбора кланов (Railway): {e}"));
    }
    let token = resolve_exbo_token(agent, cfg)?;
    let region = cfg.region.trim().to_ascii_lowercase();
    let region_enc = url_encode_component(&region);
    let page_limit = 100usize;

    let first_url = format!("https://eapi.stalcraft.net/{region_enc}/clans?limit={page_limit}&offset=0");
    let first_page: ExboClansResponse =
        exbo_get_json_retry(agent, &first_url, &token, "Ошибка запроса кланов (offset 0)")?;

    let total = first_page
        .total_clans
        .unwrap_or(first_page.data.len() as i64)
        .max(0) as usize;
    let first_len = first_page.data.len();

    if first_len == 0 || first_len >= total || first_len < page_limit {
        return Ok(ExboClansResponse {
            total_clans: first_page.total_clans.or(Some(first_len as i64)),
            data: first_page.data,
        });
    }

    let mut offsets: Vec<usize> = Vec::new();
    let mut off = first_len;
    while off < total {
        offsets.push(off);
        off += page_limit;
    }

    let workers = 2usize.min(offsets.len()).max(1);
    let queue = Arc::new(Mutex::new(offsets));
    let results: Arc<Mutex<Vec<(usize, Vec<ExboClanItem>)>>> = Arc::new(Mutex::new(Vec::new()));
    let first_err: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let queue = Arc::clone(&queue);
        let results = Arc::clone(&results);
        let first_err = Arc::clone(&first_err);
        let token = token.clone();
        let region_enc = region_enc.clone();
        handles.push(std::thread::spawn(move || {
            let worker_agent = build_http_agent(25);
            loop {
                if first_err.lock().ok().and_then(|g| g.clone()).is_some() {
                    break;
                }
                let next_offset = match queue.lock() {
                    Ok(mut q) => q.pop(),
                    Err(_) => None,
                };
                let Some(offset) = next_offset else {
                    break;
                };
                let url = format!(
                    "https://eapi.stalcraft.net/{region_enc}/clans?limit={page_limit}&offset={offset}"
                );
                let label = format!("Ошибка запроса кланов (offset {offset})");
                match exbo_get_json_retry::<ExboClansResponse>(&worker_agent, &url, &token, &label)
                {
                    Ok(page) => {
                        if let Ok(mut res) = results.lock() {
                            res.push((offset, page.data));
                        }
                    }
                    Err(e) => {
                        if let Ok(mut err) = first_err.lock() {
                            if err.is_none() {
                                *err = Some(e);
                            }
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(220));
            }
        }));
    }

    for h in handles {
        let _ = h.join();
    }

    let has_results = results.lock().map(|r| !r.is_empty()).unwrap_or(false);
    if !has_results {
        if let Some(err) = first_err.lock().ok().and_then(|mut g| g.take()) {
            return Err(err);
        }
    }

    let mut pages = match results.lock() {
        Ok(mut g) => std::mem::take(&mut *g),
        Err(_) => Vec::new(),
    };
    pages.sort_by_key(|(offset, _)| *offset);

    let mut all_clans = first_page.data;
    for (_, batch) in pages {
        all_clans.extend(batch);
    }

    Ok(ExboClansResponse {
        total_clans: first_page.total_clans.or(Some(all_clans.len() as i64)),
        data: all_clans,
    })
}

fn fetch_exbo_clan_info(
    agent: &ureq::Agent,
    cfg: &Config,
    clan_id: &str,
) -> Result<ExboClanInfo, String> {
    let token = resolve_exbo_token(agent, cfg)?;
    let region = cfg.region.trim().to_ascii_lowercase();
    let id = clan_id.trim();
    if id.is_empty() {
        return Err("Введите ID клана".into());
    }
    let url = format!(
        "https://eapi.stalcraft.net/{}/clan/{}/info",
        url_encode_component(&region),
        url_encode_component(id),
    );
    exbo_get_json_retry(agent, &url, &token, "Ошибка запроса клана")
}

fn fetch_exbo_player_profile(
    agent: &ureq::Agent,
    cfg: &Config,
    name: &str,
) -> Result<ExboPlayerProfile, String> {
    let token = resolve_exbo_token(agent, cfg)?;
    let region = cfg.region.trim().to_ascii_lowercase();
    let player = name.trim();
    if player.is_empty() {
        return Err("Введите никнейм игрока".into());
    }
    let url = format!(
        "https://eapi.stalcraft.net/{}/character/by-name/{}/profile",
        url_encode_component(&region),
        url_encode_component(player),
    );
    exbo_get_json_retry(agent, &url, &token, "Ошибка запроса профиля игрока")
}

fn short_uuid(uuid: &str) -> String {
    let s = uuid.trim();
    let count = s.chars().count();
    if count <= 16 {
        return s.to_string();
    }
    let prefix: String = s.chars().take(8).collect();
    let suffix: String = s.chars().skip(count.saturating_sub(5)).collect();
    format!("{prefix}…{suffix}")
}

fn format_iso_local(iso: &str) -> String {
    // Converts ISO-8601 (respecting TZ offset) -> MSK (UTC+3) "20.12.2026, 14:08"
    if let Some(ts) = parse_iso_unix_secs(iso) {
        return unix_to_msk_str(ts);
    }
    let s = iso.trim();
    if let Some(head) = s.get(0..16) {
        let b = head.as_bytes();
        if b[4] == b'-' && b[7] == b'-' && (b[10] == b'T' || b[10] == b' ') && b[13] == b':' {
            let yyyy = head.get(0..4).unwrap_or("");
            let mm = head.get(5..7).unwrap_or("");
            let dd = head.get(8..10).unwrap_or("");
            let hhmm = head.get(11..16).unwrap_or("");
            return format!("{dd}.{mm}.{yyyy}, {hhmm}");
        }
    }
    s.to_string()
}

fn unix_to_msk_str(ts_utc: i64) -> String {
    let ts = ts_utc + 3 * 3600; // MSK = UTC+3
    let days = ts.div_euclid(86400);
    let secs_of_day = ts.rem_euclid(86400);
    let hh = secs_of_day / 3600;
    let mm = (secs_of_day % 3600) / 60;
    let (year, m, d) = civil_from_days(days);
    format!("{d:02}.{m:02}.{year:04}, {hh:02}:{mm:02}")
}

fn parse_iso_unix(iso: &str) -> Option<i64> {
    parse_iso_unix_secs(iso)
}

fn format_duration_ru(secs: i64) -> String {
    let s = secs.max(0);
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let sec = s % 60;
    if h > 0 {
        format!("{h} ч. {m} мин.")
    } else if m > 0 {
        format!("{m} мин. {sec} сек.")
    } else {
        format!("{sec} сек.")
    }
}

fn format_stat_value(value: &serde_json::Value) -> String {
    let fmt_float = |f: f64| -> Option<String> {
        if !f.is_finite() {
            return None;
        }
        if f.abs() >= (i64::MAX / 2) as f64 {
            return Some(format!("{f:.2e}"));
        }
        if f.abs() >= 100.0 || f.fract().abs() < 0.005 {
            Some(format_num(f.round() as i64))
        } else {
            let rounded = format!("{f:.2}");
            let rounded = rounded.trim_end_matches('0').trim_end_matches('.');
            Some(rounded.replace('.', ","))
        }
    };
    match value {
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                format_num(i)
            } else if let Some(f) = n.as_f64().and_then(fmt_float) {
                f
            } else {
                n.to_string()
            }
        }
        serde_json::Value::String(s) => {
            let trimmed = s.trim();
            if parse_iso_unix_secs(trimmed).is_some() {
                return format_iso_local(trimmed);
            }
            if let Ok(i) = trimmed.parse::<i64>() {
                format_num(i)
            } else if let Ok(f) = trimmed.parse::<f64>() {
                fmt_float(f).unwrap_or_else(|| s.clone())
            } else {
                s.clone()
            }
        }
        other => other.to_string(),
    }
}

fn is_accent_stat(key: &str) -> bool {
    matches!(
        key,
        "won-bf" | "won-st" | "dam-dea-pla" | "kil" | "pla-kil" | "mut-kil" | "mut-alp-kil"
    )
}

fn stat_key_ru(key: &str) -> &str {
    match key {
        // Победа / сессии / арены / ивенты
        "won-bf" => "Победы в сессиях",
        "won-st" => "Победы (стычки)",
        "won-du" => "Победы в дуэлях",
        "won-fights-personal" => "Победы в личных боях",
        "won-fights-equal" => "Победы в равных боях",
        "fights-part" => "Участие в боях",
        "part-bf" => "Участие в сессиях",
        "lost-bf" => "Поражения в сессиях",
        "los-bf" => "Поражения в сессиях",
        "los-st" => "Поражения (стычки)",
        "deaths-bf" => "Смертей в сессиях",
        "kills-bf" => "Убийств в сессиях",
        "earned-on-arenas" => "Заработано на аренах",
        "gg-won" => "Победы в GG",
        "incident-part" => "Участие в инцидентах",
        "incident-win" => "Победы в инцидентах",
        "ravent-count" => "Участие в Равенте",
        "ravent-won" => "Победы в Равенте",
        "rudolf-streak" => "Серия (Рудольф)",
        "rudolf-won" => "Победы (Рудольф)",
        "rudolf-deaths" => "Смертей (Рудольф)",
        "rudolf-dmg" => "Урон (Рудольф)",

        // Операции (ops)
        "completed-ops" => "Выполнено операций",
        "focus-monkey-ops" => "Операции (focus)",
        "focus-max-key-ops" => "Макс. ключ (focus)",
        "focus-completed-ops" => "Завершено операций (focus)",
        "big-cleanup-completed-ops" => "Завершено (Большая зачистка)",
        "big-cleanup-max-key-ops" => "Макс. ключ (Большая зачистка)",
        "sea-alienation-completed-ops" => "Завершено (Отчуждение)",
        "sea-alienation-max-key-ops" => "Макс. ключ (Отчуждение)",
        "kills-ops" => "Убийств в операциях",
        "deaths-ops" => "Смертей в операциях",
        "scout-powerful-shot-damage-ops" => "Урон мощным выстрелом (ops)",
        "scout-powerful-shot-max-damage-ops" => "Макс. урон мощным выстр. (ops)",
        "support-healed-ops" => "Вылечено (поддержка, ops)",
        "support-grenades-used-ops" => "Гранат (поддержка, ops)",
        "tank-damage-delayed-ops" => "Отложенный урон (танк, ops)",
        "tank-ultimate-max-damage-ops" => "Макс. урон ульты (танк, ops)",

        // Преследования (pres)
        "pres-plr-spot" => "Засвечено игроков",
        "pres-deaths" => "Смертей (преследования)",
        "pres-wins" => "Победы (преследования)",
        "pres-revives" => "Поднятий (преследования)",
        "pres-sup-pts" => "Очки поддержки (пресл.)",
        "pres-captures" => "Захватов (преследования)",
        "pres-bat-plc" => "Поставлено батарей (пресл.)",
        "pres-recharged" => "Перезаряжено (пресл.)",
        "pres-ctrl-pts" => "Очки контроля (пресл.)",
        "pres-kills" => "Убийств (преследования)",
        "pres-cmbt-pts" => "Боевые очки (пресл.)",
        "pres-plays" => "Игр (преследования)",

        // Посылки (tpacks)
        "tpacks-distance" => "Дистанция с посылками",
        "tpacks-money-w" => "Заработано с посылок",
        "tpacks-money" => "Деньги с посылок",
        "tpacks-inter" => "Перехвачено посылок",
        "tpacks-delivered" => "Доставлено посылок",
        "tpacks-stolen" => "Украдено посылок",
        "tpacks-lost" => "Потеряно посылок",
        "tpacks-cnt" => "Всего посылок",

        // Урон и перестрелки
        "dam-dea-pla" => "Урон по игрокам",
        "dam-rec-pla" => "Получено урона от игроков",
        "dam-dea-all" => "Всего нанесено урона",
        "dam-rec-all" => "Всего получено урона",
        "dam-dea-mut" => "Урон по мутантам",
        "dam-rec-mut" => "Получено урона от мутантов",
        "dam-dea-npc" => "Урон по NPC",
        "dam-rec-npc" => "Получено урона от NPC",
        "dam-exp" => "Урон от взрывов",
        "dam-dea-exp" => "Урон от взрывов",
        "dam-rec-exp" => "Получено урона от взрывов",
        "sho-fir" => "Сделано выстрелов",
        "sho-hit" => "Попаданий",
        "sho-hea" => "Попаданий в голову",
        "sho-bod" => "Попаданий в тело",
        "sho-lim" => "Попаданий по конечностям",
        "gre-thr" => "Брошено гранат",
        "scr-thr" => "Брошено болтов",
        "hea-sho" => "Попаданий в голову",
        "hea-kil" => "Убийств в голову",
        "pla-kil" => "Убийств игроков",
        "npc-kil" => "Убийств NPC",
        "exp-kil" => "Убийств взрывом",
        "kni-kil" => "Убийств ножом",
        "kil" => "Убийств",
        "dea" => "Смертей",
        "ast" => "Помощей в убийстве",
        "ass" => "Помощей в убийстве",
        "rev" => "Поднято союзников",
        "max-kil-ser" => "Макс. серия убийств",
        "suicides" => "Самоубийств",

        // Аномалии и смерти от среды
        "ano-dea" => "Смертей в аномалиях",
        "cli-ano-dea" => "Смертей от аномалий",
        "cir-ano-dea" => "Смертей от карусели",
        "car-ano-dea" => "Смертей от карусели",
        "ele-ano-dea" => "Смертей от электры",
        "lig-ano-dea" => "Смертей от электры (молния)",
        "fir-ano-dea" => "Смертей от жарки",
        "gra-ano-dea" => "Смертей от воронки",
        "kis-ano-dea" => "Смертей от киселя",
        "ste-ano-dea" => "Смертей от пара",
        "tra-ano-dea" => "Смертей от трамплина",
        "fun-ano-dea" => "Смертей от воронки",
        "bio-ano-dea" => "Смертей от биозаражения",
        "rad-ano-dea" => "Смертей от радиации",
        "rad-dea" => "Смертей от радиации",
        "psi-ano-dea" => "Смертей от пси-излучения",
        "fal-dea" => "Смертей от падения",
        "bul-dea" => "Смертей от пуль",
        "ble-dea" => "Смертей от кровотечения",
        "ble-to-dea" => "Смертей от кровотечения",
        "col-dea" => "Смертей от холода",
        "exp-dea" => "Смертей от взрывов",
        "emi-dea" => "Смертей от выброса",

        // Мутанты
        "mut-kil" => "Убито мутантов",
        "mut-alp-kil" => "Убито альфа-мутантов",
        "mut-elp-kil" => "Убито слонов/тушканов",
        "mut-boar-kil" => "Убито кабанов",
        "mut-dog-kil" => "Убито собак",
        "mut-flesh-kil" => "Убито плотей",
        "mut-flsh-kil" => "Убито плотей",
        "mut-snork-kil" => "Убито снорков",
        "mut-krv-kil" => "Убито кровососов",
        "mut-bloodsucker-kil" => "Убито кровососов",
        "mut-pseudodog-kil" => "Убито псевдособак",
        "mut-psi-kil" => "Убито пси-мутантов",
        "mut-pse-kil" => "Убито псевдособак",
        "mut-chi-kil" => "Убито химер",
        "mut-chi-kill" => "Убито химер",
        "mut-chimera-kil" => "Убито химер",
        "mut-gig-kil" => "Убито псевдогигантов",
        "mut-giant-kil" => "Убито псевдогигантов",
        "mut-tush-kil" => "Убито тушканов",
        "mut-rat-kil" => "Убито крыс",

        // Убежище, крафт, снаряжение
        "hid-ktch-crft" => "Скрафчено (кухня убежища)",
        "hid-lab-crft" => "Скрафчено (лаборатория)",
        "hid-wrk-crft" => "Скрафчено (верстак)",
        "hid-enrg" => "Потрачено энергии (убежище)",
        "hid-plc" => "Поставлено объектов (убежище)",
        "hid-mat-mon" => "Материалы убежища (деньги)",
        "equ-upg" => "Улучшений снаряжения",
        "suc-equ-upg" => "Успешных улучшений",
        "wea-fix" => "Починок оружия",
        "arm-fix" => "Починок брони",
        "med-sup-use" => "Использовано медикаментов",
        "foo-eat" => "Съедено еды",

        // Экономика, лут, сигналы, аирдропы
        "air-drops-hckd" => "Взломано аирдропов",
        "air-drops-opn" => "Открыто аирдропов",
        "max-mon-amo" => "Макс. баланс денег",
        "mon-gai-dro" => "Заработано с дропов",
        "mon-gai-que" => "Заработано с квестов",
        "mon-gai-sel" => "Заработано с продажи",
        "mon-gai-tra" => "Заработано с торговли",
        "mon-spe" => "Потрачено денег",
        "tra" => "Обменов / сделок",
        "ite-sol-tra" => "Продано предметов (торг)",
        "ite-bou-tra" => "Куплено предметов (торг)",
        "mining-count" => "Добыто ресурсов",
        "scn-cnt" => "Сканирований (сигналов)",
        "sgn-fnd" => "Найдено сигналов",
        "sig-fou" => "Найдено сигналов",
        "art-fou" => "Найдено артефактов",
        "art-col" => "Собрано артефактов",

        // Достижения, квесты, социальное, время
        "ach-gai" => "Получено достижений",
        "ach-points" => "Очки достижений",
        "que-com" => "Выполнено квестов",
        "que-fin" => "Завершено квестов",
        "cha-mes-sen" => "Сообщений в чат",
        "unit-ent" => "Входов в отряд",
        "pre-pla-spot" => "Засвечено игроков",
        "reg-tim" => "Дата регистрации",
        "joined-guild" => "Вступил в клан",
        "pla-tim" => "Время в игре",
        "par-tim" => "Время в отряде",
        "play-time" => "Время в игре",

        // Передвижение
        "dis-wal" => "Пройдено пешком",
        "dis-run" => "Пробежано",
        "dis-on-foo" => "Пройдено пешком",
        "dis-air" => "Пролетел по воздуху",
        "dis-sne" => "Пройдено в приседе",
        "dis-cra" => "Прополз",
        "dis-all" => "Всего пройдено",
        _ => key,
    }
}

fn is_hidden_kind(path: &str) -> bool {
    path.trim().split('/').next() == Some("weapon_modules")
}

fn filter_hidden_categories(items: Vec<AigexCategoryItem>) -> Vec<AigexCategoryItem> {
    items
        .into_iter()
        .filter(|item| !is_hidden_kind(&item.path))
        .map(|mut item| {
            item.children = filter_hidden_categories(item.children);
            item
        })
        .collect()
}

fn find_category_by_path<'a>(
    nodes: &'a [AigexCategoryItem],
    path: &str,
) -> Option<&'a AigexCategoryItem> {
    for node in nodes {
        if node.path == path {
            return Some(node);
        }
        if let Some(found) = find_category_by_path(&node.children, path) {
            return Some(found);
        }
    }
    None
}

/// Port of `LotsBoardViewModel.UpdateAttributeVisibility`.
fn attribute_visibility_for_path(
    categories: &[AigexCategoryItem],
    active_path: Option<&str>,
) -> (bool, bool) {
    let Some(path) = active_path.map(str::trim).filter(|s| !s.is_empty()) else {
        return (true, true);
    };
    if let Some(item) = find_category_by_path(categories, path) {
        return (item.has_quality, item.has_upgrade);
    }
    let root = path.split('/').next().unwrap_or("");
    let show_quality = matches!(root, "artefact" | "other" | "containers" | "misc");
    let show_upgrade = root != "artefact" || path.contains('/');
    (show_quality, show_upgrade)
}

/// Port of `MarketFormatting.UpgradeRange`.
fn upgrade_range(min_text: &str, max_text: &str) -> Vec<i32> {
    let min_v = parse_opt_i32(&min_text.replace('+', ""));
    let max_v = parse_opt_i32(&max_text.replace('+', ""));
    if min_v.is_none() && max_v.is_none() {
        return Vec::new();
    }
    let mut lo = min_v.unwrap_or(0).clamp(0, 15);
    let mut hi = max_v.unwrap_or(15).clamp(0, 15);
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    (lo..=hi).collect()
}

fn default_categories() -> Vec<AigexCategoryItem> {
    let leaf = |path: &str, label: &str, has_quality: bool, has_upgrade: bool, has_stacks: bool| {
        AigexCategoryItem {
            path: path.into(),
            label: label.into(),
            has_quality,
            has_upgrade,
            has_stacks,
            children: Vec::new(),
        }
    };
    let node = |path: &str,
                label: &str,
                has_quality: bool,
                has_upgrade: bool,
                has_stacks: bool,
                children: Vec<AigexCategoryItem>| AigexCategoryItem {
        path: path.into(),
        label: label.into(),
        has_quality,
        has_upgrade,
        has_stacks,
        children,
    };

    vec![
        node(
            "armor",
            "Броня",
            false,
            true,
            false,
            vec![
                leaf("armor/clothes", "Одежда", false, false, false),
                leaf("armor/combat", "Боевая", false, true, false),
                leaf("armor/combined", "Комбинированная", false, true, false),
                leaf("armor/scientist", "Научная", false, true, false),
            ],
        ),
        node(
            "artefact",
            "Артефакты",
            true,
            true,
            false,
            vec![
                leaf("artefact/biochemical", "Биохимические", true, true, false),
                leaf("artefact/electrophysical", "Электрофизические", true, true, false),
                leaf("artefact/gravity", "Гравитационные", true, true, false),
                leaf("artefact/other_arts", "Прочие", true, true, false),
                leaf("artefact/thermal", "Термальные", true, true, false),
            ],
        ),
        node(
            "attachment",
            "Обвесы",
            false,
            false,
            false,
            vec![
                leaf("attachment/accessory", "Аксессуары", false, false, false),
                leaf("attachment/barrel", "Стволы", false, false, false),
                leaf("attachment/collimator_sights", "Коллиматорные прицелы", false, false, false),
                leaf("attachment/forend", "Цевья", false, false, false),
                leaf("attachment/handgrips", "Рукояти", false, false, false),
                leaf("attachment/mag", "Магазины", false, false, false),
                leaf("attachment/other", "Прочие", false, false, false),
                leaf("attachment/pistol_handle", "Пистолетные рукояти", false, false, false),
            ],
        ),
        leaf("backpacks", "Рюкзаки", false, false, false),
        leaf("bullet", "Патроны", false, false, true),
        leaf("containers", "Контейнеры", false, false, false),
        leaf("grenade", "Гранаты", false, false, true),
        node(
            "hideout",
            "Убежище",
            false,
            false,
            true,
            vec![
                leaf("hideout/craft", "Крафты", false, false, true),
                leaf("hideout/material", "Материалы", false, false, true),
            ],
        ),
        leaf("medicine", "Медицина", false, false, true),
        leaf("misc", "Прочее", false, false, true),
        node(
            "other",
            "Прочие",
            true,
            false,
            true,
            vec![
                leaf("other/camo", "Камуфляж", false, false, true),
                leaf("other/skins", "Облики", false, false, false),
            ],
        ),
        node(
            "supply",
            "Расходка",
            false,
            false,
            true,
            vec![
                leaf("supply/drink", "Напитки", false, false, true),
                leaf("supply/food", "Еда", false, false, true),
                leaf("supply/medicine", "Медицина", false, false, true),
            ],
        ),
        node(
            "weapon",
            "Оружие",
            false,
            true,
            false,
            vec![
                leaf("weapon/assault_rifle", "Автоматы", false, true, false),
                leaf("weapon/device", "Устройства", false, false, false),
                leaf("weapon/machine_gun", "Пулемёты", false, true, false),
                leaf("weapon/melee", "Ближний бой", false, false, false),
                leaf("weapon/pistol", "Пистолеты", false, true, false),
                leaf("weapon/shotgun_rifle", "Дробовики", false, true, false),
                leaf("weapon/sniper_rifle", "Снайперские", false, true, false),
                leaf("weapon/submachine_gun", "ПП", false, true, false),
            ],
        ),
    ]
}

fn fetch_aigex_categories(
    agent: &ureq::Agent,
    cfg: &Config,
) -> Result<Vec<AigexCategoryItem>, String> {
    let token = resolve_exbo_token(agent, cfg).ok();
    let mut req = agent
        .get("https://aigex.ru/api/v1/items/categories")
        .set("User-Agent", "TochkaProduct/0.1");
    if let Some(tok) = token.as_deref().filter(|t| !t.is_empty()) {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    let resp: AigexCategoryResponse = req
        .call()
        .map_err(|e| format!("Ошибка загрузки категорий: {e}"))?
        .into_json()
        .map_err(|e| format!("Ошибка парсинга категорий: {e}"))?;
    let filtered = filter_hidden_categories(resp.items);
    if filtered.is_empty() {
        Err("Список категорий пуст".into())
    } else {
        Ok(filtered)
    }
}

fn fetch_aigex_catalog(
    agent: &ureq::Agent,
    cfg: &Config,
) -> Result<(Vec<(String, String)>, HashMap<String, (String, String)>), String> {
    let token = resolve_exbo_token(agent, cfg).ok();
    let mut out = Vec::new();
    let mut meta: HashMap<String, (String, String)> = HashMap::new();
    let mut page = 1i32;
    let mut total_pages: Option<i32> = None;
    let mut consecutive_failures = 0usize;

    loop {
        let url = format!(
            "https://aigex.ru/api/v1/items?page={page}&page_size=100"
        );
        let mut page_result: Option<AigexItemListResponse> = None;
        let mut skip_page = false;

        for attempt in 1..=3 {
            let mut req = agent
                .get(&url)
                .set("User-Agent", "TochkaProduct/0.1");
            if let Some(tok) = token.as_deref().filter(|t| !t.is_empty()) {
                req = req.set("Authorization", &format!("Bearer {tok}"));
            }
            match req.call() {
                Ok(resp) => match resp.into_json::<AigexItemListResponse>() {
                    Ok(r) => {
                        page_result = Some(r);
                        break;
                    }
                    Err(e) => {
                        if attempt == 3 {
                            return Err(format!("Ошибка парсинга базы (стр. {page}): {e}"));
                        }
                        thread::sleep(Duration::from_secs(1));
                    }
                },
                Err(e) => {
                    let status = e.to_string();
                    if looks_like_auth_error(&status) {
                        return Err(format!("Ошибка авторизации базы (стр. {page}): {e}"));
                    }
                    if status.contains("503") || status.contains("502") || status.contains("504") {
                        if attempt == 3 {
                            // Пропускаем проблемную страницу, не прерываем всю загрузку.
                            skip_page = true;
                            break;
                        }
                        thread::sleep(Duration::from_secs(2));
                    } else {
                        if attempt == 3 {
                            return Err(format!("Ошибка загрузки базы (стр. {page}): {e}"));
                        }
                        thread::sleep(Duration::from_secs(1));
                    }
                }
            }
        }

        if skip_page {
            consecutive_failures += 1;
            let pages = total_pages.unwrap_or(1);
            if consecutive_failures >= 3 || page >= pages {
                break;
            }
            page += 1;
            continue;
        }

        let Some(r) = page_result else {
            break;
        };
        consecutive_failures = 0;

        let received = r.items.len();
        if received == 0 {
            break;
        }
        for item in r.items {
            if !item.item_id.is_empty() && !item.name_ru.is_empty() {
                if !item.kind.is_empty() || !item.category.is_empty() {
                    meta.insert(item.item_id.clone(), (item.kind, item.category));
                }
                if item.sold_per_day.unwrap_or(0.0) > 0.0 {
                    out.insert(0, (item.item_id, item.name_ru));
                } else {
                    out.push((item.item_id, item.name_ru));
                }
            }
        }

        let pages = total_pages_from(r.total, r.page_size, r.pages);
        total_pages = Some(pages);

        if page >= pages || (r.pages == 0 && r.total == 0 && (received as i32) < 100) {
            break;
        }
        page += 1;
        // Небольшая пауза между страницами, чтобы не перегружать API.
        thread::sleep(Duration::from_millis(100));
    }

    if out.is_empty() {
        return Err("Список предметов пуст".into());
    }
    Ok((out, meta))
}

fn fetch_aigex_lots<F>(
    agent: &ureq::Agent,
    token: Option<&str>,
    item_ids: &[String],
    query: &AigexServerQuery,
    max_pages: i32,
    mut on_page: F,
) -> Result<usize, String>
where
    F: FnMut(Vec<Lot>),
{
    let mut total_loaded = 0usize;
    let mut page = 1i32;
    let max_pages = max_pages.max(1);
    let mut total_pages: Option<i32> = None;
    let mut consecutive_failures = 0usize;

    loop {
        let mut url = format!(
            "https://aigex.ru/api/v1/items/lots?page={page}&page_size=100&include_fee=true&sort=profit&order=desc"
        );
        if let Some(kind) = query.kind.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            url.push_str("&kind=");
            url.push_str(&url_encode_component(kind));
        }
        if let Some(q) = query.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            url.push_str("&q=");
            url.push_str(&url_encode_component(q));
        }
        for q_val in &query.qualities {
            url.push_str(&format!("&quality={q_val}"));
        }
        if query.include_null_quality {
            url.push_str("&include_null_quality=true");
        }
        for u_val in &query.upgrade_levels {
            url.push_str(&format!("&upgrade_level={u_val}"));
        }
        if let Some(min_p) = query.min_profit {
            url.push_str(&format!("&min_profit={min_p}"));
        }
        for id in item_ids {
            let trimmed = id.trim();
            if !trimmed.is_empty() {
                url.push_str("&item_id=");
                url.push_str(&url_encode_component(trimmed));
            }
        }

        let mut page_result: Option<AigexLotListResponse> = None;
        let mut skip_page = false;

        for attempt in 1..=3 {
            let mut req = agent
                .get(&url)
                .set("User-Agent", "TochkaProduct/0.1");
            if let Some(tok) = token.filter(|t| !t.is_empty()) {
                req = req.set("Authorization", &format!("Bearer {tok}"));
            }
            match req.call() {
                Ok(resp) => match resp.into_json::<AigexLotListResponse>() {
                    Ok(r) => {
                        page_result = Some(r);
                        break;
                    }
                    Err(e) => {
                        if attempt == 3 {
                            return Err(format!("Ошибка парсинга лотов (стр. {page}): {e}"));
                        }
                        thread::sleep(Duration::from_secs(1));
                    }
                },
                Err(e) => {
                    let status = e.to_string();
                    if looks_like_auth_error(&status) {
                        return Err(format!("Ошибка авторизации лотов (стр. {page}): {e}"));
                    }
                    if status.contains("503") || status.contains("502") || status.contains("504") {
                        if attempt == 3 {
                            skip_page = true;
                            break;
                        }
                        thread::sleep(Duration::from_secs(2));
                    } else {
                        if attempt == 3 {
                            return Err(format!("Ошибка загрузки лотов (стр. {page}): {e}"));
                        }
                        thread::sleep(Duration::from_secs(1));
                    }
                }
            }
        }

        if skip_page {
            consecutive_failures += 1;
            if consecutive_failures >= 3 || page >= max_pages {
                break;
            }
            page += 1;
            continue;
        }

        let Some(r) = page_result else {
            break;
        };
        consecutive_failures = 0;

        let received = r.items.len();
        if received == 0 {
            break;
        }

        let mut page_lots = Vec::with_capacity(received);
        for item in r.items {
            if item.item_id.is_empty() {
                continue;
            }
            let buyout_price = f64_to_i64(item.buyout_price);
            if buyout_price <= 0 {
                continue;
            }
            let amount = if item.amount > 0 { item.amount } else { 1 };
            let unit_price = item
                .buy_price
                .filter(|p| p.is_finite() && *p > 0.0)
                .or_else(|| Some(item.buyout_price / f64::from(amount)));
            let target_sell_f = item
                .target_sell_price
                .filter(|p| p.is_finite() && *p > 0.0);
            let settlement = auction_fee_settlement(target_sell_f, item.net_revenue);
            let target_sell = settlement
                .map(|s| s.sale_price)
                .or_else(|| target_sell_f.map(f64_to_i64));
            let net_rev = settlement.map(|s| s.net_revenue).or_else(|| {
                item.net_revenue
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .map(f64_to_i64)
            });
            let profit = item
                .profit
                .filter(|v| v.is_finite())
                .map(f64_to_i64)
                .unwrap_or_else(|| {
                    net_rev
                        .map(|n| n.saturating_sub(buyout_price))
                        .unwrap_or(0)
                });
            let profit_pct = item.profit_pct.filter(|v| v.is_finite()).or_else(|| {
                (buyout_price > 0).then(|| (profit as f64 / buyout_price as f64) * 100.0)
            });
            let median_price = item.median_price.filter(|v| v.is_finite() && *v > 0.0);
            let sold_per_day = item.sold_per_day.filter(|v| v.is_finite() && *v >= 0.0);
            let units_sold_per_day = item
                .units_sold_per_day
                .filter(|v| v.is_finite() && *v >= 0.0);
            let liquidity = sold_per_day
                .map(f64_to_i32)
                .filter(|&v| v > 0)
                .unwrap_or_else(|| f64_to_i32(item.liquidity));
            let units_day_i32 = units_sold_per_day.map(f64_to_i32).filter(|&v| v > 0);
            let fingerprint = if item.id > 0 {
                format!("aigex:{}:{}:{}", item.id, item.item_id, buyout_price)
            } else {
                format!("{}:{}:{}", item.item_id, buyout_price, amount)
            };
            let iso_raw = if !item.last_lots_at.trim().is_empty() {
                item.last_lots_at
            } else {
                item.fetched_at
            };
            let updated_at = extract_hms_or_default(&iso_raw);
            let updated_iso = (!iso_raw.trim().is_empty()).then_some(iso_raw);
            page_lots.push(Lot {
                item_id: item.item_id,
                item_name: item.name_ru,
                category: item.category,
                kind: item.kind,
                buyout_price,
                unit_price,
                median_price,
                profit,
                profit_pct,
                target_sell_price: target_sell.filter(|&v| v > 0),
                net_revenue: net_rev.filter(|&v| v > 0),
                liquidity,
                sold_per_day,
                units_per_day: units_day_i32,
                units_sold_per_day,
                quality: item.quality,
                quality_label: item.quality_label,
                upgrade_level: item.upgrade_level,
                amount,
                fingerprint,
                updated_at,
                updated_iso,
            });
        }

        total_loaded += page_lots.len();
        on_page(page_lots);

        let pages = match total_pages {
            Some(prev) if r.pages == 0 && r.total == 0 => prev,
            _ => total_pages_from(r.total, r.page_size, r.pages).min(max_pages),
        };
        total_pages = Some(pages);

        if page >= pages || (r.pages == 0 && r.total == 0 && (received as i32) < 100) {
            break;
        }
        page += 1;
        thread::sleep(Duration::from_millis(100));
    }

    Ok(total_loaded)
}

fn fetch_exbo_item_lots_cached(
    agent: &ureq::Agent,
    region: &str,
    item_id: &str,
    token: &str,
    history_cache: &Mutex<HashMap<String, (ExboAttrStatsMap, Instant)>>,
) -> Result<Vec<Lot>, String> {
    // Fetch active lots first so items with zero buyout lots skip the slower /history request.
    let url = format!(
        "https://eapi.stalcraft.net/{}/auction/{}/lots?limit=50&sort=time_created&order=desc&additional=true",
        url_encode_component(region),
        url_encode_component(item_id),
    );
    let resp: ExboLotsResponse = agent
        .get(&url)
        .set("Authorization", &format!("Bearer {token}"))
        .set("User-Agent", "TochkaProduct/0.1")
        .call()
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;

    let valid_lots: Vec<ExboLot> = resp
        .lots
        .into_iter()
        .filter(|raw| raw.buyout_price > 0 && raw.amount > 0)
        .collect();
    if valid_lots.is_empty() {
        return Ok(Vec::new());
    }

    let cache_key = format!("{region}:{item_id}");
    let now = Instant::now();
    let cached = history_cache
        .lock()
        .ok()
        .and_then(|g| g.get(&cache_key).cloned())
        .filter(|(_, ts)| now.duration_since(*ts) < Duration::from_secs(600));

    let stats_by_attr = if let Some((map, _)) = cached {
        map
    } else {
        let map = fetch_exbo_history_stats(agent, region, item_id, token)?;
        if let Ok(mut g) = history_cache.lock() {
            g.insert(cache_key, (map.clone(), now));
        }
        map
    };
    if stats_by_attr.is_empty() {
        return Ok(Vec::new());
    }

    let mut out = Vec::with_capacity(valid_lots.len());
    for raw in valid_lots {
        let attr_key = normalize_exbo_attr_key(raw.additional.as_ref());
        // Match market price strictly by the same rarity (`qlt`) AND upgrade level (`ptn`)
        // so +0/common items are never valued against +15/rare sales.
        let Some(&(market_unit_sell, liquidity)) = stats_by_attr.get(&attr_key) else {
            continue;
        };
        if market_unit_sell <= 0 {
            continue;
        }
        let quality = raw.additional.as_ref().and_then(|a| a.qlt).filter(|&q| q >= 0);
        let upgrade_level = raw.additional.as_ref().and_then(|a| a.ptn);
        let gross_sell = market_unit_sell.saturating_mul(i64::from(raw.amount));
        // When EXBO omits `qlt` (`None`), common and rare deals can share the same bucket;
        // skip extreme >3x price mismatches so common artefacts are never valued as rare.
        if attr_key.0.is_none() && raw.buyout_price.saturating_mul(3) < gross_sell {
            continue;
        }
        let settlement = auction_fee_settlement(Some(gross_sell as f64), None);
        let net_sell_total = settlement
            .map(|s| s.net_revenue)
            .unwrap_or_else(|| commission_breakdown(gross_sell).1);
        let profit = net_sell_total.saturating_sub(raw.buyout_price);
        let unit_price = raw.buyout_price as f64 / f64::from(raw.amount);
        let profit_pct = (raw.buyout_price > 0).then(|| (profit as f64 / raw.buyout_price as f64) * 100.0);
        let updated_iso = (!raw.start_time.trim().is_empty()).then_some(raw.start_time.clone());
        let quality_label = quality.map(|q| quality_label(Some(q)));
        out.push(Lot {
            item_id: item_id.to_string(),
            item_name: String::new(),
            category: String::new(),
            kind: String::new(),
            buyout_price: raw.buyout_price,
            unit_price: Some(unit_price),
            median_price: Some(market_unit_sell as f64),
            profit,
            profit_pct,
            target_sell_price: Some(gross_sell),
            net_revenue: Some(net_sell_total),
            liquidity,
            sold_per_day: Some(f64::from(liquidity)),
            units_per_day: None,
            units_sold_per_day: None,
            quality,
            quality_label,
            upgrade_level,
            amount: raw.amount,
            fingerprint: format!(
                "{item_id}:{}:{}:{}:{}:{}",
                raw.start_time,
                raw.buyout_price,
                raw.amount,
                quality.unwrap_or(-1),
                upgrade_level.unwrap_or(0),
            ),
            updated_at: String::new(),
            updated_iso,
        });
    }
    Ok(out)
}

fn fetch_exbo_lots_streaming<F>(
    region: &str,
    watch_items: &[String],
    token: &str,
    agent: &ureq::Agent,
    history_cache: &Mutex<HashMap<String, (ExboAttrStatsMap, Instant)>>,
    empty_lots_cache: &Mutex<HashMap<String, Instant>>,
    running: &AtomicBool,
    on_item: F,
) -> Result<(usize, usize), String>
where
    F: Fn(Vec<Lot>, usize, usize) + Sync,
{
    let targets: Vec<String> = watch_items
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if targets.is_empty() {
        return Err("Список предметов для EXBO пуст".into());
    }
    let total = targets.len();
    let region = region.trim().to_lowercase();
    let next_idx = AtomicUsize::new(0);
    let done_count = AtomicUsize::new(0);
    let total_lots = AtomicUsize::new(0);
    let errors: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let auth_failed = AtomicBool::new(false);
    let rate_limit_until: Mutex<Option<Instant>> = Mutex::new(None);
    let workers = targets.len().min(64).max(1);

    thread::scope(|s| {
        for _ in 0..workers {
            let _ = thread::Builder::new().stack_size(256 * 1024).spawn_scoped(s, || {
                while running.load(Ordering::SeqCst) {
                    if let Some(rem) = exbo_global_cooldown_remaining() {
                        thread::sleep(rem.min(Duration::from_secs(3)));
                        continue;
                    }
                    if let Ok(g) = rate_limit_until.lock() {
                        if let Some(until) = *g {
                            let now = Instant::now();
                            if until > now {
                                let wait = until.duration_since(now).min(Duration::from_secs(3));
                                drop(g);
                                thread::sleep(wait);
                                continue;
                            }
                        }
                    }
                    let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    if idx >= targets.len() {
                        break;
                    }
                    let item_id = &targets[idx];
                    let empty_key = format!("{region}:{item_id}");
                    let mut res = Err(String::new());
                    for attempt in 1..=2 {
                        res = fetch_exbo_item_lots_cached(
                            agent,
                            &region,
                            item_id,
                            token,
                            history_cache,
                        );
                        match &res {
                            Err(e) if e.contains("429") && attempt == 1 => {
                                set_exbo_global_cooldown(Duration::from_secs(2));
                                if let Ok(mut g) = rate_limit_until.lock() {
                                    *g = Some(Instant::now() + Duration::from_secs(2));
                                }
                                thread::sleep(Duration::from_secs(2));
                            }
                            _ => break,
                        }
                    }
                    let done = done_count.fetch_add(1, Ordering::SeqCst) + 1;
                    match res {
                        Ok(lots) => {
                            if lots.is_empty() {
                                if let Ok(mut ec) = empty_lots_cache.lock() {
                                    ec.insert(empty_key, Instant::now());
                                }
                            } else if let Ok(mut ec) = empty_lots_cache.lock() {
                                ec.remove(&empty_key);
                            }
                            total_lots.fetch_add(lots.len(), Ordering::Relaxed);
                            on_item(lots, done, total);
                        }
                        Err(e) => {
                            if looks_like_auth_error(&e) {
                                auth_failed.store(true, Ordering::SeqCst);
                            }
                            if let Ok(mut g) = errors.lock() {
                                if g.len() < 4 {
                                    g.push(format!("{item_id}: {e}"));
                                }
                            }
                        }
                    }
                }
            });
        }
    });

    let loaded = total_lots.load(Ordering::Relaxed);
    let err_list = errors.into_inner().unwrap_or_default();
    if loaded == 0 && !err_list.is_empty() {
        let msg = err_list.into_iter().take(2).collect::<Vec<_>>().join("; ");
        if auth_failed.load(Ordering::SeqCst) {
            return Err(format!("401 Unauthorized: {msg}"));
        }
        Err(msg)
    } else {
        Ok((loaded, done_count.load(Ordering::Relaxed)))
    }
}

fn fetch_custom_lots(agent: &ureq::Agent, cfg: &Config) -> Result<Vec<Lot>, String> {
    let url = cfg.custom_api_url.trim();
    if url.is_empty() {
        return Err("Не указан custom_api_url в config.json".into());
    }
    let lots: Vec<Lot> = agent
        .get(url)
        .set("User-Agent", "TochkaProduct/0.1")
        .call()
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    Ok(lots
        .into_iter()
        .map(|mut lot| {
            if lot.amount <= 0 {
                lot.amount = 1;
            }
            if lot.unit_price.is_none() && lot.buyout_price > 0 {
                lot.unit_price = Some(lot.buyout_price as f64 / f64::from(lot.amount));
            }
            if let Some(target) = lot.target_sell_price {
                if let Some(s) =
                    auction_fee_settlement(Some(target as f64), lot.net_revenue.map(|v| v as f64))
                {
                    lot.net_revenue = Some(s.net_revenue);
                }
            }
            if lot.profit_pct.is_none() && lot.buyout_price > 0 {
                lot.profit_pct = Some((lot.profit as f64 / lot.buyout_price as f64) * 100.0);
            }
            if lot.sold_per_day.is_none() && lot.liquidity > 0 {
                lot.sold_per_day = Some(f64::from(lot.liquidity));
            }
            if lot.units_sold_per_day.is_none() {
                lot.units_sold_per_day = lot.units_per_day.map(f64::from);
            }
            if lot.fingerprint.is_empty() {
                lot.fingerprint = lot_fingerprint(&lot);
            }
            lot
        })
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortColumn {
    Name,
    Amount,
    Buyout,
    UnitPrice,
    Target,
    Profit,
    Liquidity,
    UnitsPerDay,
    Updated,
}

impl SortColumn {
    fn default_asc(self) -> bool {
        matches!(self, Self::Name)
    }
}

fn lot_effective_unit_price(lot: &Lot) -> f64 {
    lot.unit_price
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or_else(|| lot.buyout_price as f64 / f64::from(lot.amount.max(1)))
}

fn lot_effective_updated_unix(lot: &Lot) -> i64 {
    lot.updated_iso
        .as_deref()
        .and_then(parse_iso_unix_secs)
        .unwrap_or(0)
}

fn lot_effective_units_per_day(lot: &Lot) -> Option<f64> {
    lot.units_sold_per_day
        .filter(|v| v.is_finite())
        .or_else(|| lot.units_per_day.map(f64::from))
}

fn compare_lots_by_col(a: &Lot, b: &Lot, col: SortColumn) -> std::cmp::Ordering {
    match col {
        SortColumn::Name => {
            let na = if a.item_name.is_empty() {
                a.item_id.as_str()
            } else {
                a.item_name.as_str()
            };
            let nb = if b.item_name.is_empty() {
                b.item_id.as_str()
            } else {
                b.item_name.as_str()
            };
            na.to_lowercase().cmp(&nb.to_lowercase())
        }
        SortColumn::Amount => a.amount.cmp(&b.amount),
        SortColumn::Buyout => a.buyout_price.cmp(&b.buyout_price),
        SortColumn::UnitPrice => lot_effective_unit_price(a).total_cmp(&lot_effective_unit_price(b)),
        SortColumn::Target => a
            .target_sell_price
            .unwrap_or(i64::MIN)
            .cmp(&b.target_sell_price.unwrap_or(i64::MIN)),
        SortColumn::Profit => a.profit.cmp(&b.profit),
        SortColumn::Liquidity => a
            .sold_per_day
            .filter(|v| v.is_finite())
            .unwrap_or(f64::from(a.liquidity))
            .total_cmp(
                &b.sold_per_day
                    .filter(|v| v.is_finite())
                    .unwrap_or(f64::from(b.liquidity)),
            ),
        SortColumn::UnitsPerDay => lot_effective_units_per_day(a)
            .unwrap_or(-1.0)
            .total_cmp(&lot_effective_units_per_day(b).unwrap_or(-1.0)),
        SortColumn::Updated => lot_effective_updated_unix(a).cmp(&lot_effective_updated_unix(b)),
    }
}

fn sort_lots_multi(lots: &mut [Lot], keys: &[(SortColumn, bool)]) {
    if keys.is_empty() {
        return;
    }
    lots.sort_by(|a, b| {
        for &(col, asc) in keys {
            let ord = compare_lots_by_col(a, b, col);
            if ord != std::cmp::Ordering::Equal {
                return if asc { ord } else { ord.reverse() };
            }
        }
        std::cmp::Ordering::Equal
    });
}

#[cfg(test)]
fn sort_lots(lots: &mut [Lot], col: SortColumn, asc: bool) {
    sort_lots_multi(lots, &[(col, asc)]);
}

struct AppState {
    cfg: Config,
    config_error: Option<String>,
    min_profit_input: String,
    max_buyout_input: String,
    min_buyout_input: String,
    min_liquidity_input: String,
    max_liquidity_input: String,
    poll_interval_input: String,
    show_extra_filters: bool,
    item_search: String,
    categories: Vec<AigexCategoryItem>,
    selected_category_path: Option<String>,
    selected_subgroup_path: Option<String>,
    quality_filter: QualityFilter,
    upgrade_min_input: String,
    upgrade_max_input: String,
    show_quality_filter: bool,
    show_upgrade_filter: bool,
    qty_filter: String,
    catalog_requested: bool,
    catalog: Vec<(String, String)>,
    catalog_names: HashMap<String, String>,
    catalog_meta: HashMap<String, (String, String)>,
    catalog_search: String,
    watch_filter: String,
    watch_items_shared: Arc<Mutex<Vec<String>>>,
    catalog_ids_shared: Arc<Mutex<Vec<String>>>,
    region_shared: Arc<Mutex<String>>,
    filters_shared: Arc<Mutex<(Filters, u64)>>,
    aigex_query_shared: Arc<Mutex<AigexServerQuery>>,
    poll_wake: Arc<AtomicBool>,
    catalog_rx: Option<Receiver<PollMsg>>,
    running: Arc<AtomicBool>,
    rx: Option<Receiver<PollMsg>>,
    lots: Vec<Lot>,
    toasts: Vec<Toast>,
    status: String,
    catalog_len: usize,
    scanned_items: usize,
    found_lots: usize,
    selected_lot: Option<Lot>,
    current_page: usize,
    chart_period: ChartPeriod,
    always_on_top: bool,
    active_tab: NavTab,
    only_favorites: bool,
    show_catalog_drawer: bool,
    sort_keys: Vec<(SortColumn, bool)>,
    extra_tx: Option<Sender<ExboExtraMsg>>,
    extra_rx: Option<Receiver<ExboExtraMsg>>,
    emission_data: Option<ExboEmissionResponse>,
    emission_status: String,
    emission_loading: bool,
    clans_data: Option<ExboClansResponse>,
    clans_status: String,
    clans_loading: bool,
    clan_id_input: String,
    clan_info: Option<ExboClanInfo>,
    clan_info_status: String,
    clan_info_loading: bool,
    player_name_input: String,
    player_profile: Option<ExboPlayerProfile>,
    player_status: String,
    player_loading: bool,
    acc_entries: Vec<AccountingEntry>,
    acc_next_id: u64,
    acc_search: String,
    acc_filter: AccountingFilter,
    acc_page: usize,
    acc_show_help: bool,
    acc_show_add: bool,
    acc_new_name: String,
    acc_new_comment: String,
    acc_new_qty: String,
    acc_new_buy: String,
    acc_new_sell: String,
    acc_new_fee: bool,
    acc_merge_selected: Option<u64>,
}

impl AppState {
    fn new() -> Self {
        let (cfg, config_error) = load_config();
        let initial_status = config_error
            .clone()
            .unwrap_or_else(|| "Готов к запуску".into());
        let min_profit_input = cfg
            .filters
            .min_profit
            .map(|v| v.to_string())
            .unwrap_or_default();
        let max_buyout_input = cfg
            .filters
            .max_buyout
            .map(|v| v.to_string())
            .unwrap_or_default();
        let min_buyout_input = cfg
            .filters
            .min_buyout
            .map(|v| v.to_string())
            .unwrap_or_default();
        let min_liquidity_input = cfg
            .filters
            .min_liquidity
            .map(|v| v.to_string())
            .unwrap_or_default();
        let max_liquidity_input = cfg
            .filters
            .max_liquidity
            .map(|v| v.to_string())
            .unwrap_or_default();
        let poll_interval_input = cfg.poll_interval_sec.to_string();
        let watch_items_shared = Arc::new(Mutex::new(cfg.watch_items.clone()));
        let region_shared = Arc::new(Mutex::new(cfg.region.trim().to_lowercase()));
        let filters_shared = Arc::new(Mutex::new((cfg.filters.clone(), cfg.poll_interval_sec)));
        let aigex_query_shared = Arc::new(Mutex::new(AigexServerQuery {
            min_profit: cfg.filters.min_profit,
            ..Default::default()
        }));

        let acc_entries = load_accounting();
        let acc_next_id = acc_entries
            .iter()
            .map(|e| e.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        Self {
            cfg,
            config_error,
            min_profit_input,
            max_buyout_input,
            min_buyout_input,
            min_liquidity_input,
            max_liquidity_input,
            poll_interval_input,
            show_extra_filters: false,
            item_search: String::new(),
            categories: default_categories(),
            selected_category_path: None,
            selected_subgroup_path: None,
            quality_filter: QualityFilter::All,
            upgrade_min_input: String::new(),
            upgrade_max_input: String::new(),
            show_quality_filter: true,
            show_upgrade_filter: true,
            qty_filter: "Все".into(),
            catalog_requested: false,
            catalog: Vec::new(),
            catalog_names: HashMap::new(),
            catalog_meta: HashMap::new(),
            catalog_search: String::new(),
            watch_filter: String::new(),
            watch_items_shared,
            catalog_ids_shared: Arc::new(Mutex::new(Vec::new())),
            region_shared,
            filters_shared,
            aigex_query_shared,
            poll_wake: Arc::new(AtomicBool::new(false)),
            catalog_rx: None,
            running: Arc::new(AtomicBool::new(false)),
            rx: None,
            lots: Vec::new(),
            toasts: Vec::new(),
            status: initial_status,
            catalog_len: 0,
            scanned_items: 0,
            found_lots: 0,
            selected_lot: None,
            current_page: 0,
            chart_period: ChartPeriod::H24,
            always_on_top: false,
            active_tab: NavTab::Lots,
            only_favorites: false,
            show_catalog_drawer: false,
            sort_keys: vec![(SortColumn::Profit, false)],
            extra_tx: None,
            extra_rx: None,
            emission_data: None,
            emission_status: "Ожидание запроса".into(),
            emission_loading: false,
            clans_data: None,
            clans_status: "Кланы не загружены".into(),
            clans_loading: false,
            clan_id_input: String::new(),
            clan_info: None,
            clan_info_status: String::new(),
            clan_info_loading: false,
            player_name_input: String::new(),
            player_profile: None,
            player_status: "Введите никнейм игрока".into(),
            player_loading: false,
            acc_entries,
            acc_next_id,
            acc_search: String::new(),
            acc_filter: AccountingFilter::All,
            acc_page: 0,
            acc_show_help: false,
            acc_show_add: false,
            acc_new_name: String::new(),
            acc_new_comment: String::new(),
            acc_new_qty: "1".into(),
            acc_new_buy: String::new(),
            acc_new_sell: String::new(),
            acc_new_fee: true,
            acc_merge_selected: None,
        }
    }

    fn active_kind_path(&self) -> Option<&str> {
        self.selected_subgroup_path
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.selected_category_path
                    .as_deref()
                    .filter(|s| !s.is_empty())
            })
    }

    fn selected_category_label(&self) -> String {
        self.selected_category_path
            .as_deref()
            .and_then(|p| find_category_by_path(&self.categories, p))
            .map(|c| c.label.clone())
            .unwrap_or_else(|| "Все".into())
    }

    fn selected_subgroup_label(&self) -> String {
        self.selected_subgroup_path
            .as_deref()
            .and_then(|p| find_category_by_path(&self.categories, p))
            .map(|c| c.label.clone())
            .unwrap_or_else(|| "Все".into())
    }

    fn current_subgroup_options(&self) -> Vec<AigexCategoryItem> {
        self.selected_category_path
            .as_deref()
            .and_then(|p| find_category_by_path(&self.categories, p))
            .map(|c| c.children.clone())
            .unwrap_or_default()
    }

    fn update_attribute_visibility(&mut self) {
        let (show_q, show_u) =
            attribute_visibility_for_path(&self.categories, self.active_kind_path());
        self.show_quality_filter = show_q;
        self.show_upgrade_filter = show_u;
        if !show_q {
            self.quality_filter = QualityFilter::All;
        }
        if !show_u {
            self.upgrade_min_input.clear();
            self.upgrade_max_input.clear();
        }
    }

    fn build_aigex_query(&self) -> AigexServerQuery {
        let kind = self.active_kind_path().map(ToString::to_string);
        let q = {
            let trimmed = self.item_search.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        };
        let (qualities, include_null_quality) = match self.quality_filter {
            QualityFilter::All => (Vec::new(), false),
            QualityFilter::NullOnly => (Vec::new(), true),
            QualityFilter::Exact(qv) => (vec![qv], false),
            QualityFilter::Min(min_q) => ((min_q..=5).collect(), false),
        };
        let upgrade_levels = if self.show_upgrade_filter {
            upgrade_range(&self.upgrade_min_input, &self.upgrade_max_input)
        } else {
            Vec::new()
        };
        AigexServerQuery {
            kind,
            q,
            qualities,
            include_null_quality,
            upgrade_levels,
            min_profit: self.cfg.filters.min_profit,
        }
    }

    fn sync_aigex_query(&self, wake_poller: bool) {
        let next = self.build_aigex_query();
        if let Ok(mut guard) = self.aigex_query_shared.lock() {
            *guard = next;
        }
        if wake_poller && self.running.load(Ordering::SeqCst) {
            self.poll_wake.store(true, Ordering::SeqCst);
        }
    }

    fn persist_config(&self) {
        if self.config_error.is_some() {
            return;
        }
        save_config(&self.cfg);
    }

    fn sync_filters_from_inputs(&mut self) {
        self.cfg.filters.min_profit = parse_opt_i64(&self.min_profit_input);
        self.cfg.filters.max_buyout = parse_opt_i64(&self.max_buyout_input);
        self.cfg.filters.min_buyout = parse_opt_i64(&self.min_buyout_input);
        self.cfg.filters.min_liquidity = parse_opt_i32(&self.min_liquidity_input);
        self.cfg.filters.max_liquidity = parse_opt_i32(&self.max_liquidity_input);
        if let Ok(secs) = self.poll_interval_input.trim().parse::<u64>() {
            self.cfg.poll_interval_sec = secs.clamp(1, 3600);
        }
        if let Ok(mut guard) = self.filters_shared.lock() {
            *guard = (self.cfg.filters.clone(), self.cfg.poll_interval_sec);
        }
    }

    fn sync_watch_items(&self) {
        if let Ok(mut guard) = self.watch_items_shared.lock() {
            *guard = self.cfg.watch_items.clone();
        }
    }

    fn sync_region(&self) {
        if let Ok(mut guard) = self.region_shared.lock() {
            *guard = self.cfg.region.trim().to_lowercase();
        }
    }

    fn enrich_lot_from_catalog(&self, lot: &mut Lot) {
        if lot.item_name.is_empty() || lot.item_name == lot.item_id {
            if let Some(name) = self.catalog_names.get(&lot.item_id) {
                lot.item_name = name.clone();
            }
        }
        if let Some((kind, cat)) = self.catalog_meta.get(&lot.item_id) {
            if lot.kind.trim().is_empty() && !kind.is_empty() {
                lot.kind = kind.clone();
            }
            if lot.category.trim().is_empty() && !cat.is_empty() {
                lot.category = cat.clone();
            }
        }
    }

    fn apply_catalog(
        &mut self,
        items: Vec<(String, String)>,
        meta: HashMap<String, (String, String)>,
        update_status: bool,
    ) {
        self.catalog_len = items.len();
        if update_status && self.config_error.is_none() {
            self.status = format!("База загружена: {} предметов", items.len());
        }
        self.catalog_names = items.iter().cloned().collect();
        self.catalog_meta = meta;
        if let Ok(mut guard) = self.catalog_ids_shared.lock() {
            *guard = items.iter().map(|(id, _)| id.clone()).collect();
        }
        for i in 0..self.lots.len() {
            let mut lot = self.lots[i].clone();
            self.enrich_lot_from_catalog(&mut lot);
            self.lots[i] = lot;
        }
        if let Some(mut sel) = self.selected_lot.take() {
            self.enrich_lot_from_catalog(&mut sel);
            self.selected_lot = Some(sel);
        }
        self.catalog = items;
    }

    fn load_catalog(&mut self, ctx: egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.catalog_rx = Some(rx);
        let cfg = self.cfg.clone();
        if let Some(base) = railway_base_url(&cfg) {
            self.status = "Загрузка базы предметов с Railway...".into();
            thread::spawn(move || {
                let r_agent = build_railway_agent();
                match fetch_railway_catalog(&r_agent, &base) {
                    Ok((items, meta)) => {
                        let _ = tx.send(PollMsg::CatalogLoaded(items, meta));
                    }
                    Err(e) => {
                        let _ = tx.send(PollMsg::Status(e));
                    }
                }
                ctx.request_repaint();
            });
            return;
        }
        self.status = "Загрузка базы предметов с сервера TochkaProduct...".into();
        thread::spawn(move || {
            let agent = build_http_agent(10);
            if let Ok(cats) = fetch_aigex_categories(&agent, &cfg) {
                if !cats.is_empty() {
                    let _ = tx.send(PollMsg::CategoriesLoaded(cats));
                }
            }
            match fetch_aigex_catalog(&agent, &cfg) {
                Ok((items, meta)) => {
                    let _ = tx.send(PollMsg::CatalogLoaded(items, meta));
                }
                Err(e) => {
                    let _ = tx.send(PollMsg::Status(e));
                }
            }
            ctx.request_repaint();
        });
    }

    fn start_polling(&mut self, ctx: egui::Context) {
        if self.running.load(Ordering::SeqCst) {
            return;
        }
        self.sync_filters_from_inputs();
        self.sync_aigex_query(false);
        self.sync_watch_items();
        self.sync_region();
        self.persist_config();

        // Each run gets its own stop flag. Otherwise a quick Stop -> Start
        // could resurrect a previous run's still-running threads.
        let running = Arc::new(AtomicBool::new(true));
        self.running = running.clone();
        let cfg = self.cfg.clone();
        let watch_items_shared = self.watch_items_shared.clone();
        let catalog_ids_shared = self.catalog_ids_shared.clone();
        let region_shared = self.region_shared.clone();
        let filters_shared = self.filters_shared.clone();
        let aigex_query_shared = self.aigex_query_shared.clone();
        let poll_wake = self.poll_wake.clone();
        let (tx, rx): (Sender<PollMsg>, Receiver<PollMsg>) = mpsc::channel();
        self.rx = Some(rx);
        self.status = format!("Мониторинг запущен ({})...", cfg.mode);
        self.lots.clear();
        self.selected_lot = None;
        self.scanned_items = 0;
        self.found_lots = 0;
        self.current_page = 0;

        thread::spawn(move || {
            let mut seen = SeenSet::new(SEEN_MAX_LEN);
            let mut cached_token: Option<String> = None;
            let mut cached_token_at: Option<Instant> = None;
            let blocked_items: HashSet<String> = cfg.blocked_items.iter().cloned().collect();
            let blocked_fps: HashSet<String> = cfg.blocked_fingerprints.iter().cloned().collect();
            let history_cache =
                Arc::new(Mutex::new(HashMap::<String, (ExboAttrStatsMap, Instant)>::new()));
            let empty_lots_cache: Mutex<HashMap<String, Instant>> = Mutex::new(HashMap::new());
            let agent = build_http_agent(25);
            let mode = cfg.mode.trim().to_lowercase();

            while running.load(Ordering::SeqCst) {
                poll_wake.store(false, Ordering::SeqCst);
                if let Some(ts) = cached_token_at {
                    if ts.elapsed() >= Duration::from_secs(45 * 60) {
                        cached_token = None;
                        cached_token_at = None;
                    }
                }
                let (current_filters, wait_secs) = filters_shared
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| (cfg.filters.clone(), cfg.poll_interval_sec));
                let current_watch = watch_items_shared
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| cfg.watch_items.clone());
                let current_region = region_shared
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| cfg.region.trim().to_lowercase());
                let current_aigex_query = aigex_query_shared
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();

                let fetch_res: Result<String, String> = match mode.as_str() {
                    "demo" => {
                        let items = fetch_demo_lots();
                        let (loaded, passed, new_count) = emit_batch(
                            items,
                            &blocked_items,
                            &blocked_fps,
                            &current_filters,
                            &mut seen,
                            &tx,
                        );
                        Ok(format!(
                            "Загружено: {loaded} | Прошло фильтр: {passed} | Новых: {new_count}"
                        ))
                    }
                    "custom" => fetch_custom_lots(&agent, &cfg).map(|items| {
                        let (loaded, passed, new_count) = emit_batch(
                            items,
                            &blocked_items,
                            &blocked_fps,
                            &current_filters,
                            &mut seen,
                            &tx,
                        );
                        format!(
                            "Загружено: {loaded} | Прошло фильтр: {passed} | Новых: {new_count}"
                        )
                    }),
                    "railway" => {
                        let mut rcfg = cfg.clone();
                        let base = railway_base_url(&cfg)
                            .unwrap_or_else(|| DEFAULT_RAILWAY_URL.to_string());
                        rcfg.custom_api_url = format!("{base}/api/lots");
                        let railway_agent = build_railway_agent();
                        fetch_custom_lots(&railway_agent, &rcfg)
                            .map_err(|e| format!("Railway недоступен: {e}"))
                            .map(|items| {
                                let (loaded, passed, new_count) = emit_batch(
                                    items,
                                    &blocked_items,
                                    &blocked_fps,
                                    &current_filters,
                                    &mut seen,
                                    &tx,
                                );
                                if loaded == 0 {
                                    "Railway: 0 лотов (сервер ещё сканирует или нет данных)".into()
                                } else {
                                    format!(
                                        "Railway: {loaded} | Прошло фильтр: {passed} | Новых: {new_count}"
                                    )
                                }
                            })
                    }
                    "aigex" => {
                        let mut passed_total = 0usize;
                        let mut new_total = 0usize;
                        if cached_token.is_none() {
                            cached_token = resolve_exbo_token(&agent, &cfg).ok();
                            if cached_token.is_some() {
                                cached_token_at = Some(Instant::now());
                            }
                        }
                        fetch_aigex_lots(
                            &agent,
                            cached_token.as_deref(),
                            &current_watch,
                            &current_aigex_query,
                            10,
                            |page_lots| {
                                let (_l, p, n) = emit_batch(
                                    page_lots,
                                    &blocked_items,
                                    &blocked_fps,
                                    &current_filters,
                                    &mut seen,
                                    &tx,
                                );
                                passed_total += p;
                                new_total += n;
                                ctx.request_repaint();
                            },
                        )
                        .map(|loaded| {
                            if !current_watch.is_empty() && loaded == 0 {
                                format!(
                                    "По watch_items ({}) лотов не найдено — очистите отслеживаемые для скана всех лотов",
                                    current_watch.len()
                                )
                            } else {
                                format!(
                                    "Загружено: {loaded} | Прошло фильтр: {passed_total} | Новых: {new_total}"
                                )
                            }
                        })
                    }
                    _ => {
                        let target_items: Vec<String> = if !current_watch.is_empty() {
                            current_watch.clone()
                        } else {
                            let existing = catalog_ids_shared
                                .lock()
                                .map(|g| g.clone())
                                .unwrap_or_default();
                            if !existing.is_empty() {
                                existing
                            } else {
                                let _ = tx.send(PollMsg::Status(
                                    "Загрузка полного каталога для EXBO...".into(),
                                ));
                                ctx.request_repaint();
                                match fetch_aigex_catalog(&agent, &cfg) {
                                    Ok((items, meta)) => {
                                        let ids: Vec<String> =
                                            items.iter().map(|(id, _)| id.clone()).collect();
                                        if let Ok(mut g) = catalog_ids_shared.lock() {
                                            *g = ids.clone();
                                        }
                                        let _ = tx.send(PollMsg::CatalogLoaded(items, meta));
                                        ids
                                    }
                                    Err(e) => {
                                        let _ = tx.send(PollMsg::Status(format!(
                                            "Не удалось загрузить каталог для EXBO: {e}"
                                        )));
                                        Vec::new()
                                    }
                                }
                            }
                        };

                        // Skip items that recently returned 0 buyout lots for 180s on subsequent cycles.
                        let now_scan = Instant::now();
                        let scan_items: Vec<String> = if current_watch.is_empty() {
                            let filtered: Vec<String> = empty_lots_cache
                                .lock()
                                .map(|cache| {
                                    target_items
                                        .iter()
                                        .filter(|id| {
                                            let key = format!("{current_region}:{id}");
                                            cache
                                                .get(&key)
                                                .map(|ts| {
                                                    now_scan.duration_since(*ts)
                                                        >= Duration::from_secs(180)
                                                })
                                                .unwrap_or(true)
                                        })
                                        .cloned()
                                        .collect()
                                })
                                .unwrap_or_else(|_| target_items.clone());
                            if filtered.is_empty() {
                                target_items
                            } else {
                                filtered
                            }
                        } else {
                            target_items
                        };

                        if scan_items.is_empty() {
                            Err("Список предметов пуст — дождитесь загрузки каталога".into())
                        } else {
                            let tok_res = if cached_token.is_none() {
                                resolve_exbo_token(&agent, &cfg).map(|tok| {
                                    cached_token = Some(tok.clone());
                                    cached_token_at = Some(Instant::now());
                                    tok
                                })
                            } else {
                                Ok(cached_token.clone().unwrap_or_default())
                            };
                            match tok_res {
                                Err(e) => Err(e),
                                Ok(tok) => {
                                    let seen_placeholder = SeenSet::new(1);
                                    let seen_mtx = Mutex::new(std::mem::replace(
                                        &mut seen,
                                        seen_placeholder,
                                    ));
                                    let counters = Mutex::new((0usize, 0usize, 0usize));
                                    let now_hms = format_utc_hms();
                                    let res = fetch_exbo_lots_streaming(
                                        &current_region,
                                        &scan_items,
                                        &tok,
                                        &agent,
                                        &history_cache,
                                        &empty_lots_cache,
                                        &running,
                                        |item_lots, done, total| {
                                            let mut passed_inc = 0usize;
                                            let mut new_inc = 0usize;
                                            let item_len = item_lots.len();
                                            if let Ok(mut s_guard) = seen_mtx.lock() {
                                                for mut lot in item_lots {
                                                    if lot.updated_at.is_empty() {
                                                        lot.updated_at = now_hms.clone();
                                                    }
                                                    let fp = lot_fingerprint(&lot);
                                                    if blocked_items.contains(&lot.item_id)
                                                        || blocked_fps.contains(&fp)
                                                    {
                                                        continue;
                                                    }
                                                    if !passes_filters(&lot, &current_filters) {
                                                        continue;
                                                    }
                                                    passed_inc += 1;
                                                    if s_guard.insert(fp) {
                                                        new_inc += 1;
                                                        let _ = tx.send(PollMsg::NewLot(lot));
                                                    }
                                                }
                                            }
                                            let should_emit = done == total || done % 5 == 0 || new_inc > 0;
                                            let (p_sum, n_sum, scanned_delta) = if let Ok(mut c) = counters.lock()
                                            {
                                                c.0 += passed_inc;
                                                c.1 += new_inc;
                                                c.2 += item_len;
                                                let delta = if should_emit {
                                                    std::mem::take(&mut c.2)
                                                } else {
                                                    0
                                                };
                                                (c.0, c.1, delta)
                                            } else {
                                                (passed_inc, new_inc, item_len)
                                            };
                                            if should_emit {
                                                let _ = tx.send(PollMsg::ScanProgress {
                                                    text: format!(
                                                        "EXBO: {done}/{total} | Прошло: {p_sum} | Новых: {n_sum}"
                                                    ),
                                                    scanned: scanned_delta,
                                                });
                                                ctx.request_repaint();
                                            }
                                        },
                                    );
                                    if let Ok(restored) = seen_mtx.into_inner() {
                                        seen = restored;
                                    }
                                    let (p_sum, n_sum, _) =
                                        counters.into_inner().unwrap_or((0, 0, 0));
                                    res.map(|(loaded, done)| {
                                        format!(
                                            "EXBO ({done} предм.): лотов {loaded} | Прошло: {p_sum} | Новых: {n_sum}"
                                        )
                                    })
                                }
                            }
                        }
                    }
                };

                match fetch_res {
                    Ok(msg_text) => {
                        let _ = tx.send(PollMsg::Status(msg_text));
                    }
                    Err(e) => {
                        if looks_like_auth_error(&e) {
                            cached_token = None;
                        }
                        let _ = tx.send(PollMsg::Status(format!("Ошибка лотов: {e}")));
                    }
                }

                ctx.request_repaint();

                let wait_until =
                    Instant::now() + Duration::from_secs(wait_secs.clamp(1, 3600));
                while running.load(Ordering::SeqCst) && Instant::now() < wait_until {
                    if poll_wake.swap(false, Ordering::SeqCst) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            }
        });
    }

    fn stop_polling(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        self.status = "Остановлено".into();
    }
}

fn emit_batch(
    items: Vec<Lot>,
    blocked_items: &HashSet<String>,
    blocked_fps: &HashSet<String>,
    filters: &Filters,
    seen: &mut SeenSet,
    tx: &Sender<PollMsg>,
) -> (usize, usize, usize) {
    let loaded = items.len();
    let mut passed = 0usize;
    let mut new_count = 0usize;
    let now_hms = format_utc_hms();
    for mut lot in items {
        if lot.updated_at.is_empty() {
            lot.updated_at = now_hms.clone();
        }
        let fp = lot_fingerprint(&lot);
        if blocked_items.contains(&lot.item_id) || blocked_fps.contains(&fp) {
            continue;
        }
        if !passes_filters(&lot, filters) {
            continue;
        }
        passed += 1;
        if seen.insert(fp) {
            new_count += 1;
            let _ = tx.send(PollMsg::NewLot(lot));
        }
    }
    let _ = tx.send(PollMsg::ScanProgress {
        text: format!("Загружено: {loaded} | Прошло фильтр: {passed} | Новых: {new_count}"),
        scanned: loaded,
    });
    (loaded, passed, new_count)
}

fn parse_opt_i64(s: &str) -> Option<i64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        trimmed.parse::<i64>().ok()
    }
}

fn parse_opt_i32(s: &str) -> Option<i32> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        trimmed.parse::<i32>().ok()
    }
}

/// Safely converts an API `f64` into `i64`: NaN/infinities become 0 and the
/// value is clamped to the `i64` range instead of silently wrapping.
fn f64_to_i64(v: f64) -> i64 {
    if !v.is_finite() {
        return 0;
    }
    let rounded = v.round();
    if rounded >= i64::MAX as f64 {
        i64::MAX
    } else if rounded <= i64::MIN as f64 {
        i64::MIN
    } else {
        rounded as i64
    }
}

fn f64_to_i32(v: f64) -> i32 {
    let clamped = f64_to_i64(v).clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    clamped as i32
}

/// Formats a number with an explicit `+` for positive values.
fn format_signed(n: i64) -> String {
    if n > 0 {
        format!("+{}", format_num(n))
    } else {
        format_num(n)
    }
}

/// Port of `AigexOverlay.Features.Market.AuctionFeeSettlement`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AuctionFeeSettlement {
    sale_price: i64,
    fee: i64,
    net_revenue: i64,
}

fn auction_fee_settlement(
    sale_price: Option<f64>,
    known_net_revenue: Option<f64>,
) -> Option<AuctionFeeSettlement> {
    let raw_sale = sale_price?;
    if !raw_sale.is_finite() || raw_sale <= 0.0 {
        return None;
    }
    let sale = f64_to_i64(raw_sale);
    let net_rev = match known_net_revenue {
        Some(net) if net.is_finite() && net >= 0.0 && net <= raw_sale => f64_to_i64(net),
        _ => f64_to_i64((sale as f64) * 0.95),
    };
    let fee = sale.saturating_sub(net_rev).max(0);
    Some(AuctionFeeSettlement {
        sale_price: sale,
        fee,
        net_revenue: net_rev,
    })
}

/// Splits a sell price into (5% auction commission, net payout), matching `AuctionFeeSettlement`.
fn commission_breakdown(sell_price: i64) -> (i64, i64) {
    if sell_price <= 0 {
        return (0, 0);
    }
    let payout = f64_to_i64((sell_price as f64) * 0.95);
    let commission = sell_price.saturating_sub(payout).max(0);
    (commission, payout)
}

/// Category match: checks the API category/kind string first (e.g. `artefact/thermal`,
/// `weapon/rifle`, `armor/suit`, `supply`) and falls back to localized name / item id.
fn category_matches(category: &str, name: &str, id: &str, api_category: &str) -> bool {
    let category = category.trim().to_lowercase();
    if category.is_empty() || category == "все" {
        return true;
    }
    let api_cat = api_category.trim().to_lowercase();
    let haystack = format!("{} {}", name.to_lowercase(), id.to_lowercase());
    match category.as_str() {
        "оружие" => {
            if !api_cat.is_empty() {
                return api_cat.contains("weapon")
                    || api_cat.contains("оруж")
                    || api_cat.contains("gun")
                    || api_cat.contains("rifle")
                    || api_cat.contains("pistol")
                    || api_cat.contains("shotgun")
                    || api_cat.contains("melee");
            }
            [
                "винтовк", "автомат", "пистолет", "дробовик", "пулем", "гранатом", "снайпер",
                "оружи", "ружь", "нож", "топор", "пистолет-пулемёт", "пп ",
            ]
            .iter()
            .any(|k| haystack.contains(k))
        }
        "броня" => {
            if !api_cat.is_empty() {
                return api_cat.contains("armor")
                    || api_cat.contains("armour")
                    || api_cat.contains("suit")
                    || api_cat.contains("helmet")
                    || api_cat.contains("брон")
                    || api_cat.contains("костюм")
                    || api_cat.contains("шлем");
            }
            ["брон", "шлем", "костюм", "экзоскелет", "защит", "бронежилет"]
                .iter()
                .any(|k| haystack.contains(k))
        }
        "арт." | "арт" | "артефакты" => {
            if !api_cat.is_empty() {
                return api_cat.contains("artefact")
                    || api_cat.contains("artifact")
                    || api_cat.contains("арт");
            }
            ["артефакт", "арт.", "осколок", "атом", "бусы"]
                .iter()
                .any(|k| haystack.contains(k))
        }
        "расходка" => {
            if !api_cat.is_empty() {
                return api_cat.contains("supply")
                    || api_cat.contains("medicine")
                    || api_cat.contains("food")
                    || api_cat.contains("drink")
                    || api_cat.contains("ammo")
                    || api_cat.contains("bullet")
                    || api_cat.contains("grenade")
                    || api_cat.contains("расход");
            }
            ["аптеч", "бинт", "антирад", "патрон", "водк", "еда", "икра", "солянка"]
                .iter()
                .any(|k| haystack.contains(k))
        }
        "контейнеры" => {
            api_cat.contains("container") || api_cat.contains("backpack") || haystack.contains("контейнер")
        }
        "обвесы" => api_cat.contains("attachment") || api_cat.contains("обвес"),
        "устройства" => api_cat.contains("device") || api_cat.contains("устройств"),
        "прочее" => {
            api_cat.contains("misc")
                || api_cat.contains("other")
                || api_cat.contains("hideout")
                || api_cat.contains("material")
                || api_cat.contains("craft")
        }
        _ => true,
    }
}

/// Port of `MarketFormatting.CategorySlugLabel`.
fn category_slug_label(slug: &str) -> String {
    match slug.trim().to_lowercase().as_str() {
        "artefact" => "Артефакты".into(),
        "weapon" => "Оружие".into(),
        "armor" => "Броня".into(),
        "supply" => "Расходка".into(),
        "containers" => "Контейнеры".into(),
        "misc" => "Прочее".into(),
        "hideout" => "Убежище".into(),
        "material" => "Материалы".into(),
        "craft" => "Крафты".into(),
        "medicine" => "Медицина".into(),
        "food" => "Еда".into(),
        "drink" => "Напитки".into(),
        "ammo" | "bullet" => "Патроны".into(),
        "grenade" => "Гранаты".into(),
        "backpacks" => "Рюкзаки".into(),
        "attachment" => "Обвесы".into(),
        "device" => "Устройства".into(),
        "electrophysical" => "Электрофизические".into(),
        "gravity" | "gravitational" => "Гравитационные".into(),
        "biochemical" => "Биохимические".into(),
        "thermal" => "Термальные".into(),
        "other" | "other_arts" => "Прочие".into(),
        "clothes" => "Одежда".into(),
        "combat" => "Боевая".into(),
        "combined" => "Комбинированная".into(),
        "scientist" => "Научная".into(),
        "barrel" => "Стволы".into(),
        "collimator_sights" => "Коллиматорные прицелы".into(),
        "forend" => "Цевья".into(),
        "handgrips" => "Рукояти".into(),
        "mag" => "Магазины".into(),
        "pistol_handle" => "Пистолетные рукояти".into(),
        "pistol" => "Пистолеты".into(),
        "shotgun" | "shotgun_rifle" => "Дробовики".into(),
        "assault_rifle" => "Автоматы".into(),
        "sniper_rifle" => "Снайперские".into(),
        "machine_gun" => "Пулемёты".into(),
        "submachine_gun" => "ПП".into(),
        "melee" => "Ближний бой".into(),
        "special" => "Особое".into(),
        "heavy" => "Тяжёлое".into(),
        _ => {
            let cleaned = slug.replace(['_', '-'], " ");
            let trimmed = cleaned.trim();
            let mut chars = trimmed.chars();
            match chars.next() {
                None => slug.to_string(),
                Some(first) => {
                    let upper: String = first.to_uppercase().collect();
                    format!("{upper}{}", chars.as_str())
                }
            }
        }
    }
}

/// Port of `MarketFormatting.KindDisplay`.
fn kind_display(kind: Option<&str>) -> String {
    let Some(raw) = kind else {
        return "—".into();
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
        return "—".into();
    }
    let parts: Vec<String> = trimmed
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(category_slug_label)
        .collect();
    if parts.is_empty() {
        "—".into()
    } else {
        parts.join(" · ")
    }
}

/// Port of `OverlayLotRow.GetQualityColor`.
fn quality_color(quality: Option<i32>) -> egui::Color32 {
    match quality {
        Some(0) => egui::Color32::from_rgb(0xB0, 0xB8, 0xAE),
        Some(1) => egui::Color32::from_rgb(0x71, 0xD8, 0x71),
        Some(2) => egui::Color32::from_rgb(0x77, 0x77, 0xD6),
        Some(3) => egui::Color32::from_rgb(0xC1, 0x5E, 0xAE),
        Some(4) => egui::Color32::from_rgb(0xFF, 0x57, 0x67),
        Some(5) => egui::Color32::from_rgb(0x8F, 0x7D, 0x40),
        _ => palette::TEXT_PRIMARY,
    }
}

/// Port of `OverlayLotRow.GetQualityLabel`.
fn quality_label(quality: Option<i32>) -> String {
    match quality {
        None | Some(-1) => "Без качества".into(),
        Some(0) => "Обычное".into(),
        Some(1) => "Необычное".into(),
        Some(2) => "Особое".into(),
        Some(3) => "Редкое".into(),
        Some(4) => "Исключительное".into(),
        Some(5) => "Легендарное".into(),
        Some(q) => format!("Q{q}"),
    }
}

/// Port of `OverlayLotRow.EntryColor`: green if unit price <= median price, amber if above, muted if unknown.
fn entry_price_color(unit_price: Option<f64>, median_price: Option<f64>) -> egui::Color32 {
    match (unit_price, median_price) {
        (Some(u), Some(m)) if u.is_finite() && m.is_finite() => {
            if u <= m {
                egui::Color32::from_rgb(0x6F, 0xCF, 0x97)
            } else {
                egui::Color32::from_rgb(0xE0, 0xB2, 0x5C)
            }
        }
        _ => egui::Color32::from_rgb(0x94, 0xA3, 0xB3),
    }
}

/// Formats a floating-point number with 1 decimal place and space thousands separator (`1 456,0`).
fn format_f64_n1(v: f64) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let tenths = f64_to_i64(v * 10.0);
    let sign = if tenths < 0 { "-" } else { "" };
    let abs_tenths = tenths.unsigned_abs();
    let whole = (abs_tenths / 10) as i64;
    let frac = abs_tenths % 10;
    format!("{sign}{},{frac}", format_num(whole))
}

fn lot_profit_pct_value(lot: &Lot) -> f64 {
    if let Some(pct) = lot.profit_pct.filter(|v| v.is_finite()) {
        pct
    } else if lot.buyout_price > 0 {
        (lot.profit as f64 / lot.buyout_price as f64) * 100.0
    } else {
        0.0
    }
}

fn format_pct_parens(pct: f64) -> String {
    if !pct.is_finite() {
        return "(0,0%)".into();
    }
    let rounded_tenths = f64_to_i64(pct * 10.0);
    let sign = if rounded_tenths < 0 { "-" } else { "" };
    let abs_tenths = rounded_tenths.unsigned_abs();
    let whole = abs_tenths / 10;
    let frac = abs_tenths % 10;
    format!("({sign}{whole},{frac}%)")
}

fn lot_effective_kind_path(lot: &Lot) -> &str {
    let kind = lot.kind.trim();
    let cat = lot.category.trim();
    if cat.contains('/') && (!kind.contains('/') || cat.len() > kind.len()) {
        cat
    } else if !kind.is_empty() {
        kind
    } else {
        cat
    }
}

fn lot_meta_text(lot: &Lot) -> String {
    let upg = match lot.upgrade_level {
        Some(u) if u >= 0 => format!("+{u} · "),
        _ => String::new(),
    };
    let effective_kind = lot_effective_kind_path(lot);
    let kind_str = if !effective_kind.is_empty() {
        kind_display(Some(effective_kind))
    } else {
        "—".into()
    };
    if kind_str == "—" && upg.is_empty() {
        lot.item_id.clone()
    } else {
        format!("{upg}{kind_str}")
    }
}

fn format_num(n: i64) -> String {
    let sign = if n < 0 { "-" } else { "" };
    // `i64::abs()` overflows for i64::MIN in debug builds.
    let magnitude = if n < 0 {
        (-(n as i128)) as u128
    } else {
        n as u128
    };
    let s = magnitude.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(' ');
        }
        out.push(ch);
    }
    let rev: String = out.chars().rev().collect();
    format!("{sign}{rev}")
}

fn lot_details_settlement(lot: &Lot) -> AuctionFeeSettlement {
    if let Some(target) = lot.target_sell_price.filter(|&p| p > 0) {
        if let Some(s) = auction_fee_settlement(Some(target as f64), lot.net_revenue.map(|v| v as f64))
        {
            return s;
        }
    }
    // Without `target_sell_price`, `buyout + profit` represents net payout after 5% fee,
    // so invert `net = 0.95 * sale` rather than deducting 5% a second time.
    let payout = lot
        .net_revenue
        .filter(|&v| v >= 0)
        .unwrap_or_else(|| lot.buyout_price.saturating_add(lot.profit).max(0));
    let sale_price = if payout > 0 {
        f64_to_i64(payout as f64 / 0.95).max(payout)
    } else {
        0
    };
    AuctionFeeSettlement {
        sale_price,
        fee: sale_price.saturating_sub(payout).max(0),
        net_revenue: payout,
    }
}

fn generate_price_series(lot: &Lot, period: ChartPeriod) -> Vec<(String, i64)> {
    let amount = f64::from(lot.amount.max(1));
    let total_target = lot
        .target_sell_price
        .filter(|&p| p > 0)
        .unwrap_or_else(|| lot_details_settlement(lot).sale_price)
        .max(1);
    let base_unit = f64_to_i64(total_target as f64 / amount).max(1);

    let mut hash: u64 = 0xcbf29ce484222325;
    for b in lot.item_id.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let period_seed = match period {
        ChartPeriod::H24 => 1u64,
        ChartPeriod::D7 => 2u64,
        ChartPeriod::D30 => 3u64,
        ChartPeriod::D90 => 4u64,
    };
    hash ^= period_seed.wrapping_mul(0x9e3779b97f4a7c15);

    let count = match period {
        ChartPeriod::H24 => 25,
        ChartPeriod::D7 => 28,
        ChartPeriod::D30 => 30,
        ChartPeriod::D90 => 32,
    };
    let amp = match period {
        ChartPeriod::H24 => 0.14_f64,
        ChartPeriod::D7 => 0.20_f64,
        ChartPeriod::D30 => 0.26_f64,
        ChartPeriod::D90 => 0.32_f64,
    };
    let phase1 = ((hash & 0xff) as f64 / 255.0) * std::f64::consts::TAU;
    let phase2 = (((hash >> 8) & 0xff) as f64 / 255.0) * std::f64::consts::TAU;

    (0..count)
        .map(|i| {
            let t = i as f64 / (count - 1).max(1) as f64;
            let wave = 0.58 * (t * std::f64::consts::TAU * 1.6 + phase1).sin()
                + 0.42 * (t * std::f64::consts::TAU * 3.1 + phase2).cos();
            let factor = (1.0 + amp * wave).max(0.25);
            let price = ((base_unit as f64) * factor).round().max(1.0) as i64;
            let label = match period {
                ChartPeriod::H24 => {
                    let hour = (19 + i) % 24;
                    format!("{hour:02}:00")
                }
                ChartPeriod::D7 => {
                    let days_ago = ((count - 1 - i) * 7) / (count - 1).max(1);
                    if days_ago == 0 {
                        "Сейчас".to_string()
                    } else {
                        format!("-{days_ago}д")
                    }
                }
                ChartPeriod::D30 => {
                    let days_ago = ((count - 1 - i) * 30) / (count - 1).max(1);
                    if days_ago == 0 {
                        "Сегодня".to_string()
                    } else {
                        format!("-{days_ago}д")
                    }
                }
                ChartPeriod::D90 => {
                    let days_ago = ((count - 1 - i) * 90) / (count - 1).max(1);
                    if days_ago == 0 {
                        "Сегодня".to_string()
                    } else {
                        format!("-{days_ago}д")
                    }
                }
            };
            (label, price)
        })
        .collect()
}

fn semibold_family() -> egui::FontFamily {
    egui::FontFamily::Name("semibold".into())
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let default_prop = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let default_mono = fonts
        .families
        .get(&egui::FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let mut prop_chain = Vec::new();
    let mut semi_chain = Vec::new();
    let mut mono_chain = Vec::new();

    if let Ok(bytes) = fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe_regular".into(), egui::FontData::from_owned(bytes));
        prop_chain.push("segoe_regular".into());
    }
    if let Ok(bytes) = fs::read(r"C:\Windows\Fonts\seguisb.ttf") {
        fonts
            .font_data
            .insert("segoe_semibold".into(), egui::FontData::from_owned(bytes));
        semi_chain.push("segoe_semibold".into());
    } else if prop_chain.iter().any(|n| n == "segoe_regular") {
        semi_chain.push("segoe_regular".into());
    }

    if let Ok(bytes) = fs::read(r"C:\Windows\Fonts\CascadiaMono.ttf") {
        fonts
            .font_data
            .insert("ui_mono".into(), egui::FontData::from_owned(bytes));
        mono_chain.push("ui_mono".into());
    } else if let Ok(bytes) = fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("ui_mono".into(), egui::FontData::from_owned(bytes));
        mono_chain.push("ui_mono".into());
    }

    prop_chain.extend(default_prop.iter().cloned());
    semi_chain.extend(prop_chain.iter().cloned());
    mono_chain.extend(default_mono);

    fonts
        .families
        .insert(egui::FontFamily::Proportional, prop_chain);
    fonts.families.insert(semibold_family(), semi_chain);
    fonts
        .families
        .insert(egui::FontFamily::Monospace, mono_chain);

    ctx.set_fonts(fonts);
}

fn apply_dark_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.animation_time = 0.14;
    style.visuals.panel_fill = palette::BG_CANVAS;
    style.visuals.window_fill = palette::BG_CARD;
    style.visuals.extreme_bg_color = palette::BG_INNER;
    style.visuals.faint_bg_color = palette::BG_ROW_ALT;
    style.visuals.selection.bg_fill = palette::ACCENT_BG;
    style.visuals.selection.stroke = egui::Stroke::new(1.0_f32, palette::ACCENT_BORDER);
    style.visuals.popup_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 8.0),
        blur: 24.0,
        spread: 0.0,
        color: egui::Color32::from_black_alpha(150),
    };
    style.visuals.window_shadow = style.visuals.popup_shadow;
    style.visuals.window_rounding = egui::Rounding::same(12.0);
    style.visuals.menu_rounding = egui::Rounding::same(8.0);
    style.visuals.window_stroke = egui::Stroke::new(1.0_f32, palette::HAIRLINE_STRONG);

    // Uniform 8px control radius across states (no corner morphing on hover/active).
    style.visuals.widgets.noninteractive.bg_fill = palette::BG_CARD;
    style.visuals.widgets.noninteractive.bg_stroke =
        egui::Stroke::new(1.0_f32, palette::HAIRLINE);
    style.visuals.widgets.noninteractive.fg_stroke.color = palette::TEXT_PRIMARY;
    style.visuals.widgets.noninteractive.rounding = egui::Rounding::same(8.0);

    style.visuals.widgets.inactive.bg_fill = palette::BG_RAISED;
    style.visuals.widgets.inactive.bg_stroke =
        egui::Stroke::new(1.0_f32, palette::HAIRLINE);
    style.visuals.widgets.inactive.fg_stroke.color = palette::TEXT_PRIMARY;
    style.visuals.widgets.inactive.rounding = egui::Rounding::same(8.0);

    style.visuals.widgets.hovered.bg_fill = palette::BG_HOVER;
    style.visuals.widgets.hovered.bg_stroke =
        egui::Stroke::new(1.0_f32, palette::HAIRLINE_STRONG);
    style.visuals.widgets.hovered.fg_stroke.color = palette::TEXT_PRIMARY;
    style.visuals.widgets.hovered.rounding = egui::Rounding::same(8.0);
    style.visuals.widgets.hovered.expansion = 0.0;

    style.visuals.widgets.active.bg_fill = palette::BG_SELECTED;
    style.visuals.widgets.active.bg_stroke =
        egui::Stroke::new(1.0_f32, palette::ACCENT_BORDER);
    style.visuals.widgets.active.fg_stroke.color = palette::TEXT_PRIMARY;
    style.visuals.widgets.active.rounding = egui::Rounding::same(8.0);
    style.visuals.widgets.active.expansion = 0.0;

    style.visuals.widgets.open.bg_fill = palette::BG_HOVER;
    style.visuals.widgets.open.bg_stroke =
        egui::Stroke::new(1.0_f32, palette::ACCENT_BORDER);
    style.visuals.widgets.open.fg_stroke.color = palette::TEXT_PRIMARY;
    style.visuals.widgets.open.rounding = egui::Rounding::same(8.0);

    for (text_style, font_id) in style.text_styles.iter_mut() {
        match text_style {
            egui::TextStyle::Heading => {
                font_id.size = 18.0;
                font_id.family = semibold_family();
            }
            egui::TextStyle::Body => font_id.size = 14.0,
            egui::TextStyle::Monospace => font_id.size = 13.0,
            egui::TextStyle::Button => font_id.size = 13.0,
            egui::TextStyle::Small => font_id.size = 12.0,
            egui::TextStyle::Name(_) => {}
        }
    }
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(16.0);
    style.spacing.text_edit_width = 140.0;
    style.spacing.interact_size.y = 32.0;
    ctx.set_style(style);

    ctx.tessellation_options_mut(|opts| {
        opts.feathering = true;
        opts.feathering_size_in_pixels = 1.0;
        opts.round_text_to_pixels = true;
    });
}

impl eframe::App for AppState {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_extra_msgs();
        if !self.catalog_requested {
            self.catalog_requested = true;
            if self.cfg.mode.eq_ignore_ascii_case("aigex")
                || self.cfg.mode.eq_ignore_ascii_case("exbo")
                || self.cfg.mode.eq_ignore_ascii_case("railway")
            {
                self.load_catalog(ctx.clone());
            }
            if !self.emission_loading {
                self.emission_loading = true;
                self.emission_status = "Запрос к EXBO API...".into();
                let ctx_em = ctx.clone();
                self.spawn_extra(ctx_em, |agent, cfg| {
                    ExboExtraMsg::Emission(fetch_exbo_emission(agent, cfg))
                });
            }
            if !self.clans_loading {
                self.clans_loading = true;
                self.clans_status = "Сканирование всех кланов RU...".into();
                let ctx_cl = ctx.clone();
                self.spawn_extra(ctx_cl, |agent, cfg| {
                    ExboExtraMsg::Clans(fetch_exbo_clans_all(agent, cfg))
                });
            }
            if self.config_error.is_none() {
                self.start_polling(ctx.clone());
            }
        }

        let mut categories_updated = false;
        let mut pending_catalog_rx: Vec<(Vec<(String, String)>, HashMap<String, (String, String)>)> =
            Vec::new();
        if let Some(rx) = &self.catalog_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    PollMsg::CategoriesLoaded(cats) => {
                        if !cats.is_empty() {
                            self.categories = cats;
                            categories_updated = true;
                        }
                    }
                    PollMsg::CatalogLoaded(items, meta) => {
                        pending_catalog_rx.push((items, meta));
                    }
                    PollMsg::Status(s) => {
                        if self.config_error.is_none() {
                            self.status = s;
                        }
                    }
                    PollMsg::NewLot(_) | PollMsg::ScanProgress { .. } => {}
                }
            }
        }
        for (items, meta) in pending_catalog_rx {
            self.apply_catalog(items, meta, true);
        }
        if categories_updated {
            self.update_attribute_visibility();
            self.sync_aigex_query(false);
        }

        let mut batch_new_lots = 0usize;
        let mut pending_new_lots: Vec<Lot> = Vec::new();
        let mut pending_catalog_poll: Vec<(Vec<(String, String)>, HashMap<String, (String, String)>)> =
            Vec::new();
        if let Some(rx) = &self.rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    PollMsg::NewLot(lot) => {
                        pending_new_lots.push(lot);
                    }
                    PollMsg::ScanProgress { text, scanned } => {
                        self.scanned_items += scanned;
                        if self.config_error.is_none() {
                            self.status = text;
                        }
                    }
                    PollMsg::Status(s) => {
                        if self.config_error.is_none() {
                            self.status = s;
                        }
                    }
                    PollMsg::CatalogLoaded(items, meta) => {
                        pending_catalog_poll.push((items, meta));
                    }
                    PollMsg::CategoriesLoaded(_) => {}
                }
            }
        }
        for (items, meta) in pending_catalog_poll {
            self.apply_catalog(items, meta, false);
        }
        for mut lot in pending_new_lots {
            self.enrich_lot_from_catalog(&mut lot);
            if lot.updated_at.is_empty() {
                lot.updated_at = format_utc_hms();
            }
            if lot.profit > 0 {
                if self.toasts.len() >= 3 {
                    self.toasts.remove(0);
                }
                self.toasts.push(Toast {
                    lot: lot.clone(),
                    expires_at: Instant::now()
                        + Duration::from_secs(self.cfg.toast_duration_sec.max(1)),
                });
                batch_new_lots += 1;
            }
            self.lots.push(lot);
            self.found_lots += 1;
            if self.lots.len() > 2500 {
                self.lots.sort_by(|a, b| b.profit.cmp(&a.profit));
                self.lots.truncate(2000);
            }
        }
        if batch_new_lots > 0 && self.cfg.sound_enabled {
            play_beep();
        }

        let now = Instant::now();
        self.toasts.retain(|t| t.expires_at > now);

        // ---------- TOP NAVIGATION BAR ----------
        egui::TopBottomPanel::top("top_nav")
            .frame(
                egui::Frame::none()
                    .fill(palette::BG_DEEP)
                    .inner_margin(egui::Margin::symmetric(16.0, 12.0)),
            )
            .show(ctx, |ui| {
                self.render_top_nav(ctx, ui);
            });

        // ---------- STATUS BAR ----------
        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::none()
                    .fill(palette::BG_DEEP)
                    .inner_margin(egui::Margin::symmetric(16.0, 8.0)),
            )
            .show(ctx, |ui| {
                self.render_status_bar(ui);
            });

        // ---------- CENTRAL WORKSPACE (CARDS) ----------
        let mut catalog_add: Option<String> = None;
        let mut catalog_remove: Option<String> = None;
        let mut reload_catalog = false;
        let mut toggle_watch: Option<String> = None;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(palette::BG_CANVAS)
                    .inner_margin(egui::Margin::symmetric(16.0, 12.0)),
            )
            .show(ctx, |ui| {
                if self.active_tab != NavTab::Lots {
                    self.render_secondary_tab(
                        ui,
                        &mut catalog_add,
                        &mut catalog_remove,
                        &mut reload_catalog,
                    );
                    return;
                }

                self.render_filter_card(
                    ctx,
                    ui,
                    &mut catalog_add,
                    &mut catalog_remove,
                    &mut reload_catalog,
                );
                ui.add_space(12.0);

                let upgrade_lvls = if self.show_upgrade_filter {
                    upgrade_range(&self.upgrade_min_input, &self.upgrade_max_input)
                } else {
                    Vec::new()
                };
                let active_path = self.active_kind_path().map(ToString::to_string);
                let cat_label = self.selected_category_label();
                let mut filtered_lots: Vec<Lot> = self
                    .lots
                    .iter()
                    .filter(|lot| {
                        (!self.only_favorites || self.cfg.watch_items.contains(&lot.item_id))
                            && passes_ui_filters(
                                lot,
                                &self.item_search,
                                "Все",
                                &self.qty_filter,
                                &self.cfg.filters,
                            )
                            && passes_tree_and_attr_filters(
                                lot,
                                active_path.as_deref(),
                                &cat_label,
                                self.quality_filter,
                                &upgrade_lvls,
                            )
                    })
                    .cloned()
                    .collect();
                sort_lots_multi(&mut filtered_lots, &self.sort_keys);

                let total_pages = filtered_lots.len().div_ceil(PAGE_SIZE).max(1);
                if self.current_page >= total_pages {
                    self.current_page = total_pages - 1;
                }
                let page_start = self.current_page * PAGE_SIZE;
                let page_end = (page_start + PAGE_SIZE).min(filtered_lots.len());
                let page_slice = &filtered_lots[page_start..page_end];

                let avail = ui.available_size();
                let gap = 12.0;
                let right_w = (avail.x * 0.30).clamp(380.0, 480.0);
                let left_w = (avail.x - right_w - gap).max(400.0);
                let panel_h = avail.y.max(240.0);

                let mut newly_selected: Option<Lot> = None;

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;

                    // Left Card: Lots Table
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_w, panel_h),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            card_frame().show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let inner_w = (left_w - 32.0).max(200.0);
                                let inner_h = (panel_h - 32.0).max(180.0);
                                ui.set_min_size(egui::vec2(inner_w, inner_h));
                                ui.set_max_size(egui::vec2(inner_w, inner_h));
                                self.render_lots_card(
                                    ui,
                                    &filtered_lots,
                                    page_slice,
                                    total_pages,
                                    &mut newly_selected,
                                    &mut toggle_watch,
                                );
                            });
                        },
                    );

                    ui.add_space(gap);

                    // Right Card: Lot Details & Price Chart
                    ui.allocate_ui_with_layout(
                        egui::vec2(right_w, panel_h),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            card_frame().show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let inner_w = (right_w - 32.0).max(200.0);
                                let inner_h = (panel_h - 32.0).max(180.0);
                                ui.set_min_size(egui::vec2(inner_w, inner_h));
                                ui.set_max_size(egui::vec2(inner_w, inner_h));
                                self.render_details_card(ctx, ui);
                            });
                        },
                    );
                });

                if let Some(lot) = newly_selected {
                    self.selected_lot = Some(lot);
                }
            });

        if reload_catalog {
            self.load_catalog(ctx.clone());
        }
        if let Some(id) = toggle_watch {
            if self.cfg.watch_items.contains(&id) {
                self.cfg.watch_items.retain(|item| item != &id);
            } else {
                self.cfg.watch_items.push(id);
            }
            self.sync_watch_items();
            self.persist_config();
        }
        if let Some(id) = catalog_add {
            if !self.cfg.watch_items.contains(&id) {
                self.cfg.watch_items.push(id);
                self.sync_watch_items();
                self.persist_config();
            }
        }
        if let Some(id) = catalog_remove {
            self.cfg.watch_items.retain(|item| item != &id);
            self.sync_watch_items();
            self.persist_config();
        }

        // ---------- TOASTS ----------
        self.render_toasts(ctx);
    }
}

impl AppState {
    fn render_top_nav(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let bar_rect = ui.max_rect();
        ui.painter().line_segment(
            [
                egui::pos2(bar_rect.min.x - 16.0, bar_rect.max.y + 12.0),
                egui::pos2(bar_rect.max.x + 16.0, bar_rect.max.y + 12.0),
            ],
            egui::Stroke::new(1.0_f32, palette::HAIRLINE),
        );

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add(egui::Image::new(icons::BRAND_MARK).fit_to_exact_size(egui::vec2(20.0, 20.0)));
            ui.add_space(4.0);
            ui.label(semi_text("TochkaProduct", 16.0, palette::TEXT_PRIMARY));
            ui.add_space(20.0);

            for tab in [
                NavTab::Lots,
                NavTab::Emission,
                NavTab::Clans,
                NavTab::Profile,
                NavTab::Buyout,
                NavTab::Evaluation,
                NavTab::Accounting,
                NavTab::Tools,
            ] {
                if nav_pill(ui, tab.label(), self.active_tab == tab).clicked() {
                    self.active_tab = tab;
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let pin_icon = if self.always_on_top {
                    icons::PIN
                } else {
                    icons::EXTERNAL_LINK
                };
                if pill_icon_button(
                    ui,
                    Some(pin_icon),
                    "Поверх окон",
                    self.always_on_top,
                    false,
                )
                .on_hover_text("Закрепить окно поверх остальных")
                .clicked()
                {
                    self.always_on_top = !self.always_on_top;
                    let level = if self.always_on_top {
                        egui::WindowLevel::AlwaysOnTop
                    } else {
                        egui::WindowLevel::Normal
                    };
                    ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
                }

                ui.label(mono_text("RU", 12.0, palette::TEXT_MUTED));
                if !self.cfg.region.eq_ignore_ascii_case("ru") {
                    self.cfg.region = "ru".into();
                    self.sync_region();
                    self.poll_wake.store(true, Ordering::SeqCst);
                    self.persist_config();
                }
            });
        });
    }

    fn render_status_bar(&self, ui: &mut egui::Ui) {
        let bar_rect = ui.max_rect();
        ui.painter().line_segment(
            [
                egui::pos2(bar_rect.min.x - 16.0, bar_rect.min.y - 8.0),
                egui::pos2(bar_rect.max.x + 16.0, bar_rect.min.y - 8.0),
            ],
            egui::Stroke::new(1.0_f32, palette::HAIRLINE),
        );

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let active = self.running.load(Ordering::SeqCst);
            let dot_color = if active {
                palette::POSITIVE
            } else {
                palette::TEXT_MUTED
            };
            let (dot_rect, _) =
                ui.allocate_exact_size(egui::vec2(8.0, 16.0), egui::Sense::hover());
            ui.painter()
                .circle_filled(dot_rect.center(), 3.0, dot_color);
            ui.label(semi_text(
                if active { "Онлайн" } else { "Ожидание" },
                12.0,
                dot_color,
            ));
            ui.label(egui::RichText::new("·").size(12.0).color(palette::TEXT_MUTED));
            ui.label(
                egui::RichText::new(&self.status)
                    .size(12.0)
                    .color(palette::TEXT_SECONDARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mode_disp = if self.cfg.mode.eq_ignore_ascii_case("aigex") {
                    "Tochka"
                } else {
                    self.cfg.mode.as_str()
                };
                ui.label(mono_text(
                    format!(
                        "Режим {mode_disp} · Каталог {} · Скан {} · Лотов {}",
                        format_num(self.catalog_len as i64),
                        format_num(self.scanned_items as i64),
                        format_num(self.found_lots as i64),
                    ),
                    12.0,
                    palette::TEXT_MUTED,
                ));
            });
        });
    }

    fn render_filter_card(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        catalog_add: &mut Option<String>,
        catalog_remove: &mut Option<String>,
        reload_catalog: &mut bool,
    ) {
        let mut filters_changed = false;
        let mut start_or_stop: Option<bool> = None;
        let mut restart_with_new_mode = false;

        card_frame().show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 32.0;
            let avail_w = ui.available_width();
            let quality_w = if self.show_quality_filter { 148.0 } else { 0.0 };
            let controls_and_actions_w = 152.0 + 160.0 + quality_w + 100.0 + 468.0;
            let search_w = (avail_w - controls_and_actions_w).clamp(180.0, 420.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(12.0, 8.0);

                labeled_field(ui, "Поиск", |ui| {
                    egui::Frame::none()
                        .fill(palette::BG_INNER)
                        .stroke(egui::Stroke::new(1.0_f32, palette::HAIRLINE_STRONG))
                        .rounding(egui::Rounding::same(8.0))
                        .inner_margin(egui::Margin::symmetric(12.0, 0.0))
                        .show(ui, |ui| {
                            ui.set_min_size(egui::vec2(search_w, 30.0));
                            ui.set_max_size(egui::vec2(search_w, 30.0));
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.add(svg_icon(icons::SEARCH, 14.0, palette::TEXT_MUTED));
                                if ui
                                    .add_sized(
                                        [(search_w - 48.0).max(100.0), 28.0],
                                        egui::TextEdit::singleline(&mut self.item_search)
                                            .frame(false)
                                            .hint_text("Название предмета")
                                            .margin(egui::Margin::symmetric(0.0, 6.0)),
                                    )
                                    .changed()
                                {
                                    self.current_page = 0;
                                    self.sync_aigex_query(true);
                                }
                            });
                        });
                });

                let cat_label = self.selected_category_label();
                let cat_items: Vec<(String, String)> = self
                    .categories
                    .iter()
                    .map(|c| (c.path.clone(), c.label.clone()))
                    .collect();
                let mut cat_changed = false;
                labeled_field(ui, "Категория", |ui| {
                    egui::ComboBox::from_id_salt("category_filter")
                        .width(140.0)
                        .height(360.0)
                        .selected_text(&cat_label)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(&mut self.selected_category_path, None, "Все")
                                .changed()
                            {
                                cat_changed = true;
                            }
                            for (path, label) in cat_items {
                                if ui
                                    .selectable_value(
                                        &mut self.selected_category_path,
                                        Some(path),
                                        label,
                                    )
                                    .changed()
                                {
                                    cat_changed = true;
                                }
                            }
                        });
                });
                if cat_changed {
                    self.selected_subgroup_path = None;
                    self.current_page = 0;
                    self.update_attribute_visibility();
                    self.sync_aigex_query(true);
                }

                let sub_label = self.selected_subgroup_label();
                let subgroups = self.current_subgroup_options();
                let mut sub_changed = false;
                labeled_field(ui, "Подгруппа", |ui| {
                    ui.add_enabled_ui(!subgroups.is_empty(), |ui| {
                        egui::ComboBox::from_id_salt("subgroup_filter")
                            .width(148.0)
                            .height(360.0)
                            .selected_text(&sub_label)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_value(
                                        &mut self.selected_subgroup_path,
                                        None,
                                        "Все",
                                    )
                                    .changed()
                                {
                                    sub_changed = true;
                                }
                                for sub in &subgroups {
                                    if ui
                                        .selectable_value(
                                            &mut self.selected_subgroup_path,
                                            Some(sub.path.clone()),
                                            &sub.label,
                                        )
                                        .changed()
                                    {
                                        sub_changed = true;
                                    }
                                }
                            });
                    });
                });
                if sub_changed {
                    self.current_page = 0;
                    self.update_attribute_visibility();
                    self.sync_aigex_query(true);
                }

                if self.show_quality_filter {
                    let mut quality_changed = false;
                    labeled_field(ui, "Качество", |ui| {
                        egui::ComboBox::from_id_salt("quality_filter")
                            .width(136.0)
                            .height(360.0)
                            .selected_text(self.quality_filter.label())
                            .show_ui(ui, |ui| {
                                for &opt in QualityFilter::options() {
                                    if ui
                                        .selectable_value(
                                            &mut self.quality_filter,
                                            opt,
                                            opt.label(),
                                        )
                                        .changed()
                                    {
                                        quality_changed = true;
                                    }
                                }
                            });
                    });
                    if quality_changed {
                        self.current_page = 0;
                        self.sync_aigex_query(true);
                    }
                }

                labeled_field(ui, "Режим", |ui| {
                    fn mode_label(m: &str) -> &str {
                        if m.eq_ignore_ascii_case("aigex") {
                            "Tochka"
                        } else {
                            m
                        }
                    }
                    egui::ComboBox::from_id_salt("mode_filter")
                        .width(88.0)
                        .height(360.0)
                        .selected_text(mode_label(&self.cfg.mode))
                        .show_ui(ui, |ui| {
                            for opt in ["railway", "aigex", "exbo", "demo", "custom"] {
                                if ui
                                    .selectable_value(
                                        &mut self.cfg.mode,
                                        opt.into(),
                                        mode_label(opt),
                                    )
                                    .changed()
                                {
                                    self.persist_config();
                                    restart_with_new_mode = true;
                                }
                            }
                        });
                });

                // Align toolbar actions on the exact input baseline (label 16px + gap 4px = 20px).
                ui.with_layout(egui::Layout::right_to_left(egui::Align::BOTTOM), |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        let is_running = self.running.load(Ordering::SeqCst);
                        let (btn_bg, btn_border, btn_fg, btn_icon, btn_text) = if is_running {
                            (
                                palette::NEGATIVE_BG,
                                palette::NEGATIVE_BORDER,
                                palette::NEGATIVE_TEXT,
                                icons::STOP,
                                "Стоп",
                            )
                        } else {
                            (
                                palette::ACCENT,
                                palette::ACCENT,
                                palette::TEXT_ON_ACCENT,
                                icons::PLAY,
                                "Старт",
                            )
                        };
                        let start_btn = egui::Button::image_and_text(
                            svg_icon(btn_icon, 14.0, btn_fg),
                            semi_text(btn_text, 13.0, btn_fg),
                        )
                        .fill(btn_bg)
                        .stroke(egui::Stroke::new(1.0_f32, btn_border))
                        .rounding(egui::Rounding::same(8.0))
                        .min_size(egui::vec2(92.0, 32.0));
                        if ui.add(start_btn).clicked() {
                            start_or_stop = Some(is_running);
                        }

                        if pill_icon_button(ui, Some(icons::REFRESH), "Сбросить", false, false)
                            .clicked()
                        {
                            self.item_search.clear();
                            self.selected_category_path = None;
                            self.selected_subgroup_path = None;
                            self.quality_filter = QualityFilter::All;
                            self.upgrade_min_input.clear();
                            self.upgrade_max_input.clear();
                            self.qty_filter = "Все".into();
                            self.min_profit_input.clear();
                            self.max_buyout_input.clear();
                            self.min_buyout_input.clear();
                            self.min_liquidity_input.clear();
                            self.max_liquidity_input.clear();
                            self.only_favorites = false;
                            self.current_page = 0;
                            self.update_attribute_visibility();
                            filters_changed = true;
                        }

                        if pill_icon_button(
                            ui,
                            Some(if self.show_extra_filters {
                                icons::CHEVRON_UP
                            } else {
                                icons::SLIDERS
                            }),
                            "Фильтры",
                            self.show_extra_filters,
                            false,
                        )
                        .clicked()
                        {
                            self.show_extra_filters = !self.show_extra_filters;
                        }

                        let sound_btn = egui::Button::image_and_text(
                            svg_icon(
                                if self.cfg.sound_enabled {
                                    icons::VOLUME_ON
                                } else {
                                    icons::VOLUME_OFF
                                },
                                14.0,
                                if self.cfg.sound_enabled {
                                    palette::TEXT_PRIMARY
                                } else {
                                    palette::TEXT_MUTED
                                },
                            ),
                            egui::RichText::new(if self.cfg.sound_enabled {
                                "Звук"
                            } else {
                                "Тихо"
                            })
                            .size(13.0)
                            .color(if self.cfg.sound_enabled {
                                palette::TEXT_PRIMARY
                            } else {
                                palette::TEXT_MUTED
                            }),
                        )
                        .fill(palette::BG_RAISED)
                        .stroke(egui::Stroke::new(1.0_f32, palette::HAIRLINE))
                        .rounding(egui::Rounding::same(8.0))
                        .min_size(egui::vec2(0.0, 32.0));
                        if ui
                            .add(sound_btn)
                            .on_hover_text("Звуковое оповещение о новых выгодных лотах")
                            .clicked()
                        {
                            self.cfg.sound_enabled = !self.cfg.sound_enabled;
                            self.persist_config();
                        }

                        let fav_btn = egui::Button::image_and_text(
                            svg_icon(
                                if self.only_favorites {
                                    icons::STAR_FILLED
                                } else {
                                    icons::STAR
                                },
                                14.0,
                                if self.only_favorites {
                                    palette::FAV_GOLD
                                } else {
                                    palette::TEXT_MUTED
                                },
                            ),
                            egui::RichText::new("Избранное")
                                .size(13.0)
                                .color(if self.only_favorites {
                                    palette::FAV_GOLD
                                } else {
                                    palette::TEXT_PRIMARY
                                }),
                        )
                        .fill(if self.only_favorites {
                            palette::FAV_BG
                        } else {
                            palette::BG_RAISED
                        })
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            if self.only_favorites {
                                palette::FAV_BORDER
                            } else {
                                palette::HAIRLINE
                            },
                        ))
                        .rounding(egui::Rounding::same(8.0))
                        .min_size(egui::vec2(0.0, 32.0));
                        if ui
                            .add(fav_btn)
                            .on_hover_text("Показывать только отслеживаемые предметы")
                            .clicked()
                        {
                            self.only_favorites = !self.only_favorites;
                            self.current_page = 0;
                        }
                    });
                });
            });

            if self.show_extra_filters {
                ui.add_space(12.0);
                paint_divider(ui);
                ui.add_space(12.0);

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(12.0, 8.0);

                    labeled_field(ui, "Кол-во", |ui| {
                        egui::ComboBox::from_id_salt("qty_filter")
                            .width(84.0)
                            .height(360.0)
                            .selected_text(&self.qty_filter)
                            .show_ui(ui, |ui| {
                                for opt in ["Все", "1", "10", "50"] {
                                    if ui
                                        .selectable_value(&mut self.qty_filter, opt.into(), opt)
                                        .changed()
                                    {
                                        self.current_page = 0;
                                    }
                                }
                            });
                    });

                    if self.show_upgrade_filter {
                        labeled_field(ui, "Заточка от", |ui| {
                            if ui
                                .add_sized(
                                    [72.0, 32.0],
                                    egui::TextEdit::singleline(&mut self.upgrade_min_input)
                                        .font(egui::FontId::monospace(13.0))
                                        .hint_text("0")
                                        .margin(egui::Margin::symmetric(8.0, 6.0)),
                                )
                                .changed()
                            {
                                self.current_page = 0;
                                self.sync_aigex_query(true);
                            }
                        });

                        labeled_field(ui, "Заточка до", |ui| {
                            if ui
                                .add_sized(
                                    [72.0, 32.0],
                                    egui::TextEdit::singleline(&mut self.upgrade_max_input)
                                        .font(egui::FontId::monospace(13.0))
                                        .hint_text("15")
                                        .margin(egui::Margin::symmetric(8.0, 6.0)),
                                )
                                .changed()
                            {
                                self.current_page = 0;
                                self.sync_aigex_query(true);
                            }
                        });
                    }

                    labeled_field(ui, "Прибыль от", |ui| {
                        if ui
                            .add_sized(
                                [104.0, 32.0],
                                egui::TextEdit::singleline(&mut self.min_profit_input)
                                    .font(egui::FontId::monospace(13.0))
                                    .hint_text("мин")
                                    .margin(egui::Margin::symmetric(8.0, 6.0)),
                            )
                            .changed()
                        {
                            filters_changed = true;
                            self.current_page = 0;
                        }
                    });

                    labeled_field(ui, "Выкуп от", |ui| {
                        if ui
                            .add_sized(
                                [104.0, 32.0],
                                egui::TextEdit::singleline(&mut self.min_buyout_input)
                                    .font(egui::FontId::monospace(13.0))
                                    .hint_text("мин")
                                    .margin(egui::Margin::symmetric(8.0, 6.0)),
                            )
                            .changed()
                        {
                            filters_changed = true;
                            self.current_page = 0;
                        }
                    });

                    labeled_field(ui, "Выкуп до", |ui| {
                        if ui
                            .add_sized(
                                [104.0, 32.0],
                                egui::TextEdit::singleline(&mut self.max_buyout_input)
                                    .font(egui::FontId::monospace(13.0))
                                    .hint_text("макс")
                                    .margin(egui::Margin::symmetric(8.0, 6.0)),
                            )
                            .changed()
                        {
                            filters_changed = true;
                            self.current_page = 0;
                        }
                    });

                    labeled_field(ui, "Сделок/день от", |ui| {
                        if ui
                            .add_sized(
                                [92.0, 32.0],
                                egui::TextEdit::singleline(&mut self.min_liquidity_input)
                                    .font(egui::FontId::monospace(13.0))
                                    .hint_text("мин")
                                    .margin(egui::Margin::symmetric(8.0, 6.0)),
                            )
                            .changed()
                        {
                            filters_changed = true;
                            self.current_page = 0;
                        }
                    });

                    labeled_field(ui, "Сделок/день до", |ui| {
                        if ui
                            .add_sized(
                                [92.0, 32.0],
                                egui::TextEdit::singleline(&mut self.max_liquidity_input)
                                    .font(egui::FontId::monospace(13.0))
                                    .hint_text("макс")
                                    .margin(egui::Margin::symmetric(8.0, 6.0)),
                            )
                            .changed()
                        {
                            filters_changed = true;
                            self.current_page = 0;
                        }
                    });

                    labeled_field(ui, "Интервал, с", |ui| {
                        if ui
                            .add_sized(
                                [76.0, 32.0],
                                egui::TextEdit::singleline(&mut self.poll_interval_input)
                                    .font(egui::FontId::monospace(13.0))
                                    .margin(egui::Margin::symmetric(8.0, 6.0)),
                            )
                            .changed()
                        {
                            filters_changed = true;
                        }
                    });

                    if !self.catalog.is_empty() {
                        labeled_field(ui, "Каталог", |ui| {
                            let cat_label = format!(
                                "{} предметов · {} отслеж.",
                                format_num(self.catalog.len() as i64),
                                format_num(self.cfg.watch_items.len() as i64),
                            );
                            if pill_button(ui, &cat_label, self.show_catalog_drawer, false)
                                .clicked()
                            {
                                self.show_catalog_drawer = !self.show_catalog_drawer;
                            }
                        });
                    }
                });

                if self.show_catalog_drawer && !self.catalog.is_empty() {
                    ui.add_space(12.0);
                    self.render_catalog_box(ui, catalog_add, catalog_remove, reload_catalog);
                }
            }

            if let Some(err) = &self.config_error {
                ui.add_space(8.0);
                ui.label(egui::RichText::new(err).size(12.0).color(palette::NEGATIVE));
            }
        });

        if filters_changed {
            self.sync_filters_from_inputs();
            self.sync_aigex_query(true);
            self.persist_config();
        }
        if let Some(is_running) = start_or_stop {
            if is_running {
                self.stop_polling();
            } else {
                self.start_polling(ctx.clone());
            }
        } else if restart_with_new_mode {
            self.catalog_requested = false;
            if self.running.load(Ordering::SeqCst) {
                self.stop_polling();
                self.start_polling(ctx.clone());
            }
        }
    }

    fn render_catalog_box(
        &mut self,
        ui: &mut egui::Ui,
        catalog_add: &mut Option<String>,
        catalog_remove: &mut Option<String>,
        reload_catalog: &mut bool,
    ) {
        inner_panel_frame()
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(semi_text(
                        "База предметов и отслеживаемые",
                        13.0,
                        palette::TEXT_PRIMARY,
                    ));
                    ui.add_space(4.0);
                    ui.add_sized(
                        [240.0, 32.0],
                        egui::TextEdit::singleline(&mut self.catalog_search)
                            .hint_text("Поиск в каталоге")
                            .margin(egui::Margin::symmetric(8.0, 6.0)),
                    );
                    ui.add_sized(
                        [180.0, 32.0],
                        egui::TextEdit::singleline(&mut self.watch_filter)
                            .hint_text("Фильтр отслеживаемых")
                            .margin(egui::Margin::symmetric(8.0, 6.0)),
                    );
                    ui.label(mono_text(
                        format!("Отслеживается {}", format_num(self.cfg.watch_items.len() as i64)),
                        12.0,
                        palette::TEXT_MUTED,
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if pill_icon_button(ui, Some(icons::REFRESH), "Обновить", false, false)
                            .clicked()
                        {
                            *reload_catalog = true;
                        }
                    });
                });

                let q = self.catalog_search.trim().to_lowercase();
                if q.chars().count() >= 2 {
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical()
                        .id_salt("catalog_search_scroll")
                        .max_height(120.0)
                        .show(ui, |ui| {
                            for (id, name) in self
                                .catalog
                                .iter()
                                .filter(|(id, n)| {
                                    n.to_lowercase().contains(&q) || id.to_lowercase().contains(&q)
                                })
                                .take(15)
                            {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(name)
                                            .size(13.0)
                                            .color(palette::TEXT_PRIMARY),
                                    );
                                    ui.label(mono_text(id, 12.0, palette::TEXT_MUTED));
                                    if !self.cfg.watch_items.contains(id)
                                        && pill_button(ui, "Добавить", false, false).clicked()
                                    {
                                        *catalog_add = Some(id.clone());
                                    }
                                });
                            }
                        });
                }

                if !self.cfg.watch_items.is_empty() {
                    ui.add_space(8.0);
                    let watch_q = self.watch_filter.trim().to_lowercase();
                    let tracked: Vec<String> = self
                        .cfg
                        .watch_items
                        .iter()
                        .filter(|id| {
                            watch_q.is_empty()
                                || id.to_lowercase().contains(&watch_q)
                                || self
                                    .catalog_names
                                    .get(*id)
                                    .map(|n| n.to_lowercase().contains(&watch_q))
                                    .unwrap_or(false)
                        })
                        .cloned()
                        .collect();
                    egui::ScrollArea::horizontal()
                        .id_salt("watch_items_scroll")
                        .max_height(36.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                for id in tracked.iter().take(30) {
                                    let title = self
                                        .catalog_names
                                        .get(id)
                                        .map(|n| n.as_str())
                                        .unwrap_or(id);
                                    let chip = egui::Button::image_and_text(
                                        svg_icon(icons::CLOSE, 12.0, palette::TEXT_MUTED),
                                        egui::RichText::new(title)
                                            .size(12.0)
                                            .color(palette::TEXT_SECONDARY),
                                    )
                                    .fill(palette::BG_RAISED)
                                    .stroke(egui::Stroke::new(1.0_f32, palette::HAIRLINE))
                                    .rounding(egui::Rounding::same(6.0))
                                    .min_size(egui::vec2(0.0, 28.0));
                                    if ui
                                        .add(chip)
                                        .on_hover_text("Убрать из отслеживаемых")
                                        .clicked()
                                    {
                                        *catalog_remove = Some(id.clone());
                                    }
                                }
                            });
                        });
                }
            });
    }

    fn render_lots_card(
        &mut self,
        ui: &mut egui::Ui,
        filtered_lots: &[Lot],
        page_slice: &[Lot],
        total_pages: usize,
        newly_selected: &mut Option<Lot>,
        toggle_watch: &mut Option<String>,
    ) {
        let selected_fp = self.selected_lot.as_ref().map(lot_fingerprint);
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let freshness_text = self
            .lots
            .iter()
            .filter_map(|l| l.updated_iso.as_deref().and_then(parse_iso_unix_secs))
            .max()
            .map(|ts| format!("обновлено {}", format_age_from_unix(ts, now_unix)));

        // Card header row
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.label(semi_text("Лоты", 18.0, palette::TEXT_PRIMARY));
            let count_str = if filtered_lots.len() == self.lots.len() {
                format_num(self.lots.len() as i64)
            } else {
                format!(
                    "{} из {}",
                    format_num(filtered_lots.len() as i64),
                    format_num(self.lots.len() as i64)
                )
            };
            ui.label(mono_text(count_str, 12.0, palette::TEXT_MUTED));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(note) = freshness_text.as_deref() {
                    ui.label(mono_text(note, 12.0, palette::TEXT_MUTED));
                }
            });
        });

        ui.add_space(12.0);

        // Table container (reserve 40px at bottom for pagination)
        let table_container_h = (ui.available_height() - 40.0).max(120.0);
        let table_container_w = ui.available_width();
        let cols_layout = LotTableColumns::compute((table_container_w - 2.0).max(200.0));
        let table_w = cols_layout.total_w;
        let mut clicked_sort: Option<(SortColumn, bool)> = None;
        let name_x_offset = TABLE_PAD_X + TABLE_STAR_SLOT_W + 4.0;

        inner_panel_frame().show(ui, |ui| {
            ui.set_min_size(egui::vec2(table_container_w - 2.0, table_container_h));
            ui.set_max_size(egui::vec2(table_container_w - 2.0, table_container_h));

            egui::ScrollArea::horizontal()
                .id_salt("lots_table_h_scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.set_min_width(table_w);

                    // Table header row (pixel-aligned to LotTableColumns)
                    let (header_rect, _) = ui.allocate_exact_size(
                        egui::vec2(table_w, 36.0),
                        egui::Sense::hover(),
                    );
                    ui.painter().rect_filled(
                        header_rect,
                        egui::Rounding {
                            nw: 7.0,
                            ne: 7.0,
                            sw: 0.0,
                            se: 0.0,
                        },
                        palette::BG_CARD,
                    );
                    ui.painter().line_segment(
                        [
                            egui::pos2(header_rect.min.x, header_rect.max.y),
                            egui::pos2(header_rect.max.x, header_rect.max.y),
                        ],
                        egui::Stroke::new(1.0_f32, palette::HAIRLINE),
                    );
                    let header_defs = [
                        (0usize, SortColumn::Name, "Предмет", egui::Align::LEFT),
                        (1, SortColumn::Amount, "Кол-во", egui::Align::RIGHT),
                        (2, SortColumn::Buyout, "Выкуп", egui::Align::RIGHT),
                        (3, SortColumn::UnitPrice, "За 1 шт", egui::Align::RIGHT),
                        (4, SortColumn::Target, "Цель", egui::Align::RIGHT),
                        (5, SortColumn::Profit, "Прибыль", egui::Align::RIGHT),
                        (6, SortColumn::Liquidity, "Сделок/д", egui::Align::RIGHT),
                        (7, SortColumn::UnitsPerDay, "Шт/д", egui::Align::RIGHT),
                        (8, SortColumn::Updated, "Обновлено", egui::Align::RIGHT),
                    ];
                    let multi_sort = self.sort_keys.len() > 1;
                    for (col_idx, col_id, title, align) in header_defs {
                        let mut rect = cols_layout.cell_rect(header_rect, col_idx);
                        if col_idx == 0 {
                            // Align header label pixel-for-pixel with row item names.
                            rect.min.x = (header_rect.min.x + name_x_offset).min(rect.max.x);
                        }
                        let sort_state = self
                            .sort_keys
                            .iter()
                            .position(|&(c, _)| c == col_id)
                            .map(|pos| (self.sort_keys[pos].1, multi_sort.then_some(pos + 1)));
                        let resp = table_col_rect(ui, rect, title, align, sort_state, col_idx);
                        if resp.secondary_clicked() {
                            clicked_sort = Some((col_id, true));
                        } else if resp.clicked() {
                            let shift = ui.input(|i| i.modifiers.shift);
                            clicked_sort = Some((col_id, shift));
                        }
                    }

                    let rows_h = (table_container_h - 36.0).max(80.0);
                    egui::ScrollArea::vertical()
                        .id_salt("lots_table_v_scroll")
                        .max_height(rows_h)
                        .show(ui, |ui| {
                            if page_slice.is_empty() {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(table_w, rows_h.min(260.0)),
                                    egui::Layout::top_down(egui::Align::Center),
                                    |ui| {
                                        ui.add_space(72.0);
                                        ui.add(svg_icon(icons::SEARCH, 20.0, palette::TEXT_MUTED));
                                        ui.add_space(8.0);
                                        ui.label(semi_text(
                                            "Лотов пока нет",
                                            14.0,
                                            palette::TEXT_PRIMARY,
                                        ));
                                        ui.add_space(4.0);
                                        let hint = if self.scanned_items > 0 {
                                            format!(
                                                "Проверено {} — ослабьте фильтры или нажмите «Сбросить»",
                                                format_num(self.scanned_items as i64)
                                            )
                                        } else {
                                            "Нажмите «Старт», чтобы начать мониторинг".to_string()
                                        };
                                        ui.label(
                                            egui::RichText::new(hint)
                                                .size(13.0)
                                                .color(palette::TEXT_MUTED),
                                        );
                                    },
                                );
                            } else {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for (idx, lot) in page_slice.iter().enumerate() {
                                    let fp = lot_fingerprint(lot);
                                    let is_selected =
                                        selected_fp.as_deref() == Some(fp.as_str());
                                    let is_watched = self.cfg.watch_items.contains(&lot.item_id);

                                    let (row_rect, _) = ui.allocate_exact_size(
                                        egui::vec2(table_w, 48.0),
                                        egui::Sense::hover(),
                                    );
                                    let star_rect = egui::Rect::from_min_size(
                                        egui::pos2(row_rect.min.x + TABLE_PAD_X, row_rect.min.y),
                                        egui::vec2(TABLE_STAR_SLOT_W, row_rect.height()),
                                    );
                                    let click_rect = egui::Rect::from_min_max(
                                        egui::pos2(star_rect.max.x, row_rect.min.y),
                                        row_rect.max,
                                    );

                                    let star_resp = ui
                                        .interact(
                                            star_rect,
                                            ui.id().with(("lot_star", idx, &fp)),
                                            egui::Sense::click(),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    let row_resp = ui
                                        .interact(
                                            click_rect,
                                            ui.id().with(("lot_row", idx, &fp)),
                                            egui::Sense::click(),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);

                                    let row_bg = if is_selected {
                                        palette::BG_SELECTED
                                    } else if row_resp.hovered() || star_resp.hovered() {
                                        palette::BG_HOVER
                                    } else if idx % 2 == 1 {
                                        palette::BG_ROW_ALT
                                    } else {
                                        palette::BG_INNER
                                    };
                                    ui.painter().rect_filled(row_rect, 0.0, row_bg);
                                    ui.painter().line_segment(
                                        [
                                            egui::pos2(row_rect.min.x, row_rect.max.y),
                                            egui::pos2(row_rect.max.x, row_rect.max.y),
                                        ],
                                        egui::Stroke::new(1.0_f32, palette::HAIRLINE),
                                    );
                                    // Signature: crisp 2px terracotta selection marker
                                    if is_selected {
                                        ui.painter().rect_filled(
                                            egui::Rect::from_min_size(
                                                row_rect.min,
                                                egui::vec2(2.0, row_rect.height()),
                                            ),
                                            0.0,
                                            palette::ACCENT,
                                        );
                                    }

                                    // SVG Star icon
                                    let star_icon_rect = egui::Rect::from_center_size(
                                        star_rect.center(),
                                        egui::vec2(14.0, 14.0),
                                    );
                                    let star_color = if is_watched {
                                        palette::FAV_GOLD
                                    } else if star_resp.hovered() {
                                        palette::TEXT_SECONDARY
                                    } else {
                                        palette::TEXT_MUTED
                                    };
                                    svg_icon(
                                        if is_watched {
                                            icons::STAR_FILLED
                                        } else {
                                            icons::STAR
                                        },
                                        14.0,
                                        star_color,
                                    )
                                    .paint_at(ui, star_icon_rect);

                                    if star_resp.clicked() {
                                        *toggle_watch = Some(lot.item_id.clone());
                                    } else if row_resp.clicked() {
                                        *newly_selected = Some(lot.clone());
                                    }

                                    // Column 0: Предмет (pixel-aligned with header)
                                    let name_col_rect = cols_layout.cell_rect(row_rect, 0);
                                    let name_text_rect = egui::Rect::from_min_max(
                                        egui::pos2(
                                            row_rect.min.x + name_x_offset,
                                            row_rect.min.y + 8.0,
                                        ),
                                        egui::pos2(name_col_rect.max.x, row_rect.max.y - 8.0),
                                    );
                                    let name = if lot.item_name.is_empty() {
                                        &lot.item_id
                                    } else {
                                        &lot.item_name
                                    };
                                    let meta = lot_meta_text(lot);
                                    let rarity_opt =
                                        if lot.quality.is_some() || lot.quality_label.is_some() {
                                            lot.quality_label
                                                .as_deref()
                                                .filter(|s| !s.trim().is_empty())
                                                .map(str::to_string)
                                                .or_else(|| {
                                                    lot.quality
                                                        .filter(|&q| q >= 0)
                                                        .map(|q| quality_label(Some(q)))
                                                })
                                        } else {
                                            None
                                        };
                                    let name_color = if is_selected {
                                        palette::TEXT_PRIMARY
                                    } else {
                                        quality_color(lot.quality)
                                    };
                                    ui.allocate_new_ui(
                                        egui::UiBuilder::new()
                                            .max_rect(name_text_rect)
                                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.add(
                                                egui::Label::new(semi_text(name, 13.0, name_color))
                                                    .truncate()
                                                    .selectable(false),
                                            );
                                            if let Some(rarity) = rarity_opt {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 0.0;
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(rarity)
                                                                .size(12.0)
                                                                .color(quality_color(lot.quality)),
                                                        )
                                                        .selectable(false),
                                                    );
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(format!(
                                                                " · {meta}"
                                                            ))
                                                            .size(12.0)
                                                            .color(palette::TEXT_MUTED),
                                                        )
                                                        .truncate()
                                                        .selectable(false),
                                                    );
                                                });
                                            } else {
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(meta)
                                                            .size(12.0)
                                                            .color(palette::TEXT_MUTED),
                                                    )
                                                    .truncate()
                                                    .selectable(false),
                                                );
                                            }
                                        },
                                    );

                                    let unit_f = lot_effective_unit_price(lot);
                                    let unit_text = format_num(f64_to_i64(unit_f));
                                    let unit_color =
                                        entry_price_color(Some(unit_f), lot.median_price);
                                    let target_text = lot
                                        .target_sell_price
                                        .map(format_num)
                                        .unwrap_or_else(|| "—".into());
                                    let profit_color = if lot.profit >= 0 {
                                        palette::POSITIVE
                                    } else {
                                        palette::NEGATIVE
                                    };
                                    let pct_text = format_pct_parens(lot_profit_pct_value(lot));
                                    let liq_text = lot
                                        .sold_per_day
                                        .map(format_f64_n1)
                                        .unwrap_or_else(|| {
                                            if lot.liquidity > 0 {
                                                format_f64_n1(f64::from(lot.liquidity))
                                            } else {
                                                "—".into()
                                            }
                                        });
                                    let units_text = lot
                                        .units_sold_per_day
                                        .map(format_f64_n1)
                                        .or_else(|| {
                                            lot.units_per_day
                                                .map(|u| format_f64_n1(f64::from(u)))
                                        })
                                        .unwrap_or_else(|| "—".into());
                                    let age_text = format_age_from_iso(
                                        lot.updated_iso.as_deref(),
                                        &lot.updated_at,
                                        now_unix,
                                    );

                                    // Columns 1..8 (tabular mono numbers)
                                    cell_right_rect(
                                        ui,
                                        cols_layout.cell_rect(row_rect, 1),
                                        &format_num(i64::from(lot.amount)),
                                        palette::TEXT_SECONDARY,
                                        false,
                                    );
                                    cell_right_rect(
                                        ui,
                                        cols_layout.cell_rect(row_rect, 2),
                                        &format_num(lot.buyout_price),
                                        palette::TEXT_PRIMARY,
                                        true,
                                    );
                                    cell_right_rect(
                                        ui,
                                        cols_layout.cell_rect(row_rect, 3),
                                        &unit_text,
                                        unit_color,
                                        false,
                                    );
                                    cell_right_rect(
                                        ui,
                                        cols_layout.cell_rect(row_rect, 4),
                                        &target_text,
                                        if lot.target_sell_price.is_some() {
                                            palette::TEXT_SECONDARY
                                        } else {
                                            palette::TEXT_MUTED
                                        },
                                        false,
                                    );

                                    // Column 5: Two-line Profit + (%)
                                    let profit_rect = cols_layout
                                        .cell_rect(row_rect, 5)
                                        .shrink2(egui::vec2(0.0, 8.0));
                                    ui.allocate_new_ui(
                                        egui::UiBuilder::new()
                                            .max_rect(profit_rect)
                                            .layout(egui::Layout::top_down(egui::Align::Max)),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.add(
                                                egui::Label::new(mono_text(
                                                    format_signed(lot.profit),
                                                    13.0,
                                                    profit_color,
                                                ))
                                                .truncate()
                                                .selectable(false),
                                            );
                                            ui.add(
                                                egui::Label::new(mono_text(
                                                    pct_text,
                                                    12.0,
                                                    profit_color,
                                                ))
                                                .truncate()
                                                .selectable(false),
                                            );
                                        },
                                    );

                                    cell_right_rect(
                                        ui,
                                        cols_layout.cell_rect(row_rect, 6),
                                        &liq_text,
                                        if liq_text == "—" {
                                            palette::TEXT_MUTED
                                        } else {
                                            palette::TEXT_SECONDARY
                                        },
                                        false,
                                    );
                                    cell_right_rect(
                                        ui,
                                        cols_layout.cell_rect(row_rect, 7),
                                        &units_text,
                                        if units_text == "—" {
                                            palette::TEXT_MUTED
                                        } else {
                                            palette::TEXT_SECONDARY
                                        },
                                        false,
                                    );
                                    cell_right_rect(
                                        ui,
                                        cols_layout.cell_rect(row_rect, 8),
                                        &age_text,
                                        palette::TEXT_MUTED,
                                        false,
                                    );
                                }
                            }
                        });
                });
        });

        if let Some((col, multi)) = clicked_sort {
            if multi {
                if let Some(pos) = self.sort_keys.iter().position(|&(c, _)| c == col) {
                    let cur_asc = self.sort_keys[pos].1;
                    if cur_asc == col.default_asc() {
                        self.sort_keys[pos].1 = !cur_asc;
                    } else if self.sort_keys.len() > 1 {
                        self.sort_keys.remove(pos);
                    } else {
                        self.sort_keys[pos].1 = !cur_asc;
                    }
                } else {
                    self.sort_keys.push((col, col.default_asc()));
                }
            } else if self.sort_keys.len() == 1 && self.sort_keys[0].0 == col {
                self.sort_keys[0].1 = !self.sort_keys[0].1;
            } else {
                self.sort_keys = vec![(col, col.default_asc())];
            }
            self.current_page = 0;
        }

        // Bottom pagination bar
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let start_idx = if filtered_lots.is_empty() {
                0
            } else {
                self.current_page * PAGE_SIZE + 1
            };
            let end_idx = (self.current_page * PAGE_SIZE + page_slice.len()).min(filtered_lots.len());
            ui.label(mono_text(
                format!(
                    "{start_idx}–{end_idx} из {}",
                    format_num(filtered_lots.len() as i64)
                ),
                12.0,
                palette::TEXT_MUTED,
            ));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let has_next = !filtered_lots.is_empty() && self.current_page + 1 < total_pages;
                let has_prev = !filtered_lots.is_empty() && self.current_page > 0;

                if page_nav_icon_btn(ui, icons::CHEVRONS_RIGHT, has_next).clicked() {
                    self.current_page = total_pages - 1;
                }
                if page_nav_icon_btn(ui, icons::CHEVRON_RIGHT, has_next).clicked() {
                    self.current_page = (self.current_page + 1).min(total_pages - 1);
                }

                egui::Frame::none()
                    .fill(palette::BG_INNER)
                    .stroke(egui::Stroke::new(1.0_f32, palette::HAIRLINE))
                    .rounding(egui::Rounding::same(6.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 4.0))
                    .show(ui, |ui| {
                        let page_label = if filtered_lots.is_empty() {
                            "0 / 0".to_string()
                        } else {
                            format!("{} / {total_pages}", self.current_page + 1)
                        };
                        ui.add(
                            egui::Label::new(mono_text(page_label, 12.0, palette::TEXT_PRIMARY))
                                .selectable(false),
                        );
                    });

                if page_nav_icon_btn(ui, icons::CHEVRON_LEFT, has_prev).clicked() {
                    self.current_page = self.current_page.saturating_sub(1);
                }
                if page_nav_icon_btn(ui, icons::CHEVRONS_LEFT, has_prev).clicked() {
                    self.current_page = 0;
                }
            });
        });
    }

    fn render_details_card(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let Some(lot) = self.selected_lot.clone() else {
            ui.allocate_ui_with_layout(
                ui.available_size(),
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    ui.add_space(ui.available_height() * 0.36);
                    ui.add(svg_icon(icons::SLIDERS, 20.0, palette::TEXT_MUTED));
                    ui.add_space(8.0);
                    ui.label(semi_text("Выберите лот", 14.0, palette::TEXT_PRIMARY));
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("Кликните по строке слева,\nчтобы открыть расчёт 5% и оценку цены")
                            .size(13.0)
                            .color(palette::TEXT_MUTED),
                    );
                },
            );
            return;
        };

        let display_name = if lot.item_name.is_empty() {
            &lot.item_id
        } else {
            &lot.item_name
        };

        // Header: Item name + copy button + subtitle
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add(
                egui::Label::new(semi_text(display_name, 18.0, palette::TEXT_PRIMARY)).truncate(),
            );
            let copy_btn = egui::Button::image(svg_icon(icons::COPY, 14.0, palette::TEXT_MUTED))
                .fill(egui::Color32::TRANSPARENT)
                .stroke(egui::Stroke::NONE)
                .rounding(egui::Rounding::same(6.0))
                .min_size(egui::vec2(28.0, 28.0));
            if ui
                .add(copy_btn)
                .on_hover_text(format!("Скопировать название ({})", lot.item_id))
                .clicked()
            {
                ctx.copy_text(display_name.to_string());
            }
        });

        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let age_text = format_age_from_iso(lot.updated_iso.as_deref(), &lot.updated_at, now_unix);
        let meta = lot_meta_text(&lot);
        let subtitle = if lot.quality.is_some() {
            let ql = lot
                .quality_label
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| quality_label(lot.quality));
            format!("{meta} · {ql} · {age_text}")
        } else {
            format!("{meta} · {age_text}")
        };
        ui.label(egui::RichText::new(subtitle).size(12.0).color(palette::TEXT_MUTED));
        ui.add_space(12.0);

        let settlement = lot_details_settlement(&lot);
        let sell_price = settlement.sale_price;
        let commission = settlement.fee;
        let payout = settlement.net_revenue;
        let net_profit = payout.saturating_sub(lot.buyout_price);
        let profit_color = if net_profit >= 0 {
            palette::POSITIVE
        } else {
            palette::NEGATIVE
        };
        let liq_text = lot
            .sold_per_day
            .map(format_f64_n1)
            .unwrap_or_else(|| format_f64_n1(f64::from(lot.liquidity)));
        let target_kpi_text = lot
            .target_sell_price
            .map(format_num)
            .unwrap_or_else(|| "—".into());

        // Two-tier KPI summary (clear hierarchy, no cramped 5-column truncation)
        inner_panel_frame()
            .inner_margin(egui::Margin::symmetric(16.0, 12.0))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("Чистая прибыль после 5%")
                        .size(12.0)
                        .color(palette::TEXT_MUTED),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(mono_text(format_signed(net_profit), 24.0, profit_color));
                    ui.label(mono_text(
                        format_pct_parens(lot_profit_pct_value(&lot)),
                        13.0,
                        profit_color,
                    ));
                });

                ui.add_space(12.0);
                paint_divider(ui);
                ui.add_space(12.0);

                ui.columns(4, |cols| {
                    metric_cell(&mut cols[0], "Выкуп", &format_num(lot.buyout_price), None);
                    metric_cell(&mut cols[1], "Цель", &target_kpi_text, None);
                    metric_cell(&mut cols[2], "Сделок/д", &liq_text, None);
                    metric_cell(&mut cols[3], "Кол-во", &format!("×{}", lot.amount), None);
                });
            });

        ui.add_space(12.0);

        // Commission breakdown card
        inner_panel_frame()
            .inner_margin(egui::Margin::symmetric(16.0, 12.0))
            .show(ui, |ui| {
                let compare_note = {
                    let mut parts: Vec<String> = Vec::new();
                    if lot.quality.is_some() || lot.quality_label.is_some() {
                        let ql = lot
                            .quality_label
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .map(str::to_string)
                            .unwrap_or_else(|| quality_label(lot.quality));
                        parts.push(ql);
                    }
                    if let Some(u) = lot.upgrade_level.filter(|&v| v > 0) {
                        parts.push(format!("+{u}"));
                    }
                    if parts.is_empty() {
                        "Расчёт комиссии аукциона 5%".to_string()
                    } else {
                        format!("Комиссия 5% · сравнение: {}", parts.join(" "))
                    }
                };
                ui.label(
                    egui::RichText::new(compare_note)
                        .size(12.0)
                        .color(palette::TEXT_MUTED),
                );
                ui.add_space(8.0);
                detail_row(
                    ui,
                    "Цена продажи",
                    format_num(sell_price),
                    palette::TEXT_SECONDARY,
                    palette::TEXT_PRIMARY,
                    false,
                );
                ui.add_space(4.0);
                detail_row(
                    ui,
                    "Комиссия 5%",
                    format!("-{}", format_num(commission)),
                    palette::TEXT_SECONDARY,
                    palette::NEGATIVE,
                    false,
                );
                ui.add_space(8.0);
                paint_divider(ui);
                ui.add_space(8.0);
                detail_row(
                    ui,
                    "К получению",
                    format_num(payout),
                    palette::TEXT_PRIMARY,
                    palette::POSITIVE,
                    true,
                );
            });

        ui.add_space(16.0);

        // Segmented period selector + honest chart caption
        ui.horizontal(|ui| {
            egui::Frame::none()
                .fill(palette::BG_INNER)
                .stroke(egui::Stroke::new(1.0_f32, palette::HAIRLINE))
                .rounding(egui::Rounding::same(8.0))
                .inner_margin(egui::Margin::same(4.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for period in [
                            ChartPeriod::H24,
                            ChartPeriod::D7,
                            ChartPeriod::D30,
                            ChartPeriod::D90,
                        ] {
                            if time_chip(ui, period.label(), self.chart_period == period).clicked() {
                                self.chart_period = period;
                            }
                        }
                    });
                });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(self.chart_period.subtitle())
                        .size(12.0)
                        .color(palette::TEXT_MUTED),
                );
            });
        });

        ui.add_space(8.0);
        render_price_chart(ui, &lot, self.chart_period);
    }

    fn render_secondary_tab(
        &mut self,
        ui: &mut egui::Ui,
        catalog_add: &mut Option<String>,
        catalog_remove: &mut Option<String>,
        reload_catalog: &mut bool,
    ) {
        let tab = self.active_tab;
        card_frame().show(ui, |ui| {
            ui.set_min_size(ui.available_size() - egui::vec2(32.0, 32.0));
            ui.horizontal(|ui| {
                ui.label(semi_text(tab.label(), 24.0, palette::TEXT_PRIMARY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if pill_icon_button(ui, Some(icons::ARROW_LEFT), "К лотам", false, false)
                        .clicked()
                    {
                        self.active_tab = NavTab::Lots;
                    }
                });
            });
            ui.add_space(12.0);
            paint_divider(ui);
            ui.add_space(16.0);

            if tab == NavTab::Tools {
                ui.label(
                    egui::RichText::new("Управление каталогом и отслеживаемыми предметами")
                        .size(14.0)
                        .color(palette::TEXT_SECONDARY),
                );
                ui.add_space(12.0);
                if self.catalog.is_empty() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.label(
                            egui::RichText::new("Каталог пока не загружен")
                                .size(13.0)
                                .color(palette::TEXT_MUTED),
                        );
                        if pill_icon_button(
                            ui,
                            Some(icons::REFRESH),
                            "Загрузить каталог",
                            false,
                            false,
                        )
                        .clicked()
                        {
                            *reload_catalog = true;
                        }
                    });
                } else {
                    self.render_catalog_box(ui, catalog_add, catalog_remove, reload_catalog);
                }
            } else if tab == NavTab::Emission {
                self.render_emission_tab(ui);
            } else if tab == NavTab::Clans {
                self.render_clans_tab(ui);
            } else if tab == NavTab::Profile {
                self.render_profile_tab(ui);
            } else if tab == NavTab::Accounting {
                self.render_accounting_tab(ui);
            } else {
                ui.add_space(32.0);
                ui.vertical_centered(|ui| {
                    ui.add(svg_icon(icons::SLIDERS, 20.0, palette::TEXT_MUTED));
                    ui.add_space(8.0);
                    ui.label(semi_text(
                        format!("Раздел «{}» в разработке", tab.label()),
                        14.0,
                        palette::TEXT_PRIMARY,
                    ));
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("Мониторинг аукциона доступен во вкладке «Лоты»")
                            .size(13.0)
                            .color(palette::TEXT_MUTED),
                    );
                });
            }
        });
    }

    fn poll_extra_msgs(&mut self) {
        let mut msgs = Vec::new();
        if let Some(rx) = &self.extra_rx {
            while let Ok(msg) = rx.try_recv() {
                msgs.push(msg);
            }
        }
        for msg in msgs {
            match msg {
                ExboExtraMsg::Emission(res) => {
                    self.emission_loading = false;
                    match res {
                        Ok(data) => {
                            self.emission_status = "Данные обновлены".into();
                            self.emission_data = Some(data);
                        }
                        Err(err) => {
                            self.emission_status = err;
                        }
                    }
                }
                ExboExtraMsg::Clans(res) => {
                    self.clans_loading = false;
                    match res {
                        Ok(data) => {
                            let count = data.data.len();
                            self.clans_status = format!("Загружено кланов: {count}");
                            self.clans_data = Some(data);
                        }
                        Err(err) => {
                            self.clans_status = err;
                        }
                    }
                }
                ExboExtraMsg::ClanInfo(res) => {
                    self.clan_info_loading = false;
                    match res {
                        Ok(info) => {
                            self.clan_info_status = "Клан загружен".into();
                            self.clan_info = Some(info);
                        }
                        Err(err) => {
                            self.clan_info_status = err;
                        }
                    }
                }
                ExboExtraMsg::PlayerProfile(res) => {
                    self.player_loading = false;
                    match res {
                        Ok(profile) => {
                            self.player_status = "Профиль загружен".into();
                            self.player_profile = Some(profile);
                        }
                        Err(err) => {
                            self.player_status = err;
                        }
                    }
                }
            }
        }
    }

    fn spawn_extra<F>(&mut self, ctx: egui::Context, job: F)
    where
        F: FnOnce(&ureq::Agent, &Config) -> ExboExtraMsg + Send + 'static,
    {
        let tx = if let Some(existing) = &self.extra_tx {
            existing.clone()
        } else {
            let (tx, rx) = mpsc::channel();
            self.extra_tx = Some(tx.clone());
            self.extra_rx = Some(rx);
            tx
        };
        let cfg = self.cfg.clone();
        std::thread::spawn(move || {
            let agent = build_http_agent(25);
            let msg = job(&agent, &cfg);
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }

    fn render_emission_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let btn_text = if self.emission_loading {
                "Обновление"
            } else {
                "Обновить"
            };
            if pill_icon_button(ui, Some(icons::REFRESH), btn_text, true, true).clicked()
                && !self.emission_loading
            {
                self.emission_loading = true;
                self.emission_status = "Запрос к EXBO API".into();
                let ctx = ui.ctx().clone();
                self.spawn_extra(ctx, |agent, cfg| {
                    ExboExtraMsg::Emission(fetch_exbo_emission(agent, cfg))
                });
            }
            ui.label(
                egui::RichText::new(&self.emission_status)
                    .size(13.0)
                    .color(palette::TEXT_MUTED),
            );
        });
        ui.add_space(16.0);

        let Some(em) = self.emission_data.clone() else {
            return;
        };

        let avail_w = ui.available_width();
        let max_w = avail_w.min(920.0);

        let active = em
            .current_start
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);

        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        let start_ts = em.previous_start.as_deref().and_then(parse_iso_unix);
        let end_ts = em.previous_end.as_deref().and_then(parse_iso_unix);

        let status_text = if active {
            "Идёт выброс"
        } else {
            "Выброса сейчас нет"
        };
        let status_color = if active {
            palette::NEGATIVE
        } else {
            palette::POSITIVE
        };
        let hero_metric = if active {
            em.current_start
                .as_deref()
                .map(|s| format!("{} МСК", format_iso_local(s)))
                .unwrap_or_else(|| "—".into())
        } else if let Some(et) = end_ts {
            format_duration_ru((now_secs - et).max(0))
        } else {
            "—".into()
        };
        let subtitle = if active {
            "Время начала по МСК"
        } else {
            "Прошло с последнего выброса"
        };

        ui.allocate_ui_with_layout(
            egui::vec2(max_w, ui.available_height()),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                // Hero Status Banner
                inner_panel_frame()
                    .inner_margin(egui::Margin::same(20.0))
                    .show(ui, |ui| {
                        ui.set_width((max_w - 42.0).max(200.0));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            let (dot_rect, _) = ui.allocate_exact_size(
                                egui::vec2(12.0, 12.0),
                                egui::Sense::hover(),
                            );
                            ui.painter()
                                .circle_filled(dot_rect.center(), 5.0, status_color);
                            ui.label(semi_text(status_text, 18.0, status_color));
                        });
                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new(subtitle)
                                .size(12.0)
                                .color(palette::TEXT_MUTED),
                        );
                        ui.add_space(4.0);
                        ui.label(mono_text(hero_metric, 24.0, palette::TEXT_PRIMARY));
                    });

                ui.add_space(20.0);
                ui.label(semi_text("Последний выброс", 14.0, palette::TEXT_SECONDARY));
                ui.add_space(8.0);

                let start_fmt = em
                    .previous_start
                    .as_deref()
                    .map(|s| format!("{} МСК", format_iso_local(s)))
                    .unwrap_or_else(|| "—".into());
                let end_fmt = em
                    .previous_end
                    .as_deref()
                    .map(|s| format!("{} МСК", format_iso_local(s)))
                    .unwrap_or_else(|| "—".into());
                let duration_fmt = match (start_ts, end_ts) {
                    (Some(s), Some(e)) if e >= s => format_duration_ru(e - s),
                    _ => "—".into(),
                };

                let gap = 12.0;
                let card_w = ((max_w - gap * 2.0) / 3.0).max(160.0);
                let items = [
                    ("Начало", start_fmt, palette::TEXT_PRIMARY),
                    ("Окончание", end_fmt, palette::TEXT_PRIMARY),
                    ("Длительность", duration_fmt, palette::ACCENT),
                ];

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (label, value, color) in items {
                        inner_panel_frame()
                            .inner_margin(egui::Margin::symmetric(16.0, 12.0))
                            .show(ui, |ui| {
                                ui.set_width((card_w - 34.0).max(120.0));
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    ui.label(
                                        egui::RichText::new(label)
                                            .size(12.0)
                                            .color(palette::TEXT_MUTED),
                                    );
                                    ui.label(mono_text(value, 18.0, color));
                                });
                            });
                    }
                });
            },
        );
    }

    fn render_clans_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let btn_text = if self.clans_loading {
                "Загрузка"
            } else {
                "Загрузить кланы"
            };
            if pill_icon_button(ui, Some(icons::REFRESH), btn_text, true, true).clicked()
                && !self.clans_loading
            {
                self.clans_loading = true;
                self.clans_status = "Загрузка кланов RU".into();
                let ctx = ui.ctx().clone();
                self.spawn_extra(ctx, |agent, cfg| {
                    ExboExtraMsg::Clans(fetch_exbo_clans_all(agent, cfg))
                });
            }
            ui.label(
                egui::RichText::new(&self.clans_status)
                    .size(13.0)
                    .color(palette::TEXT_MUTED),
            );
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                egui::RichText::new("Поиск клана")
                    .size(13.0)
                    .color(palette::TEXT_SECONDARY),
            );
            ui.add_sized(
                [240.0, 32.0],
                egui::TextEdit::singleline(&mut self.clan_id_input)
                    .hint_text("UUID, название или тег")
                    .margin(egui::Margin::symmetric(8.0, 6.0)),
            );
            if pill_button(
                ui,
                if self.clan_info_loading {
                    "Загрузка"
                } else {
                    "Открыть"
                },
                false,
                false,
            )
            .clicked()
                && !self.clan_info_loading
            {
                let raw = self.clan_id_input.trim().to_string();
                let resolved_id = if let Some(clans) = &self.clans_data {
                    let q = raw.to_lowercase();
                    clans
                        .data
                        .iter()
                        .find(|c| {
                            c.id.eq_ignore_ascii_case(&raw)
                                || c.name.to_lowercase() == q
                                || c.tag.to_lowercase() == q
                        })
                        .map(|c| c.id.clone())
                        .unwrap_or(raw)
                } else {
                    raw
                };
                self.clan_info_loading = true;
                self.clan_info_status = "Запрос данных клана".into();
                let ctx = ui.ctx().clone();
                self.spawn_extra(ctx, move |agent, cfg| {
                    ExboExtraMsg::ClanInfo(fetch_exbo_clan_info(agent, cfg, &resolved_id))
                });
            }
            if !self.clan_info_status.is_empty() {
                ui.label(
                    egui::RichText::new(&self.clan_info_status)
                        .size(12.0)
                        .color(palette::TEXT_MUTED),
                );
            }
        });
        ui.add_space(16.0);
        if let Some(info) = &self.clan_info {
            inner_panel_frame()
                .inner_margin(egui::Margin::same(16.0))
                .show(ui, |ui| {
                    ui.set_width((ui.available_width()).min(720.0));
                    ui.label(semi_text(
                        format!("[{}] {}", info.tag, info.name),
                        18.0,
                        palette::TEXT_PRIMARY,
                    ));
                    ui.add_space(12.0);
                    detail_row_text(
                        ui,
                        "Лидер",
                        info.leader.as_deref().unwrap_or("—").to_string(),
                    );
                    ui.add_space(4.0);
                    detail_row_text(
                        ui,
                        "Альянс",
                        info.alliance.as_deref().unwrap_or("—").to_string(),
                    );
                    ui.add_space(4.0);
                    detail_row(
                        ui,
                        "Уровень",
                        info.level
                            .map(|v| format_num(i64::from(v)))
                            .unwrap_or_else(|| "—".into()),
                        palette::TEXT_SECONDARY,
                        palette::TEXT_PRIMARY,
                        false,
                    );
                    ui.add_space(4.0);
                    detail_row(
                        ui,
                        "Участников",
                        info.member_count
                            .map(|v| format_num(i64::from(v)))
                            .unwrap_or_else(|| "—".into()),
                        palette::TEXT_SECONDARY,
                        palette::TEXT_PRIMARY,
                        false,
                    );
                    if let Some(desc) = &info.description {
                        if !desc.trim().is_empty() {
                            ui.add_space(12.0);
                            paint_divider(ui);
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(desc)
                                    .size(13.0)
                                    .color(palette::TEXT_SECONDARY),
                            );
                        }
                    }
                });
            ui.add_space(16.0);
        }
        let mut clicked_clan_id: Option<String> = None;
        if let Some(clans) = &self.clans_data {
            if let Some(total) = clans.total_clans {
                ui.label(mono_text(
                    format!("Всего кланов в регионе: {}", format_num(total)),
                    12.0,
                    palette::TEXT_MUTED,
                ));
                ui.add_space(8.0);
            }
            let clan_info_loading = self.clan_info_loading;
            let list_h = (ui.available_height() - 8.0).max(200.0);
            inner_panel_frame().show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("clans_list_scroll")
                    .max_height(list_h)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (i, clan) in clans.data.iter().enumerate() {
                            let row_bg = if i % 2 == 1 {
                                palette::BG_ROW_ALT
                            } else {
                                palette::BG_INNER
                            };
                            egui::Frame::none()
                                .fill(row_bg)
                                .inner_margin(egui::Margin::symmetric(16.0, 8.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 12.0;
                                        ui.label(mono_text(
                                            format!("[{}]", clan.tag),
                                            13.0,
                                            palette::TEXT_MUTED,
                                        ));
                                        ui.label(semi_text(
                                            &clan.name,
                                            13.0,
                                            palette::TEXT_PRIMARY,
                                        ));
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.x = 12.0;
                                                if pill_button(ui, "Детали", false, false).clicked()
                                                    && !clan_info_loading
                                                {
                                                    clicked_clan_id = Some(clan.id.clone());
                                                }
                                                ui.label(mono_text(
                                                    format!(
                                                        "ур. {} · {} уч.",
                                                        clan.level.unwrap_or(0),
                                                        clan.member_count.unwrap_or(0)
                                                    ),
                                                    12.0,
                                                    palette::TEXT_SECONDARY,
                                                ));
                                            },
                                        );
                                    });
                                });
                            paint_divider(ui);
                        }
                    });
            });
        }
        if let Some(id) = clicked_clan_id {
            self.clan_id_input = id.clone();
            self.clan_info_loading = true;
            self.clan_info_status = "Запрос данных клана".into();
            let ctx = ui.ctx().clone();
            self.spawn_extra(ctx, move |agent, cfg| {
                ExboExtraMsg::ClanInfo(fetch_exbo_clan_info(agent, cfg, &id))
            });
        }
    }

    fn render_profile_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                egui::RichText::new("Никнейм")
                    .size(13.0)
                    .color(palette::TEXT_SECONDARY),
            );
            let resp = ui.add_sized(
                [240.0, 32.0],
                egui::TextEdit::singleline(&mut self.player_name_input)
                    .hint_text("Имя игрока")
                    .margin(egui::Margin::symmetric(8.0, 6.0)),
            );
            let enter_pressed =
                resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (pill_icon_button(
                ui,
                Some(icons::SEARCH),
                if self.player_loading {
                    "Поиск"
                } else {
                    "Найти"
                },
                true,
                true,
            )
            .clicked()
                || enter_pressed)
                && !self.player_loading
            {
                let name = self.player_name_input.clone();
                self.player_loading = true;
                self.player_status = "Запрос профиля игрока".into();
                let ctx = ui.ctx().clone();
                self.spawn_extra(ctx, move |agent, cfg| {
                    ExboExtraMsg::PlayerProfile(fetch_exbo_player_profile(agent, cfg, &name))
                });
            }
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(&self.player_status)
                    .size(13.0)
                    .color(palette::TEXT_MUTED),
            );
        });
        ui.add_space(16.0);

        let Some(p) = self.player_profile.clone() else {
            return;
        };

        let max_w = ui.available_width().min(1320.0);

        ui.allocate_ui_with_layout(
            egui::vec2(max_w, ui.available_height()),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                // Profile header panel
                inner_panel_frame()
                    .inner_margin(egui::Margin::symmetric(20.0, 16.0))
                    .show(ui, |ui| {
                        ui.set_width((max_w - 42.0).max(200.0));
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(semi_text(&p.username, 24.0, palette::TEXT_PRIMARY));
                            if let Some(clan) = &p.clan {
                                if let Some(cm) = &clan.member {
                                    if !cm.rank.trim().is_empty() {
                                        egui::Frame::none()
                                            .fill(palette::BG_RAISED)
                                            .stroke(egui::Stroke::new(
                                                1.0_f32,
                                                palette::HAIRLINE_STRONG,
                                            ))
                                            .rounding(egui::Rounding::same(6.0))
                                            .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    egui::RichText::new(&cm.rank)
                                                        .size(12.0)
                                                        .color(palette::TEXT_SECONDARY),
                                                );
                                            });
                                    }
                                }
                                if let Some(ci) = &clan.info {
                                    egui::Frame::none()
                                        .fill(palette::BG_RAISED)
                                        .stroke(egui::Stroke::new(1.0_f32, palette::HAIRLINE))
                                        .rounding(egui::Rounding::same(6.0))
                                        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "[{}] {}",
                                                    ci.tag, ci.name
                                                ))
                                                .size(12.0)
                                                .color(palette::TEXT_PRIMARY),
                                            );
                                        });
                                }
                            }
                        });

                        ui.add_space(12.0);
                        paint_divider(ui);
                        ui.add_space(12.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 32.0;

                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.label(
                                    egui::RichText::new("UUID")
                                        .size(12.0)
                                        .color(palette::TEXT_MUTED),
                                );
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    ui.label(mono_text(
                                        short_uuid(&p.uuid),
                                        13.0,
                                        palette::TEXT_SECONDARY,
                                    ))
                                    .on_hover_text(&p.uuid);
                                    let copy_btn = egui::Button::image(svg_icon(
                                        icons::COPY,
                                        14.0,
                                        palette::TEXT_MUTED,
                                    ))
                                    .fill(egui::Color32::TRANSPARENT)
                                    .stroke(egui::Stroke::NONE)
                                    .rounding(egui::Rounding::same(6.0))
                                    .min_size(egui::vec2(24.0, 24.0));
                                    if ui
                                        .add(copy_btn)
                                        .on_hover_text("Скопировать полный UUID")
                                        .clicked()
                                    {
                                        ui.output_mut(|o| o.copied_text = p.uuid.clone());
                                    }
                                });
                            });

                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.label(
                                    egui::RichText::new("Альянс")
                                        .size(12.0)
                                        .color(palette::TEXT_MUTED),
                                );
                                ui.label(semi_text(
                                    p.alliance.as_deref().unwrap_or("—"),
                                    13.0,
                                    palette::TEXT_PRIMARY,
                                ));
                            });

                            let status_str = p
                                .status
                                .as_deref()
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or("—");
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.label(
                                    egui::RichText::new("Статус")
                                        .size(12.0)
                                        .color(palette::TEXT_MUTED),
                                );
                                ui.label(
                                    egui::RichText::new(status_str)
                                        .size(13.0)
                                        .color(palette::TEXT_PRIMARY),
                                );
                            });

                            let login_fmt = p
                                .last_login
                                .as_deref()
                                .map(format_iso_local)
                                .unwrap_or_else(|| "—".into());
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.label(
                                    egui::RichText::new("Последний вход")
                                        .size(12.0)
                                        .color(palette::TEXT_MUTED),
                                );
                                ui.label(mono_text(login_fmt, 13.0, palette::TEXT_PRIMARY))
                                    .on_hover_text(p.last_login.as_deref().unwrap_or(""));
                            });
                        });
                    });

                if !p.stats.is_empty() {
                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(semi_text("Статистика", 14.0, palette::TEXT_SECONDARY));
                        ui.label(mono_text(
                            format!("{} метрик", format_num(p.stats.len() as i64)),
                            12.0,
                            palette::TEXT_MUTED,
                        ));
                    });
                    ui.add_space(8.0);

                    let cols = ((max_w / 240.0).floor() as usize).clamp(2, 4);
                    let gap = 12.0;
                    let card_w = ((max_w - gap * (cols as f32 - 1.0)) / cols as f32).max(160.0);
                    let scroll_h =
                        (ui.ctx().screen_rect().bottom() - ui.cursor().top() - 56.0).max(200.0);

                    egui::ScrollArea::vertical()
                        .id_salt("profile_stats_scroll")
                        .min_scrolled_height(scroll_h)
                        .max_height(scroll_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(max_w);
                            for chunk in p.stats.chunks(cols) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = gap;
                                    for st in chunk {
                                        let label = stat_key_ru(&st.id);
                                        let val_text = format_stat_value(&st.value);
                                        let val_color = if is_accent_stat(&st.id) {
                                            palette::ACCENT
                                        } else {
                                            palette::TEXT_PRIMARY
                                        };
                                        let resp = inner_panel_frame()
                                            .inner_margin(egui::Margin::symmetric(16.0, 12.0))
                                            .show(ui, |ui| {
                                                ui.set_width((card_w - 34.0).max(120.0));
                                                ui.vertical(|ui| {
                                                    ui.spacing_mut().item_spacing.y = 4.0;
                                                    ui.label(
                                                        egui::RichText::new(label)
                                                            .size(12.0)
                                                            .color(palette::TEXT_MUTED),
                                                    );
                                                    ui.label(mono_text(val_text, 18.0, val_color));
                                                });
                                            })
                                            .response;
                                        resp.on_hover_text(format!("Ключ API: {}", st.id));
                                    }
                                });
                                ui.add_space(gap);
                            }
                        });
                }
            },
        );
    }

    fn render_accounting_tab(&mut self, ui: &mut egui::Ui) {
        let mut dirty = false;

        // Filter entries first so the summary strip reflects the visible ledger.
        let q = self.acc_search.trim().to_lowercase();
        let filtered_indices: Vec<usize> = self
            .acc_entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                let is_closed = e.closed
                    || parse_money_input(&e.sell_total)
                        .map(|v| v > 0)
                        .unwrap_or(false);
                let match_filter = match self.acc_filter {
                    AccountingFilter::Open => !is_closed,
                    AccountingFilter::Closed => is_closed,
                    AccountingFilter::All => true,
                    AccountingFilter::Favorites => e.favorite,
                };
                let match_q = q.is_empty()
                    || e.item_name.to_lowercase().contains(&q)
                    || e.comment.to_lowercase().contains(&q);
                match_filter && match_q
            })
            .map(|(i, _)| i)
            .collect();

        // Compute summary totals over filtered entries (moment: ledger summary strip).
        let mut sum_buy: i64 = 0;
        let mut sum_revenue: i64 = 0;
        let mut closed_buy: i64 = 0;
        let mut sum_profit: i64 = 0;
        for &idx in &filtered_indices {
            let e = &self.acc_entries[idx];
            let b_opt = parse_money_input(&e.buy_total).filter(|v| *v >= 0);
            let s_opt = parse_money_input(&e.sell_total).filter(|v| *v > 0);
            if let Some(b) = b_opt {
                sum_buy = sum_buy.saturating_add(b);
            }
            if let Some(s) = s_opt {
                let g = if e.fee_5pct {
                    (s as f64 * 0.95).round() as i64
                } else {
                    s
                };
                sum_revenue = sum_revenue.saturating_add(g);
                if let Some(b) = b_opt {
                    closed_buy = closed_buy.saturating_add(b);
                    sum_profit = sum_profit.saturating_add(g.saturating_sub(b));
                }
            }
        }
        let roi_text = if closed_buy > 0 {
            let roi = (sum_profit as f64 / closed_buy as f64) * 100.0;
            format!("{roi:.1}%").replace('.', ",")
        } else {
            "—".into()
        };
        let profit_col = if sum_profit > 0 {
            palette::POSITIVE
        } else if sum_profit < 0 {
            palette::NEGATIVE
        } else {
            palette::TEXT_PRIMARY
        };

        // Summary KPI strip (4 compact stat cards, numbers only)
        let avail_w = ui.available_width();
        let stat_gap = 12.0;
        let stat_w = ((avail_w - stat_gap * 3.0) / 4.0).max(160.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = stat_gap;
            for (label, value, color) in [
                ("Покупки", format_num(sum_buy), palette::TEXT_PRIMARY),
                (
                    "Выручка после 5%",
                    format_num(sum_revenue),
                    palette::TEXT_PRIMARY,
                ),
                ("Чистая прибыль", format_signed(sum_profit), profit_col),
                ("ROI по закрытым", roi_text, profit_col),
            ] {
                inner_panel_frame()
                    .inner_margin(egui::Margin::symmetric(16.0, 12.0))
                    .show(ui, |ui| {
                        ui.set_width((stat_w - 34.0).max(120.0));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.label(
                                egui::RichText::new(label)
                                    .size(12.0)
                                    .color(palette::TEXT_MUTED),
                            );
                            ui.label(mono_text(value, 18.0, color));
                        });
                    });
            }
        });

        ui.add_space(12.0);

        // Toolbar: primary button, search, unified segmented filter, help
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if pill_button(ui, "Добавить", true, true).clicked() {
                self.acc_show_add = !self.acc_show_add;
                self.acc_show_help = false;
            }

            let search_w = (ui.available_width() - 480.0).clamp(160.0, 360.0);
            egui::Frame::none()
                .fill(palette::BG_INNER)
                .stroke(egui::Stroke::new(1.0_f32, palette::HAIRLINE_STRONG))
                .rounding(egui::Rounding::same(8.0))
                .inner_margin(egui::Margin::symmetric(12.0, 0.0))
                .show(ui, |ui| {
                    ui.set_min_size(egui::vec2(search_w, 30.0));
                    ui.set_max_size(egui::vec2(search_w, 30.0));
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.add(svg_icon(icons::SEARCH, 14.0, palette::TEXT_MUTED));
                        if ui
                            .add_sized(
                                [(search_w - 48.0).max(100.0), 28.0],
                                egui::TextEdit::singleline(&mut self.acc_search)
                                    .frame(false)
                                    .hint_text("Поиск")
                                    .margin(egui::Margin::symmetric(0.0, 6.0)),
                            )
                            .changed()
                        {
                            self.acc_page = 0;
                        }
                    });
                });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                if pill_button(ui, "Справка", self.acc_show_help, false).clicked() {
                    self.acc_show_help = !self.acc_show_help;
                    self.acc_show_add = false;
                }

                // Segmented filter group (outer 8px, pad 4px -> inner 4px)
                egui::Frame::none()
                    .fill(palette::BG_INNER)
                    .stroke(egui::Stroke::new(1.0_f32, palette::HAIRLINE))
                    .rounding(egui::Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(4.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (filter, label, icon) in [
                                (AccountingFilter::Open, "Открытые", None),
                                (AccountingFilter::Closed, "Закрытые", None),
                                (AccountingFilter::All, "Все", None),
                                (
                                    AccountingFilter::Favorites,
                                    "Избранное",
                                    Some(if self.acc_filter == AccountingFilter::Favorites {
                                        icons::STAR_FILLED
                                    } else {
                                        icons::STAR
                                    }),
                                ),
                            ] {
                                let active = self.acc_filter == filter;
                                let fg = if active {
                                    palette::TEXT_PRIMARY
                                } else {
                                    palette::TEXT_MUTED
                                };
                                let icon_tint = if filter == AccountingFilter::Favorites && active {
                                    palette::FAV_GOLD
                                } else {
                                    fg
                                };
                                let rt = if active {
                                    semi_text(label, 12.0, fg)
                                } else {
                                    egui::RichText::new(label).size(12.0).color(fg)
                                };
                                let btn = match icon {
                                    Some(src) => egui::Button::image_and_text(
                                        svg_icon(src, 14.0, icon_tint),
                                        rt,
                                    ),
                                    None => egui::Button::new(rt),
                                }
                                .fill(if active {
                                    palette::BG_RAISED
                                } else {
                                    egui::Color32::TRANSPARENT
                                })
                                .stroke(if active {
                                    egui::Stroke::new(1.0_f32, palette::HAIRLINE_STRONG)
                                } else {
                                    egui::Stroke::NONE
                                })
                                .rounding(egui::Rounding::same(4.0))
                                .min_size(egui::vec2(0.0, 24.0));
                                if ui.add(btn).clicked() {
                                    self.acc_filter = filter;
                                    self.acc_page = 0;
                                }
                            }
                        });
                    });
            });
        });

        // Inline Add Form
        if self.acc_show_add {
            ui.add_space(12.0);
            inner_panel_frame()
                .stroke(egui::Stroke::new(1.0_f32, palette::ACCENT_BORDER))
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        ui.add_sized(
                            [220.0, 32.0],
                            egui::TextEdit::singleline(&mut self.acc_new_name)
                                .hint_text("Название предмета")
                                .margin(egui::Margin::symmetric(8.0, 6.0)),
                        );
                        ui.add_sized(
                            [180.0, 32.0],
                            egui::TextEdit::singleline(&mut self.acc_new_comment)
                                .hint_text("Комментарий")
                                .margin(egui::Margin::symmetric(8.0, 6.0)),
                        );
                        ui.add_sized(
                            [56.0, 32.0],
                            egui::TextEdit::singleline(&mut self.acc_new_qty)
                                .font(egui::FontId::monospace(13.0))
                                .hint_text("Шт")
                                .margin(egui::Margin::symmetric(8.0, 6.0)),
                        );
                        ui.add_sized(
                            [104.0, 32.0],
                            egui::TextEdit::singleline(&mut self.acc_new_buy)
                                .font(egui::FontId::monospace(13.0))
                                .hint_text("Покупка")
                                .margin(egui::Margin::symmetric(8.0, 6.0)),
                        );
                        ui.add_sized(
                            [104.0, 32.0],
                            egui::TextEdit::singleline(&mut self.acc_new_sell)
                                .font(egui::FontId::monospace(13.0))
                                .hint_text("Продажа")
                                .margin(egui::Margin::symmetric(8.0, 6.0)),
                        );
                        ui.checkbox(&mut self.acc_new_fee, "5%");

                        if pill_button(ui, "Сохранить", true, true).clicked() {
                            let name = self.acc_new_name.trim().to_string();
                            if !name.is_empty() {
                                let (date, time) = current_msk_date_time();
                                let closed = parse_money_input(&self.acc_new_sell)
                                    .map(|v| v > 0)
                                    .unwrap_or(false);
                                let id = self.acc_next_id;
                                self.acc_next_id += 1;
                                self.acc_entries.insert(
                                    0,
                                    AccountingEntry {
                                        id,
                                        date,
                                        time,
                                        item_name: name,
                                        comment: self.acc_new_comment.trim().to_string(),
                                        qty: if self.acc_new_qty.trim().is_empty() {
                                            "1".into()
                                        } else {
                                            self.acc_new_qty.trim().to_string()
                                        },
                                        buy_total: self.acc_new_buy.trim().to_string(),
                                        sell_total: self.acc_new_sell.trim().to_string(),
                                        fee_5pct: self.acc_new_fee,
                                        favorite: false,
                                        closed,
                                    },
                                );
                                self.acc_new_name.clear();
                                self.acc_new_comment.clear();
                                self.acc_new_qty = "1".into();
                                self.acc_new_buy.clear();
                                self.acc_new_sell.clear();
                                self.acc_show_add = false;
                                self.acc_page = 0;
                                if closed && self.acc_filter == AccountingFilter::Open {
                                    self.acc_filter = AccountingFilter::All;
                                } else if !closed && self.acc_filter == AccountingFilter::Closed {
                                    self.acc_filter = AccountingFilter::All;
                                }
                                dirty = true;
                            }
                        }
                        if pill_button(ui, "Отмена", false, false).clicked() {
                            self.acc_show_add = false;
                        }
                    });
                });
        }

        // Inline Help Box
        if self.acc_show_help {
            ui.add_space(12.0);
            inner_panel_frame()
                .inner_margin(egui::Margin::symmetric(16.0, 12.0))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(
                            "Данные сохраняются автоматически в accounting.json.\n\
                             Заполните поле «Продажа», чтобы рассчитать выручку, прибыль и ROI (запись станет закрытой).\n\
                             Флаг «5%» учитывает комиссию аукциона (× 0,95).\n\
                             Ctrl+клик по двум строкам с одинаковым предметом объединит их.\n\
                             Правый клик по строке открывает избранное, закрытие и удаление.",
                        )
                        .size(13.0)
                        .color(palette::TEXT_SECONDARY),
                    );
                });
        }

        ui.add_space(12.0);

        let total_filtered = filtered_indices.len();
        let page_size = 25usize;
        let total_pages = total_filtered.max(1).div_ceil(page_size);
        if self.acc_page >= total_pages {
            self.acc_page = total_pages - 1;
        }
        let start = self.acc_page * page_size;
        let end = (start + page_size).min(total_filtered);
        let page_indices = filtered_indices[start..end].to_vec();

        let table_h = (ui.ctx().screen_rect().bottom() - ui.cursor().top() - 56.0).max(160.0);
        let mut to_delete: Option<usize> = None;
        let mut merge_click: Option<(usize, u64)> = None;
        let ctrl_held = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);

        if let Some(sel_id) = self.acc_merge_selected {
            if let Some(sel) = self.acc_entries.iter().find(|e| e.id == sel_id) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        egui::RichText::new(format!(
                            "Объединение: выбрано «{}» — Ctrl+клик по второй записи",
                            sel.item_name
                        ))
                        .size(12.0)
                        .color(palette::ACCENT),
                    );
                    if pill_button(ui, "Отменить", false, false).clicked() {
                        self.acc_merge_selected = None;
                    }
                });
                ui.add_space(8.0);
            } else {
                self.acc_merge_selected = None;
            }
        }

        // Main Accounting Table
        inner_panel_frame().show(ui, |ui| {
            let inner_w = ui.available_width();
            ui.set_min_height(table_h);

            let col_date = 88.0;
            let col_name = 192.0;
            let col_qty = 48.0;
            let col_buy = 92.0;
            let col_unit = 84.0;
            let col_sell = 92.0;
            let col_get = 88.0;
            let col_diff = 88.0;
            let col_pct = 64.0;
            let col_fee = 36.0;
            let gap = 8.0;
            let fixed_sum = col_date
                + col_name
                + col_qty
                + col_buy
                + col_unit
                + col_sell
                + col_get
                + col_diff
                + col_pct
                + col_fee
                + gap * 10.0
                + 24.0;
            let col_comment = (inner_w - fixed_sum).max(120.0);

            // Header Row
            egui::Frame::none()
                .fill(palette::BG_CARD)
                .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        let hdr = |ui: &mut egui::Ui, text: &str, w: f32, right: bool| {
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(w, 20.0), egui::Sense::hover());
                            let (pos, align) = if right {
                                (
                                    egui::pos2(rect.right(), rect.center().y),
                                    egui::Align2::RIGHT_CENTER,
                                )
                            } else {
                                (
                                    egui::pos2(rect.left(), rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                )
                            };
                            ui.painter().text(
                                pos,
                                align,
                                text,
                                egui::FontId::proportional(12.0),
                                palette::TEXT_MUTED,
                            );
                        };
                        hdr(ui, "Дата", col_date, false);
                        hdr(ui, "Предмет", col_name, false);
                        hdr(ui, "Комментарий", col_comment, false);
                        hdr(ui, "Шт", col_qty, true);
                        hdr(ui, "Покупка", col_buy, true);
                        hdr(ui, "За шт", col_unit, true);
                        hdr(ui, "Продажа", col_sell, true);
                        hdr(ui, "Получу", col_get, true);
                        hdr(ui, "Прибыль", col_diff, true);
                        hdr(ui, "ROI", col_pct, true);
                        hdr(ui, "5%", col_fee, true);
                    });
                });
            paint_divider(ui);

            let body_h = (table_h - 84.0).max(160.0);
            egui::ScrollArea::vertical()
                .id_salt("accounting_table_scroll")
                .min_scrolled_height(body_h)
                .max_height(body_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if page_indices.is_empty() {
                        ui.add_space(48.0);
                        ui.vertical_centered(|ui| {
                            ui.label(semi_text("Записей пока нет", 14.0, palette::TEXT_PRIMARY));
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new("Нажмите «Добавить», чтобы внести первую сделку")
                                    .size(13.0)
                                    .color(palette::TEXT_MUTED),
                            );
                        });
                    }

                    let mut last_date = String::new();
                    for (row_i, idx) in page_indices.into_iter().enumerate() {
                        let entry_date = self.acc_entries[idx].date.clone();
                        if entry_date != last_date {
                            last_date = entry_date.clone();
                            egui::Frame::none()
                                .fill(palette::BG_CARD)
                                .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(semi_text(
                                        format_date_group_ru(&entry_date),
                                        12.0,
                                        palette::TEXT_SECONDARY,
                                    ));
                                });
                            paint_divider(ui);
                        }

                        let entry = &mut self.acc_entries[idx];
                        let qty_val = parse_money_input(&entry.qty).unwrap_or(1).max(1);
                        let buy_opt = parse_money_input(&entry.buy_total).filter(|v| *v >= 0);
                        let sell_opt = parse_money_input(&entry.sell_total).filter(|v| *v > 0);
                        let is_closed = entry.closed || sell_opt.is_some();
                        let is_merge_sel = self.acc_merge_selected == Some(entry.id);

                        let row_bg = if is_merge_sel {
                            palette::BG_SELECTED
                        } else if !is_closed {
                            palette::BG_INNER
                        } else if row_i % 2 == 1 {
                            palette::BG_ROW_ALT
                        } else {
                            palette::BG_INNER
                        };

                        let row_resp = egui::Frame::none()
                            .fill(row_bg)
                            .stroke(if is_merge_sel {
                                egui::Stroke::new(1.0_f32, palette::ACCENT_BORDER)
                            } else {
                                egui::Stroke::NONE
                            })
                            .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = gap;

                                    // Date / Time stacked (quiet borderless mono)
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(col_date, 36.0),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.y = 0.0;
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(&mut entry.date)
                                                        .desired_width(col_date)
                                                        .frame(false)
                                                        .font(egui::FontId::monospace(12.0))
                                                        .text_color(palette::TEXT_SECONDARY),
                                                )
                                                .changed()
                                            {
                                                dirty = true;
                                            }
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(&mut entry.time)
                                                        .desired_width(col_date)
                                                        .frame(false)
                                                        .font(egui::FontId::monospace(12.0))
                                                        .text_color(palette::TEXT_MUTED),
                                                )
                                                .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );

                                    // Favorite SVG star + Item name + copy icon
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(col_name, 36.0),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            let star_btn = egui::Button::image(svg_icon(
                                                if entry.favorite {
                                                    icons::STAR_FILLED
                                                } else {
                                                    icons::STAR
                                                },
                                                14.0,
                                                if entry.favorite {
                                                    palette::FAV_GOLD
                                                } else {
                                                    palette::TEXT_MUTED
                                                },
                                            ))
                                            .fill(egui::Color32::TRANSPARENT)
                                            .stroke(egui::Stroke::NONE)
                                            .min_size(egui::vec2(20.0, 20.0));
                                            if ui
                                                .add(star_btn)
                                                .on_hover_text("В избранное")
                                                .clicked()
                                            {
                                                entry.favorite = !entry.favorite;
                                                dirty = true;
                                            }

                                            let name_resp = ui.add(
                                                egui::Label::new(semi_text(
                                                    &entry.item_name,
                                                    13.0,
                                                    palette::TEXT_PRIMARY,
                                                ))
                                                .truncate()
                                                .sense(egui::Sense::click()),
                                            );
                                            if name_resp
                                                .on_hover_text(&entry.item_name)
                                                .clicked()
                                                && ctrl_held
                                            {
                                                merge_click = Some((idx, entry.id));
                                            }
                                            if ui
                                                .add(
                                                    egui::Button::image(svg_icon(
                                                        icons::COPY,
                                                        12.0,
                                                        palette::TEXT_MUTED,
                                                    ))
                                                    .fill(egui::Color32::TRANSPARENT)
                                                    .stroke(egui::Stroke::NONE),
                                                )
                                                .on_hover_text("Скопировать название")
                                                .clicked()
                                            {
                                                ui.output_mut(|o| {
                                                    o.copied_text = entry.item_name.clone()
                                                });
                                            }
                                        },
                                    );

                                    // Comment (borderless)
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut entry.comment)
                                                .desired_width(col_comment)
                                                .hint_text("Комментарий")
                                                .frame(false),
                                        )
                                        .changed()
                                    {
                                        dirty = true;
                                    }

                                    // Qty
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut entry.qty)
                                                .desired_width(col_qty)
                                                .frame(false)
                                                .font(egui::FontId::monospace(13.0))
                                                .horizontal_align(egui::Align::RIGHT),
                                        )
                                        .changed()
                                    {
                                        dirty = true;
                                    }

                                    // Buy total
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut entry.buy_total)
                                                .desired_width(col_buy)
                                                .frame(false)
                                                .font(egui::FontId::monospace(13.0))
                                                .horizontal_align(egui::Align::RIGHT)
                                                .hint_text("—"),
                                        )
                                        .changed()
                                    {
                                        dirty = true;
                                    }

                                    // Per unit (calculated)
                                    let unit_str = buy_opt
                                        .map(|b| format_num(b / qty_val))
                                        .unwrap_or_else(|| "—".into());
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(col_unit, 24.0),
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(mono_text(
                                                unit_str,
                                                12.0,
                                                palette::TEXT_MUTED,
                                            ));
                                        },
                                    );

                                    // Sell total
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut entry.sell_total)
                                                .desired_width(col_sell)
                                                .frame(false)
                                                .font(egui::FontId::monospace(13.0))
                                                .horizontal_align(egui::Align::RIGHT)
                                                .hint_text("—"),
                                        )
                                        .changed()
                                    {
                                        dirty = true;
                                    }

                                    // Net proceeds ("Получу")
                                    let get_opt = sell_opt.map(|s| {
                                        if entry.fee_5pct {
                                            (s as f64 * 0.95).round() as i64
                                        } else {
                                            s
                                        }
                                    });
                                    let get_str = get_opt
                                        .map(format_num)
                                        .unwrap_or_else(|| "—".into());
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(col_get, 24.0),
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(mono_text(
                                                get_str,
                                                13.0,
                                                palette::TEXT_SECONDARY,
                                            ));
                                        },
                                    );

                                    // Profit
                                    let diff_opt = match (get_opt, buy_opt) {
                                        (Some(g), Some(b)) => Some(g.saturating_sub(b)),
                                        _ => None,
                                    };
                                    let (diff_str, diff_col) = match diff_opt {
                                        Some(d) if d > 0 => {
                                            (format_signed(d), palette::POSITIVE)
                                        }
                                        Some(d) if d < 0 => {
                                            (format_num(d), palette::NEGATIVE)
                                        }
                                        Some(_) => ("0".into(), palette::TEXT_SECONDARY),
                                        None => ("—".into(), palette::TEXT_MUTED),
                                    };
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(col_diff, 24.0),
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(mono_text(diff_str, 13.0, diff_col));
                                        },
                                    );

                                    // ROI % (Russian comma decimal)
                                    let (pct_str, pct_col) = match (diff_opt, buy_opt) {
                                        (Some(d), Some(b)) if b > 0 => {
                                            let pct = (d as f64 / b as f64) * 100.0;
                                            let col = if pct > 0.0 {
                                                palette::POSITIVE
                                            } else if pct < 0.0 {
                                                palette::NEGATIVE
                                            } else {
                                                palette::TEXT_SECONDARY
                                            };
                                            (format!("{pct:.1}%").replace('.', ","), col)
                                        }
                                        _ => ("—".into(), palette::TEXT_MUTED),
                                    };
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(col_pct, 24.0),
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(mono_text(pct_str, 12.0, pct_col));
                                        },
                                    );

                                    // 5% checkbox
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(col_fee, 24.0),
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.checkbox(&mut entry.fee_5pct, "").changed() {
                                                dirty = true;
                                            }
                                        },
                                    );
                                });
                            })
                            .response;

                        row_resp.context_menu(|ui| {
                            let fav_label = if self.acc_entries[idx].favorite {
                                "Убрать из избранного"
                            } else {
                                "В избранное"
                            };
                            if ui.button(fav_label).clicked() {
                                self.acc_entries[idx].favorite = !self.acc_entries[idx].favorite;
                                dirty = true;
                                ui.close_menu();
                            }
                            let close_label = if self.acc_entries[idx].closed {
                                "Открыть заново"
                            } else {
                                "Отметить закрытым"
                            };
                            if ui.button(close_label).clicked() {
                                self.acc_entries[idx].closed = !self.acc_entries[idx].closed;
                                dirty = true;
                                ui.close_menu();
                            }
                            if ui.button("Удалить запись").clicked() {
                                to_delete = Some(idx);
                                ui.close_menu();
                            }
                        });
                        paint_divider(ui);
                    }
                });

            paint_divider(ui);
            egui::Frame::none()
                .fill(palette::BG_CARD)
                .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(mono_text(
                            format!(
                                "Всего {} · Ctrl+клик объединяет одинаковые предметы",
                                format_num(total_filtered as i64)
                            ),
                            12.0,
                            palette::TEXT_MUTED,
                        ));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let next_enabled = self.acc_page + 1 < total_pages;
                            if page_nav_icon_btn(ui, icons::CHEVRON_RIGHT, next_enabled).clicked() {
                                self.acc_page += 1;
                            }
                            egui::Frame::none()
                                .fill(palette::BG_INNER)
                                .stroke(egui::Stroke::new(1.0_f32, palette::HAIRLINE))
                                .rounding(egui::Rounding::same(6.0))
                                .inner_margin(egui::Margin::symmetric(12.0, 4.0))
                                .show(ui, |ui| {
                                    ui.label(mono_text(
                                        format!("{} / {total_pages}", self.acc_page + 1),
                                        12.0,
                                        palette::TEXT_PRIMARY,
                                    ));
                                });
                            let prev_enabled = self.acc_page > 0;
                            if page_nav_icon_btn(ui, icons::CHEVRON_LEFT, prev_enabled).clicked() {
                                self.acc_page = self.acc_page.saturating_sub(1);
                            }
                        });
                    });
                });
        });

        let mut merge_pair: Option<(usize, usize)> = None;
        if let Some((clicked_idx, clicked_id)) = merge_click {
            if let Some(prev_id) = self.acc_merge_selected {
                if prev_id != clicked_id {
                    if let Some(prev_idx) = self.acc_entries.iter().position(|e| e.id == prev_id) {
                        merge_pair = Some((prev_idx, clicked_idx));
                    }
                }
                self.acc_merge_selected = None;
            } else {
                self.acc_merge_selected = Some(clicked_id);
            }
        }

        if let Some((i1, i2)) = merge_pair {
            let (keep, drop_idx) = if i1 < i2 { (i1, i2) } else { (i2, i1) };
            let n1 = self.acc_entries[keep].item_name.trim().to_lowercase();
            let n2 = self.acc_entries[drop_idx].item_name.trim().to_lowercase();
            if !n1.is_empty() && n1 == n2 {
                let q1 = parse_money_input(&self.acc_entries[keep].qty)
                    .unwrap_or(1)
                    .max(1);
                let q2 = parse_money_input(&self.acc_entries[drop_idx].qty)
                    .unwrap_or(1)
                    .max(1);
                let b1 = parse_money_input(&self.acc_entries[keep].buy_total)
                    .filter(|v| *v >= 0)
                    .unwrap_or(0);
                let b2 = parse_money_input(&self.acc_entries[drop_idx].buy_total)
                    .filter(|v| *v >= 0)
                    .unwrap_or(0);
                let s1 = parse_money_input(&self.acc_entries[keep].sell_total)
                    .filter(|v| *v >= 0)
                    .unwrap_or(0);
                let s2 = parse_money_input(&self.acc_entries[drop_idx].sell_total)
                    .filter(|v| *v >= 0)
                    .unwrap_or(0);
                let dropped_fav = self.acc_entries[drop_idx].favorite;
                let dropped_closed = self.acc_entries[drop_idx].closed;
                let dropped_comment = self.acc_entries[drop_idx].comment.trim().to_string();
                let b_sum = b1.saturating_add(b2);
                let s_sum = s1.saturating_add(s2);
                self.acc_entries[keep].qty = q1.saturating_add(q2).to_string();
                self.acc_entries[keep].buy_total = if b_sum > 0 {
                    b_sum.to_string()
                } else {
                    String::new()
                };
                self.acc_entries[keep].sell_total = if s_sum > 0 {
                    s_sum.to_string()
                } else {
                    String::new()
                };
                self.acc_entries[keep].favorite |= dropped_fav;
                self.acc_entries[keep].closed =
                    (self.acc_entries[keep].closed && dropped_closed) || s_sum > 0;
                if !dropped_comment.is_empty() {
                    if self.acc_entries[keep].comment.trim().is_empty() {
                        self.acc_entries[keep].comment = dropped_comment;
                    } else {
                        self.acc_entries[keep]
                            .comment
                            .push_str(&format!("; {dropped_comment}"));
                    }
                }
                self.acc_entries.remove(drop_idx);
                dirty = true;
            }
        }

        if let Some(idx) = to_delete {
            if idx < self.acc_entries.len() {
                let removed_id = self.acc_entries[idx].id;
                if self.acc_merge_selected == Some(removed_id) {
                    self.acc_merge_selected = None;
                }
                self.acc_entries.remove(idx);
                dirty = true;
            }
        }

        if dirty {
            save_accounting(&self.acc_entries);
        }
    }

    fn render_toasts(&self, ctx: &egui::Context) {
        if self.toasts.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::new("toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -36.0])
            .show(ctx, |ui| {
                ui.set_max_width(296.0);
                for t in &self.toasts {
                    let profit_col = if t.lot.profit >= 0 {
                        palette::POSITIVE
                    } else {
                        palette::NEGATIVE
                    };
                    let resp = egui::Frame::popup(ui.style())
                        .fill(palette::BG_CARD)
                        .stroke(egui::Stroke::new(1.0_f32, palette::HAIRLINE_STRONG))
                        .rounding(egui::Rounding::same(12.0))
                        .inner_margin(egui::Margin {
                            left: 16.0,
                            right: 12.0,
                            top: 10.0,
                            bottom: 10.0,
                        })
                        .show(ui, |ui| {
                            ui.set_width(268.0);
                            let title = if t.lot.item_name.is_empty() {
                                &t.lot.item_id
                            } else {
                                &t.lot.item_name
                            };
                            ui.horizontal(|ui| {
                                ui.set_width(268.0);
                                ui.add(
                                    egui::Label::new(semi_text(
                                        format!("{title} ×{}", t.lot.amount),
                                        13.0,
                                        palette::TEXT_PRIMARY,
                                    ))
                                    .truncate()
                                    .selectable(false),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(mono_text(
                                            format_signed(t.lot.profit),
                                            13.0,
                                            profit_col,
                                        ));
                                    },
                                );
                            });
                            ui.add_space(2.0);
                            let meta = match t.lot.sold_per_day {
                                Some(spd) if spd > 0.0 => format!(
                                    "Выкуп {} · {} сделок/д",
                                    format_num(t.lot.buyout_price),
                                    format_f64_n1(spd)
                                ),
                                _ => format!("Выкуп {}", format_num(t.lot.buyout_price)),
                            };
                            ui.label(mono_text(meta, 12.0, palette::TEXT_MUTED));
                        })
                        .response;

                    let bar = egui::Rect::from_min_max(
                        egui::pos2(resp.rect.min.x + 1.0, resp.rect.min.y + 10.0),
                        egui::pos2(resp.rect.min.x + 3.0, resp.rect.max.y - 10.0),
                    );
                    ui.painter().rect_filled(bar, 1.0, profit_col);
                    ui.add_space(8.0);
                }
            });
        if let Some(next_exp) = self.toasts.iter().map(|t| t.expires_at).min() {
            let delay = next_exp
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(50));
            ctx.request_repaint_after(delay);
        }
    }
}

fn semi_text(text: impl Into<String>, size: f32, color: egui::Color32) -> egui::RichText {
    egui::RichText::new(text)
        .font(egui::FontId::new(size, semibold_family()))
        .color(color)
}

fn mono_text(text: impl Into<String>, size: f32, color: egui::Color32) -> egui::RichText {
    egui::RichText::new(text)
        .font(egui::FontId::monospace(size))
        .color(color)
}

fn card_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(palette::BG_CARD)
        .stroke(egui::Stroke::new(1.0_f32, palette::HAIRLINE))
        .rounding(egui::Rounding::same(12.0))
        .inner_margin(egui::Margin::same(16.0))
}

fn inner_panel_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(palette::BG_INNER)
        .stroke(egui::Stroke::new(1.0_f32, palette::HAIRLINE))
        .rounding(egui::Rounding::same(8.0))
}

fn paint_divider(ui: &mut egui::Ui) {
    let rect = ui.available_rect_before_wrap();
    let y = rect.min.y;
    ui.painter().line_segment(
        [egui::pos2(rect.min.x, y), egui::pos2(rect.max.x, y)],
        egui::Stroke::new(1.0_f32, palette::HAIRLINE),
    );
    ui.allocate_exact_size(egui::vec2(rect.width().max(1.0), 1.0), egui::Sense::hover());
}

struct LotTableColumns {
    total_w: f32,
    spans: [(f32, f32); 9],
}

impl LotTableColumns {
    fn compute(container_w: f32) -> Self {
        let fixed_w = COL_AMOUNT_W
            + COL_PRICE_W
            + COL_UNIT_W
            + COL_TARGET_W
            + COL_PROFIT_W
            + COL_LIQ_W
            + COL_UNITS_DAY_W
            + COL_UPDATED_W
            + COL_GAP * 8.0
            + TABLE_PAD_X * 2.0;
        let name_w = (container_w - fixed_w).max(COL_NAME_MIN_W);
        let widths = [
            name_w,
            COL_AMOUNT_W,
            COL_PRICE_W,
            COL_UNIT_W,
            COL_TARGET_W,
            COL_PROFIT_W,
            COL_LIQ_W,
            COL_UNITS_DAY_W,
            COL_UPDATED_W,
        ];
        let mut spans = [(0.0, 0.0); 9];
        let mut x = TABLE_PAD_X;
        for (i, w) in widths.iter().enumerate() {
            spans[i] = (x, *w);
            x += *w + COL_GAP;
        }
        Self {
            total_w: name_w + fixed_w,
            spans,
        }
    }

    fn cell_rect(&self, row_rect: egui::Rect, col_idx: usize) -> egui::Rect {
        let (x, w) = self.spans[col_idx];
        egui::Rect::from_min_size(
            egui::pos2(row_rect.min.x + x, row_rect.min.y),
            egui::vec2(w, row_rect.height()),
        )
    }
}

fn svg_icon<'a>(
    source: egui::ImageSource<'a>,
    size: f32,
    tint: egui::Color32,
) -> egui::Image<'a> {
    egui::Image::new(source)
        .fit_to_exact_size(egui::vec2(size, size))
        .tint(tint)
}

fn labeled_field(ui: &mut egui::Ui, label: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(egui::RichText::new(label).size(12.0).color(palette::TEXT_MUTED));
        add_contents(ui);
    });
}

fn pill_button(ui: &mut egui::Ui, text: &str, active: bool, accent: bool) -> egui::Response {
    pill_icon_button(ui, None, text, active, accent)
}

fn pill_icon_button(
    ui: &mut egui::Ui,
    icon: Option<egui::ImageSource<'static>>,
    text: &str,
    active: bool,
    accent: bool,
) -> egui::Response {
    let (bg, border, txt) = if accent && active {
        (palette::ACCENT, palette::ACCENT, palette::TEXT_ON_ACCENT)
    } else if active {
        (palette::BG_SELECTED, palette::ACCENT_BORDER, palette::ACCENT)
    } else {
        (palette::BG_RAISED, palette::HAIRLINE, palette::TEXT_PRIMARY)
    };
    let rt = if accent && active {
        semi_text(text, 13.0, txt)
    } else {
        egui::RichText::new(text).size(13.0).color(txt)
    };
    let button = match icon {
        Some(src) => egui::Button::image_and_text(svg_icon(src, 14.0, txt), rt),
        None => egui::Button::new(rt),
    }
    .fill(bg)
    .stroke(egui::Stroke::new(1.0_f32, border))
    .rounding(egui::Rounding::same(8.0))
    .min_size(egui::vec2(0.0, 32.0));
    ui.add(button)
}

fn page_nav_icon_btn(
    ui: &mut egui::Ui,
    icon: egui::ImageSource<'static>,
    enabled: bool,
) -> egui::Response {
    let tint = if enabled {
        palette::TEXT_PRIMARY
    } else {
        palette::TEXT_MUTED.linear_multiply(0.5)
    };
    let button = egui::Button::image(svg_icon(icon, 14.0, tint))
        .fill(palette::BG_RAISED)
        .stroke(egui::Stroke::new(1.0_f32, palette::HAIRLINE))
        .rounding(egui::Rounding::same(8.0))
        .min_size(egui::vec2(28.0, 28.0));
    ui.add_enabled(enabled, button)
}

fn metric_cell(ui: &mut egui::Ui, label: &str, value: &str, color: Option<egui::Color32>) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.add(
            egui::Label::new(egui::RichText::new(label).size(12.0).color(palette::TEXT_MUTED))
                .truncate(),
        );
        ui.add(
            egui::Label::new(mono_text(
                value,
                14.0,
                color.unwrap_or(palette::TEXT_PRIMARY),
            ))
            .truncate(),
        );
    });
}

fn detail_row(
    ui: &mut egui::Ui,
    label: &str,
    value: String,
    label_color: egui::Color32,
    value_color: egui::Color32,
    strong: bool,
) {
    ui.horizontal(|ui| {
        let lrt = if strong {
            semi_text(label, 13.0, label_color)
        } else {
            egui::RichText::new(label).size(13.0).color(label_color)
        };
        let vrt = mono_text(value, if strong { 14.0 } else { 13.0 }, value_color);
        ui.label(lrt);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(vrt);
        });
    });
}

fn detail_row_text(ui: &mut egui::Ui, label: &str, value: String) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(label)
                .size(13.0)
                .color(palette::TEXT_SECONDARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(value)
                    .size(13.0)
                    .color(palette::TEXT_PRIMARY),
            );
        });
    });
}

fn cell_right_rect(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    text: &str,
    color: egui::Color32,
    _strong: bool,
) {
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            ui.add(
                egui::Label::new(mono_text(text, 13.0, color))
                    .truncate()
                    .selectable(false),
            );
        },
    );
}

fn nav_pill(ui: &mut egui::Ui, text: &str, active: bool) -> egui::Response {
    let (bg, border, txt_color) = if active {
        (
            palette::BG_RAISED,
            palette::HAIRLINE_STRONG,
            palette::TEXT_PRIMARY,
        )
    } else {
        (
            egui::Color32::TRANSPARENT,
            egui::Color32::TRANSPARENT,
            palette::TEXT_MUTED,
        )
    };
    let rt = if active {
        semi_text(text, 13.0, txt_color)
    } else {
        egui::RichText::new(text).size(13.0).color(txt_color)
    };
    let button = egui::Button::new(rt)
        .fill(bg)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .rounding(egui::Rounding::same(8.0))
        .min_size(egui::vec2(0.0, 32.0));
    let resp = ui.add(button);
    if active {
        let r = resp.rect;
        ui.painter().line_segment(
            [
                egui::pos2(r.min.x + 8.0, r.min.y + 1.0),
                egui::pos2(r.max.x - 8.0, r.min.y + 1.0),
            ],
            egui::Stroke::new(1.0_f32, palette::HIGHLIGHT_TOP),
        );
    }
    resp
}

fn table_col_rect(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    text: &str,
    align: egui::Align,
    sort_state: Option<(bool, Option<usize>)>,
    col_idx: usize,
) -> egui::Response {
    let resp = ui
        .interact(
            rect,
            ui.id().with(("lot_col_hdr", col_idx)),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(
            "ЛКМ — сортировать по колонке\nShift+ЛКМ или ПКМ — дополнительная сортировка",
        );
    let color = if sort_state.is_some() {
        palette::TEXT_PRIMARY
    } else if resp.hovered() {
        palette::TEXT_SECONDARY
    } else {
        palette::TEXT_MUTED
    };
    let layout = if align == egui::Align::RIGHT {
        egui::Layout::right_to_left(egui::Align::Center)
    } else {
        egui::Layout::left_to_right(egui::Align::Center)
    };
    ui.allocate_new_ui(
        egui::UiBuilder::new().max_rect(rect).layout(layout),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let draw_indicator = |ui: &mut egui::Ui, asc: bool, rank: Option<usize>| {
                let arrow = if asc {
                    icons::ARROW_UP
                } else {
                    icons::ARROW_DOWN
                };
                ui.add(svg_icon(arrow, 12.0, palette::ACCENT));
                if let Some(r) = rank {
                    ui.label(mono_text(r.to_string(), 11.0, palette::ACCENT));
                }
            };
            let label = if sort_state.is_some() {
                semi_text(text, 12.0, color)
            } else {
                egui::RichText::new(text).size(12.0).color(color)
            };
            if align == egui::Align::RIGHT {
                if let Some((asc, rank)) = sort_state {
                    draw_indicator(ui, asc, rank);
                }
                ui.add(egui::Label::new(label).truncate().selectable(false));
            } else {
                ui.add(egui::Label::new(label).truncate().selectable(false));
                if let Some((asc, rank)) = sort_state {
                    draw_indicator(ui, asc, rank);
                }
            }
        },
    );
    resp
}

fn time_chip(ui: &mut egui::Ui, text: &str, active: bool) -> egui::Response {
    let (bg, border, txt_color) = if active {
        (palette::BG_RAISED, palette::HAIRLINE_STRONG, palette::ACCENT)
    } else {
        (
            egui::Color32::TRANSPARENT,
            egui::Color32::TRANSPARENT,
            palette::TEXT_MUTED,
        )
    };
    let rt = if active {
        semi_text(text, 12.0, txt_color)
    } else {
        egui::RichText::new(text).size(12.0).color(txt_color)
    };
    let button = egui::Button::new(rt)
        .fill(bg)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .rounding(egui::Rounding::same(4.0))
        .min_size(egui::vec2(40.0, 24.0));
    ui.add(button)
}

/// Port of `PriceChartControl.NiceCeiling` & `CreateAxisScale` & `FormatAxis`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ChartAxisScale {
    min: f64,
    max: f64,
    step: f64,
    intervals: usize,
}

fn nice_ceiling(value: f64) -> f64 {
    let safe = value.max(1e-9);
    let y = safe.log10().floor();
    let pow = 10.0_f64.powf(y);
    let norm = safe / pow;
    let mult = if norm <= 1.0 {
        1.0
    } else if norm <= 2.0 {
        2.0
    } else if norm <= 2.5 {
        2.5
    } else if norm <= 5.0 {
        5.0
    } else {
        10.0
    };
    mult * pow
}

fn create_axis_scale(data_min: f64, data_max: f64) -> ChartAxisScale {
    let mid = (data_min + data_max) / 2.0;
    let span = (data_max - data_min).max(0.0);
    let pad = if span > 0.0 {
        (span * 0.08).max(mid.abs() * 0.0025)
    } else {
        (mid.abs() * 0.04).max(0.5)
    };
    let low = (data_min - pad).max(0.0);
    let high = data_max + pad;
    let mut step = nice_ceiling(((high - low) / 4.0).max(f64::MIN_POSITIVE));
    let mut min = ((low / step).floor() * step).max(0.0);
    let mut max = (high / step).ceil() * step;
    let mut intervals = ((max - min) / step).round().max(1.0) as usize;
    if intervals > 6 {
        step = nice_ceiling(step * 1.01);
        min = ((low / step).floor() * step).max(0.0);
        max = (high / step).ceil() * step;
        intervals = ((max - min) / step).round().max(1.0) as usize;
    }
    ChartAxisScale {
        min,
        max,
        step,
        intervals,
    }
}

fn format_scaled_axis(value: f64, step: f64, divisor: f64, suffix: &str) -> String {
    let scaled_step = step / divisor;
    let scaled_val = value / divisor;
    let formatted = if scaled_step < 0.1 {
        format!("{scaled_val:.2}").replace('.', ",")
    } else if scaled_step < 1.0 {
        format!("{scaled_val:.1}").replace('.', ",")
    } else {
        format!("{scaled_val:.0}")
    };
    format!("{formatted}{suffix}")
}

fn format_axis_step(value: f64, step: f64) -> String {
    let abs = value.abs();
    if abs >= 1_000_000.0 {
        format_scaled_axis(value, step, 1_000_000.0, "м")
    } else if abs >= 1_000.0 {
        format_scaled_axis(value, step, 1_000.0, "к")
    } else if step < 0.1 {
        format!("{value:.2}").replace('.', ",")
    } else if step < 1.0 {
        format!("{value:.1}").replace('.', ",")
    } else {
        format_num(f64_to_i64(value))
    }
}

fn catmull_rom_smooth(pts: &[egui::Pos2], steps_per_seg: usize) -> Vec<egui::Pos2> {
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
            out.push(egui::pos2(x, y));
        }
    }
    out.push(pts[last]);
    out
}

fn render_price_chart(ui: &mut egui::Ui, lot: &Lot, period: ChartPeriod) {
    let series = generate_price_series(lot, period);
    let min_val = series.iter().map(|(_, v)| *v).min().unwrap_or(0);
    let max_val = series.iter().map(|(_, v)| *v).max().unwrap_or(100);
    let buyout_unit = f64_to_i64(lot_effective_unit_price(lot));

    // Compact mono summary strip above the chart (moment: instant price context)
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        ui.label(mono_text(
            format!("Мин {}", format_num(min_val)),
            12.0,
            palette::TEXT_MUTED,
        ));
        ui.label(mono_text(
            format!("Макс {}", format_num(max_val)),
            12.0,
            palette::TEXT_MUTED,
        ));
        ui.label(mono_text(
            format!("Выкуп {}", format_num(buyout_unit)),
            12.0,
            palette::TEXT_SECONDARY,
        ));
    });
    ui.add_space(8.0);

    let chart_h = ui.available_height().clamp(168.0, 260.0);
    let chart_w = ui.available_width().max(180.0);

    let (outer_rect, resp) =
        ui.allocate_exact_size(egui::vec2(chart_w, chart_h), egui::Sense::hover());
    let p = ui.painter();

    p.rect(
        outer_rect,
        egui::Rounding::same(8.0),
        palette::BG_INNER,
        egui::Stroke::new(1.0_f32, palette::HAIRLINE),
    );

    if series.len() < 2 {
        return;
    }

    let left_pad = 52.0;
    let right_pad = 16.0;
    let top_pad = 16.0;
    let bottom_pad = 28.0;

    let plot = egui::Rect::from_min_max(
        egui::pos2(outer_rect.min.x + left_pad, outer_rect.min.y + top_pad),
        egui::pos2(outer_rect.max.x - right_pad, outer_rect.max.y - bottom_pad),
    );
    if plot.width() <= 10.0 || plot.height() <= 10.0 {
        return;
    }

    // Include buyout_unit in the vertical axis range when close enough so the reference line reads cleanly.
    let series_min = min_val as f64;
    let series_max = max_val as f64;
    let span = (series_max - series_min).max(1.0);
    let bu_f = buyout_unit as f64;
    let show_buyout_ref =
        bu_f > 0.0 && bu_f >= series_min - span * 0.6 && bu_f <= series_max + span * 0.6;
    let scale_min = if show_buyout_ref {
        series_min.min(bu_f)
    } else {
        series_min
    };
    let scale_max = if show_buyout_ref {
        series_max.max(bu_f)
    } else {
        series_max
    };
    let scale = create_axis_scale(scale_min, scale_max);
    let y_min = scale.min;
    let y_max = if scale.max > y_min {
        scale.max
    } else {
        y_min + 1.0
    };

    // Horizontal grid lines & readable mono Y-axis labels
    for t_idx in 0..=scale.intervals {
        let frac = t_idx as f32 / scale.intervals as f32;
        let y = plot.min.y + frac * plot.height();
        p.line_segment(
            [egui::pos2(plot.min.x, y), egui::pos2(plot.max.x, y)],
            egui::Stroke::new(1.0_f32, palette::HAIRLINE),
        );
        let val = (scale.max - scale.step * f64::from(t_idx as u32)).max(0.0);
        p.text(
            egui::pos2(plot.min.x - 8.0, y),
            egui::Align2::RIGHT_CENTER,
            format_axis_step(val, scale.step),
            egui::FontId::monospace(11.0),
            palette::TEXT_MUTED,
        );
    }

    // X-axis labels (start, mid, end)
    let x_indices = [0usize, series.len() / 2, series.len() - 1];
    for &idx in &x_indices {
        let frac = idx as f32 / (series.len() - 1) as f32;
        let x = plot.min.x + frac * plot.width();
        let align = if idx == 0 {
            egui::Align2::LEFT_TOP
        } else if idx == series.len() - 1 {
            egui::Align2::RIGHT_TOP
        } else {
            egui::Align2::CENTER_TOP
        };
        p.text(
            egui::pos2(x, plot.max.y + 8.0),
            align,
            &series[idx].0,
            egui::FontId::monospace(11.0),
            palette::TEXT_MUTED,
        );
    }

    // Raw data points
    let pts: Vec<egui::Pos2> = series
        .iter()
        .enumerate()
        .map(|(i, (_, val))| {
            let tx = i as f32 / (series.len() - 1) as f32;
            let ty = ((*val as f64 - y_min) / (y_max - y_min)).clamp(0.0, 1.0) as f32;
            egui::pos2(
                plot.min.x + tx * plot.width(),
                plot.max.y - ty * plot.height(),
            )
        })
        .collect();

    // Smooth curve clipped vertically to plot bounds
    let smooth_pts: Vec<egui::Pos2> = catmull_rom_smooth(&pts, 6)
        .into_iter()
        .map(|pt| egui::pos2(pt.x, pt.y.clamp(plot.min.y, plot.max.y)))
        .collect();

    // Terracotta area gradient under smooth curve (matches brand accent)
    let fill_top = egui::Color32::from_rgba_unmultiplied(217, 119, 87, 46);
    let fill_bottom = egui::Color32::from_rgba_unmultiplied(217, 119, 87, 0);
    let mut mesh = egui::Mesh::default();
    for (i, pt) in smooth_pts.iter().enumerate() {
        let top_idx = mesh.vertices.len() as u32;
        mesh.colored_vertex(*pt, fill_top);
        mesh.colored_vertex(egui::pos2(pt.x, plot.max.y), fill_bottom);
        if i > 0 {
            let prev_top = top_idx - 2;
            let prev_bot = top_idx - 1;
            mesh.add_triangle(prev_top, top_idx, top_idx + 1);
            mesh.add_triangle(prev_top, top_idx + 1, prev_bot);
        }
    }
    p.add(egui::Shape::mesh(mesh));

    // Dashed horizontal reference line for unit buyout price
    if show_buyout_ref {
        let ty = ((bu_f - y_min) / (y_max - y_min)).clamp(0.0, 1.0) as f32;
        let ref_y = plot.max.y - ty * plot.height();
        let dash_stroke = egui::Stroke::new(
            1.0_f32,
            egui::Color32::from_rgba_unmultiplied(236, 234, 228, 86),
        );
        let mut x = plot.min.x;
        while x < plot.max.x {
            let x_end = (x + 4.0).min(plot.max.x);
            p.line_segment([egui::pos2(x, ref_y), egui::pos2(x_end, ref_y)], dash_stroke);
            x += 8.0;
        }
        p.text(
            egui::pos2(plot.max.x, (ref_y - 4.0).max(plot.min.y + 10.0)),
            egui::Align2::RIGHT_BOTTOM,
            "выкуп",
            egui::FontId::monospace(11.0),
            palette::TEXT_SECONDARY,
        );
    }

    // Smooth terracotta line
    p.add(egui::Shape::line(
        smooth_pts,
        egui::Stroke::new(2.0_f32, palette::ACCENT),
    ));

    // Last data point marker
    if let Some(&last_pt) = pts.last() {
        p.circle_filled(last_pt, 3.5, palette::ACCENT);
        p.circle_stroke(last_pt, 5.0, egui::Stroke::new(1.5_f32, palette::BG_INNER));
    }

    // Interactive hover crosshair & tooltip with Δ vs buyout
    if let Some(hover_pos) = resp.hover_pos() {
        if plot.contains(hover_pos) {
            let rel_x = ((hover_pos.x - plot.min.x) / plot.width()).clamp(0.0, 1.0);
            let idx = (rel_x * (pts.len() - 1) as f32).round() as usize;
            let idx = idx.min(pts.len() - 1);
            let pt = pts[idx];
            let (ref time_lbl, price_val) = series[idx];
            let delta = price_val.saturating_sub(buyout_unit);

            p.line_segment(
                [egui::pos2(pt.x, plot.min.y), egui::pos2(pt.x, plot.max.y)],
                egui::Stroke::new(
                    1.0_f32,
                    egui::Color32::from_rgba_unmultiplied(236, 234, 228, 72),
                ),
            );
            p.circle_filled(pt, 4.0, palette::ACCENT);
            p.circle_stroke(pt, 6.0, egui::Stroke::new(1.5_f32, palette::BG_INNER));

            let tip_w = 148.0;
            let tip_h = 64.0;
            let tip_x = if pt.x + 12.0 + tip_w <= outer_rect.max.x - 8.0 {
                pt.x + 12.0
            } else {
                (pt.x - tip_w - 12.0).max(outer_rect.min.x + 8.0)
            };
            let tip_y = (pt.y - tip_h - 8.0).max(outer_rect.min.y + 8.0);
            let tip_rect = egui::Rect::from_min_size(
                egui::pos2(tip_x, tip_y),
                egui::vec2(tip_w, tip_h),
            );
            p.rect(
                tip_rect,
                egui::Rounding::same(8.0),
                palette::BG_RAISED,
                egui::Stroke::new(1.0_f32, palette::HAIRLINE_STRONG),
            );
            p.text(
                egui::pos2(tip_rect.min.x + 12.0, tip_rect.min.y + 8.0),
                egui::Align2::LEFT_TOP,
                time_lbl,
                egui::FontId::monospace(11.0),
                palette::TEXT_MUTED,
            );
            p.text(
                egui::pos2(tip_rect.min.x + 12.0, tip_rect.min.y + 24.0),
                egui::Align2::LEFT_TOP,
                format_num(price_val),
                egui::FontId::monospace(13.0),
                palette::TEXT_PRIMARY,
            );
            p.text(
                egui::pos2(tip_rect.min.x + 12.0, tip_rect.min.y + 42.0),
                egui::Align2::LEFT_TOP,
                format!("{} к выкупу", format_signed(delta)),
                egui::FontId::monospace(11.0),
                if delta >= 0 {
                    palette::POSITIVE
                } else {
                    palette::NEGATIVE
                },
            );
        }
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        multisampling: 4,
        vsync: true,
        hardware_acceleration: eframe::HardwareAcceleration::Preferred,
        viewport: egui::ViewportBuilder::default().with_inner_size([1600.0, 900.0]),
        ..Default::default()
    };
    eframe::run_native(
        "TochkaProduct",
        options,
        Box::new(|cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            setup_fonts(&cc.egui_ctx);
            apply_dark_theme(&cc.egui_ctx);
            Ok(Box::new(AppState::new()))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_lot(id: &str, name: &str, buyout: i64, profit: i64, liq: i32, amount: i32) -> Lot {
        Lot {
            item_id: id.into(),
            item_name: name.into(),
            category: String::new(),
            kind: String::new(),
            buyout_price: buyout,
            unit_price: (amount > 0).then(|| buyout as f64 / f64::from(amount)),
            median_price: None,
            profit,
            profit_pct: (buyout > 0).then(|| (profit as f64 / buyout as f64) * 100.0),
            target_sell_price: None,
            net_revenue: None,
            liquidity: liq,
            sold_per_day: Some(f64::from(liq)),
            units_per_day: None,
            units_sold_per_day: None,
            quality: None,
            quality_label: None,
            upgrade_level: None,
            amount,
            fingerprint: format!("{id}:{buyout}:{amount}"),
            updated_at: String::new(),
            updated_iso: None,
        }
    }

    #[test]
    fn test_format_num() {
        assert_eq!(format_num(0), "0");
        assert_eq!(format_num(999), "999");
        assert_eq!(format_num(1_000), "1 000");
        assert_eq!(format_num(1_234_567), "1 234 567");
        assert_eq!(format_num(-1_234_567), "-1 234 567");
        assert_eq!(format_num(i64::MIN), "-9 223 372 036 854 775 808");
        assert_eq!(format_num(i64::MAX), "9 223 372 036 854 775 807");
    }

    #[test]
    fn test_format_signed() {
        assert_eq!(format_signed(0), "0");
        assert_eq!(format_signed(42_000), "+42 000");
        assert_eq!(format_signed(-42_000), "-42 000");
    }

    #[test]
    fn test_f64_to_i64_and_i32() {
        assert_eq!(f64_to_i64(f64::NAN), 0);
        assert_eq!(f64_to_i64(f64::INFINITY), 0);
        assert_eq!(f64_to_i64(f64::NEG_INFINITY), 0);
        assert_eq!(f64_to_i64(123.6), 124);
        assert_eq!(f64_to_i64(-123.6), -124);
        assert_eq!(f64_to_i64(1e30), i64::MAX);
        assert_eq!(f64_to_i64(-1e30), i64::MIN);

        assert_eq!(f64_to_i32(f64::NAN), 0);
        assert_eq!(f64_to_i32(1e20), i32::MAX);
        assert_eq!(f64_to_i32(-1e20), i32::MIN);
        assert_eq!(f64_to_i32(42.4), 42);
    }

    #[test]
    fn test_commission_breakdown() {
        assert_eq!(commission_breakdown(0), (0, 0));
        assert_eq!(commission_breakdown(100_000), (5_000, 95_000));
        assert_eq!(commission_breakdown(1_000_000), (50_000, 950_000));
        // Matches `AuctionFeeSettlement`: payout = round(10 * 0.95) = 10, fee = 0
        assert_eq!(commission_breakdown(10), (0, 10));
        assert_eq!(commission_breakdown(30), (1, 29));
    }

    #[test]
    fn test_category_matches() {
        assert!(category_matches("Все", "Что угодно", "y1q9", ""));
        assert!(category_matches("", "Что угодно", "y1q9", ""));
        assert!(category_matches("Оружие", "Автомат АК-74", "abc", ""));
        assert!(!category_matches("Оружие", "Осколок (Исключительный)", "y1q9", "artefact/thermal"));
        assert!(category_matches("Броня", "Экзоскелет", "xyz", ""));
        assert!(category_matches("Арт.", "Осколок (Исключительный)", "y1q9", ""));
        assert!(category_matches("арт", "Вспышка", "1234", "artefact/thermal"));
        assert!(!category_matches("Арт.", "Автомат АК-74", "abc", "weapon/rifle"));
        assert!(category_matches("Оружие", "АК", "abc", "weapon/rifle"));
        assert!(category_matches("Броня", "Комбез", "abc", "armor/suit"));
    }

    #[test]
    fn test_seen_set_fifo_eviction() {
        let mut seen = SeenSet::new(3);
        assert!(seen.insert("a".into()));
        assert!(!seen.insert("a".into()));
        assert!(seen.insert("b".into()));
        assert!(seen.insert("c".into()));
        assert_eq!(seen.len(), 3);

        // Inserting "d" evicts the oldest ("a") and keeps "b", "c", "d".
        assert!(seen.insert("d".into()));
        assert_eq!(seen.len(), 3);
        assert!(seen.insert("a".into()));
        assert_eq!(seen.len(), 3);
        // "b" was evicted when "a" was reinserted.
        assert!(seen.insert("b".into()));
        assert_eq!(seen.len(), 3);
    }

    #[test]
    fn test_passes_filters() {
        let lot = make_lot("y1q9", "Осколок", 100_000, 45_000, 80, 1);
        let default_f = Filters {
            min_profit: Some(40_000),
            ..Default::default()
        };
        assert!(passes_filters(&lot, &default_f));

        assert!(!passes_filters(
            &lot,
            &Filters {
                min_profit: Some(50_000),
                ..Default::default()
            }
        ));
        assert!(!passes_filters(
            &lot,
            &Filters {
                max_buyout: Some(90_000),
                ..Default::default()
            }
        ));
        assert!(!passes_filters(
            &lot,
            &Filters {
                min_buyout: Some(110_000),
                ..Default::default()
            }
        ));
        assert!(!passes_filters(
            &lot,
            &Filters {
                min_liquidity: Some(90),
                ..Default::default()
            }
        ));
        assert!(!passes_filters(
            &lot,
            &Filters {
                max_liquidity: Some(50),
                ..Default::default()
            }
        ));

        let unprofitable = make_lot("y1q9", "Осколок", 100_000, 0, 80, 1);
        assert!(passes_filters(&unprofitable, &Filters::default()));
        assert!(!passes_filters(
            &unprofitable,
            &Filters {
                min_profit: Some(1),
                ..Default::default()
            }
        ));
        let zero_buyout = make_lot("y1q9", "Осколок", 0, 500, 80, 1);
        assert!(!passes_filters(&zero_buyout, &Filters::default()));
    }

    #[test]
    fn test_extract_hms_or_default() {
        assert_eq!(extract_hms_or_default("2026-12-14T15:56:15.313421Z"), "15:56:15");
        assert_eq!(extract_hms_or_default("bad").len(), 8);
    }

    #[test]
    fn test_passes_ui_filters() {
        let lot = make_lot("y1q9", "Осколок (Исключительный)", 100_000, 45_000, 80, 10);
        let f = Filters::default();
        assert!(passes_ui_filters(&lot, "оскол", "Арт.", "10", &f));
        assert!(!passes_ui_filters(&lot, "атом", "Все", "Все", &f));
        assert!(!passes_ui_filters(&lot, "", "Оружие", "Все", &f));
        assert!(!passes_ui_filters(&lot, "", "Все", "50", &f));
        assert!(passes_ui_filters(&lot, "y1q9", "Все", "1", &f));
    }

    #[test]
    fn test_total_pages_from() {
        assert_eq!(total_pages_from(250, 100, 3), 3);
        assert_eq!(total_pages_from(250, 100, 0), 3);
        assert_eq!(total_pages_from(201, 100, 0), 3);
        assert_eq!(total_pages_from(0, 0, 0), 1);
    }

    #[test]
    fn test_looks_like_auth_error() {
        assert!(looks_like_auth_error("HTTP 401 Unauthorized"));
        assert!(looks_like_auth_error("403 Forbidden"));
        assert!(looks_like_auth_error("invalid_token"));
        assert!(!looks_like_auth_error("503 Service Unavailable"));
    }

    #[test]
    fn test_serde_defaults_and_secret_not_serialized() {
        let lot: AigexLotOut = serde_json::from_str(
            r#"{"item_id":"y1q9","buyout_price":1000.0,"profit":200.0,"liquidity":10.0}"#,
        )
        .unwrap();
        assert_eq!(lot.amount, 1);

        let cfg: Config = serde_json::from_str(
            r#"{"client_secret":"top-secret","watch_items":["y1q9"]}"#,
        )
        .unwrap();
        assert_eq!(cfg.mode, "aigex");
        assert_eq!(cfg.client_secret, "top-secret");

        let serialized = serde_json::to_string(&cfg).unwrap();
        assert!(!serialized.contains("client_secret"));
        assert!(!serialized.contains("top-secret"));
    }

    #[test]
    fn test_lot_fingerprint_fallback() {
        let mut lot = make_lot("y1q9", "Осколок", 1000, 200, 10, 2);
        assert_eq!(lot_fingerprint(&lot), "y1q9:1000:2");
        lot.fingerprint = "custom-fp".into();
        assert_eq!(lot_fingerprint(&lot), "custom-fp");
    }

    #[test]
    fn test_format_profit_pct_and_axis() {
        let mut lot = make_lot("y1q9", "Солянка", 120_000, 4_909, 1456, 34);
        assert_eq!(format_pct_parens(lot_profit_pct_value(&lot)), "(4,1%)");
        lot.profit_pct = Some(5.84);
        assert_eq!(format_pct_parens(lot_profit_pct_value(&lot)), "(5,8%)");
        assert_eq!(format_pct_parens(-2.5), "(-2,5%)");

        assert_eq!(format_axis_step(850.0, 100.0), "850");
        assert_eq!(format_axis_step(10_000.0, 2_000.0), "10к");
        assert_eq!(format_axis_step(2_500.0, 500.0), "2,5к");
        assert_eq!(format_axis_step(1_500_000.0, 500_000.0), "1,5м");
        assert_eq!(format_axis_step(2_000_000.0, 1_000_000.0), "2м");
    }

    #[test]
    fn test_generate_price_series() {
        let lot = make_lot("y1q9", "Солянка", 120_000, 4_909, 1456, 34);
        let s24 = generate_price_series(&lot, ChartPeriod::H24);
        let s7 = generate_price_series(&lot, ChartPeriod::D7);
        assert_eq!(s24.len(), 25);
        assert_eq!(s7.len(), 28);
        assert!(s24.iter().all(|(_, p)| *p > 0));
    }

    #[test]
    fn test_auction_fee_settlement() {
        assert_eq!(auction_fee_settlement(None, None), None);
        assert_eq!(auction_fee_settlement(Some(0.0), None), None);
        // Screenshot 1 Solyanka: sale 131_483 -> 5% fee = 6_574, net = 124_909
        let s = auction_fee_settlement(Some(131_483.0), None).unwrap();
        assert_eq!(s.sale_price, 131_483);
        assert_eq!(s.fee, 6_574);
        assert_eq!(s.net_revenue, 124_909);

        // Known net revenue overrides 0.95 estimate if within [0, sale_price]
        let known = auction_fee_settlement(Some(100_000.0), Some(94_500.0)).unwrap();
        assert_eq!(known.net_revenue, 94_500);
        assert_eq!(known.fee, 5_500);

        // Invalid known_net_revenue (> sale_price) falls back to 0.95
        let fallback = auction_fee_settlement(Some(100_000.0), Some(120_000.0)).unwrap();
        assert_eq!(fallback.net_revenue, 95_000);
        assert_eq!(fallback.fee, 5_000);
    }

    #[test]
    fn test_kind_display_and_quality() {
        assert_eq!(kind_display(None), "—");
        assert_eq!(kind_display(Some("all")), "—");
        assert_eq!(kind_display(Some("supply")), "Расходка");
        assert_eq!(
            kind_display(Some("artefact/thermal")),
            "Артефакты · Термальные"
        );
        assert_eq!(
            kind_display(Some("weapon/assault_rifle")),
            "Оружие · Автоматы"
        );
        assert_eq!(quality_label(Some(4)), "Исключительное");
        assert_eq!(quality_label(None), "Без качества");
        assert_eq!(
            quality_color(Some(4)),
            egui::Color32::from_rgb(0xFF, 0x57, 0x67)
        );
    }

    #[test]
    fn test_entry_color_and_n1_and_age() {
        assert_eq!(
            entry_price_color(Some(3529.0), Some(4000.0)),
            egui::Color32::from_rgb(0x6F, 0xCF, 0x97)
        );
        assert_eq!(
            entry_price_color(Some(4500.0), Some(4000.0)),
            egui::Color32::from_rgb(0xE0, 0xB2, 0x5C)
        );
        assert_eq!(
            entry_price_color(Some(3529.0), None),
            egui::Color32::from_rgb(0x94, 0xA3, 0xB3)
        );

        assert_eq!(format_f64_n1(1456.0), "1 456,0");
        assert_eq!(format_f64_n1(11298.3), "11 298,3");
        assert_eq!(format_f64_n1(32.74), "32,7");

        let ts = parse_iso_unix_secs("2026-12-14T15:56:15.313421Z").unwrap();
        assert_eq!(format_age_from_unix(ts, ts + 45), "45с назад");
        assert_eq!(format_age_from_unix(ts, ts + 540), "9м назад");
        assert_eq!(format_age_from_unix(ts, ts + 7200), "2ч назад");
        assert_eq!(format_age_from_unix(ts, ts + 100_000), "14.12.2026");
    }

    #[test]
    fn test_lot_meta_sorting_and_chart_scale() {
        let mut lot1 = make_lot("a1", "Бинт", 10_000, 1_000, 50, 10);
        lot1.kind = "supply".into();
        lot1.upgrade_level = Some(5);
        assert_eq!(lot_meta_text(&lot1), "+5 · Расходка");

        let lot2 = make_lot("a2", "Аптечка", 5_000, 3_000, 100, 5);
        let mut lots = vec![lot1, lot2];
        sort_lots(&mut lots, SortColumn::Profit, false);
        assert_eq!(lots[0].item_id, "a2");
        sort_lots(&mut lots, SortColumn::Name, true);
        assert_eq!(lots[0].item_id, "a2");
        sort_lots(&mut lots, SortColumn::Buyout, false);
        assert_eq!(lots[0].item_id, "a1");

        let scale = create_axis_scale(4_000.0, 10_000.0);
        assert!(scale.min <= 4_000.0);
        assert!(scale.max >= 10_000.0);
        assert!(scale.intervals >= 1 && scale.intervals <= 6);
        assert_eq!(format_axis_step(10_000.0, 2_000.0), "10к");
        assert_eq!(format_axis_step(1_500_000.0, 200_000.0), "1,5м");
    }

    #[test]
    fn test_lot_table_columns_alignment() {
        let cols = LotTableColumns::compute(1100.0);
        assert!((cols.total_w - 1100.0).abs() < 0.01);
        for i in 0..8 {
            let (x0, w0) = cols.spans[i];
            let (x1, _) = cols.spans[i + 1];
            assert!((x0 + w0 + COL_GAP - x1).abs() < 0.01);
        }
        let (last_x, last_w) = cols.spans[8];
        assert!((last_x + last_w + TABLE_PAD_X - cols.total_w).abs() < 0.01);
    }

    #[test]
    fn test_categories_tree_and_hidden_filter() {
        let raw = vec![
            AigexCategoryItem {
                path: "weapon".into(),
                label: "Оружие".into(),
                has_quality: false,
                has_upgrade: true,
                has_stacks: false,
                children: vec![
                    AigexCategoryItem {
                        path: "weapon/assault_rifle".into(),
                        label: "Автоматы".into(),
                        has_quality: false,
                        has_upgrade: true,
                        has_stacks: false,
                        children: Vec::new(),
                    },
                    AigexCategoryItem {
                        path: "weapon_modules/grip".into(),
                        label: "Рукоятки".into(),
                        has_quality: false,
                        has_upgrade: false,
                        has_stacks: false,
                        children: Vec::new(),
                    },
                ],
            },
            AigexCategoryItem {
                path: "weapon_modules".into(),
                label: "Модули".into(),
                has_quality: false,
                has_upgrade: false,
                has_stacks: false,
                children: Vec::new(),
            },
        ];
        let filtered = filter_hidden_categories(raw);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].path, "weapon");
        assert_eq!(filtered[0].children.len(), 1);
        assert_eq!(filtered[0].children[0].path, "weapon/assault_rifle");

        let defs = default_categories();
        assert_eq!(defs.len(), 13);
        assert!(defs.iter().all(|c| c.path != "weapon_modules"));
    }

    #[test]
    fn test_attribute_visibility_and_upgrade_range() {
        let cats = default_categories();
        assert_eq!(attribute_visibility_for_path(&cats, None), (true, true));
        assert_eq!(attribute_visibility_for_path(&cats, Some("artefact")), (true, true));
        assert_eq!(
            attribute_visibility_for_path(&cats, Some("artefact/thermal")),
            (true, true)
        );
        assert_eq!(attribute_visibility_for_path(&cats, Some("armor")), (false, true));
        assert_eq!(
            attribute_visibility_for_path(&cats, Some("armor/clothes")),
            (false, false)
        );
        assert_eq!(
            attribute_visibility_for_path(&cats, Some("armor/combat")),
            (false, true)
        );
        assert_eq!(attribute_visibility_for_path(&cats, Some("supply")), (false, false));
        assert_eq!(attribute_visibility_for_path(&cats, Some("other")), (true, false));
        assert_eq!(attribute_visibility_for_path(&cats, Some("other/camo")), (false, false));
        // Fallback when node is not in loaded tree:
        assert_eq!(attribute_visibility_for_path(&[], Some("artefact")), (true, false));
        assert_eq!(
            attribute_visibility_for_path(&[], Some("artefact/thermal")),
            (true, true)
        );
        assert_eq!(attribute_visibility_for_path(&[], Some("containers")), (true, true));

        assert!(upgrade_range("", "").is_empty());
        assert_eq!(upgrade_range("5", ""), (5..=15).collect::<Vec<_>>());
        assert_eq!(upgrade_range("", "3"), (0..=3).collect::<Vec<_>>());
        assert_eq!(upgrade_range("+10", "+7"), vec![7, 8, 9, 10]);
    }

    #[test]
    fn test_quality_and_tree_filters() {
        assert!(QualityFilter::All.matches(None));
        assert!(QualityFilter::NullOnly.matches(None));
        assert!(QualityFilter::NullOnly.matches(Some(-1)));
        assert!(!QualityFilter::NullOnly.matches(Some(0)));
        assert!(QualityFilter::Exact(3).matches(Some(3)));
        assert!(!QualityFilter::Exact(3).matches(Some(4)));
        assert!(!QualityFilter::Min(3).matches(Some(2)));
        assert!(QualityFilter::Min(3).matches(Some(3)));
        assert!(QualityFilter::Min(3).matches(Some(5)));

        let mut lot = make_lot("art1", "Пламя", 250_000, 30_000, 40, 1);
        lot.kind = "artefact/thermal".into();
        lot.quality = Some(4);
        lot.upgrade_level = Some(10);

        assert!(passes_tree_and_attr_filters(
            &lot,
            Some("artefact"),
            "Артефакты",
            QualityFilter::Min(3),
            &[9, 10, 11],
        ));
        assert!(passes_tree_and_attr_filters(
            &lot,
            Some("artefact/thermal"),
            "Артефакты",
            QualityFilter::Exact(4),
            &[10],
        ));
        assert!(!passes_tree_and_attr_filters(
            &lot,
            Some("artefact/electro"),
            "Артефакты",
            QualityFilter::All,
            &[],
        ));
        assert!(!passes_tree_and_attr_filters(
            &lot,
            Some("artefact"),
            "Артефакты",
            QualityFilter::All,
            &[5, 6],
        ));
    }

    #[test]
    fn test_math_audit_fixes() {
        // 1. No double 5% fee deduction when `target_sell_price` is None
        let lot_no_target = make_lot("id1", "Test", 80_000, 15_000, 10, 1);
        let s = lot_details_settlement(&lot_no_target);
        assert_eq!(s.net_revenue, 95_000);
        assert_eq!(s.sale_price, 100_000);
        assert_eq!(s.fee, 5_000);
        assert_eq!(s.net_revenue - lot_no_target.buyout_price, lot_no_target.profit);

        // 2. Exact fractional liquidity filter (`sold_per_day`)
        let mut frac_lot = make_lot("id2", "Frac", 10_000, 1_000, 1, 1);
        frac_lot.sold_per_day = Some(0.7);
        assert!(!passes_filters(
            &frac_lot,
            &Filters {
                min_liquidity: Some(1),
                ..Default::default()
            }
        ));
        frac_lot.liquidity = 5;
        frac_lot.sold_per_day = Some(5.4);
        assert!(!passes_filters(
            &frac_lot,
            &Filters {
                max_liquidity: Some(5),
                ..Default::default()
            }
        ));

        // 3. Subgroup matching & meta text when API puts root in `kind` and full path in `category`
        let mut snail = make_lot("kqj3", "Улитка", 75_000, 4_943, 35, 1);
        snail.kind = "artefact".into();
        snail.category = "artefact/biochemical".into();
        assert!(passes_tree_and_attr_filters(
            &snail,
            Some("artefact/biochemical"),
            "Артефакты",
            QualityFilter::All,
            &[],
        ));
        assert_eq!(lot_meta_text(&snail), "Артефакты · Биохимические");

        // 4. UnitsPerDay sorting falls back to `units_per_day`
        let mut l1 = make_lot("u1", "Item1", 10_000, 1_000, 10, 1);
        l1.units_per_day = Some(120);
        let mut l2 = make_lot("u2", "Item2", 10_000, 1_000, 10, 1);
        l2.units_sold_per_day = Some(40.0);
        let mut pair = vec![l2, l1];
        sort_lots(&mut pair, SortColumn::UnitsPerDay, false);
        assert_eq!(pair[0].item_id, "u1");
    }

    #[test]
    fn test_exbo_attr_key_and_trimmed_stats() {
        assert_eq!(normalize_exbo_attr_key(None), (None, None));
        let common_zero = ExboLotAdditional {
            qlt: Some(0),
            ptn: Some(0),
        };
        let common_none = ExboLotAdditional {
            qlt: Some(0),
            ptn: None,
        };
        let rare_plus10 = ExboLotAdditional {
            qlt: Some(3),
            ptn: Some(10),
        };
        assert_eq!(normalize_exbo_attr_key(Some(&common_zero)), (Some(0), None));
        assert_eq!(normalize_exbo_attr_key(Some(&common_none)), (Some(0), None));
        assert_ne!(
            normalize_exbo_attr_key(Some(&common_zero)),
            normalize_exbo_attr_key(Some(&rare_plus10))
        );
        // Outlier filtering: median of [100, 100, 100, 10_000] is 100, 10_000 dropped (> 3x)
        let (price, amt) = compute_trimmed_stats(vec![100, 100, 100, 10_000], 4);
        assert_eq!(price, 100);
        assert_eq!(amt, 4);
    }
}
