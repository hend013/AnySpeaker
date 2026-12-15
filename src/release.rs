//! Stable GitHub release metadata shared by both desktop front ends.
use crate::Result;
use semver::Version;
use serde::Deserialize;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const API: &str = "repos/hend013/AnySpeaker/releases";
pub const ARCHIVE: &str = "AnySpeaker-linux-x64.tar.gz";
// The desktop packages now include GTK, codecs and the audio tools.
pub const MAX_ARCHIVE: usize = 192 * 1024 * 1024;

#[derive(Clone, Copy)]
pub enum Access {
    Public,
    GitHubCli,
}

#[derive(Deserialize)]
pub struct Release {
    pub tag_name: String,
    draft: bool,
    prerelease: bool,
    pub assets: Vec<Asset>,
}

#[derive(Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    pub id: u64,
    pub size: usize,
    pub digest: Option<String>,
}

#[derive(Clone)]
pub struct Update {
    pub version: Version,
    pub asset: Asset,
    pub access: Access,
}

pub enum Check {
    NoAccess,
    Current(Version),
    Available(Update),
}

pub fn parse(bytes: &[u8], access: Access, filename: &str) -> Result<Check> {
    let release: Release = serde_json::from_slice(bytes)
        .map_err(|_| "GitHub returned incomplete release information.")?;
    let version = release
        .tag_name
        .strip_prefix('v')
        .and_then(|number| Version::parse(number).ok())
        .ok_or("The release has an invalid version number.")?;
    if release.draft || release.prerelease || !version.pre.is_empty() || !version.build.is_empty() {
        return Err("This release is not a stable AnySpeaker version.".into());
    }
    if version <= Version::parse(VERSION).unwrap() {
        return Ok(Check::Current(version));
    }
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == filename)
        .ok_or("This release has no download for this installation.")?;
    if !(1..=MAX_ARCHIVE).contains(&asset.size) || asset.id == 0 {
        return Err("The download has invalid file information.".into());
    }
    if !asset
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("GitHub did not provide a SHA-256 checksum for this download.".into());
    }
    Ok(Check::Available(Update {
        version,
        asset,
        access,
    }))
}
