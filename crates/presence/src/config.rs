use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::{ErrorKind, Write},
    path::PathBuf,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The public "T3 Code" application every copy shares. Not a secret.
const APPLICATION_ID: &str = "1581696771640397877";
/// The artwork of this exact version. A release tag never changes, so Discord,
/// which caches images by URL, always shows the pictures that belong to it.
const ARTWORK_URL: &str = concat!(
    "https://cdn.jsdelivr.net/gh/kleopasevan/t3-discord@v",
    env!("CARGO_PKG_VERSION"),
    "/art"
);
/// Written on first install. Everything in it is optional.
const TEMPLATE: &str = include_str!("../config.toml");

/// What `config.toml` may override.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Discord application that owns the activity. Its name is the game title.
    pub application_id: String,
    /// Public folder with the artwork. Discord downloads it from there.
    pub artwork_url: String,
    /// Clear the card after this long without a run. 0 keeps it up.
    pub idle_minutes: u32,
    /// Animate the second line: "Vibing." "Vibing.." "Vibing..." between facts.
    pub animate: bool,
    /// Install new releases by itself.
    pub auto_update: bool,
    /// Your own second button, such as a portfolio or GitHub profile. A shared
    /// project with a page takes its place while it is being worked on.
    pub button: Option<Button>,
    /// Projects that may be named, keyed by their title in T3 Code. Everything
    /// else stays anonymous.
    pub projects: BTreeMap<String, Project>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Button {
    pub label: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Project {
    /// Name to show instead of the T3 title.
    pub name: Option<String>,
    /// Public page. Adds a button and makes the project line clickable.
    pub url: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            application_id: APPLICATION_ID.into(),
            artwork_url: ARTWORK_URL.into(),
            idle_minutes: 30,
            animate: true,
            auto_update: true,
            button: None,
            projects: BTreeMap::new(),
        }
    }
}

/// Settings, log and lock live together here.
pub fn dir() -> Result<PathBuf> {
    let base = if cfg!(windows) {
        env::var_os("APPDATA").map(PathBuf::from)
    } else {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|h| h.join(".config")))
    };
    let dir = base
        .ok_or("no home folder for this user")?
        .join("t3-discord");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

impl Config {
    pub fn path() -> Result<PathBuf> {
        Ok(dir()?.join("config.toml"))
    }

    pub fn load() -> Result<Config> {
        let path = Config::path()?;
        match fs::read_to_string(&path) {
            Ok(s) => toml::from_str::<Config>(&s)
                .map_err(Into::into)
                .and_then(Config::checked)
                .map_err(|e| format!("{}: {e}", path.display()).into()),
            Err(e) if e.kind() == ErrorKind::NotFound => Config::default().checked(),
            Err(e) => Err(format!("{}: {e}", path.display()).into()),
        }
    }

    /// Gives people a file to edit, without touching one they already have.
    pub fn create() -> Result<PathBuf> {
        let path = Config::path()?;
        match File::create_new(&path) {
            Ok(mut f) => f.write_all(TEMPLATE.as_bytes())?,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        Ok(path)
    }

    fn checked(self) -> Result<Config> {
        let id = &self.application_id;
        if !(17..=20).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!(
                "{id:?} is not a Discord application id: it should be 17 to 20 digits"
            )
            .into());
        }
        let art = &self.artwork_url;
        if !art.is_empty() && !art.starts_with("https://") {
            return Err("artwork_url must start with https://".into());
        }
        if let Some(b) = &self.button
            && (b.label.is_empty() || !b.url.starts_with("https://") || b.url.len() > 512)
        {
            return Err("button needs a label and a url that starts with https://".into());
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn works_without_any_settings() {
        Config::default().checked().unwrap();
        let written: Config = toml::from_str(TEMPLATE).unwrap();
        assert_eq!(format!("{written:?}"), format!("{:?}", Config::default()));
    }

    #[test]
    fn every_option_in_the_template_is_real() {
        // Options are commented out as "#name = value", prose as "# text".
        let on: String = TEMPLATE
            .lines()
            .filter_map(|l| match l.strip_prefix('#') {
                Some(o) if o.starts_with(' ') || o.is_empty() => None,
                Some(o) => Some(format!("{o}\n")),
                None => Some(format!("{l}\n")),
            })
            .collect();
        let c: Config = toml::from_str(&on).unwrap();
        assert!(c.button.is_some() && c.projects.len() == 1);
    }
}
