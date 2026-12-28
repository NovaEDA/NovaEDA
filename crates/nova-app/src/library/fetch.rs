//! Getting a release from where it is published.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::Agent;

use super::{Halt, Phase, Progress};

/// The largest description that is read.
const LARGEST_NOTE: u64 = 64 << 10;

/// The largest packed library that is loaded.
const LARGEST: u64 = 2 << 30;

/// The most files and bytes that are unpacked.
const MOST_FILES: u64 = 1_000_000;
const MOST_BYTES: u64 = 20 << 30;

/// How long the longest load may take.
const LONGEST: Duration = Duration::from_secs(2 * 60 * 60);

/// What is published, as its description says.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Release {
    pub version: String,
    /// How many bytes the packed library has.
    pub size: u64,
    /// What they are checked with.
    pub sha256: String,
    /// How many files are in it.
    pub files: u64,
    /// How many bytes those have.
    pub unpacked: u64,
}

impl Release {
    /// Reads a description, and checks what is used of it.
    fn read(text: &str) -> Result<Self, String> {
        let release: Release = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let is_plain = |sign: char| sign.is_ascii_alphanumeric() || matches!(sign, '.' | '-');
        let version = &release.version;
        // It becomes the name of a folder and a part of an address.
        if version.is_empty() || version.len() > 64 || !version.chars().all(is_plain) {
            return Err(format!("{version:?} is no version"));
        }
        let is_too_large =
            release.size > LARGEST || release.files > MOST_FILES || release.unpacked > MOST_BYTES;
        match is_too_large {
            true => Err("the library is too large".into()),
            false => Ok(release),
        }
    }
}

/// Where releases are published.
pub(super) struct Source<'a> {
    address: &'a str,
    agent: Agent,
}

impl<'a> Source<'a> {
    pub(super) fn new(address: &'a str) -> Self {
        let agent = Agent::config_builder()
            // Not led to where it could be changed on the way.
            .https_only(address.starts_with("https:"))
            .user_agent("Nova")
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_recv_body(Some(LONGEST))
            .build()
            .new_agent();
        Source { address, agent }
    }

    /// What the newest release is.
    pub(super) fn newest(&self) -> Result<Release, String> {
        let address = format!("{}/latest/download/library.json", self.address);
        let text = (self.agent.get(&address).call())
            .and_then(|mut answer| {
                let body = answer.body_mut().with_config().limit(LARGEST_NOTE);
                body.read_to_string()
            })
            .map_err(|error| format!("{address}: {error}"))?;
        Release::read(&text).map_err(|error| format!("{address}: {error}"))
    }

    /// Writes the packed library of a release to a new file.
    pub(super) fn fetch(
        &self,
        release: &Release,
        file: &Path,
        progress: &Progress,
    ) -> Result<(), Halt> {
        progress.begin(Phase::Loading, release.size);
        let version = &release.version;
        let address = format!("{}/download/{version}/library.tar.zst", self.address);
        let failed = |error: &dyn std::fmt::Display| Halt::Failed(format!("{address}: {error}"));
        let shown = |error: std::io::Error| Halt::Failed(format!("{}: {error}", file.display()));

        let answer = (self.agent.get(&address).call()).map_err(|error| failed(&error))?;
        // One more than there should be, to see if there is more.
        let body = answer.into_body().into_with_config();
        let mut body = body.limit(LARGEST).reader().take(release.size + 1);
        let mut written = File::create_new(file).map_err(shown)?;
        let (mut hash, mut size) = (Sha256::new(), 0);
        let mut bytes = vec![0; 64 << 10];
        loop {
            let count = body.read(&mut bytes).map_err(|error| failed(&error))?;
            if count == 0 {
                break;
            }
            hash.update(&bytes[..count]);
            written.write_all(&bytes[..count]).map_err(shown)?;
            size += count as u64;
            progress.add(count as u64)?;
        }
        let hash: String = (hash.finalize().iter())
            .map(|byte| format!("{byte:02x}"))
            .collect();
        match size == release.size && hash.eq_ignore_ascii_case(&release.sha256) {
            true => Ok(()),
            false => Err(failed(&"it did not arrive as it was sent")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_is_only_used_if_it_can_be() {
        let text = |version: &str, size: u64| {
            format!(
                r#"{{"version": "{version}", "size": {size}, "sha256": "", "files": 1, "unpacked": 1}}"#
            )
        };
        assert_eq!(Release::read(&text("2026.12.27-1", 9)).unwrap().size, 9);
        for version in ["", "../up", "a/b", "a b", "a\\\\b", "1:2"] {
            assert!(Release::read(&text(version, 9)).is_err(), "{version}");
        }
        assert!(Release::read(&text("1", LARGEST + 1)).is_err());
        assert!(Release::read("{}").is_err());
    }
}
