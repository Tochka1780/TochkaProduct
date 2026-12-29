use crate::builds::{BuildItemKind, BuildsState, DbItem, WakeFn};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

const AIGEX_API_BASE: &str = "https://aigex.ru/api/v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSection {
    Builds,
    Ttk,
    Modules,
    Arsenal,
    Upgrade,
    Catalog,
}

impl ToolSection {
    pub fn all() -> &'static [Self] {
        &[
            Self::Builds,
            Self::Ttk,
            Self::Modules,
            Self::Arsenal,
            Self::Upgrade,
        ]
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Builds => "Сборки",
            Self::Ttk => "TTK",
            Self::Modules => "Модули",
            Self::Arsenal => "Арсенал",
            Self::Upgrade => "Заточка",
            Self::Catalog => "Каталог лотов",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Builds => "Контейнер, броня и артефакты",
            Self::Ttk => "Эффективность оружия",
            Self::Modules => "Калькулятор модулей оружия",
            Self::Arsenal => "Расчёт репутации",
            Self::Upgrade => "Шансы и стоимость заточки",
            Self::Catalog => "Отслеживаемые предметы",
        }
    }
}

// ---------- UPGRADE (exact UpgradeData.cs & UpgradeCalculator.cs) ----------

#[derive(Clone, Copy)]
pub struct ArmorLevel {
    pub chance: f64,
    pub parts: i32,
    pub tools: i32,
    pub max_attempts: i32,
}

#[derive(Clone, Copy)]
pub struct ArtifactLevel {
    pub chance: f64,
    pub additional_chance: f64,
    pub energy_mult: f64,
    pub supports: i32,
}

pub const ARMOR_LEVELS: [ArmorLevel; 16] = [
    ArmorLevel { chance: 0.0, parts: 0, tools: 0, max_attempts: 0 },
    ArmorLevel { chance: 1.0, parts: 1, tools: 1, max_attempts: 1 },
    ArmorLevel { chance: 1.0, parts: 2, tools: 1, max_attempts: 1 },
    ArmorLevel { chance: 1.0, parts: 3, tools: 1, max_attempts: 1 },
    ArmorLevel { chance: 0.5, parts: 4, tools: 1, max_attempts: 1 },
    ArmorLevel { chance: 0.45, parts: 5, tools: 1, max_attempts: 1 },
    ArmorLevel { chance: 0.4, parts: 10, tools: 1, max_attempts: 1 },
    ArmorLevel { chance: 0.3, parts: 15, tools: 1, max_attempts: 1 },
    ArmorLevel { chance: 0.25, parts: 20, tools: 1, max_attempts: 1 },
    ArmorLevel { chance: 0.2, parts: 25, tools: 1, max_attempts: 1 },
    ArmorLevel { chance: 0.1, parts: 30, tools: 1, max_attempts: 1 },
    ArmorLevel { chance: 0.07, parts: 35, tools: 1, max_attempts: 1 },
    ArmorLevel { chance: 0.05, parts: 40, tools: 2, max_attempts: 1 },
    ArmorLevel { chance: 0.039, parts: 50, tools: 2, max_attempts: 1 },
    ArmorLevel { chance: 0.025, parts: 60, tools: 2, max_attempts: 1 },
    ArmorLevel { chance: 0.019, parts: 70, tools: 2, max_attempts: 1 },
];

pub const ARTIFACT_LEVELS: [ArtifactLevel; 16] = [
    ArtifactLevel { chance: 0.0, additional_chance: 0.0, energy_mult: 0.0, supports: 0 },
    ArtifactLevel { chance: 0.5, additional_chance: 0.5, energy_mult: 1.0, supports: 1 },
    ArtifactLevel { chance: 0.167, additional_chance: 0.0556, energy_mult: 1.04, supports: 1 },
    ArtifactLevel { chance: 0.1, additional_chance: 0.02, energy_mult: 1.08, supports: 1 },
    ArtifactLevel { chance: 0.071, additional_chance: 0.0102, energy_mult: 1.11, supports: 1 },
    ArtifactLevel { chance: 0.056, additional_chance: 0.0062, energy_mult: 1.15, supports: 1 },
    ArtifactLevel { chance: 0.042, additional_chance: 0.0042, energy_mult: 1.2, supports: 1 },
    ArtifactLevel { chance: 0.033, additional_chance: 0.0033, energy_mult: 1.25, supports: 1 },
    ArtifactLevel { chance: 0.028, additional_chance: 0.0028, energy_mult: 1.29, supports: 1 },
    ArtifactLevel { chance: 0.024, additional_chance: 0.0024, energy_mult: 1.32, supports: 1 },
    ArtifactLevel { chance: 0.02, additional_chance: 0.002, energy_mult: 1.35, supports: 1 },
    ArtifactLevel { chance: 0.017, additional_chance: 0.0017, energy_mult: 1.38, supports: 2 },
    ArtifactLevel { chance: 0.015, additional_chance: 0.0015, energy_mult: 1.41, supports: 2 },
    ArtifactLevel { chance: 0.014, additional_chance: 0.0014, energy_mult: 1.44, supports: 2 },
    ArtifactLevel { chance: 0.012, additional_chance: 0.0012, energy_mult: 1.47, supports: 2 },
    ArtifactLevel { chance: 0.011, additional_chance: 0.0011, energy_mult: 1.5, supports: 3 },
];

pub const ARTIFACT_ENERGY_LIST: &[(&str, &str, i32)] = &[
    ("Осколок", "art.puzir_oskolok", 1750),
    ("Атом", "art.puzir_atom", 3850),
    ("Призма", "art.puzir_prisma", 3550),
    ("Спираль", "art.puzir_spiral", 1350),
    ("Зеркало", "art.puzir_zerkalo", 1550),
    ("Браслет", "art.trampoline_braslet", 2350),
    ("Солнце", "art.jarka_solnce", 1950),
    ("Мамины бусы", "art.jarka_mamybusi", 2750),
    ("Пламя", "art.jarka_plamya", 1150),
    ("Магма", "art.jarka_magma", 3550),
    ("Радиатор", "art.jarka_radiator", 2050),
    ("Волчок", "art.karousel_volchok", 5000),
    ("Остов", "art.karousel_ostov", 2100),
    ("Пружина", "art.karousel_prujina", 1500),
    ("Батарейка", "art.electra_batareyka", 850),
    ("Гелий", "art.electra_helium", 1950),
    ("Катушка", "art.electra_katushka", 3550),
    ("Трансформатор", "art.electra_transformator", 2050),
    ("Снежинка", "art.electra_snowflake", 1200),
    ("Лунный свет", "art.electra_moonlight", 1150),
    ("Пустышка", "art.electra_pustishka", 950),
    ("Вспышка", "art.electra_vspyshka", 750),
    ("Бенгальский огонь", "art.electra_bengal", 550),
    ("Дезинтегратор", "art.electra_dezintegrator", 1150),
    ("Мочалка", "art.puh_mochalka", 5000),
    ("Оксид", "art.puh_oxyd", 5000),
    ("Ёж", "art.puh_ej", 2100),
    ("Стальной колобок", "art.puh_steelkolobok", 1850),
    ("Колобок", "art.puh_kolobok", 1200),
    ("Колючка", "art.puh_koluchka", 550),
    ("Кристальная колючка", "art.puh_kkoluchka", 850),
    ("Вихрь", "art.blizzard_vortex", 2050),
    ("Опал", "art.blizzard_opal", 3550),
    ("Палантир", "art.blizzard_palantir", 3550),
    ("Фаренгейт", "art.blizzard_fahrenheit", 1500),
    ("Пятка", "art.blizzard_heel", 1900),
    ("Глаз бури", "art.blizzard_stormeye", 1700),
    ("Бубльгум", "art.inside_bubblegum", 3550),
    ("Рубик", "art.inside_rubik", 3550),
    ("Изюм", "art.inside_izum", 3550),
    ("Калина", "art.inside_kalina", 3550),
    ("Ключ", "art.inside_key", 1750),
    ("Роза", "art.inside_rose", 1750),
    ("Яйцо", "art.inside_egg", 1750),
    ("Смалец", "art.inside_smalets", 1350),
    ("Висмут", "art.inside_bismuth", 1750),
    ("Пузырь", "art.kisel_puzir", 1950),
    ("Полиэдрон", "art.kisel_poly", 1850),
    ("Светляк", "art.kisel_svetlyak", 1700),
    ("Спиннинг", "art.kisel_spinning", 3550),
    ("Виток", "art.kisel_vitok", 3550),
    ("Улитка", "art.kisel_ulitka", 1350),
    ("Слюда", "art.kisel_slyda", 1350),
    ("Золотая рыбка", "art.voronka_goldfish", 850),
    ("Янтарник", "art.voronka_yantar", 2050),
    ("Криоген", "art.voronka_kriogen", 1250),
    ("Статик", "art.voronka_static", 3550),
    ("Выверт", "art.voronka_vivert", 450),
    ("Ночная звезда", "art.trampoline_nightstar", 1000),
    ("Протомедуза", "art.trampoline_protomeduza", 1350),
    ("Тыква", "art.trampoline_pumpkin", 3550),
    ("Смольник", "art.murmur_smolnik", 3550),
    ("Жабры", "art.murmur_gills", 1750),
    ("Чёрная дыра", "art.scaries_blackhole", 3550),
    ("Другой артефакт (450)", "", 450),
    ("Другой артефакт (500)", "", 500),
    ("Другой артефакт (1000)", "", 1000),
    ("Другой артефакт (1500)", "", 1500),
    ("Другой артефакт (2000)", "", 2000),
    ("Другой артефакт (3550)", "", 3550),
    ("Другой артефакт (5000)", "", 5000),
];

/// Exact 102-entry UpgradeData.Energy map from _decompiled.
#[allow(dead_code)]
pub fn artifact_energy_for_key(key: &str) -> Option<i32> {
    let v = match key {
        "art.blizzard_chickengod" => 1400,
        "art.blizzard_crust" => 1000,
        "art.blizzard_crystal" => 450,
        "art.blizzard_fahrenheit" => 1500,
        "art.blizzard_frost" => 450,
        "art.blizzard_heel" => 1900,
        "art.blizzard_opal" => 3550,
        "art.blizzard_palantir" => 3550,
        "art.blizzard_razor" => 1000,
        "art.blizzard_stormeye" => 1700,
        "art.blizzard_vortex" => 2050,
        "art.electra_batareyka" => 850,
        "art.electra_bengal" => 550,
        "art.electra_crystal" => 450,
        "art.electra_dezintegrator" => 1150,
        "art.electra_helium" => 1950,
        "art.electra_katushka" => 3550,
        "art.electra_moonlight" => 1150,
        "art.electra_pustishka" => 950,
        "art.electra_snowflake" => 1200,
        "art.electra_transformator" => 2050,
        "art.electra_vspyshka" => 750,
        "art.inside_bismuth" => 1750,
        "art.inside_bubblegum" => 3550,
        "art.inside_crystal" => 1350,
        "art.inside_egg" => 1750,
        "art.inside_izum" => 3550,
        "art.inside_kalina" => 3550,
        "art.inside_key" => 1750,
        "art.inside_rose" => 1750,
        "art.inside_rubik" => 3550,
        "art.inside_setchatka" => 1350,
        "art.inside_smalets" => 1350,
        "art.jarka_crystal" => 450,
        "art.jarka_fireball" => 900,
        "art.jarka_glaz" => 1000,
        "art.jarka_kaplya" => 450,
        "art.jarka_magma" => 3550,
        "art.jarka_mamybusi" => 2750,
        "art.jarka_plamya" => 1150,
        "art.jarka_radiator" => 2050,
        "art.jarka_shishka" => 3550,
        "art.jarka_solnce" => 1950,
        "art.jarka_vslezy" => 550,
        "art.karousel_bloodstone" => 400,
        "art.karousel_dusha" => 850,
        "art.karousel_gnilec" => 1000,
        "art.karousel_jelch" => 450,
        "art.karousel_lomot" => 450,
        "art.karousel_ostov" => 2100,
        "art.karousel_prujina" => 1500,
        "art.karousel_volchok" => 5000,
        "art.kisel_crystal" => 550,
        "art.kisel_kisel" => 450,
        "art.kisel_plenka" => 1050,
        "art.kisel_poly" => 1850,
        "art.kisel_puzir" => 1950,
        "art.kisel_sliz" => 500,
        "art.kisel_sliznyak" => 600,
        "art.kisel_slyda" => 1350,
        "art.kisel_spinning" => 3550,
        "art.kisel_svetlyak" => 1700,
        "art.kisel_ulitka" => 1350,
        "art.kisel_vitok" => 3550,
        "art.murmur_gills" => 1750,
        "art.murmur_hoop" => 1750,
        "art.murmur_nerves" => 1350,
        "art.murmur_rosin" => 1350,
        "art.murmur_smolnik" => 3550,
        "art.puh_ej" => 2100,
        "art.puh_kkoluchka" => 850,
        "art.puh_kolobok" => 1200,
        "art.puh_koluchka" => 550,
        "art.puh_mochalka" => 5000,
        "art.puh_oxyd" => 5000,
        "art.puh_steelkolobok" => 1850,
        "art.puzir_atom" => 3850,
        "art.puzir_oskolok" => 1750,
        "art.puzir_prisma" => 3550,
        "art.puzir_spiral" => 1350,
        "art.puzir_zerkalo" => 1550,
        "art.scaries_blackhole" => 3550,
        "art.scaries_face" => 3550,
        "art.scaries_morel" => 3550,
        "art.scaries_silki" => 3550,
        "art.scaries_wood" => 3550,
        "art.trampoline_braslet" => 2350,
        "art.trampoline_darkmeduza" => 1200,
        "art.trampoline_jilnik" => 800,
        "art.trampoline_kamencvet" => 450,
        "art.trampoline_meduza" => 500,
        "art.trampoline_nightstar" => 1000,
        "art.trampoline_protomeduza" => 1350,
        "art.trampoline_pumpkin" => 3550,
        "art.voronka_crystal" => 1400,
        "art.voronka_goldfish" => 850,
        "art.voronka_goldgravi" => 1150,
        "art.voronka_gravi" => 550,
        "art.voronka_kriogen" => 1250,
        "art.voronka_static" => 3550,
        "art.voronka_vivert" => 450,
        "art.voronka_yantar" => 2050,
        _ => return None,
    };
    Some(v)
}

pub struct UpgradeRow {
    pub level: i32,
    pub chance: f64,
    pub attempts: f64,
    pub energy: f64,
    pub parts: f64,
    pub tools: f64,
    pub money: f64,
    pub tool_key: &'static str,
    pub durability: Option<f64>,
}

pub struct UpgradeCalcResult {
    pub rows: Vec<UpgradeRow>,
    pub attempts: f64,
    pub energy: f64,
    pub parts: f64,
    pub tools: f64,
    pub money: f64,
    pub min_durability: Option<f64>,
    pub missing_prices: bool,
}

pub fn calculate_upgrade(
    artifact: bool,
    from: i32,
    to: i32,
    guarantee: bool,
    base_energy: i32,
    energy_price: f64,
    amplifier: bool,
    amplifier_price: f64,
    attempt_cost: f64,
    prices: &HashMap<String, f64>,
) -> UpgradeCalcResult {
    let from = from.clamp(0, 14);
    let to = to.clamp(from + 1, 15);
    let mut rows = Vec::new();
    let mut missing_prices = false;

    for i in (from + 1)..=to {
        let idx = i as usize;
        let (chance, attempts, energy, parts, tools, money, tool_key, durability) = if artifact {
            let lv = ARTIFACT_LEVELS[idx];
            let c = (lv.chance * if amplifier && i <= 14 { 2.0 } else { 1.0 }).min(1.0);
            let att = if guarantee {
                if c >= 1.0 {
                    1.0
                } else if lv.additional_chance <= 0.0 {
                    1000.0
                } else {
                    ((1.0 - c) / lv.additional_chance).floor() + 1.0
                }
            } else {
                let mut sum = 0.0;
                let mut p_fail = 1.0;
                for j in 0..10_000 {
                    if p_fail <= 1e-12 {
                        break;
                    }
                    sum += p_fail;
                    p_fail *= 1.0 - (c + lv.additional_chance * j as f64).min(1.0);
                }
                sum
            };
            let en = att * base_energy as f64 * lv.energy_mult;
            let t = att * lv.supports as f64;
            let m = att
                * (base_energy as f64 * lv.energy_mult * energy_price
                    + if amplifier { amplifier_price } else { 0.0 });
            let dur = (1.0 - (att - 1.0).max(0.0) * if amplifier { 0.05 } else { 0.02 }).max(0.2);
            (c, att, en, 0.0, t, m, "", Some(dur))
        } else {
            let lv = ARMOR_LEVELS[idx];
            let c = lv.chance;
            let att = if guarantee {
                lv.max_attempts.max(1) as f64
            } else if c >= 1.0 {
                1.0
            } else {
                ((1.0 - (1.0 - c).powi(lv.max_attempts.max(1))) / c).max(1.0)
            };
            let part_key = if i <= 5 {
                "cheap_parts"
            } else if i <= 10 {
                "standard_parts"
            } else {
                "advanced_parts"
            };
            let tool_candidates: &[&'static str] = if i <= 5 {
                &["cheap_tools", "standard_tools", "advanced_tools"]
            } else if i <= 10 {
                &["standard_tools", "advanced_tools"]
            } else {
                &["advanced_tools"]
            };
            if !prices.contains_key(part_key)
                || tool_candidates.iter().any(|k| !prices.contains_key(*k))
            {
                missing_prices = true;
            }
            let best_tool = tool_candidates
                .iter()
                .copied()
                .filter_map(|k| prices.get(k).copied().map(|p| (k, p)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(k, _)| k)
                .unwrap_or(tool_candidates[0]);
            let part_p = prices.get(part_key).copied().unwrap_or(0.0);
            let tool_p = prices.get(best_tool).copied().unwrap_or(0.0);
            let pts = att * lv.parts as f64;
            let tls = att * lv.tools as f64;
            let m = att * (attempt_cost + lv.parts as f64 * part_p + lv.tools as f64 * tool_p);
            (c, att, 0.0, pts, tls, m, best_tool, None)
        };
        rows.push(UpgradeRow {
            level: i,
            chance,
            attempts,
            energy,
            parts,
            tools,
            money,
            tool_key,
            durability,
        });
    }

    let attempts = rows.iter().map(|r| r.attempts).sum();
    let energy = rows.iter().map(|r| r.energy).sum();
    let parts = rows.iter().map(|r| r.parts).sum();
    let tools = rows.iter().map(|r| r.tools).sum();
    let money = rows.iter().map(|r| r.money).sum();
    let min_durability = if artifact {
        rows.iter().filter_map(|r| r.durability).reduce(f64::min)
    } else {
        None
    };
    UpgradeCalcResult {
        rows,
        attempts,
        energy,
        parts,
        tools,
        money,
        min_durability,
        missing_prices,
    }
}

pub fn upgrade_key_ru(key: &str) -> &'static str {
    match key {
        "catalyst" => "Катализатор",
        "quantum_battery" => "Квантовая батарея",
        "cheap_tools" => "Дешёвые инструменты",
        "standard_tools" => "Стандартные инструменты",
        "advanced_tools" => "Продвинутые инструменты",
        "cheap_parts" => "Дешёвые детали",
        "standard_parts" => "Стандартные детали",
        "advanced_parts" => "Продвинутые детали",
        _ => "Предмет",
    }
}

// ---------- TTK (exact TtkCalculator.cs) ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TtkZone {
    Head,
    Body,
    Limbs,
}

impl TtkZone {
    pub fn label(self) -> &'static str {
        match self {
            Self::Head => "Голова",
            Self::Body => "Тело",
            Self::Limbs => "Конечности",
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct TtkDamageMods {
    pub start_mult: f64,
    pub end_mult: f64,
    pub head_mult_bonus: f64,
    pub limbs_mult_bonus: f64,
    pub plate_damage_mult: f64,
    pub first5_bonus: f64,
    pub last5_bonus: f64,
    pub per_missing_hp: f64,
}

pub fn has_burst(id: &str) -> bool {
    matches!(id, "y37kw" | "96mn0" | "3grwz")
}

pub fn ttk_damage_per_shot(
    w: &DbItem,
    ammo: Option<&DbItem>,
    zone: TtkZone,
    distance: f64,
    level: i32,
    plate_absorption_pct: Option<f64>,
    mods: TtkDamageMods,
    shot_in_mag: i32,
    mag: i32,
    missing_hp_pct: f64,
) -> f64 {
    let (Some(start_d), Some(end_d)) = (w.dmg_start, w.dmg_end) else {
        return 0.0;
    };
    let dec_s = w.dmg_dec_start.unwrap_or(0.0);
    let dec_e = w.dmg_dec_end.unwrap_or(dec_s);

    let lvl_dmg = if !w.dmg_variants.is_empty() {
        let i = (level.clamp(0, w.dmg_variants.len() as i32 - 1)) as usize;
        w.dmg_variants[i]
    } else {
        start_d
    };
    let lvl_scale = if start_d > 0.0 && lvl_dmg > 0.0 {
        lvl_dmg / start_d
    } else {
        1.0
    };

    let s_mult = if mods.start_mult > 0.0 { mods.start_mult } else { 1.0 };
    let e_mult = if mods.end_mult > 0.0 { mods.end_mult } else { 1.0 };
    let s = start_d * s_mult;
    let e = end_d * e_mult;
    let mut dmg = if distance <= dec_s {
        s
    } else if distance >= dec_e || dec_e <= dec_s {
        e
    } else {
        s + (distance - dec_s) / (dec_e - dec_s) * (e - s)
    };

    let ammo_dmg = ammo.map(|a| a.bullet_damage_pct).unwrap_or(0.0);
    dmg *= lvl_scale * (1.0 + ammo_dmg / 100.0);
    dmg *= match zone {
        TtkZone::Head => w.head_mult * (1.0 + mods.head_mult_bonus / 100.0),
        TtkZone::Limbs => w.limbs_mult * (1.0 + mods.limbs_mult_bonus / 100.0),
        TtkZone::Body => 1.0,
    };
    if zone == TtkZone::Body {
        if let Some(abs_pct) = plate_absorption_pct {
            dmg *= 1.0 - abs_pct / 100.0;
        }
    }
    if mag > 0 && shot_in_mag > 0 {
        if shot_in_mag <= mag.min(5) {
            dmg *= 1.0 + mods.first5_bonus / 100.0;
        }
        if shot_in_mag > mag - mag.min(5) {
            dmg *= 1.0 + mods.last5_bonus / 100.0;
        }
    }
    if missing_hp_pct > 0.0 {
        dmg *= 1.0 + missing_hp_pct.clamp(0.0, 100.0) * mods.per_missing_hp / 100.0;
    }
    if !dmg.is_finite() { 0.0 } else { dmg.max(0.0) }
}

pub fn ttk_calculate(
    w: &DbItem,
    ammo: Option<&DbItem>,
    bullet_res: f64,
    vitality: f64,
    zone: TtkZone,
    distance: f64,
    level: i32,
    burst: bool,
    plate_absorption_pct: Option<f64>,
    plate_armor: f64,
    mods: TtkDamageMods,
) -> (f64, i32, f64) {
    let is_burst = burst && has_burst(&w.id);
    let rof = if is_burst { 1200.0 } else { w.rate_of_fire };
    if rof <= 0.0 {
        return (0.0, 0, 0.0);
    }
    let pierce = ammo.map(|a| a.bullet_piercing_pct).unwrap_or(0.0);
    let ehp = (100.0 + bullet_res * (1.0 - pierce / 100.0)) * (100.0 + vitality) / 100.0;
    if !ehp.is_finite() || ehp <= 0.0 {
        return (0.0, 0, 0.0);
    }
    let mut hp = ehp;
    let mut plate_left = plate_armor;
    let mut shots = 0i32;
    let mag = w.clip_size;
    while hp > 0.0 && shots < 100_000 {
        let has_plate = plate_absorption_pct.is_some() && zone == TtkZone::Body && plate_left > 0.0;
        let shot_in_mag = if mag > 0 { (shots % mag) + 1 } else { shots + 1 };
        let missing_hp = (ehp - hp.max(0.0)) / ehp * 100.0;
        let d = ttk_damage_per_shot(
            w,
            ammo,
            zone,
            distance,
            level,
            if has_plate { plate_absorption_pct } else { None },
            mods,
            shot_in_mag,
            mag,
            missing_hp,
        );
        if d <= 0.0 {
            return (0.0, 0, ehp);
        }
        if has_plate {
            let raw = ttk_damage_per_shot(w, ammo, zone, distance, level, None, mods, shot_in_mag, mag, missing_hp);
            let abs = plate_absorption_pct.unwrap_or(0.0);
            plate_left -= raw * abs / 100.0 * (1.0 + mods.plate_damage_mult / 100.0);
        }
        hp -= d;
        shots += 1;
    }
    if hp > 0.0 {
        return (0.0, 0, ehp);
    }
    let bursts = (shots as f64 / 3.0).ceil();
    let mut time = if is_burst {
        ((bursts - 1.0) * 150.0 + (shots as f64 - bursts) * 60_000.0 / rof) / 1000.0
    } else {
        (shots - 1).max(0) as f64 * 60.0 / rof
    };
    if mag > 0 && w.reload_time > 0.0 {
        time += (((shots - 1).max(0) as f64) / mag as f64).floor() * w.reload_time;
    }
    (time.max(0.0), shots, ehp)
}

pub fn compatible_ammo<'a>(w: &DbItem, builds: &'a BuildsState) -> Vec<&'a DbItem> {
    let cal = w
        .ammo_type_key
        .replace("item.wpn.display_ammo_types.", "");
    let prefix = match cal.as_str() {
        "556mm" => "556",
        "545mm" => "545",
        "762mm" => "762",
        "9mm" => "9",
        "939mm" => "939",
        "127mm" => "127",
        "12gauge" => "12",
        "10gauge" => "10",
        "23mm" => "23",
        _ => "",
    };
    let bullets: Vec<&DbItem> = builds
        .items
        .iter()
        .filter(|i| i.kind == BuildItemKind::Bullet)
        .collect();
    if !prefix.is_empty() {
        let exact: Vec<&DbItem> = bullets
            .iter()
            .copied()
            .filter(|b| {
                let rest = b.name_key.strip_prefix("item.amm.").unwrap_or("");
                let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                digits == prefix
            })
            .collect();
        if !exact.is_empty() {
            return exact;
        }
    }
    let norm = |s: &str| -> String {
        s.to_lowercase()
            .replace('х', "x")
            .replace(',', ".")
            .replace("мм", "")
            .replace("mm", "")
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect()
    };
    let needle = norm(&w.ammo_type_label);
    if needle.chars().count() >= 2 {
        return bullets
            .into_iter()
            .filter(|b| norm(&b.name).contains(&needle))
            .collect();
    }
    Vec::new()
}

pub fn default_ammo<'a>(ammos: &[&'a DbItem]) -> Option<&'a DbItem> {
    ammos
        .iter()
        .copied()
        .find(|a| a.name_key.trim_end_matches(".name").ends_with("bb"))
        .or_else(|| {
            ammos
                .iter()
                .copied()
                .find(|a| a.name_key.trim_end_matches(".name").ends_with("st"))
        })
        .or_else(|| ammos.first().copied())
}

// ---------- MODULES (exact ModuleCalculator.cs) ----------

#[derive(Debug, Clone, Deserialize)]
pub struct ModuleRange {
    #[serde(default)]
    pub min: f64,
    #[serde(default)]
    pub max: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModuleStat {
    #[serde(default)]
    pub key: String,
    #[serde(rename = "type", default)]
    pub stat_type: String,
    #[serde(default)]
    pub lines: HashMap<String, String>,
    pub value: ModuleRange,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModuleDef {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub lines: HashMap<String, String>,
    #[serde(default)]
    pub stats: Vec<ModuleStat>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModuleGroup {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub lines: HashMap<String, String>,
    #[serde(default)]
    pub modules: Vec<ModuleDef>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModuleRarityThreshold {
    #[serde(default)]
    pub quality: f64,
    #[serde(default)]
    pub rarity: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ModuleCatalog {
    #[serde(rename = "qualityRarities", default)]
    pub quality_rarities: Vec<ModuleRarityThreshold>,
    #[serde(default)]
    pub groups: Vec<ModuleGroup>,
}

pub fn module_rarity_info(cat: &ModuleCatalog, quality: f64) -> (&'static str, &'static str, usize) {
    let key = cat
        .quality_rarities
        .iter()
        .filter(|r| r.quality <= quality)
        .max_by(|a, b| a.quality.total_cmp(&b.quality))
        .map(|r| r.rarity.as_str())
        .unwrap_or("common");
    match key {
        "uncommon" => ("Необычный", "#22C55E", 1),
        "special" => ("Особый", "#6366F1", 2),
        "rare" => ("Редкий", "#BF5BAD", 3),
        "exclusive" => ("Исключительный", "#F87171", 4),
        "legendary" => ("Легендарный", "#FFD700", 5),
        "unique" => ("Уникальный", "#FCB3CD", 6),
        _ => ("Обычный", "#B8BCC5", 0),
    }
}

pub fn module_stat_val(s: &ModuleStat, quality: f64) -> f64 {
    s.value.min + (s.value.max - s.value.min) * quality.clamp(0.0, 200.0) / 190.0
}

pub fn module_costs(rarity_idx: usize) -> [(&'static str, i64); 4] {
    let n = rarity_idx.min(6);
    let m_cat = [0.75, 1.0, 1.25, 3.0, 4.0, 5.0, 6.0];
    let m_dis = [0.1, 0.3, 0.7, 1.0, 1.2, 1.5, 1.8];
    let m_res = [0.2, 0.75, 2.0, 2.7, 3.3, 4.0, 4.7];
    let r = |v: f64| (v + 0.5).floor() as i64;
    [
        ("Перебор", r(100.0 * 1.3_f64.powi(n as i32) / 5.0) * 5),
        ("Разбор", r(1000.0 * m_dis[n])),
        ("Восстановление", r(1000.0 * m_res[n])),
        ("Смена категории", r(1000.0 * m_cat[n] * 1.2_f64.powi(n as i32) / 5.0) * 5),
    ]
}

// ---------- DONATE / ARSENAL / BARTER / UPGRADE-PRICES DTOs ----------

fn extract_json_ru(v: &serde_json::Value, fallback: &str) -> String {
    if let Some(s) = v.get("lines").and_then(|l| l.get("ru")).and_then(|r| r.as_str()) {
        if !s.is_empty() { return s.to_string(); }
    }
    if let Some(s) = v.get("ru").and_then(|r| r.as_str()) {
        if !s.is_empty() { return s.to_string(); }
    }
    if let Some(s) = v.as_str() {
        if !s.is_empty() { return s.to_string(); }
    }
    fallback.to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct ArsenalItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: serde_json::Value,
    #[serde(default)]
    pub drop: bool,
    #[serde(default)]
    pub reputation: f64,
    #[serde(default)]
    pub weight: f64,
    #[serde(default)]
    pub limit: Option<f64>,
    #[serde(default)]
    pub current_price: f64,
}

impl ArsenalItem {
    pub fn display_name(&self) -> String {
        extract_json_ru(&self.name, &self.id)
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ArsenalCatalog {
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub items: Vec<ArsenalItem>,
}

pub const ARSENAL_SHOP_10: &[&str] = &[
    "«Руна» (А)", "XM8 (А)", "АК-308 (А)", "HK417 (А)", "X95 (А)", "DSA-58 (А)",
    "SCAR-H (А)", "FAL (А)", "ПТРД-М (А)", "«Инвертор» (А)", "Derya MK-12 (А)",
    "Cheytac M300 (А)", "ВСК-94 (А)", "СВЧ (А)", "«Волна» (А)",
];
pub const ARSENAL_SHOP_20: &[&str] = &["АК-12 (А)", "AUG A3 (А)", "HK416 (А)"];
pub const ARSENAL_EXCHANGES: &[(&str, &str)] = &[
    ("Fortis SHIFT Vertical", "Рукоятка «Перо»"),
    ("Fortis SHIFT Vertical", "Рукоятка «Утяжелитель»"),
    ("Magpul AFG", "Рукоятка «Блиц»"),
    ("Osprey / SRD762Ti / KAC Style QD / АТГ", "Глушитель «Торопыжка»"),
    ("ДТК «Косой»", "ДТК «Окоём»"),
    ("Venom TA / Цитадель 5.45 / VG6 EPSILON", "Пламегаситель «Крен»"),
    ("Прицел Barska", "Прицел «Баркас»"),
];

#[derive(Debug, Clone, Deserialize)]
pub struct UpgradePriceItem {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub min_price: Option<f64>,
    #[serde(default)]
    pub energy_price: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpgradePricesResponse {
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub prices: Vec<UpgradePriceItem>,
}

// ---------- BACKGROUND LOADER & STATE ----------

pub enum ToolsMsg {
    Arsenal(Result<ArsenalCatalog, String>),
    UpgradePrices(Result<UpgradePricesResponse, String>),
    Modules(Result<ModuleCatalog, String>),
}

pub struct ToolsState {
    pub active: ToolSection,
    pub tx: Sender<ToolsMsg>,
    pub rx: Receiver<ToolsMsg>,

    // Upgrade
    pub upg_is_artifact: bool,
    pub upg_from: i32,
    pub upg_to: i32,
    pub upg_guarantee: bool,
    pub upg_art_idx: usize,
    pub upg_amplifier: bool,
    pub upg_attempt_cost: String,
    pub upg_prices_map: HashMap<String, f64>,
    pub upg_energy_price: f64,
    pub upg_catalyst_price: f64,
    pub upg_loaded: bool,
    pub upg_loading: bool,
    pub upg_error: Option<String>,
    pub upg_updated_at: String,

    // Arsenal
    pub arsenal: Option<ArsenalCatalog>,
    pub arsenal_loading: bool,
    pub arsenal_error: Option<String>,
    pub arsenal_target: String,
    pub arsenal_is_shop: bool,
    pub arsenal_sort: u8, // 0=reputation, 1=price, 2=needed, 3=days, 4=total
    pub arsenal_desc: bool,

    // Modules
    pub modules: Option<ModuleCatalog>,
    pub modules_loading: bool,
    pub modules_error: Option<String>,
    pub mod_slots: [usize; 3], // selected module idx per group
    pub mod_qualities: [f32; 3],

    // TTK
    pub ttk_weapon_id: Option<String>,
    pub ttk_ammo_id: Option<String>,
    pub ttk_zone: TtkZone,
    pub ttk_dist: f32,
    pub ttk_level: i32,
    pub ttk_bullet_res: String,
    pub ttk_vitality: String,
    pub ttk_plate_abs: String,
    pub ttk_plate_armor: String,
    pub ttk_burst: bool,
    pub ttk_search: String,
}

impl ToolsState {
    pub fn init(_save_dir: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            active: ToolSection::Builds,
            tx,
            rx,
            upg_is_artifact: false,
            upg_from: 0,
            upg_to: 15,
            upg_guarantee: false,
            upg_art_idx: 0,
            upg_amplifier: false,
            upg_attempt_cost: "0".into(),
            upg_prices_map: HashMap::new(),
            upg_energy_price: 5.0,
            upg_catalyst_price: 4500.0,
            upg_loaded: false,
            upg_loading: false,
            upg_error: None,
            upg_updated_at: String::new(),
            arsenal: None,
            arsenal_loading: false,
            arsenal_error: None,
            arsenal_target: "10000".into(),
            arsenal_is_shop: false,
            arsenal_sort: 4,
            arsenal_desc: false,
            modules: None,
            modules_loading: false,
            modules_error: None,
            mod_slots: [0; 3],
            mod_qualities: [50.0, 50.0, 50.0],
            ttk_weapon_id: None,
            ttk_ammo_id: None,
            ttk_zone: TtkZone::Head,
            ttk_dist: 15.0,
            ttk_level: 15,
            ttk_bullet_res: "250".into(),
            ttk_vitality: "10".into(),
            ttk_plate_abs: "0".into(),
            ttk_plate_armor: "0".into(),
            ttk_burst: true,
            ttk_search: String::new(),
        }
    }

    pub fn ensure_loaded_for(&mut self, sec: ToolSection, wake: WakeFn) {
        match sec {
            ToolSection::Arsenal if self.arsenal.is_none() && !self.arsenal_loading && self.arsenal_error.is_none() => {
                self.load_arsenal(wake);
            }
            ToolSection::Upgrade if !self.upg_loaded && !self.upg_loading && self.upg_error.is_none() => {
                self.load_upgrade_prices(wake);
            }
            ToolSection::Modules if self.modules.is_none() && !self.modules_loading && self.modules_error.is_none() => {
                self.load_modules(wake);
            }
            _ => {}
        }
    }

    fn spawn_get<T: serde::de::DeserializeOwned + Send + 'static>(
        &self,
        path: String,
        wake: WakeFn,
        map: impl FnOnce(Result<T, String>) -> ToolsMsg + Send + 'static,
    ) {
        let tx = self.tx.clone();
        thread::spawn(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(6))
                .timeout(Duration::from_secs(15))
                .build();
            let url = format!("{AIGEX_API_BASE}/{path}");
            let res = agent
                .get(&url)
                .set("User-Agent", "TochkaProduct/0.1")
                .call()
                .map_err(|e| format!("Ошибка запроса: {e}"))
                .and_then(|r| r.into_json::<T>().map_err(|e| format!("Ошибка JSON: {e}")));
            let _ = tx.send(map(res));
            (wake)();
        });
    }

    pub fn load_arsenal(&mut self, wake: WakeFn) {
        self.arsenal_loading = true;
        self.arsenal_error = None;
        self.spawn_get("tools/arsenal".into(), wake, ToolsMsg::Arsenal);
    }
    pub fn load_upgrade_prices(&mut self, wake: WakeFn) {
        self.upg_loading = true;
        self.upg_error = None;
        self.spawn_get("tools/upgrade-prices".into(), wake, ToolsMsg::UpgradePrices);
    }
    pub fn load_modules(&mut self, wake: WakeFn) {
        self.modules_loading = true;
        self.modules_error = None;
        self.spawn_get("tools/modules".into(), wake, ToolsMsg::Modules);
    }

    pub fn poll_msgs(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                ToolsMsg::Arsenal(res) => {
                    self.arsenal_loading = false;
                    match res {
                        Ok(d) => { self.arsenal = Some(d); self.arsenal_error = None; }
                        Err(e) => self.arsenal_error = Some(e),
                    }
                }
                ToolsMsg::UpgradePrices(res) => {
                    self.upg_loading = false;
                    self.upg_loaded = true;
                    match res {
                        Ok(r) => {
                            self.upg_updated_at = r.updated_at;
                            for p in r.prices {
                                if let Some(ep) = p.energy_price.filter(|v| *v > 0.0) {
                                    self.upg_energy_price = ep;
                                }
                                if let Some(mp) = p.min_price.filter(|v| *v > 0.0) {
                                    if p.key == "catalyst" {
                                        self.upg_catalyst_price = mp;
                                    }
                                    self.upg_prices_map.insert(p.key, mp);
                                }
                            }
                            self.upg_error = None;
                        }
                        Err(e) => self.upg_error = Some(e),
                    }
                }
                ToolsMsg::Modules(res) => {
                    self.modules_loading = false;
                    match res {
                        Ok(m) => { self.modules = Some(m); self.modules_error = None; }
                        Err(e) => self.modules_error = Some(e),
                    }
                }
            }
        }
    }

    pub fn active_module_damage_mods(&self) -> TtkDamageMods {
        let mut dmg = 0.0;
        let mut dmg_d = 0.0;
        let mut head = 0.0;
        let mut limbs = 0.0;
        let mut plate_dmg = 0.0;
        let mut f5 = 0.0;
        let mut l5 = 0.0;
        let mut pmh = 0.0;
        if let Some(cat) = &self.modules {
            for (gi, g) in cat.groups.iter().take(3).enumerate() {
                if let Some(m) = g.modules.get(self.mod_slots[gi]) {
                    let q = self.mod_qualities[gi] as f64;
                    for s in &m.stats {
                        let v = module_stat_val(s, q);
                        match s.key.as_str() {
                            "damage" => dmg += v,
                            "damage_distant" => dmg_d += v,
                            "head_damage_modifier" if g.key == "concept" => head += v,
                            "limbs_damage_modifier" if g.key == "concept" => limbs += v,
                            "armor_plate_damage" if g.key == "concept" => plate_dmg += v,
                            "first5_damage_bonus" if g.key == "concept" => f5 += v,
                            "last5_damage_bonus" if g.key == "concept" => l5 += v,
                            "per_missing_hp" if g.key == "concept" => pmh += v,
                            _ => {}
                        }
                    }
                }
            }
        }
        TtkDamageMods {
            start_mult: 1.0 + dmg / 100.0,
            end_mult: 1.0 + dmg_d / 100.0,
            head_mult_bonus: head,
            limbs_mult_bonus: limbs,
            plate_damage_mult: plate_dmg,
            first5_bonus: f5,
            last5_bonus: l5,
            per_missing_hp: pmh,
        }
    }
}
