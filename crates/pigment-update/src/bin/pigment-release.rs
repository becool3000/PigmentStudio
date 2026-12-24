//! Publisher's tool: creates update keys, packages releases and signs them.
//! It is not part of Studio. See docs/RELEASING.md.

use minisign::{KeyAlgorithm, KeyPair, PublicKey, SecretKey, SecretKeyBox};
use pigment_update::{Release, MANIFEST, PROGRAM, SIGNATURE};
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Cursor, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

const USAGE: &str = "Commands
  keygen <new-secret-key-file>
      Create a password-protected key and add its public half to keys.txt.
  keygen --throwaway <new-secret-key-file>
      Create an unprotected key for local trials and print its public half.
  notices <output.txt>
      Collect the licenses of the libraries inside Studio.
  package --version <x.y.z> --files <folder> --out <folder> --notes <notes.md>
          --opens-paintings-from <x.y.z> --key <secret-key-file>
      Zip the folder, then write its checksum, update description and signature.";

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["keygen", "--throwaway", path] => throwaway_key(Path::new(path)),
        ["keygen", path] if !path.starts_with('-') => create_key(Path::new(path)),
        ["notices", output] => notices(Path::new(output)),
        ["package", options @ ..] => package(options),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn throwaway_key(path: &Path) -> Outcome<()> {
    let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519)?;
    save_secret(path, &pair.sk)?;
    println!("{}", pair.pk.to_base64());
    Ok(())
}

fn create_key(path: &Path) -> Outcome<()> {
    let path = std::path::absolute(path)?;
    if path.ancestors().any(|folder| folder.join(".git").exists()) {
        return Err("Choose a place outside the repository, so the key is never published.".into());
    }
    if path.exists() {
        return Err(format!("{} already exists. Choose a new name.", path.display()).into());
    }
    let pair = KeyPair::generate_encrypted_keypair(KeyAlgorithm::Ed25519, None)?;
    save_secret(&path, &pair.sk)?;
    let keys = Path::new(env!("CARGO_MANIFEST_DIR")).join("keys.txt");
    let mut list = File::options().append(true).open(&keys)?;
    writeln!(list, "{}", pair.pk.to_base64())?;
    println!("Secret key: {}", path.display());
    println!("Its public half was added to {}.", keys.display());
    println!("Back up the secret key file and remember its password. Neither can be recovered.");
    Ok(())
}

fn save_secret(path: &Path, key: &SecretKey) -> Outcome<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut file = File::create_new(path)?;
    file.write_all(&key.to_box(None)?.to_bytes())?;
    Ok(())
}

fn package(options: &[&str]) -> Outcome<()> {
    let value = |name: &str| {
        options
            .iter()
            .position(|option| *option == name)
            .and_then(|index| options.get(index + 1))
            .copied()
            .ok_or_else(|| format!("Missing {name}.\n{USAGE}"))
    };
    let version = Version::parse(value("--version")?)?;
    let files = PathBuf::from(value("--files")?);
    let out = PathBuf::from(value("--out")?);
    let notes = short_notes(&fs::read_to_string(value("--notes")?)?);
    if notes.is_empty() {
        return Err("The notes need at least one line starting with \"- \".".into());
    }
    if !files.join(PROGRAM).is_file() {
        return Err(format!("{} has no {PROGRAM}.", files.display()).into());
    }
    let opens_paintings_from = Version::parse(value("--opens-paintings-from")?)?;
    if opens_paintings_from > version {
        return Err("--opens-paintings-from is newer than the release itself.".into());
    }
    // Ask for the password before the slow part.
    let secret = read_secret(Path::new(value("--key")?))?;
    let public = PublicKey::from_secret_key(&secret)?.to_base64();
    let trusted = pigment_update::built_in_keys();
    let public = minisign_verify::PublicKey::from_base64(&public)?;
    if !trusted.contains(&public) {
        return Err("Studio does not trust this key. Its public half is not in keys.txt.".into());
    }

    fs::create_dir_all(&out)?;
    let name = format!("pigment-studio-v{version}-windows-x64.zip");
    let bytes = zip_folder(&files)?;
    let sha256 = format!("{:x}", Sha256::digest(&bytes));
    let release = Release {
        format: 1,
        version,
        size: bytes.len() as u64,
        package: name.clone(),
        sha256: sha256.clone(),
        opens_paintings_from,
        notes,
    };
    let manifest = serde_json::to_vec_pretty(&release)?;
    let signature = minisign::sign(
        None,
        &secret,
        Cursor::new(&manifest),
        Some(&name),
        Some("Pigment Studio update"),
    )?
    .into_string();
    // The same check Studio makes, so a bad release cannot leave this PC.
    Release::verify(&manifest, &signature, &trusted)?;
    fs::write(out.join(&name), bytes)?;
    fs::write(
        out.join(format!("{name}.sha256")),
        format!("{sha256}  {name}\n"),
    )?;
    fs::write(out.join(MANIFEST), manifest)?;
    fs::write(out.join(SIGNATURE), signature)?;
    println!("Packaged and signed {}", out.join(name).display());
    Ok(())
}

fn read_secret(path: &Path) -> Outcome<SecretKey> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("Could not read the key {}. {error}", path.display()))?;
    if let Ok(key) = SecretKeyBox::from_string(&text)?.into_unencrypted_secret_key() {
        return Ok(key);
    }
    Ok(SecretKeyBox::from_string(&text)?.into_secret_key(None)?)
}

/// The dialog shows the bullet points of the release notes as plain text.
fn short_notes(markdown: &str) -> Vec<String> {
    markdown
        .lines()
        .filter_map(|line| line.strip_prefix("- "))
        .map(|line| line.replace(['`', '*'], ""))
        .take(8)
        .collect()
}

fn zip_folder(folder: &Path) -> Outcome<Vec<u8>> {
    let mut files = Vec::new();
    list_files(folder, &mut files)?;
    files.sort();
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for path in files {
        let name = path.strip_prefix(folder)?.to_string_lossy();
        zip.start_file(name.replace('\\', "/"), options)?;
        io::copy(&mut File::open(&path)?, &mut zip)?;
    }
    Ok(zip.finish()?.into_inner())
}

fn list_files(folder: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            list_files(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// Lists every library that Cargo links into Studio, with its license text.
fn notices(output: &Path) -> Outcome<()> {
    let tree = cargo(&[
        "tree",
        "--package=pigment-prototype",
        "--edges=normal",
        "--target=x86_64-pc-windows-msvc",
        "--prefix=none",
        "--format={p}",
    ])?;
    // Lines look like `egui v0.31.1` or `egui v0.31.1 (*)`.
    let linked: Vec<(&str, &str)> = tree
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            Some((words.next()?, words.next()?.strip_prefix('v')?))
        })
        .collect();
    let metadata: serde_json::Value = serde_json::from_str(&cargo(&[
        "metadata",
        "--format-version=1",
        "--filter-platform=x86_64-pc-windows-msvc",
    ])?)?;
    let mut sections = BTreeMap::new();
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let text = |field: &str| package[field].as_str().unwrap_or_default();
        let (name, version) = (text("name"), text("version"));
        // Packages without a source are Studio's own.
        if package["source"].is_null() || !linked.contains(&(name, version)) {
            continue;
        }
        let mut section = format!(
            "{name} {version}\nLicense: {}\n{}\n",
            text("license"),
            text("repository")
        );
        let folder = Path::new(text("manifest_path"))
            .parent()
            .unwrap_or(Path::new("."));
        let mut licenses = Vec::new();
        list_files(folder, &mut licenses)?;
        licenses.sort();
        for path in licenses.iter().filter(|path| is_license(path)) {
            section += &format!("\n{}\n", String::from_utf8_lossy(&fs::read(path)?).trim());
        }
        sections.insert((name.to_owned(), version.to_owned()), section);
    }
    if sections.is_empty() {
        return Err("Cargo listed no libraries.".into());
    }
    let line = "=".repeat(72);
    let mut text =
        String::from("Pigment Studio includes the following third-party software and fonts.\n");
    for section in sections.values() {
        text += &format!("\n{line}\n{section}");
    }
    fs::write(output, text)?;
    println!("Listed the licenses of {} libraries", sections.len());
    Ok(())
}

fn is_license(path: &Path) -> bool {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_uppercase();
    let text_file = path.extension().is_none_or(|kind| {
        kind == "txt" || kind == "md" || name.starts_with("LICENSE") && kind != "rs"
    });
    text_file
        && ["LICENSE", "LICENCE", "COPYING", "NOTICE", "OFL", "UFL"]
            .iter()
            .any(|start| name.starts_with(start))
}

fn cargo(args: &[&str]) -> Outcome<String> {
    let output = Command::new(std::env::var_os("CARGO").unwrap_or("cargo".into()))
        .args(args)
        .arg("--locked")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}
