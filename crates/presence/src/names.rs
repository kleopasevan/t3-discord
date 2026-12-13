//! Turns internal ids into words a friend on Discord would recognise.

/// `anthropic/claude-opus-5-5` -> `Opus 5.5`, `gpt-6.1-sol` -> `GPT 6.1 Sol`.
pub fn model(id: &str) -> String {
    let base = id.rsplit('/').next().unwrap_or(id).to_lowercase();
    let mut words: Vec<String> = Vec::new();
    for part in base.split(['-', '_', ' ']).filter(|p| !p.is_empty()) {
        let digits = part.bytes().all(|b| b.is_ascii_digit());
        let noise = matches!(
            part,
            "claude" | "free" | "preview" | "latest" | "low" | "medium" | "high"
        );
        if noise || (digits && part.len() >= 6) {
            continue;
        }
        match words.last_mut() {
            Some(last) if digits && last.bytes().all(|b| b.is_ascii_digit() || b == b'.') => {
                *last = format!("{last}.{part}");
            }
            _ => words.push(word(part)),
        }
    }
    if words.is_empty() {
        "An agent".into()
    } else {
        words.join(" ")
    }
}

fn word(w: &str) -> String {
    match w {
        "gpt" => "GPT".into(),
        "glm" => "GLM".into(),
        "minimax" => "MiniMax".into(),
        "deepseek" => "DeepSeek".into(),
        "mimo" => "MiMo".into(),
        _ => {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect())
                .unwrap_or_default()
        }
    }
}

/// Display name and badge artwork for a T3 provider driver.
pub fn provider(driver: &str) -> (&'static str, &'static str) {
    match driver {
        "claudeAgent" => ("Claude Code", "claude"),
        "codex" => ("Codex", "codex"),
        "antigravity" | "gemini" => ("Antigravity", "gemini"),
        "opencode" => ("OpenCode", "opencode"),
        "cursor" | "cursorAgent" => ("Cursor", "cursor"),
        _ => ("T3 Code", "agent"),
    }
}

/// Language for a path, or `None` when the extension says nothing useful.
pub fn language(path: &str) -> Option<&'static str> {
    let file = path.rsplit(['/', '\\']).next()?;
    if file.eq_ignore_ascii_case("dockerfile") {
        return Some("a Dockerfile");
    }
    Some(match file.rsplit_once('.')?.1.to_lowercase().as_str() {
        "rs" => "Rust",
        "ts" | "mts" | "cts" => "TypeScript",
        "tsx" | "jsx" => "React",
        "js" | "mjs" | "cjs" => "JavaScript",
        "py" => "Python",
        "go" => "Go",
        "c" | "h" => "C",
        "cpp" | "cc" | "hpp" => "C++",
        "cs" => "C#",
        "java" => "Java",
        "kt" | "kts" => "Kotlin",
        "swift" => "Swift",
        "rb" => "Ruby",
        "php" => "PHP",
        "zig" => "Zig",
        "lua" => "Lua",
        "ex" | "exs" => "Elixir",
        "dart" => "Dart",
        "vue" => "Vue",
        "svelte" => "Svelte",
        "astro" => "Astro",
        "html" => "HTML",
        "css" | "scss" => "CSS",
        "sql" => "SQL",
        "sh" | "bash" | "zsh" | "ps1" => "shell scripts",
        "md" | "mdx" => "docs",
        "json" | "toml" | "yaml" | "yml" => "config",
        _ => return None,
    })
}

/// `1234567` -> `1.2M`. Rounds down, so a number is never overstated.
pub fn compact(n: u64) -> String {
    for (size, unit) in [(1_000_000_000, "B"), (1_000_000, "M"), (1_000, "K")] {
        if n >= size {
            let tenths = n / (size / 10);
            return match (tenths / 10, tenths % 10) {
                (whole, 0) => format!("{whole}{unit}"),
                (whole, _) if whole >= 100 => format!("{whole}{unit}"),
                (whole, tenth) => format!("{whole}.{tenth}{unit}"),
            };
        }
    }
    n.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_read_naturally() {
        for (id, name) in [
            ("claude-opus-5-5", "Opus 5.5"),
            ("anthropic/claude-fable-5-2", "Fable 5.2"),
            ("9router/ag/claude-opus-5-5-high", "Opus 5.5"),
            ("claude-haiku-5-5-20261001", "Haiku 5.5"),
            ("gpt-6.1-sol", "GPT 6.1 Sol"),
            ("gemini-4-neon", "Gemini 4 Neon"),
            ("opencode-go/deepseek-v4.1-flash", "DeepSeek V4.1 Flash"),
            ("opencode/glm-5.3-flash-free", "GLM 5.3 Flash"),
            ("", "An agent"),
        ] {
            assert_eq!(model(id), name, "{id}");
        }
    }

    #[test]
    fn numbers_round_down() {
        for (n, s) in [
            (999, "999"),
            (1_000, "1K"),
            (1_290, "1.2K"),
            (999_999, "999K"),
            (1_250_000_000, "1.2B"),
        ] {
            assert_eq!(compact(n), s);
        }
    }

    #[test]
    fn languages_from_paths() {
        assert_eq!(language(r"C:\code\app\main.rs"), Some("Rust"));
        assert_eq!(language("/srv/app/Dockerfile"), Some("a Dockerfile"));
        assert_eq!(language("/srv/app.d/LICENSE"), None);
    }
}
