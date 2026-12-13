// Quota reading subset derived from ldjx7/multi-agent-account-manager
// v0.7.0 protocol_muse.rs (Apache-2.0), modified 2026-12-13: honest UA,
// cookie boundary, no_proxy, no redirects, discovery bounds, RSC depth cap.
// includeAgreement sent as false pending YU real-device check (Karina P1):
// if false yields no data, revisit with YU informed, never silently true.
use crate::storage::Quota;
use serde_json::Value;
use std::time::Duration;

const ORIGIN: &str = "https://muse.ai";
const UA: &str = "winter-muse-switcher/0.1";
const DEFAULT_ACTION_ID: &str = "40e0249eeae158685b6a8d0c3b203f53dd4f2c7d63";
const MAX_BODY: usize = 2_000_000;

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy() // env proxy must never see cookies (P0)
        .redirect(reqwest::redirect::Policy::none()) // no cross-host cookie leak
        .timeout(Duration::from_secs(15))
        .user_agent(UA)
        .build()
        .map_err(|e| e.to_string())
}

/// Sanitize a cookie name/value pair; reject CRLF/header injection (P0).
pub fn cookie_pair(name: &str, value: &str) -> Option<String> {
    let bad = |s: &str| s.chars().any(|c| c.is_control() || c == ';' || c == ' ');
    if name.is_empty() || bad(name) || bad(value) { return None; }
    Some(format!("{name}={value}"))
}

fn valid_action_id(s: &str) -> bool {
    (32..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn extract_action_id(js: &str) -> Option<String> {
    let pos = js.find("fetchSubscriptionAction")?;
    let start = pos.saturating_sub(220);
    let slice = &js[start..pos];
    let idx = slice.rfind("createServerReference").unwrap_or(0);
    slice[idx..].split('"').rev().find(|p| valid_action_id(p)).map(str::to_string)
}

fn map_value(node: &Value) -> Option<Quota> {
    let s = node.get("subscription").filter(|sub| sub.get("usage").is_some()).unwrap_or(node);
    let u = s.get("usage")?.as_object()?;
    if !["state", "percentUsed", "percent_used", "quotaStatus"].iter().any(|k| u.contains_key(*k)) {
        return None;
    }
    let pct = u.get("percentUsed").or_else(|| u.get("percent_used"))
        .and_then(|v| v.as_f64()).filter(|p| p.is_finite())
        .map(|p| p.clamp(0.0, 100.0));
    Some(Quota {
        percent_used: pct,
        resets_at: u.get("resetsAt").or_else(|| u.get("resets_at")).and_then(|v| v.as_f64()),
        tier: s.get("tier").and_then(|t| t.get("name")).and_then(|v| v.as_str()).map(str::to_string),
        label: s.get("usageRowValueLabel").and_then(|v| v.as_str())
            .map(|v| v.chars().take(120).collect()),
    })
}

fn find(node: &Value, depth: u8, budget: &mut u32) -> Option<Quota> {
    if depth > 8 || *budget == 0 { return None; } // depth/node cap (P0)
    *budget -= 1;
    if let Some(q) = map_value(node) { return Some(q); }
    match node {
        Value::Object(m) => m.values().find_map(|c| find(c, depth + 1, budget)),
        Value::Array(a) => a.iter().find_map(|c| find(c, depth + 1, budget)),
        _ => None,
    }
}

pub fn parse_rsc(body: &str) -> Option<Quota> {
    for line in body.lines() {
        let t = line.trim();
        if let Some(start) = t.find(['{', '[']) {
            if let Ok(v) = serde_json::from_str::<Value>(&t[start..]) {
                let mut budget = 10_000;
                if let Some(q) = find(&v, 0, &mut budget) { return Some(q); }
            }
        }
    }
    None
}

async fn post_action(c: &reqwest::Client, cookie: &str, id: &str) -> Result<String, String> {
    let resp = c.post(format!("{ORIGIN}/"))
        .header(reqwest::header::COOKIE, cookie)
        .header(reqwest::header::ORIGIN, ORIGIN)
        .header("next-action", id)
        .header(reqwest::header::ACCEPT, "text/x-component")
        .header(reqwest::header::CONTENT_TYPE, "text/plain;charset=UTF-8")
        .body(r#"[{"includeAgreement":false}]"#)
        .send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() { return Err(format!("quota http {}", resp.status())); }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    if bytes.len() > MAX_BODY { return Err("quota body too large".into()); }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

async fn discover(c: &reqwest::Client) -> Option<String> {
    // No cookie on discovery requests; same-origin scripts only (P0).
    let html = c.get(format!("{ORIGIN}/")).send().await.ok()?
        .text().await.ok()?;
    if html.len() > MAX_BODY { return None; }
    let mut count = 0;
    for part in html.split('"') {
        if count >= 12 { break; }
        if part.starts_with("/_next/static/") && part.ends_with(".js") {
            count += 1;
            if let Ok(resp) = c.get(format!("{ORIGIN}{part}")).send().await {
                if let Ok(js) = resp.text().await {
                    if js.len() <= MAX_BODY {
                        if let Some(id) = extract_action_id(&js) { return Some(id); }
                    }
                }
            }
        }
    }
    None
}

/// Read quota. Any failure degrades to Err; switching never depends on this.
pub async fn fetch_quota(cookie_header: &str) -> Result<Quota, String> {
    let c = client()?;
    let auth = c.post(format!("{ORIGIN}/api/auth/check"))
        .header(reqwest::header::COOKIE, cookie_header)
        .header(reqwest::header::ORIGIN, ORIGIN)
        .send().await.map_err(|e| e.to_string())?;
    if matches!(auth.status().as_u16(), 401 | 403) {
        return Err("needs re-login".into());
    }
    if let Ok(body) = post_action(&c, cookie_header, DEFAULT_ACTION_ID).await {
        if let Some(q) = parse_rsc(&body) { return Ok(q); }
    }
    let id = discover(&c).await.ok_or("action id discovery failed")?;
    let body = post_action(&c, cookie_header, &id).await?;
    parse_rsc(&body).ok_or_else(|| "quota parse failed".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rsc_fixture() {
        let body = "0:{\"a\":1}\n1:{\"subscription\":{\"usage\":{\"percentUsed\":48.0,\"resetsAt\":1797000000},\"tier\":{\"name\":\"Pro\"},\"usageRowValueLabel\":\"<img src=x onerror=alert(1)>\"}}";
        let q = parse_rsc(body).unwrap();
        assert_eq!(q.percent_used, Some(48.0));
        assert!(q.label.unwrap().contains("onerror")); // rendered via textContent in UI
    }
    #[test]
    fn action_id_extract() {
        let js = r#"createServerReference("0123456789abcdef0123456789abcdef",x) fetchSubscriptionAction"#;
        assert_eq!(extract_action_id(js).unwrap().len(), 32);
        assert!(extract_action_id("fetchSubscriptionAction").is_none());
    }
    #[test]
    fn cookie_injection_rejected() {
        assert!(cookie_pair("a", "b\r\nX: y").is_none());
        assert!(cookie_pair("a", "b;c=d").is_none());
        assert_eq!(cookie_pair("a", "b").unwrap(), "a=b");
    }
}
