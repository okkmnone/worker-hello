#![cfg_attr(false, no_std)]
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used)]
#![warn(clippy::pedantic)]
#![warn(missing_docs)]
#![warn(unused_imports)]

//! worker hello.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use worker::{
    Context, D1Database, Date, Env, Method, Request, Response, Result, ScheduleContext,
    ScheduledEvent, Url, event, wasm_bindgen::JsValue,
};

const DAY_MS: f64 = Duration::from_hours(24).as_millis() as f64;
const ONLINE_MS: f64 = Duration::from_hours(1).as_millis() as f64;

const VALID_ID_LEN: usize = 36;
const MAX_TAGS_LEN: usize = 40;

#[derive(Deserialize)]
struct Ping {
    id: String,
    ver: String,    // required, e.g. "0.1.0"
    target: String, // required, e.g. "x86_64-pc-windows-msvc"
}

#[derive(Serialize, Deserialize)]
struct Stats {
    dau: u32,
    ccu: u32,
}

fn valid_id(id: &str) -> bool {
    id.len() == VALID_ID_LEN && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// ver / target: `1..=MAX_TAGS_LEN` chars of letters, digits and . _ -  (anything else is rejected).
fn valid_tag(t: &str) -> bool {
    !t.is_empty()
        && t.len() <= MAX_TAGS_LEN
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn authorized(env: &Env, url: &Url) -> Result<bool> {
    let key = env.secret("STATS_KEY")?.to_string();
    let given = url
        .query_pairs()
        .find(|(k, _)| k == "key")
        .map(|(_, v)| v.to_string());
    Ok(given.as_deref() == Some(key.as_str()))
}

#[event(fetch)]
async fn fetch(mut req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let url = req.url()?;
    let db = env.d1("DB")?;
    let now = Date::now().as_millis() as f64;

    match (req.method(), url.path()) {
        // App heartbeat: upsert last-seen time.
        (Method::Post, "/ping") => {
            let Ok(p) = req.json::<Ping>().await else {
                return Response::error("bad", 400);
            };
            // id, ver and target are all required; invalid input is rejected, never stored.
            if !valid_id(&p.id) || !valid_tag(&p.ver) || !valid_tag(&p.target) {
                return Response::error("bad", 400);
            }

            db.prepare(
                "INSERT INTO users(id, ts, ver, target) VALUES(?1, ?2, ?3, ?4) \
                 ON CONFLICT(id) DO UPDATE SET \
                   ts = excluded.ts, ver = excluded.ver, target = excluded.target",
            )
            .bind(&[
                JsValue::from_str(&p.id),
                JsValue::from_f64(now),
                JsValue::from_str(&p.ver),
                JsValue::from_str(&p.target),
            ])?
            .run()
            .await?;
            Response::ok("ok")
        }

        // Live numbers: DAU (since UTC midnight) and CCU (last hour).
        (Method::Get, "/stats") => {
            if !authorized(&env, &url)? {
                return Response::error("no", 403);
            }

            let day_start = (now / DAY_MS).floor() * DAY_MS;
            let stats = db
                .prepare(
                    "SELECT COUNT(*) AS dau, COALESCE(SUM(ts > ?2), 0) AS ccu \
                     FROM users WHERE ts >= ?1",
                )
                .bind(&[
                    JsValue::from_f64(day_start),
                    JsValue::from_f64(now - ONLINE_MS),
                ])?
                .first::<Stats>(None)
                .await?;
            Response::from_json(&stats)
        }

        // Today's active installs grouped by client version and target triple.
        (Method::Get, "/versions") => {
            if !authorized(&env, &url)? {
                return Response::error("no", 403);
            }

            let day_start = (now / DAY_MS).floor() * DAY_MS;
            let rows = db
                .prepare(
                    "SELECT ver, target, COUNT(*) AS n FROM users \
                     WHERE ts >= ?1 GROUP BY ver, target ORDER BY n DESC",
                )
                .bind(&[JsValue::from_f64(day_start)])?
                .all()
                .await?
                .results::<serde_json::Value>()?;
            Response::from_json(&rows)
        }

        // Last 30 days from the `daily` table.
        (Method::Get, "/history") => {
            if !authorized(&env, &url)? {
                return Response::error("no", 403);
            }
            let rows = db
                .prepare(
                    "SELECT date(day * 86400, 'unixepoch') AS day, dau, ccu_end \
                     FROM daily ORDER BY day DESC LIMIT 30",
                )
                .all()
                .await?
                .results::<serde_json::Value>()?;
            Response::from_json(&rows)
        }

        _ => Response::error("not found", 404),
    }
}

/// Write today's DAU and CCU into `daily`. Runs once a day at 23:59 UTC
/// (see wrangler.toml). Re-running the same day simply overwrites the row.
async fn snapshot(db: &D1Database) -> Result<()> {
    let now = Date::now().as_millis() as f64;
    let day = (now / DAY_MS).floor();
    db.prepare(
        "INSERT INTO daily(day, dau, ccu_end) \
         SELECT ?1, COUNT(*), COALESCE(SUM(ts > ?3), 0) FROM users WHERE ts >= ?2 \
         ON CONFLICT(day) DO UPDATE SET \
           dau = excluded.dau, \
           ccu_end = excluded.ccu_end",
    )
    .bind(&[
        JsValue::from_f64(day),
        JsValue::from_f64(day * DAY_MS),
        JsValue::from_f64(now - ONLINE_MS),
    ])?
    .run()
    .await?;
    Ok(())
}

#[event(scheduled)]
async fn scheduled(_e: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    if let Ok(db) = env.d1("DB") {
        let _ = snapshot(&db).await;
    }
}
