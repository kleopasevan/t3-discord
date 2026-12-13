//! Composes the Discord card from a snapshot.

use crate::{
    config::{Button, Config},
    names,
    t3::Snapshot,
    work::{Command, Work},
};
use chrono::{DateTime, Utc};
use serde::Serialize;

/// Seconds per frame of the second line. Discord accepts about five updates in
/// twenty seconds, so this is as fast as text can move.
const BEAT: i64 = 5;
/// One round: the mood word grows its dots, then a fact holds for two beats.
const ROUND: i64 = 5;
const DOTS: [&str; 3] = [".", "..", "..."];
const T3_URL: &str = "https://t3.codes";

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Activity {
    /// 0 is "Playing".
    #[serde(rename = "type")]
    pub kind: u8,
    /// 2 puts `details` in the member list instead of the app name.
    pub status_display_type: u8,
    pub details: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamps: Option<Timestamps>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assets: Option<Assets>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub party: Option<Party>,
    pub buttons: Vec<Button>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Timestamps {
    pub start: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Assets {
    pub large_image: String,
    pub large_text: String,
    pub large_url: &'static str,
    pub small_image: String,
    pub small_text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Party {
    pub id: &'static str,
    pub size: (u32, u32),
}

#[derive(Default)]
struct Fact {
    text: String,
    url: Option<String>,
    size: Option<(u32, u32)>,
}

/// `None` when there is nothing worth showing.
pub fn compose(s: &Snapshot, cfg: &Config, now: DateTime<Utc>) -> Option<Activity> {
    let resting = matches!(s.work, Work::Idle | Work::Finished);
    if resting && cfg.idle_minutes > 0 {
        let quiet = s
            .since
            .is_none_or(|t| (now - t).num_minutes() >= i64::from(cfg.idle_minutes));
        if quiet {
            return None;
        }
    }
    let fact = second_line(s, cfg, now);
    let mut buttons = vec![Button {
        label: "Get T3 Code".into(),
        url: T3_URL.into(),
    }];
    if let Some((name, Some(url))) = shared(s, cfg) {
        buttons.insert(
            0,
            Button {
                label: clip(&format!("See {name}"), 32),
                url,
            },
        );
    }
    if let Some(b) = cfg.button.as_ref().filter(|_| buttons.len() == 1) {
        buttons.insert(
            0,
            Button {
                label: clip(&b.label, 32),
                url: b.url.clone(),
            },
        );
    }
    Some(Activity {
        kind: 0,
        status_display_type: 2,
        details: clip(&headline(s), 128),
        state: (!fact.text.is_empty()).then(|| clip(&fact.text, 128)),
        state_url: fact.url,
        timestamps: s.since.map(|t| Timestamps {
            start: t.timestamp_millis(),
        }),
        assets: (!cfg.artwork_url.is_empty()).then(|| assets(s, cfg)),
        party: fact.size.map(|size| Party {
            id: "t3-plan",
            size,
        }),
        buttons,
    })
}

fn second_line(s: &Snapshot, cfg: &Config, now: DateTime<Utc>) -> Fact {
    let beat = now.timestamp().div_euclid(BEAT);
    let (round, frame) = (beat.div_euclid(ROUND), beat.rem_euclid(ROUND));
    let turn = |n: usize| usize::try_from(round.rem_euclid(n.max(1) as i64)).unwrap_or(0);
    let mut facts = facts(s, cfg);
    let frame = usize::try_from(frame).unwrap_or(0);
    if facts.is_empty() || (cfg.animate && frame < DOTS.len()) {
        let moods = moods(&s.work);
        let dots = if cfg.animate {
            DOTS[frame % DOTS.len()]
        } else {
            DOTS[2]
        };
        return Fact {
            text: format!("{}{dots}", moods[turn(moods.len())]),
            ..Fact::default()
        };
    }
    facts.swap_remove(turn(facts.len()))
}

/// Words that set the mood. "Vibing" leads everywhere but idle and waiting.
fn moods(w: &Work) -> &'static [&'static str] {
    match w {
        Work::Idle => &["Chilling", "Recharging", "Plotting the next one"],
        Work::Finished => &["Vibing", "Celebrating", "Admiring the diff"],
        Work::Thinking => &["Vibing", "Pondering", "Connecting the dots", "Brewing"],
        Work::Writing(_) => &["Vibing", "Building", "Cooking", "In the zone"],
        Work::Running(Command::Push) => &["Vibing", "Shipping", "Sending it"],
        Work::Running(Command::Test) => &["Vibing", "Hoping for green", "Building"],
        Work::Running(_) => &["Vibing", "Building", "Hacking away"],
        Work::Reading => &["Vibing", "Digging in", "Following the trail"],
        Work::Browsing => &["Vibing", "Down the rabbit hole", "Looking it up"],
        Work::Leading(_) => &["Vibing", "Building", "Herding agents"],
        Work::Waiting => &["My move", "Holding", "Deciding"],
    }
}

fn headline(s: &Snapshot) -> String {
    let who = names::model(&s.model);
    match &s.work {
        Work::Idle => "Between runs".into(),
        Work::Finished => format!("{who} just finished a run"),
        Work::Thinking => format!("{who} is thinking"),
        Work::Writing(Some(lang)) => format!("{who} is writing {lang}"),
        Work::Writing(None) => format!("{who} is writing code"),
        Work::Reading => format!("{who} is reading the code"),
        Work::Browsing => format!("{who} is searching the web"),
        Work::Running(Command::Test) => format!("{who} is running tests"),
        Work::Running(Command::Build) => format!("{who} is building"),
        Work::Running(Command::Push) => format!("{who} is shipping it"),
        Work::Running(Command::Other) => format!("{who} is in the terminal"),
        Work::Leading(1) => format!("{who} is leading a subagent"),
        Work::Leading(n) => format!("{who} is leading {n} subagents"),
        Work::Waiting => format!("{who} has a question for me"),
    }
}

fn scene(w: &Work) -> &'static str {
    match w {
        Work::Idle => "idle",
        Work::Thinking => "thinking",
        Work::Writing(_) => "writing",
        Work::Running(Command::Push) | Work::Finished => "shipped",
        Work::Running(_) => "running",
        Work::Reading | Work::Browsing => "searching",
        Work::Leading(_) => "swarm",
        Work::Waiting => "waiting",
    }
}

fn assets(s: &Snapshot, cfg: &Config) -> Assets {
    let url = |name| format!("{}/{name}.webp", cfg.artwork_url.trim_end_matches('/'));
    let (provider, badge) = names::provider(&s.driver);
    let model = names::model(&s.model);
    Assets {
        large_image: url(scene(&s.work)),
        large_text: "Vibing and building in T3 Code".into(),
        large_url: T3_URL,
        small_image: url(badge),
        small_text: clip(
            &match &s.effort {
                Some(e) => format!("{model} in {provider}, {e} effort"),
                None => format!("{model} in {provider}"),
            },
            128,
        ),
    }
}

/// Name and link of the current project, only if the config shares it.
fn shared(s: &Snapshot, cfg: &Config) -> Option<(String, Option<String>)> {
    let title = s.project.as_ref()?;
    let p = cfg.projects.get(title)?;
    let url = p
        .url
        .clone()
        .filter(|u| u.starts_with("https://") && u.len() <= 256);
    Some((p.name.clone().unwrap_or_else(|| title.clone()), url))
}

/// What the second line cycles through.
fn facts(s: &Snapshot, cfg: &Config) -> Vec<Fact> {
    let text = |t: String| Fact {
        text: t,
        ..Fact::default()
    };
    let mut v = Vec::new();
    if let Some((name, url)) = shared(s, cfg) {
        v.push(Fact {
            text: format!("Working on {name}"),
            url,
            size: None,
        });
    }
    if let Some((done, total)) = s.plan {
        v.push(Fact {
            text: "Step".into(),
            url: None,
            size: Some((done + 1, total)),
        });
    }
    if s.agents > 1 {
        v.push(text(format!("{} agents running", s.agents)));
    }
    if let Some(pct) = s.context.filter(|p| *p > 0) {
        v.push(text(format!("Context window {pct}% full")));
    }
    let t = &s.today;
    if t.tokens >= 1_000 {
        v.push(text(format!("{} tokens today", names::compact(t.tokens))));
    }
    if t.runs > 1 {
        v.push(text(format!("{} runs today", t.runs)));
    }
    // Edits made through a shell have no diff, so small totals would mislead.
    if t.added >= 100 {
        let (a, r) = (names::compact(t.added), names::compact(t.removed));
        v.push(text(format!("+{a} \u{2212}{r} lines today")));
    }
    if t.streak > 1 {
        v.push(text(format!("{} day streak", t.streak)));
    }
    v
}

/// Discord counts UTF-16 units and rejects the whole card when one is over.
fn clip(s: &str, max: usize) -> String {
    if s.encode_utf16().count() <= max {
        return s.into();
    }
    let mut used = 1;
    let kept = s.chars().take_while(|c| {
        used += c.len_utf16();
        used <= max
    });
    kept.chain(['…']).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Project, t3::Today};

    fn now() -> DateTime<Utc> {
        DateTime::from_timestamp(1_797_163_200, 0).unwrap()
    }
    fn snap(work: Work) -> Snapshot {
        Snapshot {
            work,
            model: "claude-opus-5-5".into(),
            driver: "claudeAgent".into(),
            effort: Some("high".into()),
            project: Some("secret-client".into()),
            since: Some(now() - chrono::Duration::minutes(5)),
            agents: 4,
            plan: Some((2, 7)),
            context: Some(38),
            today: Today {
                runs: 43,
                streak: 12,
                tokens: 1_250_000_000,
                added: 1204,
                removed: 332,
            },
        }
    }
    fn cfg() -> Config {
        Config {
            artwork_url: "https://art.example/".into(),
            idle_minutes: 30,
            ..Config::default()
        }
    }

    /// Every card the rotation can produce, as the JSON Discord would get.
    fn all(s: &Snapshot, c: &Config) -> String {
        (0..200)
            .filter_map(|i| compose(s, c, now() + chrono::Duration::seconds(i * BEAT)))
            .map(|a| serde_json::to_string(&a).unwrap())
            .collect()
    }

    #[test]
    fn projects_stay_private_until_shared() {
        let s = snap(Work::Writing(Some("Rust".into())));
        assert!(!all(&s, &cfg()).contains("secret-client"));

        let mut c = cfg();
        let p = Project {
            name: Some("Moon".into()),
            url: Some("https://moon.example".into()),
        };
        c.projects.insert("secret-client".into(), p);
        let out = all(&s, &c);
        assert!(out.contains("Working on Moon") && out.contains("See Moon"));
        assert!(!out.contains("secret-client"));
    }

    #[test]
    fn a_project_page_replaces_the_personal_button() {
        let button = Button {
            label: "My GitHub".into(),
            url: "https://github.com/me".into(),
        };
        let mut c = Config {
            button: Some(button),
            ..cfg()
        };
        let labels = |c: &Config| -> Vec<String> {
            let card = compose(&snap(Work::Thinking), c, now()).unwrap();
            card.buttons.into_iter().map(|b| b.label).collect()
        };
        assert_eq!(labels(&c), ["My GitHub", "Get T3 Code"]);
        let page = Project {
            name: Some("Moon".into()),
            url: Some("https://moon.example".into()),
        };
        c.projects.insert("secret-client".into(), page);
        assert_eq!(labels(&c), ["See Moon", "Get T3 Code"]);
    }

    #[test]
    fn the_rotation_shows_every_fact() {
        let out = all(&snap(Work::Thinking), &cfg());
        for fact in [
            "\"size\":[3,7]",
            "4 agents",
            "38%",
            "1.2B tokens",
            "43 runs",
            "+1.2K \u{2212}332",
            "12 day",
        ] {
            assert!(out.contains(fact), "{fact}");
        }
    }

    #[test]
    fn the_mood_grows_its_dots_then_gives_way_to_a_fact() {
        let start = now() - chrono::Duration::seconds(now().timestamp() % (BEAT * ROUND));
        let line = |c: &Config, i| {
            let at = start + chrono::Duration::seconds(i * BEAT);
            compose(&snap(Work::Thinking), c, at)
                .unwrap()
                .state
                .unwrap()
        };
        let l: Vec<String> = (0..5).map(|i| line(&cfg(), i)).collect();
        let mood = l[0].trim_end_matches('.');
        assert!(moods(&Work::Thinking).contains(&mood));
        assert_eq!(l[..3], [".", "..", "..."].map(|d| format!("{mood}{d}")));
        assert!(!l[3].ends_with('.') && l[3] == l[4]);

        let still = Config {
            animate: false,
            ..cfg()
        };
        assert!((0..5).all(|i| !line(&still, i).ends_with('.')));
    }

    #[test]
    fn rests_then_disappears() {
        let mut s = snap(Work::Idle);
        assert_eq!(compose(&s, &cfg(), now()).unwrap().details, "Between runs");
        s.since = Some(now() - chrono::Duration::minutes(31));
        assert!(compose(&s, &cfg(), now()).is_none());
        assert!(
            compose(
                &s,
                &Config {
                    idle_minutes: 0,
                    ..cfg()
                },
                now()
            )
            .is_some()
        );
    }

    #[test]
    fn long_names_are_clipped_to_discord_limits() {
        assert_eq!(clip("abcdef", 4), "abc…");
        assert_eq!(clip("🎮🎮🎮", 5).encode_utf16().count(), 5);
        assert_eq!(clip("abcd", 4), "abcd");
    }
}
