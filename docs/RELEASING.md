# Releasing Pigment Studio

Studio checks GitHub Releases each time its window opens. When it finds a newer version it shows **Update available** in the toolbar. Nothing is installed until the person chooses **Update and restart**.

## Create the update keys once

Studio installs an update only if it is signed with a key you hold. Someone who took over the GitHub account could upload files, but could not sign them.

Create a main key and a spare, both outside the repository:

```powershell
cargo run -p pigment-update --features release-tool --bin pigment-release -- keygen D:\keys\pigment-studio.key
```

```powershell
cargo run -p pigment-update --features release-tool --bin pigment-release -- keygen D:\keys\pigment-studio-spare.key
```

Each command asks for a password and adds the public half to [keys.txt](../crates/pigment-update/keys.txt). Commit that file. It is safe to publish.

- Move the spare key file to a USB stick or another offline place, and keep both passwords in a password manager.
- Never commit, upload or send a `.key` file or its password.
- If the main key is lost or stolen, sign the next release with the spare and replace the lost key's line in `keys.txt` with a new key.
- If both are lost, Studio can no longer update itself. Everyone has to download the next version by hand.

Until `keys.txt` has a key, Studio never checks for updates.

## Publish a version

1. Raise `version` in `Cargo.toml` and run `cargo check` so that `Cargo.lock` follows.
2. Add a `## [x.y.z]` section to `CHANGELOG.md`. Lines starting with `- ` appear in Studio's update dialog, up to eight.
3. Run the checks in [TESTING.md](../TESTING.md), commit and push.
4. Close Studio, then build, sign and upload a draft:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Key D:\keys\pigment-studio.key -OpensPaintingsFrom 0.5.0 -Draft
```

5. Open the draft on GitHub, download the ZIP and try it. Then choose **Publish release** and leave **Set as the latest release** on. Studio offers whichever release GitHub marks as latest.

The script also runs the new build once to compile its shaders and packs them in a `shaders` folder. That takes about 20 seconds and makes the first start on another computer as quick as later ones.

Leave out `-Draft` to build and sign without uploading anything. Results go to `release\vX.Y.Z`, which Git ignores.

`-OpensPaintingsFrom` is the oldest version whose saved paintings the release can open. Raise it only when a release drops an older `.pigment` format. People on earlier versions then see a warning before they update.

Upload all four files together. Renaming the ZIP, or replacing it after signing, makes Studio refuse the update.

## If a release is bad

Mark the previous release as latest on GitHub, or publish a fixed version with a higher number. Studio never moves to a lower version by itself. If a new version does not start, the updater puts the previous one back and does not offer that version again on that PC.

## Windows warnings

Studio has no code-signing certificate, so Windows may warn people the first time they run a downloaded copy. To add one later, sign `pigment-studio-ink.exe` in `scripts/release.ps1` straight after the build and before it is copied.
