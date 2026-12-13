//! Finds, checks and installs new releases from GitHub.
//!
//! A release carries the program and a small signature file. The signature's
//! trusted comment names the version, so reading that one file answers "is
//! there something new?" and nobody can pass an old release off as a new one.

use crate::desktop;
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use std::{fs, process::Command, time::Duration};
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Its private half only exists in the release workflow and the owner's backup.
const PUBLIC_KEY: &str = "RWQKIxlAgL1M2AemoIeAk03rvyjXwCUg0zXuaqI0Fb8vQDshf0vCXtZf";
const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
const MAX_PROGRAM: u64 = 64 << 20;

pub fn current() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("cargo checks the version")
}

/// Installs the latest release if it is newer. Returns its version, after which
/// the caller has to restart.
pub fn install_newer() -> Result<Option<Version>> {
    let web = agent();
    let signature = web
        .get(format!("{RELEASES}/latest/download/t3-discord.exe.minisig"))
        .call()?
        .body_mut()
        .read_to_string()?;
    let version = claimed_version(&signature)?;
    if version <= current() {
        return Ok(None);
    }
    let program = web
        .get(format!("{RELEASES}/download/v{version}/t3-discord.exe"))
        .call()?
        .body_mut()
        .with_config()
        .limit(MAX_PROGRAM)
        .read_to_vec()?;
    verify(&program, &signature)?;
    put_in_place(&program)?;
    Ok(Some(version))
}

fn agent() -> Agent {
    Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .timeout_connect(Some(Duration::from_secs(20)))
        .user_agent(concat!("t3-discord/", env!("CARGO_PKG_VERSION")))
        // The system's certificates: antivirus and company proxies add theirs.
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

/// The version in the trusted comment. Only true once `verify` agrees.
fn claimed_version(signature: &str) -> Result<Version> {
    let signature = Signature::decode(signature)?;
    let comment = signature.trusted_comment();
    let version = comment
        .strip_prefix("t3-discord ")
        .ok_or_else(|| format!("not a t3-discord signature: {comment:?}"))?;
    Ok(Version::parse(version)?)
}

fn verify(program: &[u8], signature: &str) -> Result<()> {
    PublicKey::from_base64(PUBLIC_KEY)?.verify(program, &Signature::decode(signature)?, false)?;
    Ok(())
}

fn put_in_place(program: &[u8]) -> Result<()> {
    let fresh = desktop::installed()
        .ok_or("updates need an installed copy")?
        .with_file_name("t3-discord.new.exe");
    fs::write(&fresh, program)?;
    // A release that cannot even start here must not replace one that does.
    let swapped = match Command::new(&fresh).arg("version").status() {
        Ok(s) if s.success() => desktop::replace_self(&fresh).map_err(Into::into),
        Ok(s) => Err(format!("the new release does not start ({s})").into()),
        Err(e) => Err(format!("the new release does not start ({e})").into()),
    };
    let tidied = fs::remove_file(&fresh);
    swapped.and(tidied.map_err(Into::into))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGRAM: &[u8] = include_bytes!("../testdata/program");
    const SIGNATURE: &str = include_str!("../testdata/program.minisig");

    #[test]
    fn accepts_what_the_release_key_signed() {
        assert_eq!(claimed_version(SIGNATURE).unwrap(), Version::new(9, 9, 9));
        verify(PROGRAM, SIGNATURE).unwrap();
    }

    #[test]
    fn rejects_a_changed_program_or_version() {
        verify(b"something else", SIGNATURE).unwrap_err();
        let renamed = SIGNATURE.replace("9.9.9", "10.0.0");
        assert_eq!(claimed_version(&renamed).unwrap(), Version::new(10, 0, 0));
        verify(PROGRAM, &renamed).unwrap_err();
    }
}
