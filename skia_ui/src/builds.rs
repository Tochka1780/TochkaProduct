use serde::{Deserialize, Serialize};
use skia_safe::{Data, Image};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub type WakeFn = Arc<dyn Fn() + Send + Sync>;

const DB_BASE_URL: &str = "https://raw.githubusercontent.com/EXBO-Studio/stalzone-database/main/ru";
const AIGEX_BUILDS_CATALOG_URL: &str = "https://aigex.ru/api/v1/builds/catalog";
const AIGEX_BUILDS_QUOTE_URL: &str = "https://aigex.ru/api/v1/builds/quote";
const FACTOR_PREFIX: &str = "stalker.artefact_properties.factor.";
const DB_CACHE_VERSION: u32 = 3;
const EXTRA_CACHE_VERSION: u32 = 1;

/// Exact stepped armor bullet-resistance upgrade curve (matches numericVariants in STALCRAFT / oarer sc-db):
/// steps: 0, +1..4 (+5 ea), +5 (+15), +6..9 (+7.5 ea), +10 (+22), +11..14 (+11 ea), +15 (+33) out of 164.
pub const ARMOR_BR_UPGRADE_FRACS: [f64; 16] = [
    0.0,
    5.0 / 164.0,
    10.0 / 164.0,
    15.0 / 164.0,
    20.0 / 164.0,
    35.0 / 164.0,
    42.5 / 164.0,
    50.0 / 164.0,
    57.5 / 164.0,
    65.0 / 164.0,
    87.0 / 164.0,
    98.0 / 164.0,
    109.0 / 164.0,
    120.0 / 164.0,
    131.0 / 164.0,
    1.0,
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdditionalStatDef {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub min: f64,
    #[serde(default)]
    pub max: f64,
    #[serde(default)]
    pub is_percent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BuildsExtraCache {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub art_extras: HashMap<String, Vec<AdditionalStatDef>>,
    #[serde(default)]
    pub armor_br_variants: HashMap<String, Vec<f64>>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct BuildQuoteLine {
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub item_id: String,
    #[serde(default)]
    pub unit_price: Option<i64>,
    #[serde(default)]
    pub matched: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct BuildQuote {
    #[serde(default)]
    pub lines: Vec<BuildQuoteLine>,
    #[serde(default)]
    pub total: Option<i64>,
    #[serde(default)]
    pub complete: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuildItemKind {
    Container,
    Backpack,
    Armor,
    Artefact,
    WeaponPrimary,
    WeaponSecondary,
    Buff,
    Bullet,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatEntry {
    pub key: String,
    pub label: String,
    pub value: f64,
    #[serde(default)]
    pub max_value: Option<f64>,
    #[serde(default)]
    pub is_percent: bool,
    #[serde(default)]
    pub is_debuff: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbItem {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub name_key: String,
    #[serde(default)]
    pub category_label: String,
    #[serde(default)]
    pub rank_label: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub icon_path: String,
    #[serde(default)]
    pub weight: f64,
    pub kind: BuildItemKind,
    #[serde(default)]
    pub slots: usize,
    #[serde(default)]
    pub inner_protection: f64,
    #[serde(default = "default_eff")]
    pub effectiveness: f64,
    #[serde(default)]
    pub stats: Vec<StatEntry>,
    #[serde(default)]
    pub duration_secs: f64,
    #[serde(default)]
    pub effect_type: String,
    #[serde(default)]
    pub base_price: Option<i64>,
    // Weapon / TTK metadata directly from EXBO JSON
    #[serde(default)]
    pub dmg_start: Option<f64>,
    #[serde(default)]
    pub dmg_dec_start: Option<f64>,
    #[serde(default)]
    pub dmg_end: Option<f64>,
    #[serde(default)]
    pub dmg_dec_end: Option<f64>,
    #[serde(default)]
    pub dmg_max_dist: Option<f64>,
    #[serde(default)]
    pub rate_of_fire: f64,
    #[serde(default)]
    pub clip_size: i32,
    #[serde(default)]
    pub reload_time: f64,
    #[serde(default = "default_head_mult")]
    pub head_mult: f64,
    #[serde(default = "default_limbs_mult")]
    pub limbs_mult: f64,
    #[serde(default)]
    pub ammo_type_key: String,
    #[serde(default)]
    pub ammo_type_label: String,
    #[serde(default)]
    pub bullet_damage_pct: f64,
    #[serde(default)]
    pub bullet_piercing_pct: f64,
    #[serde(default)]
    pub dmg_variants: Vec<f64>,
}

fn default_eff() -> f64 {
    100.0
}
fn default_head_mult() -> f64 {
    1.4
}
fn default_limbs_mult() -> f64 {
    0.8
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BuildSlotArtefact {
    pub item_id: String,
    #[serde(default)]
    pub quality: i32,
    #[serde(default = "default_art_percent")]
    pub percent: f64,
    #[serde(default)]
    pub upgrade: i32,
    #[serde(default)]
    pub extra_stats: Vec<String>,
}

fn default_art_percent() -> f64 {
    100.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserBuild {
    pub name: String,
    #[serde(default)]
    pub container_id: Option<String>,
    #[serde(default)]
    pub armor_id: Option<String>,
    #[serde(default)]
    pub armor_upgrade: i32,
    #[serde(default)]
    pub artefacts: Vec<Option<BuildSlotArtefact>>,
    #[serde(default = "default_buffs", deserialize_with = "deserialize_buffs")]
    pub buffs: [Option<String>; 4],
    #[serde(default)]
    pub primary_weapon: Option<String>,
    #[serde(default)]
    pub secondary_weapon: Option<String>,
    #[serde(default, deserialize_with = "deserialize_sickness")]
    pub sickness: [i32; 5],
}

fn deserialize_sickness<'de, D>(de: D) -> Result<[i32; 5], D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v: Vec<i32> = Vec::deserialize(de)?;
    if v.len() >= 9 {
        // Migrate legacy [rad, thr, bio, psy, bld, cmb, txc, frs, gnr]
        Ok([v[0], v[1], v[2], v[3], v[7]])
    } else {
        Ok([
            v.first().copied().unwrap_or(0),
            v.get(1).copied().unwrap_or(0),
            v.get(2).copied().unwrap_or(0),
            v.get(3).copied().unwrap_or(0),
            v.get(4).copied().unwrap_or(0),
        ])
    }
}

fn default_buffs() -> [Option<String>; 4] {
    [None, None, None, None]
}

fn deserialize_buffs<'de, D>(de: D) -> Result<[Option<String>; 4], D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v: Vec<Option<String>> = Vec::deserialize(de)?;
    if v.len() >= 6 {
        // Migrate legacy [long, short, mobility, accum, healing, protection]
        Ok([
            v[0].clone(),
            v[2].clone(),
            v[5].clone(),
            v[1].clone(),
        ])
    } else {
        Ok([
            v.first().cloned().flatten(),
            v.get(1).cloned().flatten(),
            v.get(2).cloned().flatten(),
            v.get(3).cloned().flatten(),
        ])
    }
}

impl UserBuild {
    pub fn new(name: String) -> Self {
        Self {
            name,
            container_id: None,
            armor_id: None,
            armor_upgrade: 0,
            artefacts: Vec::new(),
            buffs: default_buffs(),
            primary_weapon: None,
            secondary_weapon: None,
            sickness: [0; 5],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.container_id.is_none()
            && self.armor_id.is_none()
            && self.artefacts.iter().all(|s| s.is_none())
            && self.buffs.iter().all(|s| s.is_none())
            && self.primary_weapon.is_none()
            && self.secondary_weapon.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildsStore {
    #[serde(default)]
    pub active_index: usize,
    #[serde(default = "default_builds_vec")]
    pub builds: Vec<UserBuild>,
}

fn default_builds_vec() -> Vec<UserBuild> {
    vec![UserBuild::new("Сборка 1".into())]
}

impl Default for BuildsStore {
    fn default() -> Self {
        Self {
            active_index: 0,
            builds: default_builds_vec(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedDbFile {
    version: u32,
    items: Vec<DbItem>,
}

pub const BUFF_GROUPS: [&str; 4] = [
    "Усиление",
    "Подвижность",
    "Защита",
    "Кратковременное усиление",
];

// Exact BuildRules.Qualities (0..=6)
pub const QUALITY_LABELS: [&str; 7] = [
    "Обычный",
    "Необычный",
    "Особый",
    "Редкий",
    "Исключительный",
    "Легендарный",
    "Уникальный",
];

pub fn quality_short_label(q: i32) -> &'static str {
    match q {
        0 => "Обычн.",
        1 => "Необычн.",
        2 => "Особый",
        3 => "Редкий",
        4 => "Исключ.",
        5 => "Легенд.",
        6 => "Уникал.",
        _ => "Обычн.",
    }
}

/// Exact BuildRules.Quality(double percent) mapping.
pub fn quality_index_from_percent(pct: f64) -> i32 {
    if pct <= 100.0 {
        0
    } else {
        ((pct - 100.0) / 15.0).ceil().clamp(0.0, 6.0) as i32
    }
}

/// Default representative percent when picking a quality tier directly from dropdown.
pub fn default_percent_for_quality(q: i32) -> f64 {
    match q {
        0 => 100.0,
        1 => 110.0,
        2 => 125.0,
        3 => 140.0,
        4 => 155.0,
        5 => 170.0,
        6 => 185.0,
        _ => 100.0,
    }
}

// Exact BuildCalculator.Categories from _decompiled
pub const STAT_CATEGORIES: &[(&str, &[&str])] = &[
    (
        "Основные",
        &[
            "health_bonus",
            "stamina_bonus",
            "speed_modifier",
            "sprint_speed_modifier",
            "max_weight_bonus",
            "regeneration_bonus",
            "stamina_regeneration_bonus",
            "heal_efficiency",
            "artefakt_heal",
        ],
    ),
    (
        "Защита",
        &[
            "bullet_dmg_factor",
            "tear_dmg_factor",
            "explosion_dmg_factor",
            "electra_dmg_factor",
            "burn_dmg_factor",
            "chemical_burn_dmg_factor",
        ],
    ),
    (
        "Защита от воздействий",
        &[
            "radiation_protection",
            "thermal_protection",
            "biological_protection",
            "psycho_protection",
            "bleeding_protection",
            "stopping_protection",
        ],
    ),
    (
        "Накопление",
        &[
            "radiation_accumulation",
            "thermal_accumulation",
            "biological_accumulation",
            "psycho_accumulation",
        ],
    ),
    ("Эффекты", &["bleeding_accumulation", "frost_accumulation"]),
    (
        "Реакции",
        &[
            "reaction_to_burn",
            "reaction_to_tear",
            "reaction_to_chemical_burn",
            "reaction_to_electroshock",
        ],
    ),
];

pub const SICKNESS_META: [(&str, &str, i32); 5] = [
    ("rad", "Радиация", 6),
    ("thr", "Термическая", 6),
    ("bio", "Био", 6),
    ("psy", "Пси", 6),
    ("frs", "Холод", 5),
];

fn sickness_debuffs(key: &str, level: i32) -> Vec<(&'static str, f64)> {
    if level <= 0 {
        return Vec::new();
    }
    let idx = (level - 1) as usize;
    let table: &[&str] = match key {
        "rad" => &[
            "regeneration_bonus:-2.5,heal_efficiency:-20",
            "regeneration_bonus:-10,heal_efficiency:-20",
            "health_bonus:-12,regeneration_bonus:-15,heal_efficiency:-20",
            "health_bonus:-25,regeneration_bonus:-15,heal_efficiency:-50",
            "health_bonus:-30,regeneration_bonus:-20,heal_efficiency:-70",
            "health_bonus:-30,regeneration_bonus:-40,heal_efficiency:-100",
        ],
        "thr" => &[
            "heal_efficiency:-50",
            "stamina_regeneration_bonus:-5,heal_efficiency:-50",
            "stamina_regeneration_bonus:-10,heal_efficiency:-100",
            "stamina_regeneration_bonus:-25,heal_efficiency:-200",
            "stamina_regeneration_bonus:-40,heal_efficiency:-300",
            "stamina_regeneration_bonus:-60,heal_efficiency:-300",
        ],
        "bio" => &[
            "regeneration_bonus:-1.25,stamina_regeneration_bonus:-2.5,heal_efficiency:-20",
            "stamina_regeneration_bonus:-2.5,regeneration_bonus:-2.5,stamina_bonus:-20",
            "stamina_regeneration_bonus:-5,health_bonus:-5,regeneration_bonus:-4,stamina_bonus:-40",
            "stamina_regeneration_bonus:-12.5,health_bonus:-10,regeneration_bonus:-8,stamina_bonus:-100",
            "stamina_regeneration_bonus:-20,health_bonus:-15,regeneration_bonus:-16,stamina_bonus:-150",
            "stamina_regeneration_bonus:-30,health_bonus:-15,regeneration_bonus:-16,stamina_bonus:-200",
        ],
        "psy" => &[
            "heal_efficiency:-20,stamina_regeneration_bonus:-5",
            "heal_efficiency:-20,stamina_regeneration_bonus:-10,speed_modifier:-5",
            "heal_efficiency:-20,stamina_regeneration_bonus:-20,health_bonus:-10,speed_modifier:-10",
            "heal_efficiency:-20,stamina_regeneration_bonus:-40,health_bonus:-20,speed_modifier:-20",
            "heal_efficiency:-20,stamina_regeneration_bonus:-60,health_bonus:-30,speed_modifier:-30",
            "heal_efficiency:-20,stamina_regeneration_bonus:-100,health_bonus:-30,speed_modifier:-40",
        ],
        "frs" => &[
            "",
            "regeneration_bonus:-10,stamina_regeneration_bonus:-5,speed_modifier:-10,heal_efficiency:-20",
            "regeneration_bonus:-15,stamina_regeneration_bonus:-10,speed_modifier:-20,heal_efficiency:-30",
            "regeneration_bonus:-20,stamina_regeneration_bonus:-15,speed_modifier:-30,heal_efficiency:-60",
            "regeneration_bonus:-25,stamina_regeneration_bonus:-20,speed_modifier:-40,heal_efficiency:-80",
        ],
        _ => &[],
    };
    let Some(spec) = table.get(idx) else {
        return Vec::new();
    };
    spec.split(',')
        .filter(|s| !s.is_empty())
        .filter_map(|pair| {
            let (k, v) = pair.split_once(':')?;
            let val = v.parse::<f64>().ok()?;
            Some((
                match k {
                    "health_bonus" => "stalker.artefact_properties.factor.health_bonus",
                    "stamina_bonus" => "stalker.artefact_properties.factor.stamina_bonus",
                    "speed_modifier" => "stalker.artefact_properties.factor.speed_modifier",
                    "regeneration_bonus" => "stalker.artefact_properties.factor.regeneration_bonus",
                    "stamina_regeneration_bonus" => {
                        "stalker.artefact_properties.factor.stamina_regeneration_bonus"
                    }
                    "heal_efficiency" => "stalker.artefact_properties.factor.heal_efficiency",
                    _ => return None,
                },
                val,
            ))
        })
        .collect()
}

pub fn stat_label_ru(key: &str) -> &'static str {
    let short = key.strip_prefix(FACTOR_PREFIX).unwrap_or(key);
    match short {
        "health_bonus" => "Живучесть",
        "stamina_bonus" => "Выносливость",
        "speed_modifier" => "Скорость бега",
        "sprint_speed_modifier" => "Скорость спринта",
        "max_weight_bonus" => "Макс. вес",
        "regeneration_bonus" => "Регенерация",
        "stamina_regeneration_bonus" => "Восст. выносливости",
        "heal_efficiency" => "Эфф. лечения",
        "artefakt_heal" => "Лечение артефактами",
        "bullet_dmg_factor" => "Пулестойкость",
        "tear_dmg_factor" => "Разрыв",
        "explosion_dmg_factor" => "Взрыв",
        "electra_dmg_factor" => "Электричество",
        "burn_dmg_factor" => "Ожог",
        "chemical_burn_dmg_factor" => "Хим. ожог",
        "radiation_protection" => "Радиация",
        "thermal_protection" => "Термо",
        "biological_protection" => "Биозаражение",
        "psycho_protection" => "Пси-излучение",
        "bleeding_protection" => "Кровотечение",
        "stopping_protection" => "Стойкость",
        "radiation_accumulation" => "Радиация",
        "thermal_accumulation" => "Термо",
        "biological_accumulation" => "Биозаражение",
        "psycho_accumulation" => "Пси-излучение",
        "bleeding_accumulation" => "Кровотечение",
        "combustion_accumulation" => "Горение",
        "frost_accumulation" => "Обморожение",
        "reaction_to_burn" => "Реакция на ожог",
        "reaction_to_tear" => "Реакция на разрыв",
        "reaction_to_chemical_burn" => "Реакция на хим. ожог",
        "reaction_to_electroshock" => "Реакция на электричество",
        _ => "Параметр",
    }
}

pub fn buff_matches_group(item: &DbItem, group: usize) -> bool {
    if item.kind != BuildItemKind::Buff {
        return false;
    }
    if !item.effect_type.is_empty() {
        return match group {
            0 => item.effect_type == "item.effects.effect_type.long_time_medicine",
            1 => item.effect_type == "item.effects.effect_type.mobility",
            2 => item.effect_type == "item.effects.effect_type.protection",
            3 => item.effect_type == "item.effects.effect_type.short_time_medicine",
            _ => true,
        };
    }
    match group {
        0 => item.duration_secs >= 180.0,
        1 => item.stats.iter().any(|s| {
            matches!(
                s.key.as_str(),
                "stalker.artefact_properties.factor.speed_modifier"
                    | "stalker.artefact_properties.factor.sprint_speed_modifier"
                    | "stalker.artefact_properties.factor.stamina_bonus"
                    | "stalker.artefact_properties.factor.stamina_regeneration_bonus"
            )
        }),
        2 => item.stats.iter().any(|s| {
            matches!(
                s.key.as_str(),
                "stalker.artefact_properties.factor.bullet_dmg_factor"
                    | "stalker.artefact_properties.factor.tear_dmg_factor"
                    | "stalker.artefact_properties.factor.explosion_dmg_factor"
                    | "stalker.artefact_properties.factor.bleeding_protection"
            ) || s.key.ends_with("_protection")
        }),
        3 => item.duration_secs > 0.0 && item.duration_secs < 180.0,
        _ => true,
    }
}

pub fn is_accumulation_core_key(key: &str) -> bool {
    matches!(
        key.strip_prefix(FACTOR_PREFIX).unwrap_or(key),
        "radiation_accumulation"
            | "thermal_accumulation"
            | "biological_accumulation"
            | "psycho_accumulation"
    )
}

/// Exact port of TtkBuildCalculator.ArtValue from _decompiled.
fn art_value(min: f64, max: f64, mut percent: f64, debuff: bool, quality_idx: i32) -> f64 {
    if percent <= 2.0 {
        percent *= 100.0;
    }
    if !debuff {
        if percent <= 85.0 {
            min
        } else if percent > 100.0 {
            max * percent / 100.0
        } else {
            min + (max - min) * (percent - 85.0) / 15.0
        }
    } else {
        let q = quality_idx.clamp(0, 6) as f64;
        let t = ((percent - (85.0 + q * 15.0)) / 15.0).clamp(0.0, 1.0);
        max + (min - max) * t
    }
}

fn round2(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 100.0).round() / 100.0
}

pub fn load_builds_store(path: &Path) -> BuildsStore {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return BuildsStore::default();
    };
    let mut store: BuildsStore = serde_json::from_str(&raw).unwrap_or_default();
    if store.builds.is_empty() {
        store.builds.push(UserBuild::new("Сборка 1".into()));
    }
    if store.active_index >= store.builds.len() {
        store.active_index = 0;
    }
    store
}

pub fn save_builds_store(path: &Path, store: &BuildsStore) {
    if let Ok(json) = serde_json::to_string_pretty(store) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, json.as_bytes()).is_ok() {
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

pub fn rank_sort_order(color: &str, rank_label: &str) -> u8 {
    match color {
        "RANK_LEGEND" => 0,
        "RANK_MASTER" => 1,
        "RANK_VETERAN" => 2,
        "RANK_STALKER" => 3,
        "RANK_NEWBIE" => 4,
        "DEFAULT" => {
            let low = rank_label.to_lowercase();
            if low.contains("отмычк") {
                5
            } else if low.contains("легенд") {
                0
            } else if low.contains("мастер") {
                1
            } else if low.contains("ветеран") {
                2
            } else if low.contains("сталкер") {
                3
            } else if low.contains("новичок") {
                4
            } else {
                5
            }
        }
        _ => 6,
    }
}

pub fn is_real_armor(item: &DbItem) -> bool {
    item.kind == BuildItemKind::Armor
        && !item.icon_path.contains("/armor/device/")
        && !item.category_label.to_lowercase().contains("устройств")
}

pub fn load_cached_db(path: &Path) -> Vec<DbItem> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    match serde_json::from_str::<CachedDbFile>(&raw) {
        Ok(cache) if cache.version == DB_CACHE_VERSION && !cache.items.is_empty() => {
            let mut items: Vec<DbItem> = cache
                .items
                .into_iter()
                .filter(|it| it.kind != BuildItemKind::Armor || is_real_armor(it))
                .collect();
            items.sort_by_key(|a| (rank_sort_order(&a.color, &a.rank_label), a.name.to_lowercase()));
            items
        }
        _ => Vec::new(),
    }
}

fn save_cached_db(path: &Path, items: &[DbItem]) {
    let cache = CachedDbFile {
        version: DB_CACHE_VERSION,
        items: items.to_vec(),
    };
    if let Ok(json) = serde_json::to_string(&cache) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, json.as_bytes()).is_ok() {
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

pub enum DbMsg {
    Progress { done: usize, total: usize },
    Loaded(Vec<DbItem>),
    ExtraLoaded(BuildsExtraCache),
    QuoteLoaded { sig: String, res: Result<BuildQuote, String> },
    Error(String),
    IconReady { id: String, bytes: Vec<u8> },
}

pub fn build_quote_sig(b: &UserBuild) -> String {
    let mut parts = Vec::with_capacity(12);
    parts.push(format!("c:{}", b.container_id.as_deref().unwrap_or("")));
    parts.push(format!(
        "a:{}:{}",
        b.armor_id.as_deref().unwrap_or(""),
        b.armor_upgrade.clamp(0, 15)
    ));
    for s in b.artefacts.iter().flatten() {
        parts.push(format!(
            "r:{}:{}:{}",
            s.item_id,
            s.quality.clamp(0, 6),
            s.upgrade.clamp(0, 15)
        ));
    }
    for bid in b.buffs.iter().flatten() {
        parts.push(format!("b:{bid}"));
    }
    parts.push(format!("p:{}", b.primary_weapon.as_deref().unwrap_or("")));
    parts.push(format!("s:{}", b.secondary_weapon.as_deref().unwrap_or("")));
    parts.join("|")
}

pub fn spawn_load_quote(b: UserBuild, sig: String, tx: Sender<DbMsg>, wake: WakeFn) {
    thread::spawn(move || {
        let arts: Vec<serde_json::Value> = b
            .artefacts
            .iter()
            .flatten()
            .map(|a| {
                serde_json::json!({
                    "item_id": a.item_id,
                    "quality": a.quality.clamp(0, 6),
                    "potential": a.upgrade.clamp(0, 15),
                })
            })
            .collect();
        let boost_ids: Vec<&str> = b.buffs.iter().flatten().map(|s| s.as_str()).collect();
        let payload = serde_json::json!({
            "arts": arts,
            "armor_id": b.armor_id,
            "armor_level": b.armor_upgrade.clamp(0, 15),
            "container_id": b.container_id,
            "boost_ids": boost_ids,
            "primary_weapon_id": b.primary_weapon,
            "primary_weapon_level": 0,
            "secondary_weapon_id": b.secondary_weapon,
            "secondary_weapon_level": 0,
        });
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(6))
            .timeout(Duration::from_secs(15))
            .build();
        let res = agent
            .post(AIGEX_BUILDS_QUOTE_URL)
            .set("User-Agent", "TochkaProduct/0.1")
            .set("Content-Type", "application/json")
            .send_json(payload)
            .map_err(|e| format!("Ошибка оценки цены: {e}"))
            .and_then(|r| {
                r.into_json::<BuildQuote>()
                    .map_err(|e| format!("Ошибка JSON цены: {e}"))
            });
        let _ = tx.send(DbMsg::QuoteLoaded { sig, res });
        (wake)();
    });
}

pub fn load_extra_cache(path: &Path) -> BuildsExtraCache {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return BuildsExtraCache::default();
    };
    match serde_json::from_str::<BuildsExtraCache>(&raw) {
        Ok(c) if c.version == EXTRA_CACHE_VERSION => c,
        _ => BuildsExtraCache::default(),
    }
}

fn save_extra_cache(path: &Path, extra: &BuildsExtraCache) {
    if let Ok(json) = serde_json::to_string(extra) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, json.as_bytes()).is_ok() {
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

pub fn spawn_load_extra(cache_path: PathBuf, tx: Sender<DbMsg>, wake: WakeFn) {
    thread::spawn(move || {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(8))
            .timeout(Duration::from_secs(30))
            .build();
        let Ok(resp) = agent
            .get(AIGEX_BUILDS_CATALOG_URL)
            .set("User-Agent", "TochkaProduct/0.1")
            .call()
        else {
            return;
        };
        let Ok(val) = resp.into_json::<serde_json::Value>() else {
            return;
        };
        let mut art_extras: HashMap<String, Vec<AdditionalStatDef>> = HashMap::new();
        if let Some(arr) = val.get("artefacts").and_then(|v| v.as_array()) {
            for a in arr {
                let Some(id) = a.get("id").and_then(|v| v.as_str()) else { continue };
                let Some(es_arr) = a.get("additional_stats").and_then(|v| v.as_array()) else { continue };
                let defs: Vec<AdditionalStatDef> = es_arr
                    .iter()
                    .filter_map(|e| serde_json::from_value(e.clone()).ok())
                    .filter(|d: &AdditionalStatDef| !d.key.is_empty())
                    .collect();
                if !defs.is_empty() {
                    art_extras.insert(id.to_string(), defs);
                }
            }
        }
        let mut armor_br_variants: HashMap<String, Vec<f64>> = HashMap::new();
        if let Some(arr) = val.get("armor").and_then(|v| v.as_array()) {
            for a in arr {
                let Some(id) = a.get("id").and_then(|v| v.as_str()) else { continue };
                let Some(blocks) = a.get("info_blocks").and_then(|v| v.as_array()) else { continue };
                for b in blocks {
                    let Some(elems) = b.get("elements").and_then(|v| v.as_array()) else { continue };
                    for el in elems {
                        let k = el.get("name").and_then(|n| n.get("key")).and_then(|v| v.as_str()).unwrap_or("");
                        if k == "stalker.artefact_properties.factor.bullet_dmg_factor"
                            && el.get("type").and_then(|v| v.as_str()) == Some("numericVariants")
                        {
                            if let Some(vs) = el.get("value").and_then(|v| v.as_array()) {
                                let nums: Vec<f64> = vs.iter().filter_map(|x| x.as_f64()).collect();
                                if !nums.is_empty() {
                                    armor_br_variants.insert(id.to_string(), nums);
                                }
                            }
                        }
                    }
                }
            }
        }
        let cache = BuildsExtraCache {
            version: EXTRA_CACHE_VERSION,
            art_extras,
            armor_br_variants,
        };
        if !cache.art_extras.is_empty() || !cache.armor_br_variants.is_empty() {
            save_extra_cache(&cache_path, &cache);
            let _ = tx.send(DbMsg::ExtraLoaded(cache));
            (wake)();
        }
    });
}

#[derive(Deserialize)]
struct ListingEntry {
    #[serde(default)]
    data: String,
    #[serde(default)]
    icon: String,
    #[serde(default)]
    name: serde_json::Value,
    #[serde(default)]
    color: String,
}

fn extract_ru(v: &serde_json::Value) -> String {
    if let Some(s) = v
        .get("lines")
        .and_then(|l| l.get("ru"))
        .and_then(|r| r.as_str())
    {
        return s.to_string();
    }
    if let Some(s) = v.get("text").and_then(|r| r.as_str()) {
        return s.to_string();
    }
    if let Some(s) = v.as_str() {
        return s.to_string();
    }
    String::new()
}

fn flatten_info_blocks<'a>(blocks: &'a [serde_json::Value], out: &mut Vec<&'a serde_json::Value>) {
    for b in blocks {
        out.push(b);
        if b.get("type").and_then(|v| v.as_str()) == Some("grouped") {
            if let Some(arr) = b.get("compact").and_then(|v| v.as_array()) {
                flatten_info_blocks(arr, out);
            }
            if let Some(arr) = b.get("detailed").and_then(|v| v.as_array()) {
                flatten_info_blocks(arr, out);
            }
        }
    }
}

fn parse_item_json(entry: &ListingEntry, raw: &serde_json::Value) -> Option<DbItem> {
    let id = raw.get("id").and_then(|v| v.as_str())?.to_string();
    let cat_seg = entry.data.split('/').nth(2).unwrap_or("");
    let name_node = raw.get("name").unwrap_or(&entry.name);
    let name_ru = {
        let n = extract_ru(name_node);
        if n.is_empty() {
            extract_ru(&entry.name)
        } else {
            n
        }
    };
    let name_key = name_node
        .get("key")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if name_ru.trim().is_empty() {
        return None;
    }

    let mut kind = match cat_seg {
        "containers" => BuildItemKind::Container,
        "backpacks" => BuildItemKind::Backpack,
        "armor" => BuildItemKind::Armor,
        "artefact" => BuildItemKind::Artefact,
        "weapon" => BuildItemKind::WeaponPrimary,
        "supply" => BuildItemKind::Buff,
        "bullet" => BuildItemKind::Bullet,
        _ => return None,
    };

    let mut category_label = String::new();
    let mut rank_label = String::new();
    let mut weight = 0.0_f64;
    let mut slots = 0usize;
    let mut inner_protection = 0.0_f64;
    let mut effectiveness = 100.0_f64;
    let mut duration_secs = 0.0_f64;
    let mut effect_type = String::new();
    let mut base_price: Option<i64> = None;
    let mut dmg_start: Option<f64> = None;
    let mut dmg_dec_start: Option<f64> = None;
    let mut dmg_end: Option<f64> = None;
    let mut dmg_dec_end: Option<f64> = None;
    let mut dmg_max_dist: Option<f64> = None;
    let mut rate_of_fire = 0.0_f64;
    let mut clip_size = 0i32;
    let mut reload_time = 0.0_f64;
    let mut head_mult = 1.4_f64;
    let mut limbs_mult = 0.8_f64;
    let mut ammo_type_key = String::new();
    let mut ammo_type_label = String::new();
    let mut bullet_damage_pct = 0.0_f64;
    let mut bullet_piercing_pct = 0.0_f64;
    let mut dmg_variants: Vec<f64> = Vec::new();
    let mut stats: Vec<StatEntry> = Vec::new();

    if let Some(raw_blocks) = raw.get("infoBlocks").and_then(|b| b.as_array()) {
        let mut flat = Vec::new();
        flatten_info_blocks(raw_blocks, &mut flat);

        for block in flat {
            let btype = block.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if btype == "damage" {
                dmg_start = block.get("startDamage").and_then(|v| v.as_f64());
                dmg_dec_start = block.get("damageDecreaseStart").and_then(|v| v.as_f64());
                dmg_end = block.get("endDamage").and_then(|v| v.as_f64());
                dmg_dec_end = block.get("damageDecreaseEnd").and_then(|v| v.as_f64());
                dmg_max_dist = block.get("maxDistance").and_then(|v| v.as_f64());
                continue;
            }
            let is_weapon_or_bullet = matches!(
                kind,
                BuildItemKind::WeaponPrimary | BuildItemKind::WeaponSecondary | BuildItemKind::Bullet
            );
            if btype != "list" && !(is_weapon_or_bullet && btype == "addStat") {
                continue;
            }
            let title_key = block
                .get("title")
                .and_then(|t| t.get("key"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let Some(elements) = block.get("elements").and_then(|v| v.as_array()) else {
                continue;
            };
            if title_key == "weapon.tooltip.weapon.info.damage_modifiers" {
                for el in elements {
                    let txt = el.get("text");
                    let tk = txt
                        .and_then(|t| t.get("key"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let mod_v = txt
                        .and_then(|t| t.get("args"))
                        .and_then(|a| a.get("modifier"))
                        .and_then(|m| {
                            m.as_f64()
                                .or_else(|| m.as_str().and_then(|s| s.parse::<f64>().ok()))
                        });
                    if let Some(v) = mod_v {
                        if tk == "weapon.tooltip.weapon.head_damage_modifier" {
                            head_mult = v;
                        } else if tk == "weapon.tooltip.weapon.limbs_damage_modifier" {
                            limbs_mult = v;
                        }
                    }
                }
                continue;
            }
            for el in elements {
                let etype = el.get("type").and_then(|v| v.as_str()).unwrap_or("");
                match etype {
                    "key-value" => {
                        let k = el
                            .get("key")
                            .and_then(|v| v.get("key"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let val_node = el.get("value");
                        let val_ru = val_node.map(extract_ru).unwrap_or_default();
                        match k {
                            "core.tooltip.info.rank" => rank_label = val_ru,
                            "core.tooltip.info.category" => category_label = val_ru,
                            "stalker.tooltip.medicine.info.effect_type" => {
                                effect_type = val_node
                                    .and_then(|v| v.get("key"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                            }
                            "weapon.tooltip.weapon.info.ammo_type" => {
                                ammo_type_key = val_node
                                    .and_then(|v| v.get("key"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                ammo_type_label = val_ru;
                            }
                            "weapon.tooltip.weapon.info.weapon_type" => {
                                let low = val_ru.to_lowercase();
                                if low.contains("вторич") || low.contains("пистолет") {
                                    kind = BuildItemKind::WeaponSecondary;
                                } else if low.contains("ближ") {
                                    return None;
                                }
                            }
                            _ => {}
                        }
                    }
                    "numeric" => {
                        let k = el
                            .get("name")
                            .and_then(|v| v.get("key"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let val = el.get("value").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let fmt_ru = el
                            .get("formatted")
                            .and_then(|f| f.get("value"))
                            .and_then(|f| f.get("ru"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let is_percent = fmt_ru.contains('%');
                        match k {
                            "core.tooltip.info.weight" => weight = val,
                            "core.tooltip.info.base_price" => base_price = Some(val.round() as i64),
                            "stalker.tooltip.backpack.info.size" => {
                                slots = val.round().max(0.0) as usize
                            }
                            "stalker.tooltip.backpack.stat_name.inner_protection" => {
                                inner_protection = val
                            }
                            "stalker.tooltip.backpack.stat_name.effectiveness" => {
                                effectiveness = val
                            }
                            "stalker.tooltip.medicine.info.duration" => duration_secs = val,
                            "weapon.tooltip.weapon.info.rate_of_fire" => rate_of_fire = val,
                            "weapon.tooltip.weapon.info.clip_size" => {
                                clip_size = val.round() as i32
                            }
                            "weapon.tooltip.magazine.info.reload_time" => reload_time = val,
                            "weapon.tooltip.bullet.stat_name.damage" => bullet_damage_pct = val,
                            "weapon.tooltip.bullet.stat_name.piercing" => bullet_piercing_pct = val,
                            k if k.starts_with(FACTOR_PREFIX) => {
                                let label = el.get("name").map(extract_ru).unwrap_or_default();
                                if !label.is_empty() && val.abs() > 1e-6 {
                                    stats.push(StatEntry {
                                        key: k.to_string(),
                                        label,
                                        value: val,
                                        max_value: None,
                                        is_percent,
                                        is_debuff: false,
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                    "numericVariants" => {
                        let k = el
                            .get("name")
                            .and_then(|v| v.get("key"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        if k == "core.tooltip.stat_name.damage_type.direct" {
                            if let Some(arr) = el.get("value").and_then(|v| v.as_array()) {
                                dmg_variants = arr
                                    .iter()
                                    .map(|v| {
                                        if let Some(f) = v.as_f64() {
                                            f
                                        } else if let Some(inner) = v.as_array() {
                                            inner
                                                .iter()
                                                .filter_map(|x| x.as_f64())
                                                .fold(0.0_f64, f64::max)
                                        } else {
                                            0.0
                                        }
                                    })
                                    .collect();
                            }
                        } else if k == "stalker.artefact_properties.factor.bullet_dmg_factor" {
                            if let Some(v0) = el
                                .get("value")
                                .and_then(|v| v.as_array())
                                .and_then(|arr| arr.first())
                                .and_then(|x| x.as_f64())
                            {
                                let label = el.get("name").map(extract_ru).unwrap_or_default();
                                if !label.is_empty() && v0.abs() > 1e-6 {
                                    stats.push(StatEntry {
                                        key: k.to_string(),
                                        label,
                                        value: v0,
                                        max_value: None,
                                        is_percent: false,
                                        is_debuff: false,
                                    });
                                }
                            }
                        }
                    }
                    "range" => {
                        let k = el
                            .get("name")
                            .and_then(|v| v.get("key"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let mn = el.get("min").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let mx = el.get("max").and_then(|v| v.as_f64()).unwrap_or(mn);
                        let fmt_ru = el
                            .get("formatted")
                            .and_then(|f| f.get("value"))
                            .and_then(|f| f.get("ru"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let val_color = el
                            .get("formatted")
                            .and_then(|f| f.get("valueColor"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let is_debuff = val_color
                            .trim_start_matches('#')
                            .eq_ignore_ascii_case("C15252");
                        let is_percent = fmt_ru.contains('%');
                        if k.starts_with(FACTOR_PREFIX) {
                            let label = el.get("name").map(extract_ru).unwrap_or_default();
                            if !label.is_empty() && (mn.abs() > 1e-6 || mx.abs() > 1e-6) {
                                stats.push(StatEntry {
                                    key: k.to_string(),
                                    label,
                                    value: mn,
                                    max_value: Some(mx),
                                    is_percent,
                                    is_debuff,
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if kind == BuildItemKind::Armor
        && (entry.data.contains("/armor/device/")
            || entry.icon.contains("/armor/device/")
            || category_label.to_lowercase().contains("устройств"))
    {
        return None;
    }

    if kind == BuildItemKind::Buff && stats.is_empty() {
        return None;
    }

    Some(DbItem {
        id,
        name: name_ru,
        name_key,
        category_label,
        rank_label,
        color: entry.color.clone(),
        icon_path: entry.icon.clone(),
        weight,
        kind,
        slots,
        inner_protection,
        effectiveness,
        stats,
        duration_secs,
        effect_type,
        base_price,
        dmg_start,
        dmg_dec_start,
        dmg_end,
        dmg_dec_end,
        dmg_max_dist,
        rate_of_fire,
        clip_size,
        reload_time,
        head_mult,
        limbs_mult,
        ammo_type_key,
        ammo_type_label,
        bullet_damage_pct,
        bullet_piercing_pct,
        dmg_variants,
    })
}

pub fn spawn_load_db(cache_path: PathBuf, tx: Sender<DbMsg>, wake: WakeFn) {
    thread::spawn(move || {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(8))
            .timeout(Duration::from_secs(20))
            .build();

        let listing_url = format!("{DB_BASE_URL}/listing.json");
        let listing: Vec<ListingEntry> = match agent
            .get(&listing_url)
            .set("User-Agent", "TochkaProduct/0.1")
            .call()
        {
            Ok(resp) => match resp.into_json() {
                Ok(l) => l,
                Err(e) => {
                    let _ = tx.send(DbMsg::Error(format!("Ошибка разбора listing.json: {e}")));
                    (wake)();
                    return;
                }
            },
            Err(e) => {
                let _ = tx.send(DbMsg::Error(format!("Не удалось загрузить базу EXBO: {e}")));
                (wake)();
                return;
            }
        };

        let wanted: Vec<ListingEntry> = listing
            .into_iter()
            .filter(|e| {
                let seg = e.data.split('/').nth(2).unwrap_or("");
                matches!(
                    seg,
                    "containers" | "backpacks" | "armor" | "artefact" | "weapon" | "supply" | "bullet"
                )
            })
            .collect();

        let total = wanted.len();
        let _ = tx.send(DbMsg::Progress { done: 0, total });
        (wake)();

        let queue = Arc::new(Mutex::new(wanted));
        let results = Arc::new(Mutex::new(Vec::<DbItem>::with_capacity(total)));
        let done_ctr = Arc::new(AtomicUsize::new(0));
        let workers = 12usize.min(total.max(1));
        let mut handles = Vec::with_capacity(workers);

        for _ in 0..workers {
            let queue = Arc::clone(&queue);
            let results = Arc::clone(&results);
            let done_ctr = Arc::clone(&done_ctr);
            let tx = tx.clone();
            let wake = wake.clone();
            handles.push(thread::spawn(move || {
                let w_agent = ureq::AgentBuilder::new()
                    .timeout_connect(Duration::from_secs(6))
                    .timeout(Duration::from_secs(12))
                    .build();
                loop {
                    let next = match queue.lock() {
                        Ok(mut q) => q.pop(),
                        Err(_) => None,
                    };
                    let Some(entry) = next else {
                        break;
                    };
                    let url = format!("{DB_BASE_URL}{}", entry.data);
                    if let Ok(resp) = w_agent.get(&url).set("User-Agent", "TochkaProduct/0.1").call()
                    {
                        if let Ok(val) = resp.into_json::<serde_json::Value>() {
                            if let Some(item) = parse_item_json(&entry, &val) {
                                if let Ok(mut res) = results.lock() {
                                    res.push(item);
                                }
                            }
                        }
                    }
                    let d = done_ctr.fetch_add(1, Ordering::Relaxed) + 1;
                    if d % 25 == 0 || d == total {
                        let _ = tx.send(DbMsg::Progress { done: d, total });
                        (wake)();
                    }
                }
            }));
        }

        for h in handles {
            let _ = h.join();
        }

        let mut items = match results.lock() {
            Ok(mut g) => std::mem::take(&mut *g),
            Err(_) => Vec::new(),
        };
        items.sort_by_key(|a| (rank_sort_order(&a.color, &a.rank_label), a.name.to_lowercase()));
        if !items.is_empty() {
            save_cached_db(&cache_path, &items);
            let _ = tx.send(DbMsg::Loaded(items));
        } else {
            let _ = tx.send(DbMsg::Error("База предметов вернула пустой результат".into()));
        }
        (wake)();
    });
}

#[derive(Default)]
pub struct BuildsState {
    pub items: Vec<DbItem>,
    pub by_id: HashMap<String, usize>,
    pub store: BuildsStore,
    pub loading: bool,
    pub load_done: usize,
    pub load_total: usize,
    pub error: Option<String>,
    pub tx: Option<Sender<DbMsg>>,
    pub rx: Option<Receiver<DbMsg>>,
    pub icons: HashMap<String, Image>,
    pub icon_requested: HashSet<String>,
    pub icon_dir: PathBuf,
    pub cache_path: PathBuf,
    pub extra_path: PathBuf,
    pub store_path: PathBuf,
    pub extra: BuildsExtraCache,
    pub extra_loading: bool,
    pub extra_boot_checked: bool,
    pub quote: Option<BuildQuote>,
    pub quote_sig: String,
    pub quote_loading: bool,
    pub quote_error: Option<String>,
    pub result_tab: u8,
    pub picker: Option<PickerKind>,
    pub picker_search: String,
    pub renaming: bool,
    pub rename_buf: String,
    pub boot_checked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKind {
    Container,
    Armor,
    Artefact(usize),
    Buff(usize),
    WeaponPrimary,
    WeaponSecondary,
}

impl PickerKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Container => "Выбор контейнера / рюкзака",
            Self::Armor => "Выбор брони",
            Self::Artefact(_) => "Выбор артефакта",
            Self::Buff(i) => BUFF_GROUPS.get(i).copied().unwrap_or("Выбор бафа"),
            Self::WeaponPrimary => "Основное оружие",
            Self::WeaponSecondary => "Вторичное оружие",
        }
    }
}

impl BuildsState {
    pub fn init(base_dir: &Path) -> Self {
        let cache_path = base_dir.join("builds_db_cache.json");
        let extra_path = base_dir.join("builds_extra_cache.json");
        let store_path = base_dir.join("builds_saved.json");
        let icon_dir = base_dir.join("builds_icons");
        let items = load_cached_db(&cache_path);
        let extra = load_extra_cache(&extra_path);
        let mut by_id = HashMap::with_capacity(items.len());
        for (i, it) in items.iter().enumerate() {
            by_id.insert(it.id.clone(), i);
        }
        let store = load_builds_store(&store_path);
        Self {
            items,
            by_id,
            store,
            loading: false,
            load_done: 0,
            load_total: 0,
            error: None,
            tx: None,
            rx: None,
            icons: HashMap::new(),
            icon_requested: HashSet::new(),
            icon_dir,
            cache_path,
            extra_path,
            store_path,
            extra,
            extra_loading: false,
            extra_boot_checked: false,
            quote: None,
            quote_sig: String::new(),
            quote_loading: false,
            quote_error: None,
            result_tab: 0,
            picker: None,
            picker_search: String::new(),
            renaming: false,
            rename_buf: String::new(),
            boot_checked: false,
        }
    }

    pub fn get_item(&self, id: &str) -> Option<&DbItem> {
        self.by_id.get(id).and_then(|&i| self.items.get(i))
    }

    pub fn active_build(&self) -> &UserBuild {
        &self.store.builds[self.store.active_index.min(self.store.builds.len() - 1)]
    }

    pub fn active_build_mut(&mut self) -> &mut UserBuild {
        let idx = self.store.active_index.min(self.store.builds.len() - 1);
        &mut self.store.builds[idx]
    }

    pub fn save_store(&self) {
        save_builds_store(&self.store_path, &self.store);
    }

    pub fn sync_artefact_slots(&mut self) {
        let slots = self
            .active_build()
            .container_id
            .as_deref()
            .and_then(|id| self.get_item(id))
            .map(|c| c.slots)
            .unwrap_or(0);
        self.active_build_mut().artefacts.resize(slots, None);
    }

    pub fn start_load_db(&mut self, wake: WakeFn) {
        if self.loading {
            return;
        }
        let tx = if let Some(tx) = &self.tx {
            tx.clone()
        } else {
            let (tx, rx) = mpsc::channel();
            self.tx = Some(tx.clone());
            self.rx = Some(rx);
            tx
        };
        self.loading = true;
        self.error = None;
        self.load_done = 0;
        self.load_total = 0;
        spawn_load_db(self.cache_path.clone(), tx, wake);
    }

    pub fn start_load_extra(&mut self, wake: WakeFn) {
        if self.extra_loading {
            return;
        }
        let tx = if let Some(tx) = &self.tx {
            tx.clone()
        } else {
            let (tx, rx) = mpsc::channel();
            self.tx = Some(tx.clone());
            self.rx = Some(rx);
            tx
        };
        self.extra_loading = true;
        spawn_load_extra(self.extra_path.clone(), tx, wake);
    }

    pub fn ensure_quote(&mut self, wake: WakeFn, force: bool) {
        let b = self.active_build().clone();
        if b.is_empty() {
            self.quote = None;
            self.quote_sig.clear();
            self.quote_loading = false;
            self.quote_error = None;
            return;
        }
        let sig = build_quote_sig(&b);
        if !force && (self.quote_sig == sig || (self.quote_loading && self.quote_sig == sig)) {
            return;
        }
        if self.quote_loading && !force {
            return;
        }
        let tx = if let Some(tx) = &self.tx {
            tx.clone()
        } else {
            let (tx, rx) = mpsc::channel();
            self.tx = Some(tx.clone());
            self.rx = Some(rx);
            tx
        };
        self.quote_sig = sig.clone();
        self.quote_loading = true;
        self.quote_error = None;
        spawn_load_quote(b, sig, tx, wake);
    }

    pub fn ensure_icon(&mut self, id: &str, wake: WakeFn) {
        if self.icons.contains_key(id) || self.icon_requested.contains(id) {
            return;
        }
        let icon_path = match self.get_item(id) {
            Some(item) if !item.icon_path.trim().is_empty() => item.icon_path.clone(),
            _ => return,
        };
        self.icon_requested.insert(id.to_string());

        let safe_id: String = id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        let disk_path = self.icon_dir.join(format!("{safe_id}.png"));
        if let Ok(bytes) = std::fs::read(&disk_path) {
            if let Some(img) = Image::from_encoded(Data::new_copy(&bytes)) {
                self.icons.insert(id.to_string(), img);
                return;
            }
        }
        let tx = if let Some(existing) = &self.tx {
            existing.clone()
        } else {
            let (tx, rx) = mpsc::channel();
            self.tx = Some(tx.clone());
            self.rx = Some(rx);
            tx
        };
        let url = format!("{DB_BASE_URL}{icon_path}");
        let id_owned = id.to_string();
        let icon_dir = self.icon_dir.clone();
        thread::spawn(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(6))
                .timeout(Duration::from_secs(12))
                .build();
            if let Ok(resp) = agent.get(&url).set("User-Agent", "TochkaProduct/0.1").call() {
                let mut bytes = Vec::new();
                if std::io::Read::read_to_end(&mut resp.into_reader(), &mut bytes).is_ok()
                    && !bytes.is_empty()
                {
                    let _ = std::fs::create_dir_all(&icon_dir);
                    let _ = std::fs::write(&disk_path, &bytes);
                    let _ = tx.send(DbMsg::IconReady {
                        id: id_owned,
                        bytes,
                    });
                    (wake)();
                }
            }
        });
    }

    pub fn poll_msgs(&mut self) {
        let mut msgs = Vec::new();
        if let Some(rx) = &self.rx {
            while let Ok(m) = rx.try_recv() {
                msgs.push(m);
            }
        }
        for m in msgs {
            match m {
                DbMsg::Progress { done, total } => {
                    self.load_done = done;
                    self.load_total = total;
                }
                DbMsg::Loaded(items) => {
                    self.loading = false;
                    self.error = None;
                    let mut by_id = HashMap::with_capacity(items.len());
                    for (i, it) in items.iter().enumerate() {
                        by_id.insert(it.id.clone(), i);
                    }
                    self.items = items;
                    self.by_id = by_id;
                    self.sync_artefact_slots();
                }
                DbMsg::ExtraLoaded(extra) => {
                    self.extra_loading = false;
                    self.extra = extra;
                }
                DbMsg::QuoteLoaded { sig, res } => {
                    if self.quote_sig == sig {
                        self.quote_loading = false;
                        match res {
                            Ok(q) => {
                                self.quote = Some(q);
                                self.quote_error = None;
                            }
                            Err(e) => {
                                self.quote_error = Some(e);
                            }
                        }
                    }
                }
                DbMsg::Error(e) => {
                    self.loading = false;
                    self.error = Some(e);
                }
                DbMsg::IconReady { id, bytes } => {
                    if let Some(img) = Image::from_encoded(Data::new_copy(&bytes)) {
                        self.icons.insert(id, img);
                    }
                }
            }
        }
    }
}

pub struct ComputedStatGroup {
    pub title: &'static str,
    pub rows: Vec<(String, String, f64, bool)>,
}

pub struct ComputedBuildStats {
    pub weight: f64,
    pub inner_protection: f64,
    pub effectiveness: f64,
    // Exact derived KPIs from BuildCalculator.cs
    pub ehp: f64,
    pub effective_heal: f64,
    pub tear_stop_pct: f64,
    pub speed_total: f64,
    pub bullet_res: f64,
    pub health_bonus: f64,
    pub groups: Vec<ComputedStatGroup>,
    pub raw_hazards: Vec<(String, String, f64, bool)>, // (key, label, raw_container_sum, is_high)
    pub warnings: Vec<String>,
}

/// Exact port of BuildCalculator.Calculate + TtkBuildCalculator.ArtifactStats from _decompiled.
pub fn armor_bullet_res(state: &BuildsState, armor: &DbItem, lvl: i32) -> f64 {
    let idx = lvl.clamp(0, 15) as usize;
    if let Some(vars) = state.extra.armor_br_variants.get(&armor.id) {
        if !vars.is_empty() {
            return vars[idx.min(vars.len() - 1)];
        }
    }
    let base = armor
        .stats
        .iter()
        .find(|s| s.key == "stalker.artefact_properties.factor.bullet_dmg_factor")
        .map(|s| s.value)
        .unwrap_or(0.0);
    base * (1.0 + 0.426 * ARMOR_BR_UPGRADE_FRACS[idx])
}

pub fn compute_build_stats(state: &BuildsState) -> ComputedBuildStats {
    let b = state.active_build();
    let mut weight = 0.0_f64;
    let mut inner_protection = 0.0_f64;
    let mut effectiveness = 100.0_f64;

    let mut totals: HashMap<String, f64> = HashMap::new();
    let mut is_pct_map: HashMap<String, bool> = HashMap::new();
    let mut labels: HashMap<String, String> = HashMap::new();
    let mut raw_acc: HashMap<String, f64> = HashMap::new();

    let mut add_stat = |key: &str, label: &str, val: f64, is_pct: bool| {
        *totals.entry(key.to_string()).or_insert(0.0) += val;
        if is_pct {
            is_pct_map.insert(key.to_string(), true);
        }
        labels
            .entry(key.to_string())
            .or_insert_with(|| {
                if label.is_empty() {
                    stat_label_ru(key).to_string()
                } else {
                    label.to_string()
                }
            });
    };

    if let Some(aid) = b.armor_id.as_deref() {
        if let Some(arm) = state.get_item(aid) {
            weight += arm.weight;
            let lvl = b.armor_upgrade.clamp(0, 15);
            for s in &arm.stats {
                let val = if s.key == "stalker.artefact_properties.factor.bullet_dmg_factor" {
                    armor_bullet_res(state, arm, lvl)
                } else {
                    s.value
                };
                add_stat(&s.key, &s.label, val, s.is_percent);
            }
        }
    }

    if let Some(cid) = b.container_id.as_deref() {
        if let Some(cont) = state.get_item(cid) {
            weight += cont.weight;
            inner_protection = cont.inner_protection;
            effectiveness = cont.effectiveness;
            for s in &cont.stats {
                add_stat(&s.key, &s.label, s.value, s.is_percent);
                if s.key.contains("accumulation") {
                    *raw_acc.entry(s.key.clone()).or_insert(0.0) += s.value;
                }
            }
        }
    }

    let eff_mult = effectiveness / 100.0;
    let prot_mult = (1.0 - inner_protection / 100.0).clamp(0.0, 1.0);

    for slot in b.artefacts.iter().flatten() {
        if let Some(art) = state.get_item(&slot.item_id) {
            weight += art.weight;
            let potential = slot.upgrade.clamp(0, 15) as f64;
            let q_idx = slot.quality.clamp(0, 6);
            let pct = if slot.percent > 0.0 {
                slot.percent
            } else {
                default_percent_for_quality(q_idx)
            };
            for s in &art.stats {
                let mut mn = s.value;
                let mut mx = s.max_value.unwrap_or(s.value);
                let debuff = s.is_debuff;
                if (s.key.contains("accumulation") && mn < mx)
                    || (debuff && mn.abs() < mx.abs())
                {
                    std::mem::swap(&mut mn, &mut mx);
                }
                let av = art_value(mn, mx, pct, debuff, q_idx);
                let val = round2(if debuff { av } else { av * (1.0 + 0.02 * potential) });

                if s.key.contains("accumulation") {
                    *raw_acc.entry(s.key.clone()).or_insert(0.0) += val;
                }
                let applied = if s.key == "stalker.artefact_properties.factor.frost_accumulation" {
                    val
                } else if is_accumulation_core_key(&s.key) {
                    if val > 0.0 {
                        val * prot_mult
                    } else {
                        val
                    }
                } else {
                    val * eff_mult
                };
                add_stat(&s.key, &s.label, applied, s.is_percent);
            }

            // Exact TtkBuildCalculator.ArtifactStats additional_stats (+5 / +10 / +15)
            if let Some(extras) = state.extra.art_extras.get(&slot.item_id) {
                let max_extra = (slot.upgrade.clamp(0, 15) / 5) as usize;
                let auto_all = slot.upgrade >= 15 && extras.len() == 3;
                let mut rem = max_extra;
                for es in extras {
                    if rem == 0 {
                        break;
                    }
                    let active = auto_all || slot.extra_stats.iter().any(|k| k == &es.key);
                    if !active {
                        continue;
                    }
                    rem -= 1;
                    let mx = if es.max < 0.0 { es.min } else { es.max };
                    let av = art_value(es.min, mx, pct, false, q_idx);
                    let val = round2(av * (1.0 + 0.02 * potential));
                    if es.key.contains("accumulation") {
                        *raw_acc.entry(es.key.clone()).or_insert(0.0) += val;
                    }
                    let applied = if es.key == "stalker.artefact_properties.factor.frost_accumulation" {
                        val
                    } else if is_accumulation_core_key(&es.key) {
                        if val > 0.0 {
                            val * prot_mult
                        } else {
                            val
                        }
                    } else {
                        val * eff_mult
                    };
                    add_stat(&es.key, stat_label_ru(&es.key), applied, es.is_percent);
                }
            }
        }
    }

    for bid in b.buffs.iter().flatten() {
        if let Some(bf) = state.get_item(bid) {
            weight += bf.weight;
            for s in &bf.stats {
                add_stat(&s.key, &s.label, s.value, s.is_percent);
            }
        }
    }

    for (i, (skey, _, _)) in SICKNESS_META.iter().enumerate() {
        let lvl = b.sickness[i];
        if lvl > 0 {
            for (k, v) in sickness_debuffs(skey, lvl) {
                add_stat(k, stat_label_ru(k), v, true);
            }
        }
    }

    if let Some(wid) = b.primary_weapon.as_deref() {
        if let Some(w) = state.get_item(wid) {
            weight += w.weight;
        }
    }
    if let Some(wid) = b.secondary_weapon.as_deref() {
        if let Some(w) = state.get_item(wid) {
            weight += w.weight;
        }
    }

    // Exact BuildCalculator.cs warnings
    let mut warnings = Vec::new();
    let mut raw_hazards = Vec::new();
    for (k, v) in &raw_acc {
        let limit = if k == "stalker.artefact_properties.factor.frost_accumulation" {
            20.0
        } else {
            10.0
        };
        let is_high = *v > limit;
        let lbl = labels
            .get(k)
            .cloned()
            .unwrap_or_else(|| stat_label_ru(k).to_string());
        if is_high {
            warnings.push(format!("{lbl}: высокое накопление ({v:+.1})").replace('.', ","));
        }
        raw_hazards.push((k.clone(), lbl, *v, is_high));
    }
    raw_hazards.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.1.cmp(&b.1)));

    // Build categorized groups
    let mut groups = Vec::new();
    let mut used = HashSet::new();
    for (title, keys) in STAT_CATEGORIES {
        let mut rows = Vec::new();
        for &short in *keys {
            let fk = format!("{FACTOR_PREFIX}{short}");
            if let Some(&v) = totals.get(&fk) {
                if v.abs() > 0.004 {
                    used.insert(fk.clone());
                    let lbl = labels
                        .get(&fk)
                        .cloned()
                        .unwrap_or_else(|| stat_label_ru(&fk).to_string());
                    let pct = is_pct_map.get(&fk).copied().unwrap_or(false);
                    rows.push((fk, lbl, round2(v), pct));
                }
            }
        }
        if !rows.is_empty() {
            groups.push(ComputedStatGroup { title, rows });
        }
    }
    let mut rest: Vec<(String, String, f64, bool)> = totals
        .iter()
        .filter(|(k, v)| !used.contains(*k) && v.abs() > 0.004)
        .map(|(k, v)| {
            let lbl = labels
                .get(k)
                .cloned()
                .unwrap_or_else(|| stat_label_ru(k).to_string());
            let pct = is_pct_map.get(k).copied().unwrap_or(false);
            (k.clone(), lbl, round2(*v), pct)
        })
        .collect();
    rest.sort_by(|a, b| a.1.cmp(&b.1));
    if !rest.is_empty() {
        groups.push(ComputedStatGroup {
            title: "Прочее",
            rows: rest,
        });
    }

    let sum_k = |short: &str| totals.get(&format!("{FACTOR_PREFIX}{short}")).copied().unwrap_or(0.0);
    let bullet_res = round2(sum_k("bullet_dmg_factor"));
    let health_bonus = round2(sum_k("health_bonus"));
    let ehp = round2((100.0 + bullet_res) * (100.0 + health_bonus) / 100.0);
    let effective_heal = round2(
        0.5 + sum_k("artefakt_heal") * (1.0 + sum_k("heal_efficiency") / 100.0)
            + sum_k("regeneration_bonus") / 5.0,
    );
    let tear_denom = (100.0 + sum_k("tear_dmg_factor")).max(1.0);
    let tear_stop_pct = round2(
        (1.0 - 100.0 / tear_denom * ((100.0 - sum_k("stopping_protection")) / 100.0)) * 100.0,
    );
    let speed_total = round2(sum_k("speed_modifier") + sum_k("sprint_speed_modifier"));

    ComputedBuildStats {
        weight: round2(weight),
        inner_protection: round2(inner_protection),
        effectiveness: round2(effectiveness),
        ehp,
        effective_heal,
        tear_stop_pct,
        speed_total,
        bullet_res,
        health_bonus,
        groups,
        raw_hazards,
        warnings,
    }
}
