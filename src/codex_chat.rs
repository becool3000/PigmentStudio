use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
};

use serde_json::json;

pub enum Activity {
    Text(String),
    Preview(egui::ColorImage),
    Finished(Result<(), String>),
}

pub struct Run {
    input: ChildStdin,
    pub activity: Receiver<Activity>,
}

pub fn find_codex() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PIGMENT_CODEX_EXE").map(PathBuf::from) {
        return Some(path);
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let path = PathBuf::from(appdata).join(
            "npm/node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe"
        );
        if path.is_file() {
            return Some(path);
        }
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|p| p.join(format!("codex{}", std::env::consts::EXE_SUFFIX)))
            .find(|p| p.is_file())
    })
}

impl Run {
    pub fn start(
        codex: &Path,
        reference: Option<&Path>,
        prompt: &str,
        session: &str,
    ) -> Result<Self, String> {
        let output = tempfile::tempdir().map_err(|err| err.to_string())?;
        let script = output.path().join("codex_paint.py");
        fs::write(&script, include_str!("../demos/codex_paint.py"))
            .map_err(|err| err.to_string())?;
        let diagnostic = output.path().join("codex.log");
        let log = File::create(&diagnostic).map_err(|err| err.to_string())?;
        let studio = std::env::current_exe().map_err(|err| err.to_string())?;
        let mut process = Command::new(if cfg!(windows) { "python" } else { "python3" });
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            process.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = process
            .args(["-X", "utf8", "-B"])
            .arg(script)
            .arg("--codex")
            .arg(codex)
            .arg("--studio")
            .arg(studio)
            .arg("--out")
            .arg(output.path())
            .arg("--live-stdin")
            .current_dir(output.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .map_err(|err| format!("Could not start Python for Codex: {err}"))?;
        let mut input = child.stdin.take().expect("piped stdin");
        let request = json!({"session": session, "prompt": prompt, "reference": reference});
        if let Err(err) = writeln!(input, "{request}") {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("Could not start the Codex session: {err}"));
        }
        let stdout = child.stdout.take().expect("piped stdout");
        let (sender, activity) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(event) = serde_json::from_str::<serde_json::Value>(&line) {
                    if let Some(text) = event["text"].as_str() {
                        let _ = sender.send(Activity::Text(text.to_owned()));
                    }
                    if event["preview"] == true {
                        if let Some(image) = load_preview(&output.path().join("preview.png")) {
                            let _ = sender.send(Activity::Preview(image));
                        }
                    }
                }
            }
            let result = match child.wait() {
                Ok(status) if status.success() => Ok(()),
                Ok(status) => {
                    let details = fs::read_to_string(diagnostic).unwrap_or_default();
                    Err(details
                        .lines()
                        .rev()
                        .find(|line| line.starts_with("Studio Codex adapter stopped:"))
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("Codex adapter exited with {status}.")))
                }
                Err(err) => Err(err.to_string()),
            };
            let _ = sender.send(Activity::Finished(result));
        });
        Ok(Self { input, activity })
    }

    pub fn cancel(&mut self) {
        let _ = writeln!(self.input, "cancel");
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn load_preview(path: &PathBuf) -> Option<egui::ColorImage> {
    let file = File::open(path).ok()?;
    let mut reader = png::Decoder::new(BufReader::new(file)).read_info().ok()?;
    let mut bytes = vec![0; reader.output_buffer_size()];
    let image = reader.next_frame(&mut bytes).ok()?;
    if image.color_type != png::ColorType::Rgba || image.bit_depth != png::BitDepth::Eight {
        return None;
    }
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [image.width as usize, image.height as usize],
        &bytes[..image.buffer_size()],
    ))
}
