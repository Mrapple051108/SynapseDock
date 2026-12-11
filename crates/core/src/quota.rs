use crate::config::{AppConfig, DiscoveryRoots, write_atomic};
use crate::error::Result;
use crate::platform::{PlatformId, discover_platform};
use chrono::{DateTime, Duration, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration as StdDuration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodexQuotaDetail {
    pub plan_type: Option<String>,
    pub primary_used_pct: Option<f64>,
    pub primary_window_mins: Option<u64>,
    pub primary_resets_at: Option<String>,
    pub secondary_used_pct: Option<f64>,
    pub secondary_window_mins: Option<u64>,
    pub secondary_resets_at: Option<String>,
    pub ordinary_usage_allowed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DshQuotaDetail {
    pub currency: String,
    pub balance: f64,
    pub today_usage: f64,
    pub total_spend_30d: f64,
    pub total_spend_all: f64,
    pub total_tokens: u64,
    pub date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaBucket {
    pub label: String,
    pub used_pct: Option<f64>,
    pub remaining_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AntigravityQuotaDetail {
    pub mode: String,
    pub raw_note: Option<String>,
    pub sessions_7d: usize,
    pub sessions_30d: usize,
    pub buckets: Vec<QuotaBucket>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformQuotaSummary {
    pub platform: String,
    pub available: bool,
    pub badge_text: String,
    pub sub_text: String,
    pub usage_percent: Option<f64>,
    pub status_level: String,
    pub updated_at: String,
    pub error_or_note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codex: Option<CodexQuotaDetail>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dsh: Option<DshQuotaDetail>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub antigravity: Option<AntigravityQuotaDetail>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyMetricPoint {
    pub date: String,
    pub value: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secondary_value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<f64>,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelBreakdownItem {
    pub model: String,
    pub cost: f64,
    pub tokens: u64,
    pub count: u64,
    pub share_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaSnapshotRecord {
    pub ts: String,
    pub platform: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secondary_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub today_usage: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaAnalyticsPayload {
    pub summaries: Vec<PlatformQuotaSummary>,
    pub dsh_daily_spend: Vec<DailyMetricPoint>,
    pub dsh_daily_balance: Vec<DailyMetricPoint>,
    pub dsh_models: Vec<ModelBreakdownItem>,
    pub codex_snapshots: Vec<QuotaSnapshotRecord>,
    pub codex_daily_sessions: Vec<DailyMetricPoint>,
    pub antigravity_daily_sessions: Vec<DailyMetricPoint>,
    pub recent_records: Vec<QuotaSnapshotRecord>,
}

pub fn quota_history_file(roots: &DiscoveryRoots) -> std::path::PathBuf {
    roots.data_dir.join("quota_history.json")
}

pub fn load_quota_history(roots: &DiscoveryRoots) -> Vec<QuotaSnapshotRecord> {
    let path = quota_history_file(roots);
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<QuotaSnapshotRecord>>(&text).unwrap_or_default()
}

pub fn save_quota_snapshots(
    roots: &DiscoveryRoots,
    new_records: &[QuotaSnapshotRecord],
) -> Result<Vec<QuotaSnapshotRecord>> {
    let mut history = load_quota_history(roots);
    let now = Local::now();

    for rec in new_records {
        let should_skip = history
            .iter()
            .rev()
            .find(|prev| prev.platform == rec.platform)
            .is_some_and(|prev| {
                let same_vals = prev.primary_pct == rec.primary_pct
                    && prev.secondary_pct == rec.secondary_pct
                    && prev.balance == rec.balance
                    && prev.today_usage == rec.today_usage;
                if !same_vals {
                    return false;
                }
                if let Ok(prev_ts) = DateTime::parse_from_rfc3339(&prev.ts) {
                    now.signed_duration_since(prev_ts.with_timezone(&Local))
                        < Duration::minutes(10)
                } else {
                    false
                }
            });

        if !should_skip {
            history.push(rec.clone());
        }
    }

    if history.len() > 2000 {
        let excess = history.len() - 2000;
        history.drain(0..excess);
    }

    fs::create_dir_all(&roots.data_dir)?;
    let json = serde_json::to_string_pretty(&history)?;
    write_atomic(&quota_history_file(roots), json.as_bytes())?;
    Ok(history)
}

pub fn collect_quota_analytics(
    roots: &DiscoveryRoots,
    config: &AppConfig,
    live_refresh: bool,
) -> Result<QuotaAnalyticsPayload> {
    let existing_history = load_quota_history(roots);
    let now_str = Local::now().to_rfc3339();

    // 1. dsh (always fast local file read)
    let dsh_parsed = parse_dsh_usage(&roots.home_dir.join(".dsh").join(".dshw-usage.json"));
    let dsh_summary = build_dsh_summary(&dsh_parsed, &now_str);

    // 2. Codex (live app-server if live_refresh, else cached snapshot + local session activity)
    let codex_info = discover_platform(PlatformId::Codex, roots, config);
    let codex_daily_sessions = scan_codex_daily_sessions(&roots.home_dir.join(".codex").join("sessions"));
    let codex_detail = if live_refresh {
        codex_info
            .cli_path
            .as_deref()
            .map(|bin| query_codex_live_quota(Path::new(bin)))
    } else {
        None
    };
    let codex_summary = build_codex_summary(
        codex_detail,
        &existing_history,
        &codex_daily_sessions,
        &now_str,
    );

    // 3. Antigravity (live agy usage --json if live_refresh + brain session activity)
    let agy_info = discover_platform(PlatformId::Antigravity, roots, config);
    let antigravity_daily_sessions =
        scan_antigravity_daily_sessions(&roots.home_dir.join(".gemini").join("antigravity").join("brain"));
    let agy_probe = if live_refresh {
        agy_info
            .cli_path
            .as_deref()
            .map(|bin| query_antigravity_live_quota(Path::new(bin)))
    } else {
        None
    };
    let agy_summary = build_antigravity_summary(agy_probe, &antigravity_daily_sessions, &now_str);

    // Save snapshots when we have fresh values
    let mut to_save = Vec::new();
    if let Some(ref d) = dsh_summary.dsh {
        to_save.push(QuotaSnapshotRecord {
            ts: now_str.clone(),
            platform: "dsh".to_string(),
            primary_pct: None,
            secondary_pct: None,
            balance: Some(d.balance),
            today_usage: Some(d.today_usage),
        });
    }
    if live_refresh {
        if let Some(ref c) = codex_summary.codex {
            to_save.push(QuotaSnapshotRecord {
                ts: now_str.clone(),
                platform: "codex".to_string(),
                primary_pct: c.primary_used_pct,
                secondary_pct: c.secondary_used_pct,
                balance: None,
                today_usage: None,
            });
        }
    }

    let history = if !to_save.is_empty() {
        save_quota_snapshots(roots, &to_save)?
    } else {
        existing_history
    };

    let codex_snapshots: Vec<QuotaSnapshotRecord> = history
        .iter()
        .filter(|r| r.platform == "codex")
        .cloned()
        .collect();
    let recent_records: Vec<QuotaSnapshotRecord> = history.iter().rev().take(80).cloned().collect();

    Ok(QuotaAnalyticsPayload {
        summaries: vec![agy_summary, codex_summary, dsh_summary],
        dsh_daily_spend: dsh_parsed.daily_spend,
        dsh_daily_balance: dsh_parsed.daily_balance,
        dsh_models: dsh_parsed.models,
        codex_snapshots,
        codex_daily_sessions,
        antigravity_daily_sessions,
        recent_records,
    })
}

#[derive(Default)]
pub struct ParsedDshUsage {
    pub found: bool,
    pub date: String,
    pub currency: String,
    pub balance: f64,
    pub today_usage: f64,
    pub total_spend_30d: f64,
    pub total_spend_all: f64,
    pub total_tokens: u64,
    pub daily_spend: Vec<DailyMetricPoint>,
    pub daily_balance: Vec<DailyMetricPoint>,
    pub models: Vec<ModelBreakdownItem>,
}

pub fn parse_dsh_usage(path: &Path) -> ParsedDshUsage {
    let Ok(raw) = fs::read_to_string(path) else {
        return ParsedDshUsage::default();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return ParsedDshUsage::default();
    };

    let date = val
        .get("date")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut balance = val
        .get("lastBalance")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let today_usage = val
        .get("todayUsage")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);

    // Daily spend from history map
    let mut spend_map: BTreeMap<String, f64> = BTreeMap::new();
    if let Some(hist) = val.get("history").and_then(|v| v.as_object()) {
        for (d, v) in hist {
            if let Some(num) = v.as_f64() {
                spend_map.insert(d.clone(), round2(num));
            }
        }
    }

    // Accounting ledger for balance curve & currency
    let mut currency = "CNY".to_string();
    let mut daily_balance = Vec::new();
    if let Some(acct) = val.get("accounting") {
        let active_book_id = acct.get("active").and_then(|v| v.as_str());
        if let Some(books) = acct.get("books").and_then(|v| v.as_object()) {
            let book = active_book_id
                .and_then(|id| books.get(id))
                .or_else(|| books.values().next());
            if let Some(b) = book {
                if let Some(cur) = b.get("currency").and_then(|v| v.as_str()) {
                    currency = cur.to_string();
                }
                if let Some(days) = b.get("days").and_then(|v| v.as_object()) {
                    let mut day_items: Vec<(&String, &Value)> = days.iter().collect();
                    day_items.sort_by(|a, b| a.0.cmp(b.0));
                    for (day_str, dv) in day_items {
                        let last_units = dv.get("lastUnits").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let credit_units = dv.get("creditUnits").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let debit_units = dv.get("debitUnits").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let closing = round2(last_units / 100_000_000.0);
                        let credit = round2(credit_units / 100_000_000.0);
                        let debit = round2(debit_units / 100_000_000.0);
                        spend_map.entry(day_str.clone()).or_insert(debit);
                        daily_balance.push(DailyMetricPoint {
                            date: day_str.clone(),
                            value: closing,
                            secondary_value: (credit > 0.0).then_some(credit),
                            extra: Some(debit),
                            label: format!("余额 ¥{closing:.2}"),
                        });
                    }
                    if balance == 0.0 {
                        if let Some(last) = daily_balance.last() {
                            balance = last.value;
                        }
                    }
                }
            }
        }
    }

    let daily_spend: Vec<DailyMetricPoint> = spend_map
        .iter()
        .map(|(d, v)| DailyMetricPoint {
            date: d.clone(),
            value: *v,
            secondary_value: None,
            extra: None,
            label: format!("消费 ¥{v:.2}"),
        })
        .collect();

    let total_spend_all: f64 = round2(daily_spend.iter().map(|p| p.value).sum());
    let total_spend_30d: f64 = round2(
        daily_spend
            .iter()
            .rev()
            .take(30)
            .map(|p| p.value)
            .sum(),
    );

    // Events breakdown by model
    let mut model_acc: HashMap<String, (f64, u64, u64)> = HashMap::new();
    let mut total_tokens = 0u64;
    if let Some(events) = val.get("events").and_then(|v| v.as_array()) {
        for ev in events {
            let model = ev
                .get("model")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            let cost = ev.get("cost").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let tokens = ev.get("tokens").and_then(|v| v.as_u64()).unwrap_or(0);
            total_tokens = total_tokens.saturating_add(tokens);
            let entry = model_acc.entry(model).or_insert((0.0, 0, 0));
            entry.0 += cost;
            entry.1 = entry.1.saturating_add(tokens);
            entry.2 += 1;
        }
    }

    let total_event_cost: f64 = model_acc.values().map(|v| v.0).sum();
    let mut models: Vec<ModelBreakdownItem> = model_acc
        .into_iter()
        .map(|(model, (cost, tokens, count))| ModelBreakdownItem {
            model,
            cost: round2(cost),
            tokens,
            count,
            share_pct: if total_event_cost > 0.0 {
                round2(cost / total_event_cost * 100.0)
            } else {
                0.0
            },
        })
        .collect();
    models.sort_by(|a, b| {
        b.cost
            .partial_cmp(&a.cost)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    ParsedDshUsage {
        found: true,
        date,
        currency,
        balance: round2(balance),
        today_usage: round2(today_usage),
        total_spend_30d,
        total_spend_all,
        total_tokens,
        daily_spend,
        daily_balance,
        models,
    }
}

fn build_dsh_summary(parsed: &ParsedDshUsage, now_str: &str) -> PlatformQuotaSummary {
    if !parsed.found {
        return PlatformQuotaSummary {
            platform: "dsh".to_string(),
            available: false,
            badge_text: "无本地账单".to_string(),
            sub_text: "未读取到 .dshw-usage.json".to_string(),
            usage_percent: None,
            status_level: "muted".to_string(),
            updated_at: now_str.to_string(),
            error_or_note: Some("未找到 ~/.dsh/.dshw-usage.json".to_string()),
            codex: None,
            dsh: None,
            antigravity: None,
        };
    }

    let symbol = if parsed.currency == "USD" { "$" } else { "¥" };
    let status_level = if parsed.balance <= 5.0 {
        "danger"
    } else if parsed.balance <= 15.0 {
        "warning"
    } else {
        "ok"
    };

    PlatformQuotaSummary {
        platform: "dsh".to_string(),
        available: true,
        badge_text: format!("{symbol}{:.2}", parsed.balance),
        sub_text: format!("今日 {symbol}{:.2}", parsed.today_usage),
        usage_percent: None,
        status_level: status_level.to_string(),
        updated_at: now_str.to_string(),
        error_or_note: None,
        codex: None,
        dsh: Some(DshQuotaDetail {
            currency: parsed.currency.clone(),
            balance: parsed.balance,
            today_usage: parsed.today_usage,
            total_spend_30d: parsed.total_spend_30d,
            total_spend_all: parsed.total_spend_all,
            total_tokens: parsed.total_tokens,
            date: parsed.date.clone(),
        }),
        antigravity: None,
    }
}

fn query_codex_live_quota(codex_bin: &Path) -> std::result::Result<CodexQuotaDetail, String> {
    let mut cmd = Command::new(codex_bin);
    cmd.args(["app-server", "-c", "mcp_servers.node_repl.enabled=false"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动 Codex app-server 失败: {e}"))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "无法打开 Codex stdin".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法打开 Codex stdout".to_string())?;

    let (tx, rx) = mpsc::channel::<Option<String>>();
    thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            match line {
                Ok(l) => {
                    if tx.send(Some(l)).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = tx.send(None);
    });

    let init_msgs = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"agent-manage","version":"0.1.0"}}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"account/rateLimits/read","params":{}}"#,
        "\n"
    );

    if let Err(e) = stdin.write_all(init_msgs.as_bytes()).and_then(|_| stdin.flush()) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("写入 Codex JSON-RPC 请求失败: {e}"));
    }

    let deadline = Instant::now() + StdDuration::from_secs(10);
    let mut rate_result: Option<Value> = None;

    while Instant::now() < deadline {
        let rem = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(rem) {
            Ok(Some(line)) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Ok(obj) = serde_json::from_str::<Value>(trimmed) {
                    if obj.get("id").and_then(|v| v.as_i64()) == Some(2) {
                        if let Some(err) = obj.get("error") {
                            let _ = child.kill();
                            let _ = child.wait();
                            return Err(format!("Codex 配额查询报错: {err}"));
                        }
                        rate_result = obj.get("result").cloned();
                        break;
                    }
                }
            }
            Ok(None) | Err(_) => break,
        }
    }

    let _ = child.kill();
    let _ = child.wait();

    let result = rate_result.ok_or_else(|| "Codex app-server 查询超时或未返回数据".to_string())?;
    let rl = result.get("rateLimits").cloned().unwrap_or(Value::Null);
    let primary = rl.get("primary").cloned().unwrap_or(Value::Null);
    let secondary = rl.get("secondary").cloned().unwrap_or(Value::Null);

    Ok(CodexQuotaDetail {
        plan_type: rl
            .get("planType")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        primary_used_pct: primary.get("usedPercent").and_then(|v| v.as_f64()),
        primary_window_mins: primary.get("windowDurationMins").and_then(|v| v.as_u64()),
        primary_resets_at: format_unix_ts(primary.get("resetsAt").and_then(|v| v.as_i64())),
        secondary_used_pct: secondary.get("usedPercent").and_then(|v| v.as_f64()),
        secondary_window_mins: secondary.get("windowDurationMins").and_then(|v| v.as_u64()),
        secondary_resets_at: format_unix_ts(secondary.get("resetsAt").and_then(|v| v.as_i64())),
        ordinary_usage_allowed: result
            .get("ordinaryUsageAllowed")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
    })
}

fn build_codex_summary(
    live: Option<std::result::Result<CodexQuotaDetail, String>>,
    history: &[QuotaSnapshotRecord],
    daily_sessions: &[DailyMetricPoint],
    now_str: &str,
) -> PlatformQuotaSummary {
    let sessions_7d: usize = daily_sessions
        .iter()
        .rev()
        .take(7)
        .map(|p| p.value as usize)
        .sum();

    match live {
        Some(Ok(detail)) => {
            let p5 = detail.primary_used_pct.unwrap_or(0.0);
            let p7 = detail.secondary_used_pct.unwrap_or(0.0);
            let max_pct = p5.max(p7);
            let status_level = if !detail.ordinary_usage_allowed || max_pct >= 90.0 {
                "danger"
            } else if max_pct >= 70.0 {
                "warning"
            } else {
                "ok"
            };
            let rem_7d = (100.0 - p7).max(0.0);

            PlatformQuotaSummary {
                platform: "codex".to_string(),
                available: true,
                badge_text: format!("5h {p5:.0}% · 7d {p7:.0}%"),
                sub_text: format!("7天余量 {rem_7d:.0}% · 近7天 {sessions_7d} 会话"),
                usage_percent: Some(max_pct),
                status_level: status_level.to_string(),
                updated_at: now_str.to_string(),
                error_or_note: None,
                codex: Some(detail),
                dsh: None,
                antigravity: None,
            }
        }
        Some(Err(err_msg)) => {
            // Fall back to latest snapshot if available
            if let Some(last) = history.iter().rev().find(|r| r.platform == "codex") {
                let p5 = last.primary_pct.unwrap_or(0.0);
                let p7 = last.secondary_pct.unwrap_or(0.0);
                return PlatformQuotaSummary {
                    platform: "codex".to_string(),
                    available: true,
                    badge_text: format!("5h {p5:.0}% · 7d {p7:.0}%"),
                    sub_text: "缓存快照（实时刷新失败）".to_string(),
                    usage_percent: Some(p5.max(p7)),
                    status_level: "warning".to_string(),
                    updated_at: last.ts.clone(),
                    error_or_note: Some(err_msg),
                    codex: Some(CodexQuotaDetail {
                        plan_type: None,
                        primary_used_pct: last.primary_pct,
                        primary_window_mins: Some(300),
                        primary_resets_at: None,
                        secondary_used_pct: last.secondary_pct,
                        secondary_window_mins: Some(10080),
                        secondary_resets_at: None,
                        ordinary_usage_allowed: true,
                    }),
                    dsh: None,
                    antigravity: None,
                };
            }
            PlatformQuotaSummary {
                platform: "codex".to_string(),
                available: false,
                badge_text: "待探测".to_string(),
                sub_text: format!("近7天 {sessions_7d} 次会话"),
                usage_percent: None,
                status_level: "muted".to_string(),
                updated_at: now_str.to_string(),
                error_or_note: Some(err_msg),
                codex: None,
                dsh: None,
                antigravity: None,
            }
        }
        None => {
            if let Some(last) = history.iter().rev().find(|r| r.platform == "codex") {
                let p5 = last.primary_pct.unwrap_or(0.0);
                let p7 = last.secondary_pct.unwrap_or(0.0);
                let max_pct = p5.max(p7);
                PlatformQuotaSummary {
                    platform: "codex".to_string(),
                    available: true,
                    badge_text: format!("5h {p5:.0}% · 7d {p7:.0}%"),
                    sub_text: format!("7天余量 {:.0}% · 正在后台更新", (100.0 - p7).max(0.0)),
                    usage_percent: Some(max_pct),
                    status_level: if max_pct >= 90.0 {
                        "danger"
                    } else if max_pct >= 70.0 {
                        "warning"
                    } else {
                        "ok"
                    }
                    .to_string(),
                    updated_at: last.ts.clone(),
                    error_or_note: None,
                    codex: Some(CodexQuotaDetail {
                        plan_type: None,
                        primary_used_pct: last.primary_pct,
                        primary_window_mins: Some(300),
                        primary_resets_at: None,
                        secondary_used_pct: last.secondary_pct,
                        secondary_window_mins: Some(10080),
                        secondary_resets_at: None,
                        ordinary_usage_allowed: true,
                    }),
                    dsh: None,
                    antigravity: None,
                }
            } else {
                PlatformQuotaSummary {
                    platform: "codex".to_string(),
                    available: false,
                    badge_text: "实时获取中".to_string(),
                    sub_text: format!("近7天 {sessions_7d} 次会话"),
                    usage_percent: None,
                    status_level: "muted".to_string(),
                    updated_at: now_str.to_string(),
                    error_or_note: None,
                    codex: None,
                    dsh: None,
                    antigravity: None,
                }
            }
        }
    }
}

enum AgyProbeResult {
    Buckets(Vec<QuotaBucket>),
    ApiKeyMode(String),
    Unavailable(String),
}

fn query_antigravity_live_quota(agy_bin: &Path) -> AgyProbeResult {
    let mut cmd = Command::new(agy_bin);
    cmd.args(["usage", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(output) = cmd.output() else {
        return AgyProbeResult::Unavailable("无法调用 agy usage".to_string());
    };

    let stdout_str = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr_str = String::from_utf8_lossy(&output.stderr).to_string();
    let combined = format!("{stdout_str}\n{stderr_str}");

    if output.status.success() {
        if let Ok(val) = serde_json::from_str::<Value>(&stdout_str) {
            let mut buckets = Vec::new();
            if let Some(arr) = val.as_array() {
                for item in arr {
                    if let Some(label) = item.get("name").or_else(|| item.get("model")).and_then(|v| v.as_str()) {
                        let pct = item.get("usedPercent").or_else(|| item.get("remainingPercent")).and_then(|v| v.as_f64());
                        buckets.push(QuotaBucket {
                            label: label.to_string(),
                            used_pct: pct,
                            remaining_text: pct.map(|p| format!("{p:.0}%")).unwrap_or_else(|| "-".into()),
                        });
                    }
                }
            }
            if !buckets.is_empty() {
                return AgyProbeResult::Buckets(buckets);
            }
        }
    }

    if combined.to_ascii_lowercase().contains("gemini api key") {
        AgyProbeResult::ApiKeyMode(
            "当前使用 Gemini API Key 模式，官方额度请前往 AI Studio 查看（下方展示本地会话活跃度）。"
                .to_string(),
        )
    } else {
        AgyProbeResult::Unavailable(combined.trim().chars().take(160).collect())
    }
}

fn build_antigravity_summary(
    probe: Option<AgyProbeResult>,
    daily_sessions: &[DailyMetricPoint],
    now_str: &str,
) -> PlatformQuotaSummary {
    let sessions_7d: usize = daily_sessions
        .iter()
        .rev()
        .take(7)
        .map(|p| p.value as usize)
        .sum();
    let sessions_30d: usize = daily_sessions
        .iter()
        .rev()
        .take(30)
        .map(|p| p.value as usize)
        .sum();

    match probe {
        Some(AgyProbeResult::Buckets(buckets)) => {
            let max_pct = buckets
                .iter()
                .filter_map(|b| b.used_pct)
                .fold(0.0_f64, f64::max);
            PlatformQuotaSummary {
                platform: "antigravity".to_string(),
                available: true,
                badge_text: format!("配额 {max_pct:.0}%"),
                sub_text: format!("近7天 {sessions_7d} 会话"),
                usage_percent: Some(max_pct),
                status_level: if max_pct >= 85.0 { "warning" } else { "ok" }.to_string(),
                updated_at: now_str.to_string(),
                error_or_note: None,
                codex: None,
                dsh: None,
                antigravity: Some(AntigravityQuotaDetail {
                    mode: "oauth".to_string(),
                    raw_note: None,
                    sessions_7d,
                    sessions_30d,
                    buckets,
                }),
            }
        }
        Some(AgyProbeResult::ApiKeyMode(note)) => PlatformQuotaSummary {
            platform: "antigravity".to_string(),
            available: false,
            badge_text: "API Key".to_string(),
            sub_text: format!("近30天 {sessions_30d} 次会话"),
            usage_percent: None,
            status_level: "muted".to_string(),
            updated_at: now_str.to_string(),
            error_or_note: Some(note.clone()),
            codex: None,
            dsh: None,
            antigravity: Some(AntigravityQuotaDetail {
                mode: "api_key".to_string(),
                raw_note: Some(note),
                sessions_7d,
                sessions_30d,
                buckets: Vec::new(),
            }),
        },
        Some(AgyProbeResult::Unavailable(note)) => PlatformQuotaSummary {
            platform: "antigravity".to_string(),
            available: false,
            badge_text: "按量/未知".to_string(),
            sub_text: format!("近30天 {sessions_30d} 次会话"),
            usage_percent: None,
            status_level: "muted".to_string(),
            updated_at: now_str.to_string(),
            error_or_note: Some(note.clone()),
            codex: None,
            dsh: None,
            antigravity: Some(AntigravityQuotaDetail {
                mode: "unknown".to_string(),
                raw_note: Some(note),
                sessions_7d,
                sessions_30d,
                buckets: Vec::new(),
            }),
        },
        None => PlatformQuotaSummary {
            platform: "antigravity".to_string(),
            available: false,
            badge_text: "API Key".to_string(),
            sub_text: format!("近30天 {sessions_30d} 次会话"),
            usage_percent: None,
            status_level: "muted".to_string(),
            updated_at: now_str.to_string(),
            error_or_note: None,
            codex: None,
            dsh: None,
            antigravity: Some(AntigravityQuotaDetail {
                mode: "cached".to_string(),
                raw_note: None,
                sessions_7d,
                sessions_30d,
                buckets: Vec::new(),
            }),
        },
    }
}

fn scan_codex_daily_sessions(sessions_root: &Path) -> Vec<DailyMetricPoint> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    if let Ok(years) = fs::read_dir(sessions_root) {
        for y in years.flatten() {
            let y_path = y.path();
            if !y_path.is_dir() {
                continue;
            }
            let y_name = y.file_name().to_string_lossy().to_string();
            if y_name.len() != 4 || !y_name.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if let Ok(months) = fs::read_dir(&y_path) {
                for m in months.flatten() {
                    let m_path = m.path();
                    if !m_path.is_dir() {
                        continue;
                    }
                    let m_name = m.file_name().to_string_lossy().to_string();
                    if let Ok(days) = fs::read_dir(&m_path) {
                        for d in days.flatten() {
                            let d_path = d.path();
                            if !d_path.is_dir() {
                                continue;
                            }
                            let d_name = d.file_name().to_string_lossy().to_string();
                            let date_key = format!("{y_name}-{m_name}-{d_name}");
                            if NaiveDate::parse_from_str(&date_key, "%Y-%m-%d").is_ok() {
                                let c = fs::read_dir(&d_path)
                                    .into_iter()
                                    .flatten()
                                    .flatten()
                                    .filter(|e| {
                                        e.path()
                                            .extension()
                                            .and_then(|x| x.to_str())
                                            .is_some_and(|x| x == "jsonl")
                                    })
                                    .count();
                                if c > 0 {
                                    *counts.entry(date_key).or_insert(0) += c;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    counts
        .into_iter()
        .map(|(date, count)| DailyMetricPoint {
            date,
            value: count as f64,
            secondary_value: None,
            extra: None,
            label: format!("{count} 次会话"),
        })
        .collect()
}

fn scan_antigravity_daily_sessions(brain_root: &Path) -> Vec<DailyMetricPoint> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    if let Ok(entries) = fs::read_dir(brain_root) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if let Ok(mtime) = meta.modified() {
                    let dt: DateTime<Local> = mtime.into();
                    let date_key = dt.format("%Y-%m-%d").to_string();
                    *counts.entry(date_key).or_insert(0) += 1;
                }
            }
        }
    }
    counts
        .into_iter()
        .map(|(date, count)| DailyMetricPoint {
            date,
            value: count as f64,
            secondary_value: None,
            extra: None,
            label: format!("{count} 个活跃会话"),
        })
        .collect()
}

fn format_unix_ts(ts: Option<i64>) -> Option<String> {
    let secs = ts?;
    Local
        .timestamp_opt(secs, 0)
        .single()
        .map(|dt| dt.format("%m-%d %H:%M").to_string())
}

fn round2(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}
