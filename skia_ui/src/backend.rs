pub type WakeHandle = Arc<dyn Fn() + Send + Sync>;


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

// Base column widths so table header and rows align pixel-for-pixel.
const COL_NAME_MIN_W: f32 = 180.0;
const COL_AMOUNT_W: f32 = 52.0;
const COL_PRICE_W: f32 = 96.0;
const COL_UNIT_W: f32 = 88.0;
const COL_TARGET_W: f32 = 96.0;
const COL_PROFIT_W: f32 = 96.0;
const COL_LIQ_W: f32 = 88.0;
const COL_UNITS_DAY_W: f32 = 104.0;
const COL_UPDATED_W: f32 = 84.0;
const COL_GAP: f32 = 12.0;
const TABLE_PAD_X: f32 = 12.0;
const TABLE_STAR_SLOT_W: f32 = 24.0;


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
    created_at: Instant,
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
    Accounting,
    Tools,
    Crosshair,
    Builds,
}

impl NavTab {
    fn label(self) -> &'static str {
        match self {
            Self::Lots => "Лоты",
            Self::Emission => "Выбросы",
            Self::Clans => "Кланы",
            Self::Profile => "Игрок",
            Self::Accounting => "Учёт",
            Self::Tools => "Инструменты",
            Self::Crosshair => "Прицел",
            Self::Builds => "Сборки",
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
                if let Some(root) = proj.parent() {
                    let in_root = root.join("config.json");
                    if in_root.exists() {
                        return in_root;
                    }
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

    pub fn load_catalog(&mut self, wake: WakeHandle) {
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
                (wake)();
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
            (wake)();
        });
    }

    pub fn start_polling(&mut self, wake: WakeHandle) {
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
                                (wake)();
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
                                (wake)();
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
                                                (wake)();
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

                (wake)();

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
fn quality_color(quality: Option<i32>) -> Color {
    match quality {
        Some(0) => Color::from_rgb(0xB0, 0xB8, 0xAE),
        Some(1) => Color::from_rgb(0x71, 0xD8, 0x71),
        Some(2) => Color::from_rgb(0x77, 0x77, 0xD6),
        Some(3) => Color::from_rgb(0xC1, 0x5E, 0xAE),
        Some(4) => Color::from_rgb(0xFF, 0x57, 0x67),
        Some(5) => Color::from_rgb(0x8F, 0x7D, 0x40),
        _ => Color::from_rgb(255, 255, 255),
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
fn entry_price_color(unit_price: Option<f64>, median_price: Option<f64>) -> Color {
    match (unit_price, median_price) {
        (Some(u), Some(m)) if u.is_finite() && m.is_finite() => {
            if u <= m {
                Color::from_rgb(0x6F, 0xCF, 0x97)
            } else {
                Color::from_rgb(0xE0, 0xB2, 0x5C)
            }
        }
        _ => Color::from_rgb(0x94, 0xA3, 0xB3),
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


impl AppState {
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

    pub fn spawn_extra<F>(&mut self, wake: WakeHandle, job: F)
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
            (wake)();
        });
    }

}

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
