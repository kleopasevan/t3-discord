#![windows_subsystem = "windows"]

mod card;
mod config;
mod desktop;
mod discord;
mod names;
mod t3;
#[cfg(windows)]
mod update;
mod work;
mod wsl;

use card::{Activity, compose};
use chrono::Utc;
use config::Config;
use discord::{Discord, Error as DiscordError};
use std::{
    fs::{self, File, TryLockError},
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, sleep},
    time::{Duration, Instant, SystemTime},
};
use t3::{Snapshot, T3};
use work::Work;
use wsl::Wsl;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const HELP: &str = "\
Shows what your T3 Code agents are doing on your Discord profile.

  t3-discord            Install or repair, then start. Same as double-clicking
  t3-discord run        Show the card until stopped (what sign-in does)
  t3-discord update     Install the latest release now
  t3-discord doctor     Check the settings, T3 Code and Discord
  t3-discord preview    Print the card it would show right now
  t3-discord uninstall  Stop and remove it
  t3-discord version    Print the version";

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How often T3 is read.
const TICK: Duration = Duration::from_secs(1);
/// Discord drops updates beyond five in twenty seconds.
const MIN_GAP: Duration = Duration::from_secs(5);
/// Re-sending the same card notices a Discord restart.
const REFRESH: Duration = Duration::from_secs(60);
const RETRY: Duration = Duration::from_secs(15);
/// Leaves sign-in alone, then looks for a release a few times a day.
const FIRST_UPDATE: Duration = Duration::from_secs(60);
const UPDATE: Duration = Duration::from_secs(6 * 60 * 60);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    // The background copy must not hold on to a terminal, which would end it
    // when closed, nor greet people with a message box at sign-in.
    if args == ["run"] {
        return match run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                log(&format!("stopped: {e}"));
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    // Inside WSL. The argument is the temporary copy that is running.
    if let ["read", copy @ ..] = args.as_slice() {
        for copy in copy {
            let _ = fs::remove_file(copy);
        }
        let mut source = None;
        let read = || read_local(&mut source).map_err(|e| e.to_string());
        return match wsl::serve(read, TICK) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    let terminal = desktop::attach_terminal();
    let done = match args.as_slice() {
        [] | ["install"] => install(),
        ["update"] => update(),
        ["preview"] => preview(),
        ["doctor"] => doctor(),
        ["uninstall"] => uninstall(),
        ["version" | "--version" | "-V"] => Ok(VERSION.into()),
        ["help" | "--help" | "-h"] => Ok(HELP.into()),
        _ => Err(format!("Unknown command.\n\n{HELP}").into()),
    };
    let quiet = args == ["version"];
    let (text, code) = match done {
        Ok(text) => {
            println!("{text}");
            (text, ExitCode::SUCCESS)
        }
        Err(e) => {
            eprintln!("{e}");
            (e.to_string(), ExitCode::FAILURE)
        }
    };
    if !terminal && !quiet {
        desktop::message(&text);
    }
    code
}

fn log(line: &str) {
    let Ok(dir) = config::dir() else { return };
    let path = dir.join("t3-discord.log");
    let full = fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024);
    let file = File::options()
        .create(true)
        .append(!full)
        .write(true)
        .truncate(full)
        .open(path);
    if let Ok(mut f) = file {
        // Nowhere left to report a failing log.
        let _ = writeln!(f, "{} {line}", Utc::now().format("%F %T"));
    }
}

/// Held for as long as the background process lives. `None` if one already is.
fn lock() -> Result<Option<File>> {
    let file = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(config::dir()?.join("lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

/// Asks a running copy to finish and waits for it.
fn stop_running() -> Result<()> {
    let flag = config::dir()?.join("stop");
    fs::write(&flag, "")?;
    let began = Instant::now();
    let free = loop {
        if lock()?.is_some() {
            break true;
        }
        if began.elapsed() > Duration::from_secs(20) {
            break false;
        }
        sleep(Duration::from_millis(200));
    };
    fs::remove_file(&flag).or_else(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Ok(())
        } else {
            Err(e)
        }
    })?;
    if free {
        Ok(())
    } else {
        Err("The running copy did not stop. End t3-discord in Task Manager.".into())
    }
}

fn install() -> Result<String> {
    Config::load()?;
    if desktop::installed().is_some() {
        stop_running()?;
    }
    desktop::install()?;
    let settings = Config::create()?;
    desktop::start()?;
    let checks: Vec<String> = checks().into_iter().map(|c| c.to_string()).collect();
    Ok(format!(
        "Installed. While T3 Code is open, your Discord profile shows what it is doing.\n\n\
         {}\n\nIt starts with Windows and updates itself. Settings:\n{}",
        checks.join("\n"),
        settings.display()
    ))
}

fn update() -> Result<String> {
    if !desktop::is_installed() {
        return Err("Only an installed copy can update. Run t3-discord to install it.".into());
    }
    Ok(match newer()? {
        Some(v) => {
            stop_running()?;
            desktop::start()?;
            format!("Updated to {v}.")
        }
        None => format!("{} is the latest version.", VERSION),
    })
}

#[cfg(windows)]
fn newer() -> Result<Option<String>> {
    Ok(update::install_newer()?.map(|v| v.to_string()))
}
#[cfg(not(windows))]
fn newer() -> Result<Option<String>> {
    Err("Updates only exist for Windows.".into())
}

fn uninstall() -> Result<String> {
    desktop::forget()?;
    stop_running()?;
    desktop::delete_program()?;
    Ok(format!(
        "Uninstalled. Your settings are still in {}",
        config::dir()?.display()
    ))
}

fn open_t3() -> Result<T3> {
    T3::open(&t3::data_dir().ok_or("no home folder for this user")?)
}

/// T3 Code in the system this process runs in.
fn read_local(source: &mut Option<T3>) -> Result<Option<Snapshot>> {
    let t3 = match source {
        Some(t) => t,
        None => source.insert(open_t3()?),
    };
    let read = t3.read(Utc::now());
    if read.is_err() {
        // Reopen next time: T3 may have moved to a new database.
        *source = None;
    }
    read
}

/// Every place T3 Code for Windows can keep its data.
#[derive(Default)]
struct Sources {
    local: Option<T3>,
    wsl: Wsl,
}

impl Sources {
    fn read(&mut self) -> Result<Option<Snapshot>> {
        let wsl = self.wsl.read();
        self.combine(wsl)
    }

    /// Waits for WSL to answer, for when there is only one chance.
    fn read_patiently(&mut self) -> Result<Option<Snapshot>> {
        let wsl = self.wsl.read_patiently();
        self.combine(wsl)
    }

    fn combine(&mut self, wsl: Option<wsl::Answer>) -> Result<Option<Snapshot>> {
        let Some(wsl) = wsl else {
            return read_local(&mut self.local);
        };
        let there = wsl.reading.map_err(Into::into);
        if wsl.only {
            return there;
        }
        // T3 can use both at once. Without data on Windows that is no problem.
        let here = read_local(&mut self.local).unwrap_or_default();
        if there.is_err() && here.is_some() {
            return Ok(here);
        }
        Ok(busier(there?, here))
    }
}

/// The one with something going on. The first if neither or both do.
fn busier(a: Option<Snapshot>, b: Option<Snapshot>) -> Option<Snapshot> {
    let rank = |s: &Option<Snapshot>| match s.as_ref().map(|s| &s.work) {
        None => 0,
        Some(Work::Idle) => 1,
        Some(Work::Finished) => 2,
        Some(_) => 3,
    };
    if rank(&b) > rank(&a) { b } else { a }
}

fn preview() -> Result<String> {
    let cfg = Config::load()?;
    let card = Sources::default()
        .read_patiently()?
        .and_then(|s| compose(&s, &cfg, Utc::now()));
    Ok(match card {
        Some(card) => serde_json::to_string_pretty(&card)?,
        None => "Nothing to show: T3 Code is closed or has been idle for a while.".into(),
    })
}

struct Check {
    name: &'static str,
    result: Result<String>,
}

impl std::fmt::Display for Check {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match &self.result {
            Ok(s) => write!(f, "{}: {s}", self.name),
            Err(e) => write!(f, "{}: PROBLEM, {e}", self.name),
        }
    }
}

fn checks() -> Vec<Check> {
    let cfg = Config::load();
    let id = cfg.as_ref().ok().map(|c| c.application_id.clone());
    let mut all = vec![
        Check {
            name: "Settings",
            result: cfg.map(|_| "fine".into()),
        },
        Check {
            name: "T3 Code",
            result: Sources::default().read_patiently().map(|s| match s {
                Some(s) => format!(
                    "open, {} agents running, {} runs today",
                    s.agents, s.today.runs
                ),
                None => "installed, not open right now".into(),
            }),
        },
    ];
    if let Some(id) = id {
        all.push(Check {
            name: "Discord",
            result: match Discord::connect(&id) {
                Ok((_, user)) => Ok(format!("connected as {user}")),
                Err(DiscordError::Offline(_)) => {
                    Ok("not open right now. It needs the desktop app, not the browser".into())
                }
                Err(e) => Err(e.into()),
            },
        });
    }
    all
}

fn doctor() -> Result<String> {
    let all = checks();
    let text = all.iter().map(|c| c.to_string()).collect::<Vec<_>>();
    let text = format!("t3-discord {}\n{}", VERSION, text.join("\n"));
    if all.iter().any(|c| c.result.is_err()) {
        Err(text.into())
    } else {
        Ok(text)
    }
}

fn run() -> Result<()> {
    let mut settings = Settings::open()?;
    let Some(lock) = lock()? else {
        return Err("Already running.".into());
    };
    let stop = config::dir()?.join("stop");
    log(&format!("started {}", VERSION));
    let updated = Arc::new(AtomicBool::new(false));
    if desktop::is_installed() {
        // After an update, Settings still lists the old version.
        if let Err(e) = desktop::list_in_settings() {
            log(&format!("could not refresh the entry in Settings: {e}"));
        }
        let updated = updated.clone();
        thread::spawn(move || keep_updated(&updated));
    }

    let mut sources = Sources::default();
    let mut sink = Sink::default();
    let mut trouble = String::new();
    while !stop.exists() && !updated.load(Ordering::Acquire) {
        if settings.refresh() {
            // Possibly another application, so start over with Discord.
            sink.clear();
            sink = Sink::default();
        }
        let cfg = &settings.current;
        let card = match read(&mut sources, cfg) {
            Ok(card) => {
                trouble.clear();
                card
            }
            Err(e) => {
                let e = e.to_string();
                if e != trouble {
                    log(&e);
                    trouble = e;
                }
                None
            }
        };
        sink.offer(&cfg.application_id, card);
        sleep(TICK);
    }
    sink.clear();
    if updated.load(Ordering::Acquire) && !stop.exists() {
        // The new copy needs the lock this one holds.
        drop(lock);
        desktop::start()?;
    } else {
        log("stopped on request");
    }
    Ok(())
}

/// Ends once a newer release is in place.
fn keep_updated(updated: &AtomicBool) {
    sleep(FIRST_UPDATE);
    loop {
        if Config::load().is_ok_and(|c| c.auto_update) {
            match newer() {
                Ok(Some(v)) => {
                    log(&format!("updated to {v}"));
                    return updated.store(true, Ordering::Release);
                }
                Ok(None) => {}
                Err(e) => log(&format!("could not update: {e}")),
            }
        }
        sleep(UPDATE);
    }
}

/// `config.toml`, picked up again whenever it is saved.
struct Settings {
    path: PathBuf,
    saved: Option<SystemTime>,
    current: Config,
}

impl Settings {
    fn open() -> Result<Settings> {
        let path = Config::path()?;
        Ok(Settings {
            saved: modified(&path),
            path,
            current: Config::load()?,
        })
    }

    /// True if the settings changed. A mistake in the file keeps the old ones.
    fn refresh(&mut self) -> bool {
        let saved = modified(&self.path);
        if saved == self.saved {
            return false;
        }
        self.saved = saved;
        match Config::load() {
            Ok(cfg) => {
                log("settings applied");
                self.current = cfg;
                true
            }
            Err(e) => {
                log(&e.to_string());
                false
            }
        }
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn read(sources: &mut Sources, cfg: &Config) -> Result<Option<Activity>> {
    Ok(sources.read()?.and_then(|s| compose(&s, cfg, Utc::now())))
}

/// Keeps Discord showing the latest card without flooding it.
#[derive(Default)]
struct Sink {
    link: Option<Discord>,
    shown: Option<Activity>,
    sent: Option<Instant>,
    failed: Option<Instant>,
    refusal: String,
}

impl Sink {
    fn offer(&mut self, id: &str, card: Option<Activity>) {
        let since = |t: Option<Instant>| t.map_or(Duration::MAX, |t| t.elapsed());
        if since(self.failed) < RETRY || since(self.sent) < MIN_GAP {
            return;
        }
        let stale = card.is_some() && since(self.sent) >= REFRESH;
        if card == self.shown && !stale {
            return;
        }
        match self.send(id, card.as_ref()) {
            Ok(()) => self.refusal.clear(),
            Err(e) => {
                let refused = matches!(e, DiscordError::Refused(_));
                let e = e.to_string();
                if refused && e != self.refusal {
                    log(&e);
                    self.refusal = e;
                }
                // Without a link the next try has to connect again.
                if !refused || self.link.is_none() {
                    self.link = None;
                    self.shown = None;
                    self.failed = Some(Instant::now());
                    return;
                }
            }
        }
        self.shown = card;
        self.sent = Some(Instant::now());
    }

    fn send(&mut self, id: &str, card: Option<&Activity>) -> std::result::Result<(), DiscordError> {
        let link = match &mut self.link {
            Some(l) => l,
            None => {
                let (link, user) = Discord::connect(id)?;
                log(&format!("connected to Discord as {user}"));
                self.link.insert(link)
            }
        };
        link.show(card)
    }

    fn clear(&mut self) {
        if let Some(link) = &mut self.link {
            // Discord also clears the card by itself when this process ends.
            let _ = link.show(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_the_busier_side() {
        let at = |work| {
            Some(Snapshot {
                work,
                model: String::new(),
                driver: String::new(),
                effort: None,
                project: None,
                since: None,
                agents: 0,
                plan: None,
                context: None,
                today: t3::Today::default(),
            })
        };
        let work = |s: Option<Snapshot>| s.unwrap().work;
        assert_eq!(
            work(busier(at(Work::Idle), at(Work::Reading))),
            Work::Reading
        );
        assert_eq!(
            work(busier(at(Work::Waiting), at(Work::Reading))),
            Work::Waiting
        );
        assert_eq!(work(busier(None, at(Work::Idle))), Work::Idle);
        assert!(busier(None, None).is_none());
    }
}
