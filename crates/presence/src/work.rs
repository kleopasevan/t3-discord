//! What an agent is doing right now, judged from its latest turn items.

use crate::names::language;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum Work {
    Idle,
    Thinking,
    Writing(Option<Cow<'static, str>>),
    Running(Command),
    Reading,
    Browsing,
    Leading(usize),
    Waiting,
    Finished,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub enum Command {
    Test,
    Build,
    Push,
    Other,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub kind: String,
    pub live: bool,
    /// Seconds since T3 last touched it.
    pub age: i64,
    /// Tool name, command line or file name, depending on `kind`. Only ever
    /// used to pick a category: it must not reach the card.
    pub detail: String,
}

/// Agents alternate between a second of thinking and a second of tools. Looking
/// at a short window and ranking what is in it stops the card from flickering.
const WINDOW: i64 = 25;

pub fn classify(items: &[Item], subagents: usize) -> Work {
    if subagents > 0 {
        return Work::Leading(subagents);
    }
    items
        .iter()
        .filter(|i| i.live || i.age <= WINDOW)
        .filter_map(rank)
        // `max_by_key` keeps the last of equals; items arrive newest first.
        .rev()
        .max_by_key(|(score, _)| *score)
        .map_or(Work::Thinking, |(_, w)| w)
}

fn rank(i: &Item) -> Option<(u8, Work)> {
    let work = match i.kind.as_str() {
        "file_change" => Work::Writing(language(&i.detail).map(Cow::Borrowed)),
        "web_search" => Work::Browsing,
        "file_search" => Work::Reading,
        "command_execution" => shell(&i.detail),
        "dynamic_tool" => tool(&i.detail)?,
        _ => return None,
    };
    let score = match work {
        Work::Running(Command::Push) => 6,
        Work::Writing(_) => 5,
        Work::Running(Command::Test | Command::Build) => 4,
        Work::Browsing => 3,
        Work::Running(Command::Other) => 2,
        _ => 1,
    };
    // Something still in flight outranks anything already done.
    Some((score + if i.live { 10 } else { 0 }, work))
}

fn tool(name: &str) -> Option<Work> {
    let n = name.to_lowercase();
    let has = |s: &str| n.contains(s);
    if has("websearch")
        || has("webfetch")
        || has("web_search")
        || has("web_fetch")
        || has("preview_")
    {
        Some(Work::Browsing)
    } else if n.starts_with("read") || has("grep") || has("glob") || has("pull_request_read") {
        Some(Work::Reading)
    } else if has("pull_request_create") || has("pull_request_merge") {
        Some(Work::Running(Command::Push))
    } else {
        None
    }
}

fn shell(line: &str) -> Work {
    let l = line.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| l.contains(w));
    if has(&["git push", "gh pr create", "gh pr merge", "gh release"]) {
        return Work::Running(Command::Push);
    }
    // Agents with shell access often write files with heredocs, several at a
    // time. Name the code among them rather than the manifest next to it.
    if l.contains("cat >") && l.contains("<<") {
        let mut langs = line.split("cat >").skip(1).filter_map(|rest| {
            let path = rest
                .trim_start_matches(['>', ' '])
                .split_whitespace()
                .next()?;
            language(path.trim_matches(['"', '\'']))
        });
        let first = langs.next();
        let code = first
            .into_iter()
            .chain(langs)
            .find(|l| !matches!(*l, "config" | "docs"));
        return Work::Writing(code.or(first).map(Cow::Borrowed));
    }
    if has(&["sed -i", "apply_patch", "git apply"]) {
        return Work::Writing(None);
    }
    if has(&[
        "cargo test",
        "nextest",
        "pytest",
        "vitest",
        "jest",
        "go test",
        "playwright test",
        " test",
    ]) {
        return Work::Running(Command::Test);
    }
    if has(&[
        "cargo build",
        "cargo check",
        "cargo clippy",
        "tsc",
        " build",
        "cmake",
        "make ",
        "docker build",
    ]) {
        return Work::Running(Command::Build);
    }
    let first = l.split_whitespace().next().unwrap_or("");
    if matches!(
        first,
        "rg" | "grep" | "ls" | "cat" | "head" | "tail" | "find" | "sed" | "tree" | "wc"
    ) {
        return Work::Reading;
    }
    Work::Running(Command::Other)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, live: bool, age: i64, detail: &str) -> Item {
        Item {
            kind: kind.into(),
            live,
            age,
            detail: detail.into(),
        }
    }

    #[test]
    fn a_recent_edit_beats_the_thinking_around_it() {
        let items = [
            item("reasoning", true, 0, ""),
            item("dynamic_tool", false, 3, "Read"),
            item("file_change", false, 12, "src/app.tsx"),
        ];
        assert_eq!(classify(&items, 0), Work::Writing(Some("React".into())));
    }

    #[test]
    fn newest_wins_between_equals() {
        let items = [
            item("file_change", false, 1, "a.rs"),
            item("file_change", false, 9, "b.py"),
        ];
        assert_eq!(classify(&items, 0), Work::Writing(Some("Rust".into())));
    }

    #[test]
    fn old_items_fall_back_to_thinking() {
        assert_eq!(
            classify(&[item("file_change", false, 90, "a.rs")], 0),
            Work::Thinking
        );
        assert_eq!(classify(&[], 0), Work::Thinking);
    }

    #[test]
    fn a_long_command_stays_visible() {
        let items = [item(
            "command_execution",
            true,
            600,
            "cargo test --workspace",
        )];
        assert_eq!(classify(&items, 0), Work::Running(Command::Test));
    }

    #[test]
    fn shell_lines() {
        assert_eq!(
            shell("cat > src/main.rs <<'E'\nfn main(){}"),
            Work::Writing(Some("Rust".into()))
        );
        assert_eq!(
            shell("cd app && git push origin main"),
            Work::Running(Command::Push)
        );
        assert_eq!(shell("rg -n todo src"), Work::Reading);
        assert_eq!(shell("cat >"), Work::Reading);
        assert_eq!(shell("pnpm build"), Work::Running(Command::Build));
    }

    #[test]
    fn subagents_lead() {
        assert_eq!(classify(&[], 3), Work::Leading(3));
    }
}
