//! Discord's local IPC: length-prefixed JSON over a named pipe (a Unix socket
//! elsewhere). https://docs.discord.com/developers/topics/rpc

use crate::card::Activity;
use serde_json::{Value, json};
use std::{
    fmt,
    io::{self, Read, Write},
};

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;
const MAX_FRAME: u32 = 1 << 20;

#[derive(Debug)]
pub enum Error {
    /// Discord is not running, or went away. Worth another try later.
    Offline(io::Error),
    /// Discord answered and said no. Trying the same thing again will not help.
    Refused(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Offline(e) => write!(f, "Discord is not reachable ({e})"),
            Error::Refused(why) => write!(f, "Discord refused: {why}"),
        }
    }
}
impl std::error::Error for Error {}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Offline(e)
    }
}

pub trait Pipe: Read + Write + Send {}
impl<T: Read + Write + Send> Pipe for T {}

pub struct Discord {
    pipe: Box<dyn Pipe>,
    nonce: u64,
}

#[cfg(windows)]
fn open() -> io::Result<Box<dyn Pipe>> {
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for i in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{i}");
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
        {
            Ok(f) => return Ok(Box::new(f)),
            // A busy pipe says more than the missing ones after it.
            Err(e) if e.kind() != io::ErrorKind::NotFound => last = e,
            Err(_) => {}
        }
    }
    Err(last)
}

#[cfg(unix)]
fn open() -> io::Result<Box<dyn Pipe>> {
    let base = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .find_map(std::env::var_os)
        .map_or_else(|| "/tmp".into(), std::path::PathBuf::from);
    for sub in ["", "app/com.discordapp.Discord", "snap.discord"] {
        for i in 0..10 {
            let path = base.join(sub).join(format!("discord-ipc-{i}"));
            if let Ok(s) = std::os::unix::net::UnixStream::connect(path) {
                return Ok(Box::new(s));
            }
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

impl Discord {
    /// Connects and returns the signed-in user's name.
    pub fn connect(application_id: &str) -> Result<(Discord, String), Error> {
        Discord::greet(open()?, application_id)
    }

    fn greet(pipe: Box<dyn Pipe>, application_id: &str) -> Result<(Discord, String), Error> {
        let mut d = Discord { pipe, nonce: 0 };
        d.send(HANDSHAKE, &json!({ "v": 1, "client_id": application_id }))?;
        let hello = d.receive()?;
        if hello["evt"] != "READY" {
            return Err(Error::Refused(reason(&hello)));
        }
        let user = hello["data"]["user"]["username"]
            .as_str()
            .unwrap_or("unknown")
            .into();
        Ok((d, user))
    }

    /// Replaces the card, or removes it with `None`.
    pub fn show(&mut self, activity: Option<&Activity>) -> Result<(), Error> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        self.send(
            FRAME,
            &json!({
                "cmd": "SET_ACTIVITY",
                "args": { "pid": std::process::id(), "activity": activity },
                "nonce": nonce,
            }),
        )?;
        loop {
            let reply = self.receive()?;
            if reply["nonce"] != nonce.as_str() {
                continue;
            }
            return match reply["evt"].as_str() {
                Some("ERROR") => Err(Error::Refused(reason(&reply))),
                _ => Ok(()),
            };
        }
    }

    fn send(&mut self, op: u32, body: &Value) -> io::Result<()> {
        let body = body.to_string();
        let len = u32::try_from(body.len()).map_err(io::Error::other)?;
        // One write per frame: Discord reads a split header as a broken frame.
        let mut frame = Vec::with_capacity(body.len() + 8);
        frame.extend(op.to_le_bytes());
        frame.extend(len.to_le_bytes());
        frame.extend(body.as_bytes());
        self.pipe.write_all(&frame)?;
        self.pipe.flush()
    }

    fn receive(&mut self) -> Result<Value, Error> {
        loop {
            let mut word = [0; 4];
            self.pipe.read_exact(&mut word)?;
            let op = u32::from_le_bytes(word);
            self.pipe.read_exact(&mut word)?;
            let len = u32::from_le_bytes(word);
            if len > MAX_FRAME {
                return Err(io::Error::from(io::ErrorKind::InvalidData).into());
            }
            let mut body = vec![0; len as usize];
            self.pipe.read_exact(&mut body)?;
            let body: Value = serde_json::from_slice(&body).map_err(io::Error::other)?;
            match op {
                PING => self.send(PONG, &body)?,
                CLOSE => return Err(Error::Refused(reason(&body))),
                _ => return Ok(body),
            }
        }
    }
}

fn reason(v: &Value) -> String {
    let m = &v["data"]["message"];
    m.as_str()
        .or(v["message"].as_str())
        .unwrap_or("no reason given")
        .into()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{os::unix::net::UnixStream, thread};

    fn read(s: &mut UnixStream) -> (u32, Value) {
        let mut head = [0; 8];
        s.read_exact(&mut head).unwrap();
        let len = u32::from_le_bytes(head[4..].try_into().unwrap());
        let mut body = vec![0; len as usize];
        s.read_exact(&mut body).unwrap();
        (
            u32::from_le_bytes(head[..4].try_into().unwrap()),
            serde_json::from_slice(&body).unwrap(),
        )
    }
    fn write(s: &mut UnixStream, op: u32, v: Value) {
        let body = v.to_string();
        s.write_all(&op.to_le_bytes()).unwrap();
        s.write_all(&(body.len() as u32).to_le_bytes()).unwrap();
        s.write_all(body.as_bytes()).unwrap();
    }

    #[test]
    fn greets_answers_pings_and_reports_refusals() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let fake = thread::spawn(move || {
            let (op, hello) = read(&mut theirs);
            assert_eq!((op, &hello["client_id"]), (HANDSHAKE, &json!("42")));
            write(
                &mut theirs,
                FRAME,
                json!({ "evt": "READY", "data": { "user": { "username": "someone" } } }),
            );

            let (_, set) = read(&mut theirs);
            write(&mut theirs, PING, json!({ "beat": 1 }));
            assert_eq!(read(&mut theirs), (PONG, json!({ "beat": 1 })));
            write(
                &mut theirs,
                FRAME,
                json!({ "evt": null, "nonce": set["nonce"] }),
            );

            let (_, set) = read(&mut theirs);
            assert!(set["args"]["activity"].is_null());
            write(
                &mut theirs,
                FRAME,
                json!({ "evt": "ERROR", "nonce": set["nonce"], "data": { "message": "nope" } }),
            );
        });
        let (mut d, user) = Discord::greet(Box::new(ours), "42").unwrap();
        assert_eq!(user, "someone");
        d.show(None).unwrap();
        assert!(matches!(d.show(None), Err(Error::Refused(m)) if m == "nope"));
        fake.join().unwrap();
        assert!(matches!(d.show(None), Err(Error::Offline(_))));
    }

    #[test]
    fn an_unknown_application_is_refused() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        write(
            &mut theirs,
            CLOSE,
            json!({ "code": 4000, "message": "Invalid Client ID" }),
        );
        assert!(
            matches!(Discord::greet(Box::new(ours), "1"), Err(Error::Refused(m)) if m == "Invalid Client ID")
        );
    }
}
