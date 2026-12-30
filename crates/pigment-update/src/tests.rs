use super::{download::RELEASES, *};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Cursor, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::Command,
    thread,
    time::Duration,
};
use tempfile::TempDir;

const PATIENCE: Duration = Duration::from_secs(20);

fn version(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn key_pair() -> (PublicKey, minisign::SecretKey) {
    let pair =
        minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
    let public = PublicKey::from_base64(&pair.pk.to_base64()).unwrap();
    (public, pair.sk)
}

fn sign(secret: &minisign::SecretKey, bytes: &[u8]) -> String {
    minisign::sign(None, secret, Cursor::new(bytes), Some("test"), None)
        .unwrap()
        .into_string()
}

fn package(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn describe(number: &str, package: &[u8]) -> Release {
    Release {
        format: 1,
        version: version(number),
        package: format!("pigment-studio-v{number}-windows-x64.zip"),
        size: package.len() as u64,
        sha256: format!("{:x}", Sha256::digest(package)),
        opens_paintings_from: version("0.5.0"),
        notes: vec!["A test release".into()],
    }
}

/// Serves GitHub-shaped URLs. `sent` is how much of the package goes out before
/// the connection drops; its declared length is always the full size.
fn serve(manifest: Vec<u8>, signature: String, package: Vec<u8>, sent: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream: TcpStream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let request = lines.next().unwrap().unwrap();
            while lines.next().is_some_and(|line| !line.unwrap().is_empty()) {}
            let path = request.split(' ').nth(1).unwrap();
            let (body, sent) = match path.rsplit('/').next().unwrap() {
                MANIFEST => (&manifest[..], manifest.len()),
                SIGNATURE => (signature.as_bytes(), signature.len()),
                _ => (&package[..], sent),
            };
            let status = if body.is_empty() {
                "404 Not Found"
            } else {
                "200 OK"
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(&body[..sent]);
        }
    });
    format!("http://{address}")
}

struct Trial {
    feed: Feed,
    release: Release,
    install: TempDir,
}

/// An installed 0.5.0 and a published 0.6.0 that can be damaged by `tamper`.
fn trial(tamper: impl FnOnce(&mut Vec<u8>, &mut usize)) -> Trial {
    let (public, secret) = key_pair();
    let mut bytes = package(&[
        (PROGRAM, b"new program"),
        ("README.md", b"new readme"),
        ("docs/new.md", b"added"),
        ("demos/demo.pigment", b"new demo"),
    ]);
    let release = describe("0.6.0", &bytes);
    let mut sent = bytes.len();
    tamper(&mut bytes, &mut sent);
    let manifest = serde_json::to_vec(&release).unwrap();
    let signature = sign(&secret, &manifest);
    let base = serve(manifest, signature, bytes, sent);
    let install = tempfile::tempdir().unwrap();
    for (name, text) in installed_files() {
        let path = install.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    Trial {
        feed: Feed::new(base, vec![public], false),
        release,
        install,
    }
}

fn installed_files() -> [(&'static str, &'static str); 4] {
    [
        (PROGRAM, "old program"),
        ("README.md", "old readme"),
        ("demos/demo.pigment", "painted over"),
        ("my painting.pigment", "mine"),
    ]
}

fn read(folder: &Path, name: &str) -> String {
    fs::read_to_string(folder.join(name)).unwrap()
}

fn assert_untouched(folder: &Path) {
    for (name, text) in installed_files() {
        assert_eq!(read(folder, name), text, "{name}");
    }
    assert!(!folder.join("docs/new.md").exists());
}

#[cfg(windows)]
fn shell(script: &'static str) -> impl FnOnce(&Path) -> Command {
    move |_| {
        let mut command = Command::new("powershell");
        command.args(["-NoProfile", "-Command", script]);
        command
    }
}

#[cfg(not(windows))]
fn shell(script: &'static str) -> impl FnOnce(&Path) -> Command {
    move |_| {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }
}

#[cfg(windows)]
const REPORT: &str = "Set-Content -LiteralPath $env:PIGMENT_UPDATE_READY ok";
#[cfg(not(windows))]
const REPORT: &str = "printf ok > \"$PIGMENT_UPDATE_READY\"";

#[cfg(windows)]
const SLEEP: &str = "Start-Sleep 60";
#[cfg(not(windows))]
const SLEEP: &str = "sleep 60";

#[test]
fn versions_compare_by_number_not_by_text() {
    let release = |number| describe(number, b"x");
    assert!(release("0.10.0").is_newer_than(&version("0.9.9")));
    assert!(release("1.0.0").is_newer_than(&version("1.0.0-beta.2")));
    assert!(!release("0.5.0").is_newer_than(&version("0.5.0")));
    assert!(!release("0.5.0+rebuild").is_newer_than(&version("0.5.0")));
    assert!(!release("0.4.9").is_newer_than(&version("0.5.0")));
    // The warning covers every version skipped on the way.
    assert!(release("0.9.0").opens_paintings_of(&version("0.5.0")));
    assert!(!release("0.9.0").opens_paintings_of(&version("0.4.0")));
}

#[test]
fn only_a_signed_unaltered_description_is_trusted() {
    let (public, secret) = key_pair();
    let (other, _) = key_pair();
    let manifest = serde_json::to_vec(&describe("0.6.0", b"x")).unwrap();
    let signature = sign(&secret, &manifest);
    let spare_first = [other.clone(), public.clone()];
    assert!(Release::verify(&manifest, &signature, &spare_first).is_ok());
    assert!(Release::verify(&manifest, &signature, &[other]).is_err());
    assert!(Release::verify(&manifest, &signature, &[]).is_err());
    assert!(Release::verify(&manifest, "nonsense", &[public.clone()]).is_err());
    let altered = String::from_utf8(manifest)
        .unwrap()
        .replace("0.6.0", "0.7.0");
    assert!(Release::verify(altered.as_bytes(), &signature, &[public]).is_err());
}

#[test]
fn a_signed_but_malformed_description_is_refused() {
    let (public, secret) = key_pair();
    let good = describe("0.6.0", b"x");
    for bad in [
        Release {
            format: 2,
            ..good.clone()
        },
        Release {
            package: "../evil.zip".into(),
            ..good.clone()
        },
        Release {
            sha256: "abc".into(),
            ..good.clone()
        },
        Release {
            size: 0,
            ..good.clone()
        },
        Release {
            size: u64::MAX,
            ..good
        },
    ] {
        let manifest = serde_json::to_vec(&bad).unwrap();
        let signature = sign(&secret, &manifest);
        assert!(Release::verify(&manifest, &signature, &[public.clone()]).is_err());
    }
}

#[test]
fn check_offers_only_newer_versions_and_tolerates_old_releases() {
    let trial = trial(|_, _| {});
    let offer = |current| trial.feed.check(&version(current)).unwrap();
    assert_eq!(offer("0.5.0"), Some(trial.release.clone()));
    assert_eq!(offer("0.6.0"), None);
    assert_eq!(offer("0.7.0"), None);
    // 0.5.0 and earlier were published without a description.
    let (public, _) = key_pair();
    let base = serve(Vec::new(), String::new(), Vec::new(), 0);
    let feed = Feed::new(base, vec![public.clone()], false);
    assert_eq!(feed.check(&version("0.5.0")), Ok(None));
    // Nothing listens here, like a PC that is offline.
    let offline = Feed::new("http://127.0.0.1:1".into(), vec![public], false);
    assert!(offline.check(&version("0.5.0")).is_err());
}

#[test]
fn the_official_feed_refuses_plain_http() {
    let trial = trial(|_, _| {});
    let strict = Feed {
        https_only: true,
        ..trial.feed.clone()
    };
    assert!(strict.check(&version("0.5.0")).is_err());
}

#[test]
fn an_update_replaces_the_program_and_keeps_paintings() {
    let trial = trial(|_, _| {});
    let folder = trial.install.path();
    let mut seen = 0;
    let staged = trial
        .feed
        .download(&trial.release, folder, |bytes| {
            seen = bytes;
            true
        })
        .unwrap();
    assert_eq!(seen, trial.release.size);
    assert_untouched(folder);
    staged.install(shell(REPORT), PATIENCE).unwrap();
    assert_eq!(read(folder, PROGRAM), "new program");
    assert_eq!(read(folder, "README.md"), "new readme");
    assert_eq!(read(folder, "docs/new.md"), "added");
    assert_eq!(read(folder, "demos/demo.pigment"), "painted over");
    assert_eq!(read(folder, "my painting.pigment"), "mine");
    clean_up(folder, PATIENCE);
    assert!(!folder.join(".pigment-update").exists());
}

#[cfg(windows)]
#[test]
fn a_running_program_can_be_replaced() {
    let trial = trial(|_, _| {});
    let folder = trial.install.path();
    let ping = Path::new(&std::env::var("SystemRoot").unwrap()).join("System32/ping.exe");
    fs::copy(ping, folder.join(PROGRAM)).unwrap();
    let mut running = Command::new(folder.join(PROGRAM))
        .args(["-n", "60", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let staged = trial
        .feed
        .download(&trial.release, folder, |_| true)
        .unwrap();
    let result = staged.install(shell(REPORT), PATIENCE);
    let survived = running.try_wait().unwrap().is_none();
    // The old program still runs from its new place, so clean-up has to wait.
    clean_up(folder, Duration::ZERO);
    let waited = folder.join(".pigment-update").exists();
    running.kill().unwrap();
    running.wait().unwrap();
    result.unwrap();
    assert!(survived && waited);
    assert_eq!(read(folder, PROGRAM), "new program");
    clean_up(folder, PATIENCE);
    assert!(!folder.join(".pigment-update").exists());
}

fn assert_download_refused(trial: Trial, reason: &str) {
    let folder = trial.install.path();
    let error = trial
        .feed
        .download(&trial.release, folder, |_| true)
        .err()
        .expect("the download must be refused");
    assert!(error.contains(reason), "{error}");
    assert_untouched(folder);
    clean_up(folder, PATIENCE);
    assert!(!folder.join(".pigment-update").exists());
}

#[test]
fn an_interrupted_download_changes_nothing() {
    assert_download_refused(trial(|_, sent| *sent /= 2), "interrupted");
}

#[test]
fn an_altered_download_changes_nothing() {
    let flip = |bytes: &mut Vec<u8>, _: &mut usize| bytes[40] ^= 1;
    assert_download_refused(trial(flip), "does not match");
}

#[test]
fn an_oversized_download_changes_nothing() {
    let grow = |bytes: &mut Vec<u8>, sent: &mut usize| {
        bytes.push(0);
        *sent += 1;
    };
    assert_download_refused(trial(grow), "larger than expected");
}

#[test]
fn a_canceled_download_can_be_tried_again() {
    let trial = trial(|_, _| {});
    let folder = trial.install.path();
    assert!(trial
        .feed
        .download(&trial.release, folder, |_| false)
        .is_err());
    assert_untouched(folder);
    assert!(trial
        .feed
        .download(&trial.release, folder, |_| true)
        .is_ok());
}

#[test]
fn two_updates_cannot_run_at_once() {
    let trial = trial(|_, _| {});
    let folder = trial.install.path();
    let first = trial.feed.download(&trial.release, folder, |_| true);
    let second = trial.feed.download(&trial.release, folder, |_| true);
    assert!(first.is_ok());
    assert!(second.err().unwrap().contains("already running"));
}

#[test]
fn packages_cannot_write_outside_the_studio_folder() {
    let (public, secret) = key_pair();
    for name in ["../escape.txt", "C:/escape.txt", ".pigment-update/lock"] {
        let bytes = package(&[(PROGRAM, b"new"), (name, b"bad")]);
        let release = describe("0.6.0", &bytes);
        let manifest = serde_json::to_vec(&release).unwrap();
        let sent = bytes.len();
        let base = serve(manifest.clone(), sign(&secret, &manifest), bytes, sent);
        let install = tempfile::tempdir().unwrap();
        let feed = Feed::new(base, vec![public.clone()], false);
        let error = feed.download(&release, install.path(), |_| true).err();
        assert!(error.unwrap().contains("unsafe"), "{name}");
    }
}

fn assert_rolls_back(start: impl FnOnce(&Path) -> Command, patience: Duration, reason: &str) {
    let trial = trial(|_, _| {});
    let folder = trial.install.path();
    let staged = trial
        .feed
        .download(&trial.release, folder, |_| true)
        .unwrap();
    let failure = staged.install(start, patience).unwrap_err();
    assert!(failure.version_is_broken);
    assert!(failure.reason.contains(reason), "{}", failure.reason);
    assert_untouched(folder);
}

#[test]
fn a_version_that_crashes_is_rolled_back() {
    assert_rolls_back(shell("exit 3"), PATIENCE, "closed while starting");
}

#[test]
fn a_version_that_hangs_is_rolled_back() {
    let short = Duration::from_millis(500);
    assert_rolls_back(shell(SLEEP), short, "did not finish starting");
}

#[test]
fn a_version_windows_cannot_run_is_rolled_back() {
    // The packaged "program" is plain text, so starting it fails outright.
    assert_rolls_back(|program| Command::new(program), PATIENCE, "");
}

#[cfg(windows)]
#[test]
fn a_locked_file_cancels_the_swap_without_blaming_the_version() {
    use std::os::windows::fs::OpenOptionsExt;
    let trial = trial(|_, _| {});
    let folder = trial.install.path();
    let staged = trial
        .feed
        .download(&trial.release, folder, |_| true)
        .unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(folder.join(PROGRAM))
        .unwrap();
    let failure = staged.install(shell(REPORT), PATIENCE).unwrap_err();
    drop(held);
    assert!(!failure.version_is_broken);
    assert_untouched(folder);
}

#[cfg(not(windows))]
#[test]
fn tar_gz_unpack_strips_wrapper_dir_and_marks_program_executable() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let archive_path = dir.path().join("release.tar.gz");
    let target = dir.path().join("unpacked");
    fs::create_dir_all(&target).unwrap();

    let gz = flate2::write::GzEncoder::new(
        fs::File::create(&archive_path).unwrap(),
        flate2::Compression::default(),
    );
    let mut builder = tar::Builder::new(gz);
    for (name, content) in [
        (format!("pigment-studio-v0.7.6-linux-x86_64/{PROGRAM}"), b"#!/bin/sh\n" as &[u8]),
        ("pigment-studio-v0.7.6-linux-x86_64/README.md".into(), b"hello" as &[u8]),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append_data(&mut header, name, content).unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap();

    let files = download::unpack_tar_gz(&archive_path, &target).unwrap();
    assert_eq!(files.len(), 2);
    assert!(target.join("README.md").is_file());
    let mode = fs::metadata(target.join(PROGRAM)).unwrap().permissions().mode();
    assert_ne!(mode & 0o111, 0, "expected executable bit on {PROGRAM}");
}

#[cfg(not(windows))]
#[test]
fn update_lock_blocks_second_holder_until_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let first = download::lock(dir.path()).unwrap();
    assert!(download::lock(dir.path()).is_err());
    drop(first);
    assert!(download::lock(dir.path()).is_ok());
}

/// Uses the real GitHub download, so it needs internet and is not run by default.
#[test]
#[ignore]
fn github_downloads_work_over_https() {
    let install = tempfile::tempdir().unwrap();
    let (public, _) = key_pair();
    let feed = Feed::new(RELEASES.into(), vec![public], true);
    let published = Release {
        size: 8_998_156,
        sha256: "dd277fc4a37017273b7864067a2b0fb5f9068e9729c6e50422c1f020d2078b1a".into(),
        ..describe("0.5.0", b"x")
    };
    let staged = feed.download(&published, install.path(), |_| true).unwrap();
    assert!(staged.files.iter().any(|path| path == Path::new(PROGRAM)));
}
