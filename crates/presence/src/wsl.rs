//! T3 Code for Windows can run its server inside WSL, where its data is out of
//! reach: SQLite cannot follow a live database across the WSL file share. So
//! this program's Linux build runs next to that server and sends back what it
//! reads, one JSON line a second.

use crate::{
    desktop,
    t3::{self, Snapshot},
};
use serde::Deserialize;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread::{self, sleep},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
/// What one line carries. `None` while T3 Code is closed.
pub type Reading = std::result::Result<Option<Snapshot>, String>;

/// The Linux build. Empty unless the build was given one, see `build.rs`.
const READER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/reader"));
const RETRY: Duration = Duration::from_secs(15);
/// Silence this long means the reader is gone or stuck.
const SILENCE: Duration = Duration::from_secs(15);
/// The first line may have to wait for a login shell.
const FIRST: Duration = Duration::from_secs(60);

/// The part of T3's `desktop-settings.json` about WSL.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
struct Desktop {
    wsl_backend_enabled: Option<bool>,
    /// How older versions stored the same choice.
    wsl_mode: Option<String>,
    /// The default distro if not set.
    wsl_distro: Option<String>,
    wsl_only: bool,
}

impl Desktop {
    fn load() -> Desktop {
        t3::data_dir()
            .and_then(|d| fs::read_to_string(d.join("desktop-settings.json")).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn uses_wsl(&self) -> bool {
        self.wsl_backend_enabled
            .unwrap_or(self.wsl_mode.as_deref() == Some("wsl"))
    }
}

#[derive(Default)]
pub struct Wsl {
    link: Option<Link>,
    failed: Option<Instant>,
}

pub struct Answer {
    pub reading: Reading,
    /// T3 runs nothing on Windows itself, so there is no point in looking.
    pub only: bool,
}

impl Wsl {
    /// `None` if T3 Code does not use WSL.
    pub fn read(&mut self) -> Option<Answer> {
        let desktop = Desktop::load();
        if !desktop.uses_wsl() {
            self.link = None;
            return None;
        }
        let only = desktop.wsl_only;
        let reading = self.ask(desktop.wsl_distro);
        Some(Answer { reading, only })
    }

    /// Like `read`, but gives a new link the time to answer.
    pub fn read_patiently(&mut self) -> Option<Answer> {
        loop {
            let answer = self.read()?;
            match &self.link {
                Some(l) if l.last().is_none() => sleep(Duration::from_millis(100)),
                _ => return Some(answer),
            }
        }
    }

    fn ask(&mut self, distro: Option<String>) -> Reading {
        // Asking starts WSL and keeps it running, so only while T3 does too.
        if !desktop::t3_is_open() {
            self.link = None;
            self.failed = None;
            return Ok(None);
        }
        if self.link.as_ref().is_some_and(|l| l.distro != distro) {
            self.link = None;
        }
        if self.link.is_none() {
            if self.failed.is_some_and(|t| t.elapsed() < RETRY) {
                return Ok(None);
            }
            self.link = Some(Link::start(distro));
        }
        let link = self.link.as_ref().expect("just set");
        let problem = match link.last() {
            None if link.began.elapsed() < FIRST => return Ok(None),
            None => "the reader in WSL did not answer".into(),
            Some((_, Line::Broken(why))) => why,
            Some((at, _)) if at.elapsed() > SILENCE => "the reader in WSL went silent".into(),
            Some((_, Line::Read(reading))) => return reading,
        };
        self.link = None;
        self.failed = Some(Instant::now());
        Err(problem)
    }
}

#[derive(Clone)]
enum Line {
    Read(Reading),
    Broken(String),
}

#[derive(Default)]
struct Shared {
    last: Option<(Instant, Line)>,
    child: Option<Child>,
    closed: bool,
}

/// A reader in one distro. Dropping it ends the reader.
struct Link {
    distro: Option<String>,
    began: Instant,
    shared: Arc<Mutex<Shared>>,
}

fn held(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Link {
    fn start(distro: Option<String>) -> Link {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (theirs, name) = (shared.clone(), distro.clone());
        thread::spawn(move || {
            let why = match follow(name.as_deref(), &theirs) {
                Ok(()) => "the reader in WSL stopped".into(),
                Err(e) => e.to_string(),
            };
            held(&theirs).last = Some((Instant::now(), Line::Broken(why)));
        });
        Link {
            distro,
            began: Instant::now(),
            shared,
        }
    }

    fn last(&self) -> Option<(Instant, Line)> {
        held(&self.shared).last.clone()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let mut shared = held(&self.shared);
        shared.closed = true;
        if let Some(child) = &mut shared.child {
            // Fails if it already ended. The reader itself stops once it
            // cannot write any more.
            let _ = child.kill();
        }
    }
}

/// Runs `script` in the distro. The script must not contain double quotes or
/// backslashes: `wsl.exe` has its own idea of those.
fn in_wsl(distro: Option<&str>, script: &str) -> Command {
    let mut wsl = Command::new(desktop::system_program("wsl.exe"));
    if let Some(name) = distro {
        wsl.args(["-d", name]);
    }
    // --exec skips the user's shell, which would expand the script's variables.
    wsl.args(["--exec", "sh", "-c", script]);
    // Its own messages are UTF-16 otherwise.
    wsl.env("WSL_UTF8", "1");
    wsl.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    desktop::without_window(&mut wsl);
    wsl
}

/// Copies the reader into the distro and stores what it says until it ends.
fn follow(distro: Option<&str>, shared: &Mutex<Shared>) -> Result<()> {
    if READER.is_empty() {
        return Err("this build cannot read T3 Code inside WSL. Use a released version".into());
    }
    // The reader deletes this file as soon as it runs.
    let file = format!(".cache/t3-discord-{}", std::process::id());
    let mut copy = in_wsl(
        distro,
        &format!("cd && umask 077 && mkdir -p .cache && cat > {file} && chmod 700 {file}"),
    )
    .stdin(Stdio::piped())
    .spawn()
    .map_err(|e| format!("WSL does not start: {e}"))?;
    let sent = copy.stdin.take().expect("stdin is piped").write_all(READER);
    let done = copy.wait_with_output()?;
    if !done.status.success() || sent.is_err() {
        let why = [done.stdout, done.stderr].concat();
        return Err(format!("WSL: {}", String::from_utf8_lossy(&why).trim()).into());
    }

    // A login shell, because that is where T3 takes T3CODE_HOME from.
    let mut child = in_wsl(
        distro,
        &format!(
            "cd && if command -v bash > /dev/null; \
             then exec bash -lc 'cd && exec ./{file} read {file}'; \
             else exec ./{file} read {file}; fi"
        ),
    )
    .spawn()?;
    let out = child.stdout.take().expect("stdout is piped");
    let mut err = child.stderr.take().expect("stderr is piped");
    {
        let mut shared = held(shared);
        if shared.closed {
            child.kill()?;
            return Ok(());
        }
        shared.child = Some(child);
    }
    let complaints = thread::spawn(move || {
        let mut s = Vec::new();
        // What was read before a failure is still worth showing.
        let _ = err.by_ref().take(4096).read_to_end(&mut s);
        let _ = std::io::copy(&mut err, &mut std::io::sink());
        s
    });
    let mut answered = false;
    for line in BufReader::new(out).lines() {
        // A login shell may print greetings first.
        if let Ok(reading) = serde_json::from_str::<Reading>(&line?) {
            answered = true;
            held(shared).last = Some((Instant::now(), Line::Read(reading)));
        }
    }
    let child = held(shared).child.take();
    if let Some(mut child) = child {
        child.wait()?;
    }
    let complaints = complaints.join().unwrap_or_default();
    if answered {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&complaints);
    Err(format!("the reader in WSL does not run: {}", why.trim()).into())
}

/// The other side: what runs inside WSL. Ends when nobody listens any more.
pub fn serve(mut read: impl FnMut() -> Reading, pause: Duration) -> Result<()> {
    let mut out = std::io::stdout().lock();
    loop {
        let line = serde_json::to_string(&read())?;
        if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
            return Ok(());
        }
        sleep(pause);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desktop(json: &str) -> Desktop {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn finds_the_wsl_choice_in_t3_settings() {
        let d = desktop(r#"{"wslBackendEnabled":true,"wslDistro":"Ubuntu","theme":"dark"}"#);
        assert!(d.uses_wsl() && !d.wsl_only);
        assert_eq!(d.wsl_distro.as_deref(), Some("Ubuntu"));
        assert!(desktop(r#"{"wslMode":"wsl","wslDistro":null}"#).uses_wsl());
        assert!(!desktop(r#"{"wslMode":"wsl","wslBackendEnabled":false}"#).uses_wsl());
        assert!(!desktop("{}").uses_wsl());
    }
}
