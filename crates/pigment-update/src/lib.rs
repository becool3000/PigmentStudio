//! Signed, in-place updates for Pigment Studio.
//!
//! A release carries a small manifest that names its package, size and SHA-256.
//! The manifest is signed with a key that never leaves the publisher's PC, so a
//! compromised download host cannot hand out a different program.

mod download;
mod install;

pub use download::{Feed, Staged};
pub use install::{clean_up, report_ready, Failure, READY_VARIABLE};

use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::{Deserialize, Serialize};

#[cfg(windows)]
pub const PROGRAM: &str = "pigment-studio-ink.exe";
#[cfg(not(windows))]
pub const PROGRAM: &str = "pigment-studio-ink";
#[cfg(windows)]
pub const MANIFEST: &str = "pigment-studio-update.json";
#[cfg(not(windows))]
pub const MANIFEST: &str = "pigment-studio-update-linux.json";
#[cfg(windows)]
pub const SIGNATURE: &str = "pigment-studio-update.json.minisig";
#[cfg(not(windows))]
pub const SIGNATURE: &str = "pigment-studio-update-linux.json.minisig";
pub const RELEASES_PAGE: &str = "https://github.com/becool3000/PigmentStudio/releases/latest";
const KEYS: &str = include_str!("../keys.txt");
const FORMAT: u32 = 1;
/// Far above any real package; stops a bad manifest from filling the disk.
const MAX_PACKAGE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub format: u32,
    pub version: Version,
    pub package: String,
    pub size: u64,
    pub sha256: String,
    /// The oldest Studio version whose saved paintings this release can open.
    pub opens_paintings_from: Version,
    /// Short plain-text lines for the update dialog.
    pub notes: Vec<String>,
}

impl Release {
    /// Trusts the manifest only after one of `keys` has verified the exact bytes.
    pub fn verify(manifest: &[u8], signature: &str, keys: &[PublicKey]) -> Result<Self, String> {
        let signature =
            Signature::decode(signature).map_err(|_| "The update signature is unreadable.")?;
        if !keys
            .iter()
            .any(|key| key.verify(manifest, &signature, false).is_ok())
        {
            return Err("The update is not signed by Pigment Studio's publisher.".into());
        }
        let release: Self = serde_json::from_slice(manifest)
            .map_err(|error| format!("The update description is unreadable. {error}"))?;
        release.validate()?;
        Ok(release)
    }

    fn validate(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err("This update needs a newer updater. Download it by hand.".into());
        }
        let plain_name = (self.package.ends_with(".zip") || self.package.ends_with(".tar.gz"))
            && self
                .package
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte));
        let valid_hash =
            self.sha256.len() == 64 && self.sha256.bytes().all(|byte| byte.is_ascii_hexdigit());
        if !plain_name || !valid_hash || self.size == 0 || self.size > MAX_PACKAGE_BYTES {
            return Err("The update description is invalid.".into());
        }
        Ok(())
    }

    pub fn is_newer_than(&self, current: &Version) -> bool {
        self.version.cmp_precedence(current).is_gt()
    }

    pub fn opens_paintings_of(&self, current: &Version) -> bool {
        self.opens_paintings_from.cmp_precedence(current).is_le()
    }
}

/// Public keys built into the program, one per line in `keys.txt`.
pub fn built_in_keys() -> Vec<PublicKey> {
    parse_keys(option_env!("PIGMENT_UPDATE_TEST_KEY").unwrap_or(KEYS))
}

/// True in builds that trust a throwaway key and may read a local feed.
pub fn is_test_build() -> bool {
    option_env!("PIGMENT_UPDATE_TEST_KEY").is_some()
}

fn parse_keys(text: &str) -> Vec<PublicKey> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| PublicKey::from_base64(line).ok())
        .collect()
}

#[cfg(test)]
mod tests;
