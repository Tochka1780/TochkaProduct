use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tiny_http::{Header, Response, Server, StatusCode};

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn default_amount() -> i32 {
    1
}

fn f64_to_i64(v: f64) -> i64 {
    if !v.is_finite() {
        return 0;
    }
    v.round().clamp(i64::MIN as f64, i64::MAX as f64) as i64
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

fn build_http_agent(timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
}

fn commission_breakdown(gross: i64) -> (i64, i64) {
    if gross <= 0 {
        return (0, 0);
    }
    let fee = f64_to_i64(gross as f64 * 0.05);
    (fee, gross.saturating_sub(fee))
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
struct ExboTokenResponse {
    #[serde(default)]
    access_token: String,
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
struct ExboLotsResponse {
    #[serde(default)]
    lots: Vec<ExboLot>,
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
struct ExboHistoryResponse {
    #[serde(default)]
    prices: Vec<ExboHistoryEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ExboEmissionResponse {
    #[serde(rename = "currentStart", default)]
    current_start: Option<String>,
    #[serde(rename = "previousStart", default)]
    previous_start: Option<String>,
    #[serde(rename = "previousEnd", default)]
    previous_end: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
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

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ExboClansResponse {
    #[serde(rename = "totalClans", default)]
    total_clans: Option<i64>,
    #[serde(default)]
    data: Vec<ExboClanItem>,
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
}

#[derive(Debug, Deserialize)]
struct AigexItemListResponse {
    #[serde(default)]
    items: Vec<AigexItemOut>,
    #[serde(default)]
    pages: i32,
}

#[derive(Debug, Clone, Serialize)]
struct CatalogItem {
    item_id: String,
    name: String,
    kind: String,
    category: String,
}

type ExboAttrKey = (Option<i32>, Option<i32>);
type ExboAttrStatsMap = HashMap<ExboAttrKey, (i64, i32)>;

fn normalize_exbo_attr_key(additional: Option<&ExboLotAdditional>) -> ExboAttrKey {
    let Some(a) = additional else {
        return (None, None);
    };
    let qlt = a.qlt.filter(|&v| v >= 0);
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
    let low = i128::from(raw_median) * 3 / 10;
    let high = i128::from(raw_median) * 3;
    let filtered: Vec<i64> = unit_prices
        .into_iter()
        .filter(|&p| i128::from(p) >= low && i128::from(p) <= high)
        .collect();
    let market_unit_price = if filtered.is_empty() {
        raw_median
    } else {
        let m = filtered.len();
        if m % 2 == 1 {
            filtered[m / 2]
        } else {
            let sum = i128::from(filtered[m / 2 - 1]) + i128::from(filtered[m / 2]);
            f64_to_i64(sum as f64 / 2.0)
        }
    };
    (market_unit_price, total_amount)
}

#[derive(Clone)]
struct AppConfig {
    region: String,
    exbo_token: String,
    client_id: String,
    client_secret: String,
    poll_interval_sec: u64,
    workers: usize,
    port: u16,
}

#[derive(Default, Clone, Serialize)]
struct SnapshotState {
    status: String,
    region: String,
    scanned_items: usize,
    total_items: usize,
    lots_updated_at: i64,
    emission_updated_at: i64,
    clans_updated_at: i64,
    lots: Vec<Lot>,
    emission: Option<ExboEmissionResponse>,
    clans: Option<ExboClansResponse>,
    catalog: Vec<CatalogItem>,
}

struct SharedState {
    cooldown_until: Mutex<Option<Instant>>,
    token_cache: Mutex<Option<(String, Instant)>>,
    snapshot: RwLock<SnapshotState>,
}

impl SharedState {
    fn new(region: String) -> Self {
        Self {
            cooldown_until: Mutex::new(None),
            token_cache: Mutex::new(None),
            snapshot: RwLock::new(SnapshotState {
                status: "Starting up...".into(),
                region,
                ..Default::default()
            }),
        }
    }

    fn set_cooldown(&self, dur: Duration) {
        let target = Instant::now() + dur;
        if let Ok(mut g) = self.cooldown_until.lock() {
            if g.map(|cur| target > cur).unwrap_or(true) {
                *g = Some(target);
            }
        }
    }

    fn wait_cooldown(&self) {
        loop {
            let wait = self.cooldown_until.lock().ok().and_then(|g| {
                g.and_then(|until| {
                    let now = Instant::now();
                    (until > now).then(|| until.duration_since(now).min(Duration::from_secs(3)))
                })
            });
            match wait {
                Some(d) => thread::sleep(d),
                None => break,
            }
        }
    }

    fn get_token(&self, agent: &ureq::Agent, cfg: &AppConfig) -> Result<String, String> {
        if !cfg.exbo_token.trim().is_empty() {
            return Ok(cfg.exbo_token.trim().to_string());
        }
        if let Ok(g) = self.token_cache.lock() {
            if let Some((tok, ts)) = g.as_ref() {
                if ts.elapsed() < Duration::from_secs(1800) {
                    return Ok(tok.clone());
                }
            }
        }
        if cfg.client_id.trim().is_empty() || cfg.client_secret.trim().is_empty() {
            return Err("Set EXBO_TOKEN or EXBO_CLIENT_ID + EXBO_CLIENT_SECRET".into());
        }
        let resp: ExboTokenResponse = agent
            .post("https://exbo.net/oauth/token")
            .set("User-Agent", "TochkaProduct-Server/0.1")
            .send_form(&[
                ("client_id", cfg.client_id.trim()),
                ("client_secret", cfg.client_secret.trim()),
                ("grant_type", "client_credentials"),
            ])
            .map_err(|e| format!("OAuth error: {e}"))?
            .into_json()
            .map_err(|e| format!("OAuth JSON error: {e}"))?;
        if resp.access_token.trim().is_empty() {
            return Err("Empty OAuth access_token".into());
        }
        if let Ok(mut g) = self.token_cache.lock() {
            *g = Some((resp.access_token.clone(), Instant::now()));
        }
        Ok(resp.access_token)
    }
}

fn exbo_get_json_retry<T: serde::de::DeserializeOwned>(
    state: &SharedState,
    agent: &ureq::Agent,
    url: &str,
    token: &str,
    err_prefix: &str,
) -> Result<T, String> {
    let mut last_err = String::new();
    for attempt in 1..=5 {
        state.wait_cooldown();
        match agent
            .get(url)
            .set("Authorization", &format!("Bearer {token}"))
            .set("User-Agent", "TochkaProduct-Server/0.1")
            .call()
        {
            Ok(resp) => {
                return resp
                    .into_json::<T>()
                    .map_err(|e| format!("{err_prefix}: JSON: {e}"));
            }
            Err(ureq::Error::Status(code, resp)) => {
                let retry_after = resp
                    .header("retry-after")
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .map(|s| s.clamp(1, 15));
                let body = resp.into_string().unwrap_or_default();
                let short: String = body.chars().take(120).collect();
                if (code == 429 || code >= 500) && attempt < 5 {
                    let wait = retry_after.unwrap_or(if code == 429 {
                        (attempt as u64) * 2
                    } else {
                        1
                    });
                    if code == 429 {
                        state.set_cooldown(Duration::from_secs(wait));
                    }
                    thread::sleep(Duration::from_secs(wait));
                    last_err = format!("{err_prefix}: HTTP {code} {short}");
                    continue;
                }
                return Err(format!("{err_prefix}: HTTP {code} {short}"));
            }
            Err(e) => {
                last_err = format!("{err_prefix}: {e}");
                if attempt < 3 {
                    thread::sleep(Duration::from_millis(800 * attempt as u64));
                } else {
                    break;
                }
            }
        }
    }
    Err(last_err)
}

fn fetch_catalog(agent: &ureq::Agent, token: Option<&str>) -> Result<Vec<CatalogItem>, String> {
    let mut out = Vec::new();
    let mut page = 1i32;
    let mut total_pages: Option<i32> = None;
    let mut failures = 0usize;

    loop {
        let url = format!("https://aigex.ru/api/v1/items/?page={page}&page_size=100");
        let mut parsed: Option<AigexItemListResponse> = None;
        for attempt in 1..=3 {
            let mut req = agent.get(&url).set("User-Agent", "TochkaProduct-Server/0.1");
            if let Some(t) = token.filter(|s| !s.is_empty()) {
                req = req.set("Authorization", &format!("Bearer {t}"));
            }
            match req.call() {
                Ok(r) => match r.into_json::<AigexItemListResponse>() {
                    Ok(p) => {
                        parsed = Some(p);
                        break;
                    }
                    Err(e) => {
                        if attempt == 3 {
                            return Err(format!("Catalog JSON p{page}: {e}"));
                        }
                        thread::sleep(Duration::from_secs(1));
                    }
                },
                Err(_) => {
                    if attempt == 3 {
                        break;
                    }
                    thread::sleep(Duration::from_secs(1));
                }
            }
        }
        let Some(resp) = parsed else {
            failures += 1;
            if failures >= 3 || page >= total_pages.unwrap_or(1) {
                break;
            }
            page += 1;
            continue;
        };
        failures = 0;
        if resp.pages > 0 {
            total_pages = Some(resp.pages);
        }
        if resp.items.is_empty() {
            break;
        }
        for it in resp.items {
            if !it.item_id.trim().is_empty() {
                out.push(CatalogItem {
                    item_id: it.item_id,
                    name: it.name_ru,
                    kind: it.kind,
                    category: it.category,
                });
            }
        }
        if page >= total_pages.unwrap_or(page) {
            break;
        }
        page += 1;
    }
    if out.is_empty() {
        return Err("Catalog is empty".into());
    }
    Ok(out)
}

fn fetch_history_stats(
    state: &SharedState,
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
    let resp: ExboHistoryResponse =
        exbo_get_json_retry(state, agent, &url, token, "History error")?;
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
    Ok(grouped
        .into_iter()
        .map(|(k, (prices, amt))| (k, compute_trimmed_stats(prices, amt)))
        .collect())
}

fn fetch_item_lots(
    state: &SharedState,
    agent: &ureq::Agent,
    region: &str,
    item: &CatalogItem,
    token: &str,
    history_cache: &Mutex<HashMap<String, (ExboAttrStatsMap, Instant)>>,
) -> Result<Vec<Lot>, String> {
    let url = format!(
        "https://eapi.stalcraft.net/{}/auction/{}/lots?limit=50&sort=time_created&order=desc&additional=true",
        url_encode_component(region),
        url_encode_component(&item.item_id),
    );
    let resp: ExboLotsResponse = exbo_get_json_retry(state, agent, &url, token, "Lots error")?;
    let valid_lots: Vec<ExboLot> = resp
        .lots
        .into_iter()
        .filter(|r| r.buyout_price > 0 && r.amount > 0)
        .collect();
    if valid_lots.is_empty() {
        return Ok(Vec::new());
    }

    let cache_key = format!("{region}:{}", item.item_id);
    let now = Instant::now();
    let cached = history_cache
        .lock()
        .ok()
        .and_then(|g| g.get(&cache_key).cloned())
        .filter(|(_, ts)| now.duration_since(*ts) < Duration::from_secs(600));

    let stats_by_attr = if let Some((map, _)) = cached {
        map
    } else {
        let map = fetch_history_stats(state, agent, region, &item.item_id, token)?;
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
        let Some(&(market_unit_sell, liquidity)) = stats_by_attr.get(&attr_key) else {
            continue;
        };
        if market_unit_sell <= 0 {
            continue;
        }
        let quality = raw.additional.as_ref().and_then(|a| a.qlt).filter(|&q| q >= 0);
        let upgrade_level = raw.additional.as_ref().and_then(|a| a.ptn);
        let gross_sell = market_unit_sell.saturating_mul(i64::from(raw.amount));
        if attr_key.0.is_none() && raw.buyout_price.saturating_mul(3) < gross_sell {
            continue;
        }
        let (_, net_sell_total) = commission_breakdown(gross_sell);
        let profit = net_sell_total.saturating_sub(raw.buyout_price);
        let unit_price = raw.buyout_price as f64 / f64::from(raw.amount);
        let profit_pct = (raw.buyout_price > 0)
            .then(|| (profit as f64 / raw.buyout_price as f64) * 100.0);
        let updated_iso = (!raw.start_time.trim().is_empty()).then_some(raw.start_time.clone());
        let q_label = quality.map(|q| quality_label(Some(q)));
        out.push(Lot {
            item_id: item.item_id.clone(),
            item_name: item.name.clone(),
            category: item.category.clone(),
            kind: item.kind.clone(),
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
            quality_label: q_label,
            upgrade_level,
            amount: raw.amount,
            fingerprint: format!(
                "{}:{}:{}:{}:{}:{}",
                item.item_id,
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

fn fetch_clans_all(
    state: &SharedState,
    agent: &ureq::Agent,
    region: &str,
    token: &str,
) -> Result<ExboClansResponse, String> {
    let region_enc = url_encode_component(region);
    let page_limit = 100usize;
    let first_url = format!("https://eapi.stalcraft.net/{region_enc}/clans?limit={page_limit}&offset=0");
    let first_page: ExboClansResponse =
        exbo_get_json_retry(state, agent, &first_url, token, "Clans offset 0")?;
    let total = first_page
        .total_clans
        .unwrap_or(first_page.data.len() as i64)
        .max(0) as usize;
    let mut all = first_page.data;
    let mut off = all.len();
    while off < total {
        let url = format!(
            "https://eapi.stalcraft.net/{region_enc}/clans?limit={page_limit}&offset={off}"
        );
        let page: ExboClansResponse =
            exbo_get_json_retry(state, agent, &url, token, "Clans page")?;
        if page.data.is_empty() {
            break;
        }
        off += page.data.len();
        all.extend(page.data);
    }
    Ok(ExboClansResponse {
        total_clans: Some(total as i64),
        data: all,
    })
}

fn spawn_emission_loop(state: Arc<SharedState>, cfg: AppConfig) {
    thread::spawn(move || {
        let agent = build_http_agent(25);
        loop {
            match state.get_token(&agent, &cfg) {
                Ok(token) => {
                    let url = format!(
                        "https://eapi.stalcraft.net/{}/emission",
                        url_encode_component(&cfg.region)
                    );
                    match exbo_get_json_retry::<ExboEmissionResponse>(
                        &state, &agent, &url, &token, "Emission",
                    ) {
                        Ok(em) => {
                            if let Ok(mut s) = state.snapshot.write() {
                                s.emission = Some(em);
                                s.emission_updated_at = now_unix_secs();
                            }
                        }
                        Err(e) => eprintln!("[emission] {e}"),
                    }
                }
                Err(e) => eprintln!("[emission token] {e}"),
            }
            thread::sleep(Duration::from_secs(60));
        }
    });
}

fn spawn_clans_loop(state: Arc<SharedState>, cfg: AppConfig) {
    thread::spawn(move || {
        let agent = build_http_agent(30);
        loop {
            match state.get_token(&agent, &cfg) {
                Ok(token) => match fetch_clans_all(&state, &agent, &cfg.region, &token) {
                    Ok(clans) => {
                        let count = clans.data.len();
                        if let Ok(mut s) = state.snapshot.write() {
                            s.clans = Some(clans);
                            s.clans_updated_at = now_unix_secs();
                        }
                        eprintln!("[clans] updated: {count}");
                    }
                    Err(e) => eprintln!("[clans] {e}"),
                },
                Err(e) => eprintln!("[clans token] {e}"),
            }
            thread::sleep(Duration::from_secs(600));
        }
    });
}

fn merge_sorted_lots(lots: impl IntoIterator<Item = Lot>) -> Vec<Lot> {
    let mut raw: Vec<Lot> = lots.into_iter().collect();
    raw.sort_by(|a, b| b.profit.cmp(&a.profit));
    let mut dedup: HashMap<String, Lot> = HashMap::new();
    for lot in raw {
        dedup.entry(lot.fingerprint.clone()).or_insert(lot);
    }
    let mut merged: Vec<Lot> = dedup.into_values().collect();
    merged.sort_by(|a, b| b.profit.cmp(&a.profit));
    merged
}

fn spawn_auction_loop(state: Arc<SharedState>, cfg: AppConfig) {
    thread::spawn(move || {
        let agent = build_http_agent(25);
        let history_cache =
            Arc::new(Mutex::new(HashMap::<String, (ExboAttrStatsMap, Instant)>::new()));
        let empty_cache = Arc::new(Mutex::new(HashMap::<String, Instant>::new()));
        let mut catalog: Vec<CatalogItem> = Vec::new();
        let mut catalog_at: Option<Instant> = None;
        let mut first_cycle = true;

        loop {
            let need_catalog = catalog.is_empty()
                || catalog_at
                    .map(|t| t.elapsed() > Duration::from_secs(6 * 3600))
                    .unwrap_or(true);
            if need_catalog {
                let tok = state.get_token(&agent, &cfg).ok();
                match fetch_catalog(&agent, tok.as_deref()) {
                    Ok(items) => {
                        eprintln!("[catalog] loaded: {}", items.len());
                        catalog = items.clone();
                        catalog_at = Some(Instant::now());
                        if let Ok(mut s) = state.snapshot.write() {
                            s.total_items = items.len();
                            s.catalog = items;
                            s.status = format!("Scanning {} items...", s.total_items);
                        }
                    }
                    Err(e) => {
                        eprintln!("[catalog] {e}");
                        if let Ok(mut s) = state.snapshot.write() {
                            s.status = format!("Catalog error: {e}");
                        }
                        thread::sleep(Duration::from_secs(15));
                        continue;
                    }
                }
            }

            let token = match state.get_token(&agent, &cfg) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("[auction token] {e}");
                    if let Ok(mut s) = state.snapshot.write() {
                        s.status = e;
                    }
                    thread::sleep(Duration::from_secs(15));
                    continue;
                }
            };

            let now = Instant::now();
            let targets: Vec<CatalogItem> = {
                let ec = empty_cache.lock().ok();
                catalog
                    .iter()
                    .filter(|it| {
                        let key = format!("{}:{}", cfg.region, it.item_id);
                        ec.as_ref()
                            .and_then(|g| g.get(&key))
                            .map(|ts| now.duration_since(*ts) >= Duration::from_secs(180))
                            .unwrap_or(true)
                    })
                    .cloned()
                    .collect()
            };

            let targets_total = targets.len();
            let queue = Arc::new(Mutex::new(targets));
            let found = Arc::new(Mutex::new(Vec::<Lot>::new()));
            let done = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let workers = cfg.workers.clamp(1, 24).min(targets_total.max(1));
            let publish_incremental = first_cycle;

            thread::scope(|s| {
                for _ in 0..workers {
                    let st = Arc::clone(&state);
                    let q = Arc::clone(&queue);
                    let f = Arc::clone(&found);
                    let d = Arc::clone(&done);
                    let hc = Arc::clone(&history_cache);
                    let ec = Arc::clone(&empty_cache);
                    let tok = token.clone();
                    let reg = cfg.region.clone();
                    s.spawn(move || {
                        let w_agent = build_http_agent(20);
                        loop {
                            let item = match q.lock() {
                                Ok(mut g) => g.pop(),
                                Err(_) => None,
                            };
                            let Some(item) = item else { break };
                            let empty_key = format!("{reg}:{}", item.item_id);
                            match fetch_item_lots(&st, &w_agent, &reg, &item, &tok, &hc) {
                                Ok(lots) => {
                                    if lots.is_empty() {
                                        if let Ok(mut g) = ec.lock() {
                                            g.insert(empty_key, Instant::now());
                                        }
                                    } else {
                                        if let Ok(mut g) = ec.lock() {
                                            g.remove(&empty_key);
                                        }
                                        if let Ok(mut g) = f.lock() {
                                            g.extend(lots);
                                        }
                                    }
                                }
                                Err(e) => {
                                    if !e.contains("429") {
                                        eprintln!("[item {}] {e}", item.item_id);
                                    }
                                }
                            }
                            let c = d.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                            if c % 50 == 0 || c == targets_total {
                                let partial = if publish_incremental {
                                    f.lock()
                                        .ok()
                                        .filter(|g| !g.is_empty())
                                        .map(|g| merge_sorted_lots(g.iter().cloned()))
                                } else {
                                    None
                                };
                                if let Ok(mut snap) = st.snapshot.write() {
                                    snap.scanned_items = c;
                                    if let Some(merged) = partial {
                                        let count = merged.len();
                                        snap.lots = merged;
                                        snap.lots_updated_at = now_unix_secs();
                                        snap.status = format!(
                                            "Scanning {c}/{targets_total} · {count} lots"
                                        );
                                    } else {
                                        snap.status = format!("Scanning {c}/{targets_total}");
                                    }
                                }
                            }
                        }
                    });
                }
            });

            if let Ok(mut lots) = found.lock() {
                let merged = merge_sorted_lots(lots.drain(..));
                drop(lots);
                let count = merged.len();
                if let Ok(mut snap) = state.snapshot.write() {
                    snap.lots = merged;
                    snap.lots_updated_at = now_unix_secs();
                    snap.scanned_items = targets_total;
                    snap.status = format!("LIVE · {count} lots");
                }
                first_cycle = false;
                eprintln!("[auction] cycle done: {targets_total} scanned, {count} lots");
            }
            thread::sleep(Duration::from_secs(cfg.poll_interval_sec.max(10)));
        }
    });
}

fn json_response(status: u16, body: String) -> Response<std::io::Cursor<Vec<u8>>> {
    let ct = Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..])
        .unwrap();
    let cors = Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap();
    Response::from_string(body)
        .with_status_code(StatusCode(status))
        .with_header(ct)
        .with_header(cors)
}

fn main() {
    let cfg = AppConfig {
        region: env::var("REGION")
            .unwrap_or_else(|_| "ru".into())
            .trim()
            .to_ascii_lowercase(),
        exbo_token: env::var("EXBO_TOKEN").unwrap_or_default(),
        client_id: env::var("EXBO_CLIENT_ID").unwrap_or_default(),
        client_secret: env::var("EXBO_CLIENT_SECRET").unwrap_or_default(),
        poll_interval_sec: env::var("POLL_INTERVAL_SEC")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(20),
        workers: env::var("SCAN_WORKERS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(12),
        port: env::var("PORT")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(8080),
    };

    let state = Arc::new(SharedState::new(cfg.region.clone()));
    spawn_emission_loop(Arc::clone(&state), cfg.clone());
    spawn_clans_loop(Arc::clone(&state), cfg.clone());
    spawn_auction_loop(Arc::clone(&state), cfg.clone());

    let addr = format!("0.0.0.0:{}", cfg.port);
    let server = Server::http(&addr).expect("Failed to bind HTTP server");
    eprintln!("[server] listening on http://{addr} (region={})", cfg.region);

    for req in server.incoming_requests() {
        let path = req.url().split('?').next().unwrap_or("/");
        let resp = match path {
            "/" | "/health" => {
                let snap = state.snapshot.read().unwrap();
                json_response(
                    200,
                    serde_json::json!({
                        "ok": true,
                        "status": snap.status,
                        "region": snap.region,
                        "lots": snap.lots.len(),
                        "scanned_items": snap.scanned_items,
                        "total_items": snap.total_items,
                        "has_emission": snap.emission.is_some(),
                        "clans_count": snap.clans.as_ref().map(|c| c.data.len()).unwrap_or(0),
                        "lots_updated_at": snap.lots_updated_at,
                        "emission_updated_at": snap.emission_updated_at,
                        "clans_updated_at": snap.clans_updated_at,
                    })
                    .to_string(),
                )
            }
            "/api/lots" => {
                let snap = state.snapshot.read().unwrap();
                let body = serde_json::to_string(&snap.lots).unwrap_or_else(|_| "[]".into());
                json_response(200, body)
            }
            "/api/emission" => {
                let snap = state.snapshot.read().unwrap();
                match &snap.emission {
                    Some(em) => json_response(
                        200,
                        serde_json::to_string(em).unwrap_or_else(|_| "{}".into()),
                    ),
                    None => json_response(503, r#"{"error":"emission not ready"}"#.into()),
                }
            }
            "/api/clans" => {
                let snap = state.snapshot.read().unwrap();
                match &snap.clans {
                    Some(cl) => json_response(
                        200,
                        serde_json::to_string(cl).unwrap_or_else(|_| "{}".into()),
                    ),
                    None => json_response(503, r#"{"error":"clans not ready"}"#.into()),
                }
            }
            "/api/snapshot" => {
                let snap = state.snapshot.read().unwrap();
                let body = serde_json::to_string(&*snap).unwrap_or_else(|_| "{}".into());
                json_response(200, body)
            }
            _ => json_response(404, r#"{"error":"not found"}"#.into()),
        };
        let _ = req.respond(resp);
    }
}
