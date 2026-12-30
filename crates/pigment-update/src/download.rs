use crate::{built_in_keys, is_test_build, Release, MANIFEST, PROGRAM, SIGNATURE};
use minisign_verify::PublicKey;
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    time::Duration,
};
use tempfile::TempDir;

pub(crate) const RELEASES: &str = "https://github.com/becool3000/PigmentStudio/releases";
pub(crate) const WORK_FOLDER: &str = ".pigment-update";
const MAX_UNPACKED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Where releases come from, laid out like GitHub Releases.
#[derive(Clone)]
pub struct Feed {
    pub(crate) base: String,
    pub(crate) keys: Vec<PublicKey>,
    pub(crate) https_only: bool,
}

impl Feed {
    /// Returns `None` until a public key has been added to `keys.txt`.
    pub fn official() -> Option<Self> {
        let keys = built_in_keys();
        if keys.is_empty() {
            return None;
        }
        if is_test_build() {
            let base = std::env::var("PIGMENT_UPDATE_FEED").ok()?;
            return Some(Self::new(base, keys, false));
        }
        Some(Self::new(RELEASES.into(), keys, true))
    }

    pub(crate) fn new(base: String, keys: Vec<PublicKey>, https_only: bool) -> Self {
        Self {
            base,
            keys,
            https_only,
        }
    }

    fn agent(&self) -> ureq::Agent {
        ureq::Agent::config_builder()
            .https_only(self.https_only)
            .user_agent("pigment-studio-update")
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .into()
    }

    /// Returns the published release when it is newer than `current`.
    pub fn check(&self, current: &Version) -> Result<Option<Release>, String> {
        let agent = self.agent();
        let fetch = |name: &str| {
            agent
                .get(format!("{}/latest/download/{name}", self.base))
                .call()
                .and_then(|mut reply| {
                    reply
                        .body_mut()
                        .with_config()
                        .limit(64 * 1024)
                        .read_to_vec()
                })
        };
        let manifest = match fetch(MANIFEST) {
            Ok(manifest) => manifest,
            // Releases made before the updater have no manifest.
            Err(ureq::Error::StatusCode(404)) => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
        let signature = fetch(SIGNATURE).map_err(|error| error.to_string())?;
        let signature =
            String::from_utf8(signature).map_err(|_| "The update signature is unreadable.")?;
        let release = Release::verify(&manifest, &signature, &self.keys)?;
        Ok(release.is_newer_than(current).then_some(release))
    }

    /// Downloads, verifies and unpacks a release beside the installed program.
    /// Nothing the installed version uses is touched. `progress` receives the
    /// bytes so far and returns false to cancel.
    pub fn download(
        &self,
        release: &Release,
        folder: &Path,
        mut progress: impl FnMut(u64) -> bool,
    ) -> Result<Staged, String> {
        let mut staged = Staged::prepare(release, folder)?;
        let is_tar_gz = release.package.ends_with(".tar.gz");
        let archive = staged
            .work
            .path()
            .join(if is_tar_gz { "package.tar.gz" } else { "package.zip" });
        let url = format!(
            "{}/download/v{}/{}",
            self.base, release.version, release.package
        );
        let reply = self
            .agent()
            .get(url)
            .call()
            .map_err(|error| format!("The download failed. {error}"))?;
        let mut body = reply.into_body().into_reader();
        let mut file = File::create(&archive).map_err(disk)?;
        let mut hash = Sha256::new();
        let mut received = 0;
        let mut buffer = vec![0; 64 * 1024];
        loop {
            let count = body
                .read(&mut buffer)
                .map_err(|error| format!("The download was interrupted. {error}"))?;
            if count == 0 {
                break;
            }
            received += count as u64;
            if received > release.size {
                return Err("The download is larger than expected.".into());
            }
            hash.update(&buffer[..count]);
            file.write_all(&buffer[..count]).map_err(disk)?;
            if !progress(received) {
                return Err("The download was canceled.".into());
            }
        }
        if received != release.size {
            return Err("The download was interrupted.".into());
        }
        if !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(&release.sha256) {
            return Err("The download does not match the published version.".into());
        }
        file.sync_all().map_err(disk)?;
        drop(file);
        staged.files = if is_tar_gz {
            unpack_tar_gz(&archive, &staged.new_files())?
        } else {
            unpack(&archive, &staged.new_files())?
        };
        Ok(staged)
    }
}

/// A verified release waiting beside the installed program. Dropping it deletes it.
pub struct Staged {
    pub release: Release,
    pub(crate) folder: PathBuf,
    pub(crate) files: Vec<PathBuf>,
    // Declared before the lock so the files are gone when the lock is released.
    pub(crate) work: TempDir,
    pub(crate) _lock: File,
}

impl Staged {
    fn prepare(release: &Release, folder: &Path) -> Result<Self, String> {
        let root = folder.join(WORK_FOLDER);
        fs::create_dir_all(&root).map_err(|error| match error.kind() {
            io::ErrorKind::PermissionDenied => {
                "Studio can't write to its own folder. Download the new version instead.".into()
            }
            _ => disk(error),
        })?;
        let lock = lock(&root).map_err(|_| "Another update is already running.")?;
        let work = tempfile::Builder::new()
            .prefix("update-")
            .tempdir_in(&root)
            .map_err(disk)?;
        Ok(Self {
            release: release.clone(),
            folder: folder.to_owned(),
            files: Vec::new(),
            work,
            _lock: lock,
        })
    }

    pub(crate) fn new_files(&self) -> PathBuf {
        self.work.path().join("new")
    }
}

/// Holds the update folder for one process; the OS releases it if that process dies.
pub(crate) fn lock(root: &Path) -> io::Result<File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    let file = options.open(root.join("lock"))?;
    #[cfg(not(windows))]
    file.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => {
            io::Error::new(io::ErrorKind::WouldBlock, "Update lock is already held")
        }
        std::fs::TryLockError::Error(error) => error,
    })?;
    Ok(file)
}

fn unpack(archive: &Path, target: &Path) -> Result<Vec<PathBuf>, String> {
    let damaged = |error: zip::result::ZipError| format!("The update package is damaged. {error}");
    let mut archive = zip::ZipArchive::new(File::open(archive).map_err(disk)?).map_err(damaged)?;
    let mut files = Vec::new();
    let mut room = MAX_UNPACKED_BYTES;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(damaged)?;
        if entry.is_dir() {
            continue;
        }
        let path = safe_path(entry.name()).ok_or("The update package has an unsafe file name.")?;
        let destination = target.join(&path);
        fs::create_dir_all(destination.parent().unwrap_or(target)).map_err(disk)?;
        let mut file = File::create_new(&destination).map_err(disk)?;
        let written = io::copy(&mut entry.by_ref().take(room + 1), &mut file).map_err(disk)?;
        room = room
            .checked_sub(written)
            .ok_or("The update package is too large.")?;
        files.push(path);
    }
    if !files.iter().any(|path| path == Path::new(PROGRAM)) {
        return Err("The update package has no Studio program.".into());
    }
    #[cfg(unix)]
    ensure_executable(&target.join(PROGRAM))?;
    Ok(files)
}

#[cfg(not(windows))]
pub(crate) fn unpack_tar_gz(archive: &Path, target: &Path) -> Result<Vec<PathBuf>, String> {
    let damaged = |error: io::Error| format!("The update package is damaged. {error}");
    let file = File::open(archive).map_err(disk)?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    let mut raw_entries: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let mut room = MAX_UNPACKED_BYTES;
    for entry in tar.entries().map_err(damaged)? {
        let mut entry = entry.map_err(damaged)?;
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            continue;
        }
        if !kind.is_file() {
            return Err("The update package contains an unsupported file type.".into());
        }
        let raw_path = entry.path().map_err(damaged)?.into_owned();
        let path_str = raw_path
            .to_str()
            .ok_or("The update package has an unsafe file name.")?;
        let path = safe_path(path_str).ok_or("The update package has an unsafe file name.")?;
        let mut bytes = Vec::new();
        let written = io::copy(&mut entry.by_ref().take(room + 1), &mut bytes).map_err(damaged)?;
        room = room
            .checked_sub(written)
            .ok_or("The update package is too large.")?;
        raw_entries.push((path, bytes));
    }

    // Strip a single wrapping top-level directory (e.g. pigment-studio-v0.7.6-linux-x86_64/)
    // so both flat and wrapped tarballs install directly into the target folder.
    let strip_prefix = {
        let mut tops = raw_entries
            .iter()
            .filter_map(|(path, _)| path.components().next().map(|c| c.as_os_str().to_owned()));
        let first = tops.next();
        let all_multi = raw_entries
            .iter()
            .all(|(path, _)| path.components().count() >= 2);
        match first {
            Some(prefix) if all_multi && tops.all(|t| t == prefix) => Some(prefix),
            _ => None,
        }
    };

    let mut files = Vec::with_capacity(raw_entries.len());
    for (raw_path, bytes) in raw_entries {
        let path = match &strip_prefix {
            Some(prefix) => raw_path
                .strip_prefix(prefix)
                .map_err(|_| "The update package has an unsafe file name.")?
                .to_path_buf(),
            None => raw_path,
        };
        let destination = target.join(&path);
        fs::create_dir_all(destination.parent().unwrap_or(target)).map_err(disk)?;
        let mut out = File::create_new(&destination).map_err(disk)?;
        out.write_all(&bytes).map_err(disk)?;
        files.push(path);
    }

    if !files.iter().any(|path| path == Path::new(PROGRAM)) {
        return Err("The update package has no Studio program.".into());
    }
    #[cfg(unix)]
    ensure_executable(&target.join(PROGRAM))?;
    Ok(files)
}

#[cfg(windows)]
fn unpack_tar_gz(_archive: &Path, _target: &Path) -> Result<Vec<PathBuf>, String> {
    Err("This update format is not supported on Windows.".into())
}

#[cfg(unix)]
fn ensure_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path).map_err(disk)?.permissions();
    perms.set_mode(perms.mode() | 0o755);
    fs::set_permissions(path, perms).map_err(disk)
}

fn safe_path(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(name);
    let plain = !name.contains(':')
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    let ours = path
        .components()
        .next()
        .is_some_and(|part| part.as_os_str().eq_ignore_ascii_case(WORK_FOLDER));
    (plain && !ours && path.components().next().is_some()).then_some(path)
}

pub(crate) fn disk(error: io::Error) -> String {
    format!("Studio could not write the update. {error}")
}
