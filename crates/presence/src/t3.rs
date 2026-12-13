//! Read-only view of the T3 Code data directory on this computer.

use crate::work::{self, Item, Work};
use chrono::{DateTime, Duration, Local, NaiveDate, SecondsFormat, Utc};
use rusqlite::{Connection, OpenFlags, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    env, fs,
    net::{TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    time::{Duration as StdDuration, Instant, SystemTime},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Snapshot {
    pub work: Work,
    pub model: String,
    pub driver: String,
    pub effort: Option<String>,
    /// Title of the project in T3. Private unless the config shares it.
    pub project: Option<String>,
    /// Start of the current run, or the end of the last one.
    pub since: Option<DateTime<Utc>>,
    /// Runs in progress, plus native subagents inside them.
    pub agents: usize,
    /// Finished and total steps of the current to-do list.
    pub plan: Option<(u32, u32)>,
    /// Share of the context window in use, in percent.
    pub context: Option<u32>,
    pub today: Today,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Today {
    pub runs: u64,
    pub streak: u32,
    pub tokens: u64,
    pub added: u64,
    pub removed: u64,
}

struct Run {
    id: String,
    thread: String,
    driver: String,
    requested: DateTime<Utc>,
    payload: Value,
    child: bool,
    project: Option<String>,
    items: Vec<Item>,
}

pub struct T3 {
    dir: PathBuf,
    db: Connection,
    focus: Option<String>,
    today: Today,
    today_read: Option<Instant>,
    lines: HashMap<String, (u64, u64)>,
}

/// `$T3CODE_HOME/userdata`, or `~/.t3/userdata`.
pub fn data_dir() -> Option<PathBuf> {
    let home = env::var_os("T3CODE_HOME")
        .map(PathBuf::from)
        .filter(|h| h.is_absolute())
        .or_else(|| env::home_dir().map(|h| h.join(".t3")))?;
    Some(home.join("userdata"))
}

/// When the T3 Code server on this computer started, if it is answering.
fn server_started(dir: &Path) -> Option<DateTime<Utc>> {
    let raw = fs::read_to_string(dir.join("server-runtime.json")).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let port = u16::try_from(v["port"].as_u64()?).ok()?;
    // It listens on one address if told to, else everywhere.
    let host = v["host"].as_str().filter(|h| *h != "0.0.0.0" && *h != "::");
    (host.unwrap_or("localhost"), port)
        .to_socket_addrs()
        .ok()?
        .any(|a| TcpStream::connect_timeout(&a, StdDuration::from_millis(400)).is_ok())
        .then(|| time(v["startedAt"].as_str()?))?
}

fn time(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|t| t.to_utc())
}

/// T3 stores UTC timestamps with milliseconds, so they compare as text.
fn stamp(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl T3 {
    pub fn open(dir: &Path) -> Result<T3> {
        // T3 moves to a new file when its storage changes shape: newest first.
        let mut files: Vec<(SystemTime, PathBuf)> = fs::read_dir(dir)
            .map_err(|e| format!("T3 Code data not found in {}: {e}", dir.display()))?
            .flatten()
            .filter(|f| {
                let n = f.file_name().to_string_lossy().into_owned();
                n.starts_with("state") && n.ends_with(".sqlite")
            })
            .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
            .collect();
        files.sort();
        for (_, path) in files.into_iter().rev() {
            let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            db.busy_timeout(StdDuration::from_secs(2))?;
            let known = db.query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'orchestration_v2_projection_runs'",
                [],
                |r| r.get::<_, i64>(0),
            )?;
            if known == 1 {
                return Ok(T3 {
                    dir: dir.into(),
                    db,
                    focus: None,
                    today: Today::default(),
                    today_read: None,
                    lines: HashMap::new(),
                });
            }
        }
        Err(format!(
            "no T3 Code database this version can read in {}",
            dir.display()
        )
        .into())
    }

    /// `None` while T3 Code is closed.
    pub fn read(&mut self, now: DateTime<Utc>) -> Result<Option<Snapshot>> {
        match server_started(&self.dir) {
            Some(started) => self.snapshot(now, started).map(Some),
            None => Ok(None),
        }
    }

    fn snapshot(&mut self, now: DateTime<Utc>, started: DateTime<Utc>) -> Result<Snapshot> {
        if self.today_read.is_none_or(|t| t.elapsed().as_secs() >= 60) {
            self.today = self.read_today(now)?;
            self.today_read = Some(Instant::now());
        }
        let runs = self.live_runs(now, started)?;
        let mut native = 0;
        let mut waiting = None;
        for r in &runs {
            native += self.subagents(&r.id, "AND origin = 'provider_native'")?;
            if waiting.is_none() && self.asks_user(&r.thread)? {
                waiting = Some(r.id.clone());
            }
        }
        let Some(run) = self.pick(&runs, waiting.as_deref()) else {
            return self.resting(now);
        };
        let work = if waiting.is_some() {
            Work::Waiting
        } else {
            work::classify(&run.items, self.subagents(&run.id, "")?)
        };
        let selection = &run.payload["modelSelection"];
        Ok(Snapshot {
            work,
            model: selection["model"].as_str().unwrap_or_default().into(),
            driver: run.driver.clone(),
            effort: effort(selection),
            project: run.project.clone(),
            since: run.payload["startedAt"]
                .as_str()
                .and_then(time)
                .or(Some(run.requested)),
            agents: runs.len() + native,
            plan: self.plan(&run.id)?,
            context: self.context(&run.payload)?,
            today: self.today.clone(),
        })
    }

    fn live_runs(&self, now: DateTime<Utc>, started: DateTime<Utc>) -> Result<Vec<Run>> {
        let mut q = self.db.prepare_cached(
            "SELECT r.run_id, r.thread_id, r.provider, r.requested_at, r.payload_json,
                    json_extract(t.payload_json, '$.lineage.parentThreadId') IS NOT NULL, p.title
             FROM orchestration_v2_projection_runs r
             JOIN orchestration_v2_projection_threads t ON t.thread_id = r.thread_id
             LEFT JOIN projection_projects p ON p.project_id = t.project_id
             WHERE r.completed_at IS NULL AND t.deleted_at IS NULL
               AND r.status NOT IN ('queued', 'completed', 'failed', 'cancelled', 'interrupted')",
        )?;
        let rows = q.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, bool>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        })?;
        let mut runs = Vec::new();
        for row in rows {
            let (id, thread, driver, requested, payload, child, project) = row?;
            let Some(requested) = time(&requested) else {
                continue;
            };
            let items = self.items(&id, now)?;
            // A crash can leave runs marked as running. Only trust the ones that
            // moved since this server came up.
            let quiet = items.iter().map(|i| i.age).min().unwrap_or(i64::MAX);
            let up = (now - started).num_seconds();
            if requested < started && quiet > up {
                continue;
            }
            let payload = serde_json::from_str(&payload)?;
            runs.push(Run {
                id,
                thread,
                driver,
                requested,
                payload,
                child,
                project,
                items,
            });
        }
        Ok(runs)
    }

    fn items(&self, run: &str, now: DateTime<Utc>) -> Result<Vec<Item>> {
        // Diffs and tool output can be megabytes: pull out only the label.
        let mut q = self.db.prepare_cached(
            "SELECT type, status, updated_at, substr(CASE type
                      WHEN 'command_execution' THEN json_extract(payload_json, '$.input')
                      WHEN 'file_change' THEN json_extract(payload_json, '$.fileName')
                      WHEN 'dynamic_tool' THEN json_extract(payload_json, '$.toolName')
                    END, 1, 2000)
             FROM orchestration_v2_projection_turn_items
             WHERE run_id = ?1 ORDER BY ordinal DESC LIMIT 16",
        )?;
        let rows = q.query_map([run], |r| {
            let status: String = r.get(1)?;
            let at = r.get::<_, Option<String>>(2)?.as_deref().and_then(time);
            Ok(Item {
                kind: r.get(0)?,
                live: matches!(status.as_str(), "running" | "pending" | "waiting"),
                age: at.map_or(i64::MAX, |t| (now - t).num_seconds().max(0)),
                detail: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    fn subagents(&self, run: &str, filter: &str) -> Result<usize> {
        let sql = format!(
            "SELECT count(*) FROM orchestration_v2_projection_subagents
             WHERE thread_id = (SELECT thread_id FROM orchestration_v2_projection_runs WHERE run_id = ?1)
               AND run_id = ?1 AND status IN ('running', 'pending', 'waiting') {filter}"
        );
        let n: i64 = self
            .db
            .prepare_cached(&sql)?
            .query_row([run], |r| r.get(0))?;
        Ok(usize::try_from(n)?)
    }

    fn asks_user(&self, thread: &str) -> Result<bool> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT 1 FROM orchestration_v2_projection_runtime_requests
                 WHERE thread_id = ?1 AND status = 'pending' LIMIT 1",
            )?
            .exists([thread])?)
    }

    /// Follows one run until it ends, so several busy threads do not fight over
    /// the card. A run that needs the user always takes over.
    fn pick<'a>(&mut self, runs: &'a [Run], waiting: Option<&str>) -> Option<&'a Run> {
        let by_id = |id: &str| runs.iter().find(|r| r.id == id);
        if let Some(r) = waiting.and_then(by_id) {
            return Some(r);
        }
        let kept = self.focus.as_deref().and_then(by_id);
        let run = kept.or_else(|| runs.iter().max_by_key(|r| (!r.child, r.requested)));
        self.focus = run.map(|r| r.id.clone());
        run
    }

    fn resting(&self, now: DateTime<Utc>) -> Result<Snapshot> {
        // `requested_at` is close enough to order by, and cheap to scan.
        let last = self
            .db
            .prepare_cached(
                "SELECT status, provider, completed_at, payload_json
             FROM orchestration_v2_projection_runs
             WHERE completed_at IS NOT NULL ORDER BY completed_at DESC LIMIT 1",
            )?
            .query_row([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            });
        let (status, driver, ended, payload) = match last {
            Ok(row) => row,
            Err(rusqlite::Error::QueryReturnedNoRows) => Default::default(),
            Err(e) => return Err(e.into()),
        };
        let payload: Value = serde_json::from_str(&payload).unwrap_or_default();
        let since = time(&ended);
        let fresh = since.is_some_and(|t| now - t < Duration::minutes(3));
        let selection = &payload["modelSelection"];
        Ok(Snapshot {
            work: if fresh && status == "completed" {
                Work::Finished
            } else {
                Work::Idle
            },
            model: selection["model"].as_str().unwrap_or_default().into(),
            driver,
            effort: effort(selection),
            project: None,
            since,
            agents: 0,
            plan: None,
            context: None,
            today: self.today.clone(),
        })
    }

    fn plan(&self, run: &str) -> Result<Option<(u32, u32)>> {
        let mut q = self.db.prepare_cached(
            "SELECT payload_json FROM orchestration_v2_projection_plans
             WHERE run_id = ?1 AND kind = 'todo_list' AND status = 'active'
             ORDER BY rowid DESC LIMIT 1",
        )?;
        let Some(raw) = q
            .query_map([run], |r| r.get::<_, String>(0))?
            .next()
            .transpose()?
        else {
            return Ok(None);
        };
        let v: Value = serde_json::from_str(&raw)?;
        let steps = v["steps"].as_array().map(Vec::as_slice).unwrap_or_default();
        let done = steps.iter().filter(|s| s["status"] == "completed").count();
        let (done, total) = (u32::try_from(done)?, u32::try_from(steps.len())?);
        Ok((total > 1 && done < total).then_some((done, total)))
    }

    fn context(&self, run: &Value) -> Result<Option<u32>> {
        let Some(attempt) = run["activeAttemptId"].as_str() else {
            return Ok(None);
        };
        let mut q = self.db.prepare_cached(
            "SELECT json_extract(payload_json, '$.tokenUsage.usedTokens') * 100
                    / json_extract(payload_json, '$.tokenUsage.maxTokens')
             FROM orchestration_v2_projection_provider_turns
             WHERE run_attempt_id = ?1 ORDER BY ordinal DESC LIMIT 1",
        )?;
        let pct = q
            .query_map([attempt], |r| r.get::<_, Option<f64>>(0))?
            .next()
            .transpose()?;
        Ok(pct.flatten().map(|p| p.clamp(0.0, 100.0) as u32))
    }

    fn read_today(&mut self, now: DateTime<Utc>) -> Result<Today> {
        let day = now.with_timezone(&Local).date_naive();
        let midnight = day
            .and_hms_opt(0, 0, 0)
            .and_then(|t| t.and_local_timezone(Local).earliest())
            .map_or(now, |t| t.to_utc());
        let runs: Vec<(String, bool)> = self
            .db
            .prepare_cached(
                "SELECT run_id, completed_at IS NOT NULL FROM orchestration_v2_projection_runs
                 WHERE requested_at >= ?1",
            )?
            .query_map([stamp(midnight)], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;

        self.lines.retain(|id, _| runs.iter().any(|(r, _)| r == id));
        let (mut added, mut removed) = (0, 0);
        for (id, done) in &runs {
            let (a, r) = match self.lines.get(id) {
                Some(known) => *known,
                None => {
                    let n = self.changed_lines(id)?;
                    if *done {
                        self.lines.insert(id.clone(), n);
                    }
                    n
                }
            };
            added += a;
            removed += r;
        }
        Ok(Today {
            runs: runs.len() as u64,
            streak: self.streak(day)?,
            tokens: tokens(&self.dir, day).unwrap_or(0),
            added,
            removed,
        })
    }

    fn changed_lines(&self, run: &str) -> Result<(u64, u64)> {
        let mut q = self.db.prepare_cached(
            "SELECT json_extract(payload_json, '$.diffStr') FROM orchestration_v2_projection_turn_items
             WHERE run_id = ?1 AND type = 'file_change' AND status = 'completed'",
        )?;
        let (mut added, mut removed) = (0, 0);
        for diff in q.query_map([run], |r| r.get::<_, Option<String>>(0))? {
            for line in diff?.unwrap_or_default().lines() {
                added += u64::from(line.starts_with('+') && !line.starts_with("+++ "));
                removed += u64::from(line.starts_with('-') && !line.starts_with("--- "));
            }
        }
        Ok((added, removed))
    }

    /// Consecutive days with at least one run, ending today or yesterday.
    fn streak(&self, today: NaiveDate) -> Result<u32> {
        let mut q = self.db.prepare_cached(
            "SELECT DISTINCT date(requested_at, 'localtime') FROM orchestration_v2_projection_runs
             WHERE requested_at IS NOT NULL ORDER BY 1 DESC LIMIT ?1",
        )?;
        let days = q.query_map(params![1000], |r| r.get::<_, String>(0))?;
        let mut expected = today;
        let mut n = 0;
        for day in days {
            let Ok(day) = day?.parse::<NaiveDate>() else {
                continue;
            };
            if n == 0 && Some(day) == today.pred_opt() {
                expected = day;
            }
            if day != expected {
                break;
            }
            n += 1;
            expected = day.pred_opt().unwrap_or(day);
        }
        Ok(n)
    }
}

fn effort(selection: &Value) -> Option<String> {
    selection["options"].as_array()?.iter().find(|o| {
        matches!(
            o["id"].as_str(),
            Some("effort" | "reasoningEffort" | "thinking_level")
        )
    })?["value"]
        .as_str()
        .map(str::to_owned)
}

/// Today's tokens across every provider, as T3's own usage page last counted
/// them. It refreshes when that page does, so it can lag but never overstates.
fn tokens(dir: &Path, day: NaiveDate) -> Option<u64> {
    let raw = fs::read_to_string(dir.join("usage-summary-cache-v1.json")).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let day = day.to_string();
    let total = |entry: &Value| -> u64 {
        let buckets = entry["summary"]["buckets"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        buckets
            .iter()
            .filter(|b| b["day"] == day.as_str())
            .map(|b| {
                [
                    "uncachedInputTokens",
                    "cachedInputTokens",
                    "cacheCreationTokens",
                    "outputTokens",
                ]
                .iter()
                .filter_map(|k| b["totals"][k].as_u64())
                .sum::<u64>()
            })
            .sum()
    };
    // Entries are overlapping date ranges, not shards: take the fullest one.
    v["entries"].as_array()?.iter().map(total).max()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = "
        CREATE TABLE projection_projects (project_id TEXT, title TEXT);
        CREATE TABLE orchestration_v2_projection_threads (thread_id TEXT, project_id TEXT, deleted_at TEXT, payload_json TEXT);
        CREATE TABLE orchestration_v2_projection_runs (run_id TEXT, thread_id TEXT, provider TEXT, status TEXT, requested_at TEXT, completed_at TEXT, payload_json TEXT);
        CREATE TABLE orchestration_v2_projection_turn_items (run_id TEXT, ordinal INTEGER, type TEXT, status TEXT, updated_at TEXT, payload_json TEXT);
        CREATE TABLE orchestration_v2_projection_subagents (thread_id TEXT, run_id TEXT, origin TEXT, status TEXT);
        CREATE TABLE orchestration_v2_projection_runtime_requests (thread_id TEXT, status TEXT);
        CREATE TABLE orchestration_v2_projection_plans (run_id TEXT, kind TEXT, status TEXT, payload_json TEXT);
        CREATE TABLE orchestration_v2_projection_provider_turns (run_attempt_id TEXT, ordinal INTEGER, payload_json TEXT);
        INSERT INTO projection_projects VALUES ('p', 'secret-client');";

    fn t3(sql: &str) -> T3 {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(SCHEMA).unwrap();
        db.execute_batch(sql).unwrap();
        T3 {
            dir: "/nonexistent".into(),
            db,
            focus: None,
            today: Today::default(),
            today_read: None,
            lines: HashMap::new(),
        }
    }
    fn at(s: &str) -> DateTime<Utc> {
        time(s).unwrap()
    }
    fn run(id: &str, status: &str, from: &str, to: &str) -> String {
        format!(
            "INSERT INTO orchestration_v2_projection_threads VALUES ('t{id}', 'p', NULL, '{{}}');
             INSERT INTO orchestration_v2_projection_runs VALUES ('{id}', 't{id}', 'claudeAgent', '{status}', '{from}', {to},
               '{{\"modelSelection\":{{\"model\":\"claude-opus-5-5\",\"options\":[{{\"id\":\"effort\",\"value\":\"high\"}}]}},\"activeAttemptId\":\"a\"}}');"
        )
    }
    const START: &str = "2026-12-13T08:00:00.000Z";
    const NOW: &str = "2026-12-13T12:00:00.000Z";

    #[test]
    fn a_live_run_becomes_a_snapshot() {
        let mut t = t3(&(run("r", "running", "2026-12-13T11:50:00.000Z", "NULL")
            + "INSERT INTO orchestration_v2_projection_turn_items VALUES ('r', 1, 'file_change', 'completed', '2026-12-13T11:59:55.000Z', '{\"fileName\":\"a.rs\"}');
               INSERT INTO orchestration_v2_projection_plans VALUES ('r', 'todo_list', 'active', '{\"steps\":[{\"status\":\"completed\"},{\"status\":\"running\"},{\"status\":\"pending\"}]}');
               INSERT INTO orchestration_v2_projection_provider_turns VALUES ('a', 1, '{\"tokenUsage\":{\"usedTokens\":380000,\"maxTokens\":1000000}}');"));
        let s = t.snapshot(at(NOW), at(START)).unwrap();
        assert_eq!(s.work, Work::Writing(Some("Rust".into())));
        assert_eq!((s.agents, s.plan, s.context), (1, Some((1, 3)), Some(38)));
        assert_eq!(s.effort.as_deref(), Some("high"));
        assert_eq!(s.project.as_deref(), Some("secret-client"));
    }

    #[test]
    fn runs_left_over_from_a_crash_are_ignored() {
        let mut t = t3(&run("old", "running", "2026-12-12T01:00:00.000Z", "NULL"));
        assert_eq!(t.snapshot(at(NOW), at(START)).unwrap().work, Work::Idle);
    }

    #[test]
    fn a_question_takes_over_from_the_followed_run() {
        let mut t = t3(&(run("a", "running", "2026-12-13T11:50:00.000Z", "NULL")
            + &run("b", "running", "2026-12-13T11:40:00.000Z", "NULL")));
        assert_eq!(t.snapshot(at(NOW), at(START)).unwrap().agents, 2);
        assert_eq!(t.focus.as_deref(), Some("a"));
        t.db.execute(
            "INSERT INTO orchestration_v2_projection_runtime_requests VALUES ('tb', 'pending')",
            [],
        )
        .unwrap();
        assert_eq!(t.snapshot(at(NOW), at(START)).unwrap().work, Work::Waiting);
    }

    #[test]
    fn success_is_celebrated_briefly_and_failure_is_not() {
        let done = |status, ended| {
            t3(&run("r", status, "2026-12-13T11:00:00.000Z", ended))
                .snapshot(at(NOW), at(START))
                .unwrap()
                .work
        };
        assert_eq!(
            done("completed", "'2026-12-13T11:59:00.000Z'"),
            Work::Finished
        );
        assert_eq!(done("completed", "'2026-12-13T11:30:00.000Z'"), Work::Idle);
        assert_eq!(done("failed", "'2026-12-13T11:59:00.000Z'"), Work::Idle);
    }

    #[test]
    fn streak_survives_until_the_day_is_over() {
        let day = |d: &str| {
            format!(
                "INSERT INTO orchestration_v2_projection_runs (requested_at) VALUES ('{d}T12:00:00.000Z');"
            )
        };
        let t = t3(&(day("2026-12-12") + &day("2026-12-11") + &day("2026-12-09")));
        assert_eq!(t.streak("2026-12-13".parse().unwrap()).unwrap(), 2);
        assert_eq!(t.streak("2026-12-14".parse().unwrap()).unwrap(), 0);
    }

    #[test]
    fn a_brand_new_install_is_idle() {
        assert_eq!(
            t3("").snapshot(at(NOW), at(START)).unwrap().work,
            Work::Idle
        );
    }
}
