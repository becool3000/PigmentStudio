use std::{
    collections::{HashMap, HashSet},
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    gpu::{self, CanvasDims, Command},
    plates::PlateRequest,
    recording::RecordedEvent,
    serve::{
        batch_fingerprint, capture_bounds, prepare_batch,
        stroke_changes::{StrokeChange, Target},
        write_capture, ServeRequest,
    },
};

const MAX_LINE: u64 = 1024 * 1024;
const MAX_RECEIPTS: usize = 4096;

#[derive(Serialize, Deserialize)]
struct Envelope<T> {
    token: String,
    request: T,
}

pub struct PaintBatch {
    pub name: String,
    pub events: Vec<RecordedEvent>,
    pub commands: Vec<Command>,
    pub complete: SyncSender<Result<(), String>>,
}

pub struct CanvasCapture {
    pub bounds: [u32; 4],
    /// A frame of the film, counted from 1, or the one on the easel.
    pub frame: Option<u32>,
    /// Trace the neighbor drawings over the picture.
    pub onion: bool,
    /// Look through the camera, as the film does.
    pub camera: bool,
    pub complete: SyncSender<Result<Vec<u8>, String>>,
}

/// Work on finished strokes. Only the workbench has the recording.
pub enum StrokeRequest {
    Read { target: Target, samples: bool },
    At { x: f32, y: f32, radius: f32 },
    Change(Vec<StrokeChange>),
    Undo,
}

pub struct StrokeJob {
    pub request: StrokeRequest,
    pub complete: SyncSender<Result<Value, String>>,
}

pub type PlateReply = SyncSender<Result<Value, String>>;

/// Work on the glass plates.
pub struct PlateJob {
    pub request: PlateRequest,
    pub complete: PlateReply,
}

/// A film to write. It changes nothing.
pub struct FilmJob {
    pub request: crate::film_export::Request,
    pub complete: PlateReply,
}

pub struct Attachment {
    address: SocketAddrV4,
    token: String,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    pub batches: Receiver<PaintBatch>,
    pub captures: Receiver<CanvasCapture>,
    pub strokes: Receiver<StrokeJob>,
    pub plates: Receiver<PlateJob>,
    pub films: Receiver<FilmJob>,
}

impl Attachment {
    pub fn start(dims: CanvasDims, tile: bool, ids: HashSet<String>) -> Result<Self, String> {
        let mut random = [0_u8; 24];
        getrandom::fill(&mut random).map_err(|err| err.to_string())?;
        let token: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|err| err.to_string())?;
        let port = listener.local_addr().map_err(|err| err.to_string())?.port();
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        listener
            .set_nonblocking(true)
            .map_err(|err| err.to_string())?;
        let (send, batches) = mpsc::sync_channel(1);
        let (capture_send, captures) = mpsc::sync_channel(1);
        let (stroke_send, strokes) = mpsc::sync_channel(1);
        let (plate_send, plates) = mpsc::sync_channel(1);
        let (film_send, films) = mpsc::sync_channel(1);
        let desk = Desk {
            batches: send,
            captures: capture_send,
            strokes: stroke_send,
            plates: plate_send,
            films: film_send,
        };
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        let paused = Arc::new(AtomicBool::new(false));
        let worker_paused = paused.clone();
        let worker_token = token.clone();
        thread::Builder::new()
            .name("studio-agent-attachment".into())
            .spawn(move || {
                let mut session = LiveSession {
                    dims,
                    tile,
                    ids,
                    revision: 0,
                    receipts: HashMap::new(),
                };
                while !worker_stop.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let result = (|| {
                                stream
                                    .set_nonblocking(false)
                                    .map_err(|err| err.to_string())?;
                                stream
                                    .set_read_timeout(Some(Duration::from_secs(2)))
                                    .map_err(|err| err.to_string())?;
                                stream
                                    .set_write_timeout(Some(Duration::from_secs(2)))
                                    .map_err(|err| err.to_string())?;
                                let envelope: Envelope<ServeRequest> = serde_json::from_str(
                                    &read_line(&mut BufReader::new(&stream))
                                        .map_err(|err| err.to_string())?,
                                )
                                .map_err(|err| err.to_string())?;
                                if envelope.token != worker_token {
                                    return Err("Invalid live session token.".into());
                                }
                                session.request(envelope.request, &desk, &worker_paused)
                            })();
                            let reply = match result {
                                Ok(data) => json!({"ok": true, "data": data}),
                                Err(error) => json!({"ok": false, "error": error}),
                            };
                            let _ = writeln!(stream, "{reply}");
                        }
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(12))
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|err| err.to_string())?;
        Ok(Self {
            address,
            token,
            stop,
            paused,
            batches,
            captures,
            strokes,
            plates,
            films,
        })
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn command(&self) -> String {
        let executable = std::env::current_exe()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "pigment-studio-ink.exe".into());
        format!(
            "& '{}' live --session '{}/{}'",
            executable.replace('\'', "''"),
            self.address,
            self.token
        )
    }

    pub fn session(&self) -> String {
        format!("{}/{}", self.address, self.token)
    }
}

impl Drop for Attachment {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// Where requests wait for the workbench.
struct Desk {
    batches: SyncSender<PaintBatch>,
    captures: SyncSender<CanvasCapture>,
    strokes: SyncSender<StrokeJob>,
    plates: SyncSender<PlateJob>,
    films: SyncSender<FilmJob>,
}

struct LiveSession {
    dims: CanvasDims,
    tile: bool,
    ids: HashSet<String>,
    revision: u64,
    receipts: HashMap<String, (u64, u64)>,
}

impl LiveSession {
    fn check_writable(&self, expected: Option<u64>, paused: &AtomicBool) -> Result<(), String> {
        if paused.load(Ordering::Acquire) {
            return Err("Studio has paused agent painting. Retry after Resume.".into());
        }
        match expected {
            Some(expected) if expected != self.revision => Err(format!(
                "Revision mismatch: expected {expected}, current revision {}.",
                self.revision
            )),
            _ => Ok(()),
        }
    }

    /// Hands the request to the workbench and waits for its answer.
    fn strokes(
        &mut self,
        request: StrokeRequest,
        send: &SyncSender<StrokeJob>,
    ) -> Result<Value, String> {
        let writes = matches!(request, StrokeRequest::Change(_) | StrokeRequest::Undo);
        let (complete, result) = mpsc::sync_channel(1);
        send.send(StrokeJob { request, complete })
            .map_err(|_| "Studio disconnected the attachment.")?;
        let mut reply = result
            .recv()
            .map_err(|_| "Studio stopped before this was done. Nothing was changed.")??;
        self.revision += u64::from(writes);
        reply["revision"] = json!(self.revision);
        Ok(reply)
    }

    fn plates(
        &mut self,
        request: PlateRequest,
        expected: Option<u64>,
        send: &SyncSender<PlateJob>,
        paused: &AtomicBool,
    ) -> Result<Value, String> {
        let writes = !matches!(request, PlateRequest::List);
        if writes {
            self.check_writable(expected, paused)?;
        }
        let (complete, result) = mpsc::sync_channel(1);
        send.send(PlateJob { request, complete })
            .map_err(|_| "Studio disconnected the attachment.")?;
        let mut reply = result
            .recv()
            .map_err(|_| "Studio stopped before this was done. Nothing was changed.")??;
        self.revision += u64::from(writes);
        reply["revision"] = json!(self.revision);
        Ok(reply)
    }

    fn request(
        &mut self,
        request: ServeRequest,
        desk: &Desk,
        paused: &AtomicBool,
    ) -> Result<Value, String> {
        let request = match request.into_plate_request() {
            Ok((request, expected)) => return self.plates(request, expected, &desk.plates, paused),
            Err(request) => request,
        };
        let (id, name, expected, mut events) = match request {
            ServeRequest::Ping => {
                return Ok(json!({
                    "mode": "live", "revision": self.revision, "width": self.dims.width,
                    "height": self.dims.height, "tile": self.tile, "writer": "agent",
                    "max_paint_commands": crate::gpu::MAX_COMMANDS - 1,
                    "paused": paused.load(Ordering::Acquire)
                }))
            }
            ServeRequest::ApplyBatch {
                id,
                name,
                expected_revision,
                events,
            } => (id, name, expected_revision, events),
            ServeRequest::Capture {
                view,
                threshold,
                out,
                surface,
                region,
                max_edge,
                frame,
                onion,
                camera,
            } => {
                if !matches!(surface, crate::serve::CaptureSurface::Canvas) {
                    return Err("Live capture supports the canvas surface.".into());
                }
                if !out.is_absolute() {
                    return Err("Live capture requires an absolute output path.".into());
                }
                let bounds = capture_bounds(self.dims, &out, surface, region, max_edge)?;
                let (complete, result) = mpsc::sync_channel(1);
                desk.captures
                    .send(CanvasCapture {
                        bounds,
                        frame,
                        onion,
                        camera,
                        complete,
                    })
                    .map_err(|_| "Studio disconnected before capture.")?;
                let bytes = result
                    .recv()
                    .map_err(|_| "Studio disconnected during capture.")??;
                let [_, _, width, height] = bounds;
                let pixels = gpu::unpad_rgba(&bytes, CanvasDims { width, height });
                let pixels = crate::serve::vision::filter(
                    pixels,
                    CanvasDims { width, height },
                    view,
                    threshold,
                )?;
                let mut response =
                    write_capture(&out, surface, bounds, self.dims, max_edge, pixels)?;
                response["revision"] = json!(self.revision);
                return Ok(response);
            }
            ServeRequest::RenderFilm {
                transparent,
                light_keys,
                out,
                repeat,
                max_edge,
            } => {
                if !out.is_absolute() {
                    return Err("Live films require an absolute output path.".into());
                }
                let request = crate::film_export::Request {
                    effects: crate::film_export::Effects {
                        transparent,
                        light_keys,
                    },
                    out,
                    repeat,
                    max_edge,
                };
                let (complete, result) = mpsc::sync_channel(1);
                (desk.films)
                    .send(FilmJob { request, complete })
                    .map_err(|_| "Studio disconnected the attachment.")?;
                let mut reply = result
                    .recv()
                    .map_err(|_| "Studio stopped before the film was done.")??;
                reply["revision"] = json!(self.revision);
                return Ok(reply);
            }
            ServeRequest::ReadStrokes {
                id,
                ids,
                group,
                indexes,
                inside,
                selected,
                samples,
            } => {
                let target = Target {
                    id,
                    ids,
                    group,
                    indexes,
                    inside,
                    selected,
                };
                return self.strokes(StrokeRequest::Read { target, samples }, &desk.strokes);
            }
            ServeRequest::StrokesAt { x, y, radius } => {
                return self.strokes(StrokeRequest::At { x, y, radius }, &desk.strokes)
            }
            ServeRequest::ChangeStrokes {
                changes,
                expected_revision,
            } => {
                self.check_writable(expected_revision, paused)?;
                return self.strokes(StrokeRequest::Change(changes), &desk.strokes);
            }
            ServeRequest::UndoStrokes { expected_revision } => {
                self.check_writable(expected_revision, paused)?;
                return self.strokes(StrokeRequest::Undo, &desk.strokes);
            }
            _ => {
                return Err(
                    "Live attachment supports ping, apply_batch, capture, read_strokes, \
                     strokes_at, change_strokes, undo_strokes, plates, add_plate, select_plate, \
                     change_plate, delete_plate, restore_plate, add_drawing, change_drawing, \
                     delete_drawing, select_frame, change_film, set_camera, add_in_betweens \
                     and render_film."
                        .into(),
                )
            }
        };
        let fingerprint = batch_fingerprint(&id, &name, expected, &events)?;
        let receipt = |revision, committed_revision, duplicate| {
            json!({
                "id": id, "name": name, "revision": revision,
                "committed_revision": committed_revision, "duplicate": duplicate, "status": "committed"
            })
        };
        if let Some(&(prior, committed)) = self.receipts.get(&id) {
            if prior != fingerprint {
                return Err("Batch ID was already used for a different request.".into());
            }
            return Ok(receipt(self.revision, committed, true));
        }
        self.check_writable(Some(expected), paused)?;
        if self.receipts.len() >= MAX_RECEIPTS {
            return Err(
                "Live batch receipt limit reached. Reattach to start a fresh session.".into(),
            );
        }
        // Assign the same recorded IDs when a rejected or interrupted request is retried.
        let mut proposed = HashSet::new();
        for event in &events {
            if let RecordedEvent::Stroke { id: Some(id), .. } = event {
                proposed.insert(id.clone());
            }
        }
        for (i, event) in events.iter_mut().enumerate() {
            if let RecordedEvent::Stroke { id, .. } = event {
                if id.is_none() {
                    let mut candidate = format!("agent-{}-{i}", self.revision);
                    while self.ids.contains(&candidate) || proposed.contains(&candidate) {
                        candidate.push('_');
                    }
                    proposed.insert(candidate.clone());
                    *id = Some(candidate);
                }
            }
        }
        let (commands, _) = prepare_batch(&mut events, &name, self.dims, self.tile, |id| {
            self.ids.contains(id)
        })?;
        let (complete, result) = mpsc::sync_channel(1);
        desk.batches
            .send(PaintBatch {
                name: name.clone(),
                events,
                commands,
                complete,
            })
            .map_err(|_| "Studio disconnected the attachment.")?;
        result
            .recv()
            .map_err(|_| "Studio canceled or disconnected before starting the batch.")??;
        self.ids.extend(proposed);
        self.revision += 1;
        let response = receipt(self.revision, self.revision, false);
        self.receipts.insert(id, (fingerprint, self.revision));
        Ok(response)
    }
}

fn read_line(reader: &mut impl BufRead) -> io::Result<String> {
    let mut line = String::new();
    reader.take(MAX_LINE + 1).read_line(&mut line)?;
    if line.len() as u64 > MAX_LINE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Live request exceeds 1 MiB.",
        ));
    }
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_attachment_authenticates_and_enqueues_once() {
        let attachment =
            Attachment::start(CanvasDims::new(256, 192), false, HashSet::new()).unwrap();
        let request = |token: &str, request: Value| {
            let mut stream = TcpStream::connect(attachment.address).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let msg = Envelope {
                token: token.into(),
                request,
            };
            writeln!(stream, "{}", serde_json::to_string(&msg).unwrap()).unwrap();
            let line = read_line(&mut BufReader::new(stream)).unwrap();
            serde_json::from_str::<Value>(&line).unwrap()
        };
        assert_eq!(request("wrong", json!({"op":"ping"}))["ok"], false);
        assert_eq!(
            request(&attachment.token, json!({"op":"ping"}))["data"]["width"],
            256
        );
        let batch = json!({
            "op":"apply_batch", "id":"first", "name":"Live pass", "expected_revision":0,
            "events":[{"type":"stroke", "surface":"canvas", "brush":"round",
              "diameter":32, "samples":[{"x":30,"y":30,"pressure":1}]}]
        });
        attachment.set_paused(true);
        assert_eq!(
            request(&attachment.token, json!({"op":"ping"}))["data"]["paused"],
            true
        );
        assert_eq!(request(&attachment.token, batch.clone())["ok"], false);
        assert!(attachment.batches.try_recv().is_err());
        attachment.set_paused(false);
        thread::scope(|scope| {
            let reply = scope.spawn(|| request(&attachment.token, batch.clone()));
            let pending = attachment
                .batches
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
            assert_eq!(pending.name, "Live pass");
            assert_eq!(pending.events.len(), 1);
            assert!(!pending.commands.is_empty());
            assert!(!reply.is_finished());
            pending.complete.send(Ok(())).unwrap();
            assert_eq!(reply.join().unwrap()["data"]["revision"], 1);
        });
        assert_eq!(request(&attachment.token, batch)["data"]["duplicate"], true);
        assert!(attachment.batches.try_recv().is_err());
        let bend = json!({"op": "change_strokes", "expected_revision": 1, "changes": [
            {"do": "bend", "selected": true, "at": [30, 30], "dy": 9, "reach": 20}]});
        thread::scope(|scope| {
            let reply = scope.spawn(|| request(&attachment.token, bend.clone()));
            let wait = Duration::from_secs(5);
            let job = attachment.strokes.recv_timeout(wait).unwrap();
            assert!(matches!(job.request, StrokeRequest::Change(_)));
            job.complete.send(Ok(json!({}))).unwrap();
            assert_eq!(reply.join().unwrap()["data"]["revision"], 2);
        });
        assert_eq!(request(&attachment.token, bend)["ok"], false);
        assert!(attachment.strokes.try_recv().is_err());
        attachment.set_paused(true);
        let temp = tempfile::tempdir().unwrap();
        let out = temp.path().join("crop.png");
        thread::scope(|scope| {
            let reply = scope.spawn(|| {
                request(
                    &attachment.token,
                    json!({
                        "op": "capture", "out": out,
                        "region": {"x": 27, "y": 29, "width": 3, "height": 2}
                    }),
                )
            });
            let capture = attachment
                .captures
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
            assert_eq!(capture.bounds, [27, 29, 3, 2]);
            capture.complete.send(Ok(vec![255; 512])).unwrap();
            let result = reply.join().unwrap();
            assert_eq!(result["data"]["revision"], 2);
            assert_eq!(result["data"]["width"], 3);
            assert!(out.is_file());
        });
    }
}

pub fn run_client(session: &str) -> Result<(), String> {
    let (address, token) = session
        .split_once('/')
        .ok_or("Expected a Studio live session address and token.")?;
    let address: SocketAddrV4 = address
        .parse()
        .map_err(|_| "Invalid live session address.")?;
    if *address.ip() != Ipv4Addr::LOCALHOST
        || token.len() != 48
        || !token.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(
            "Expected a loopback live session address and token copied from Studio.".into(),
        );
    }
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    loop {
        let line = read_line(&mut input).map_err(|err| err.to_string())?;
        if line.is_empty() {
            return Ok(());
        }
        let mut request: Value = serde_json::from_str(&line).map_err(|err| err.to_string())?;
        if request["op"] == "capture" {
            if let Some(out) = request["out"].as_str().filter(|out| !out.is_empty()) {
                let path = std::path::absolute(out).map_err(|err| err.to_string())?;
                request["out"] = json!(path);
            }
        }
        let mut stream = TcpStream::connect(address)
            .map_err(|err| format!("Could not connect to Studio: {err}"))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(120)))
            .map_err(|err| err.to_string())?;
        let envelope = Envelope {
            token: token.to_owned(),
            request,
        };
        writeln!(
            stream,
            "{}",
            serde_json::to_string(&envelope).map_err(|err| err.to_string())?
        )
        .map_err(|err| err.to_string())?;
        let reply = read_line(&mut BufReader::new(stream)).map_err(|err| err.to_string())?;
        if reply.is_empty() {
            return Err("Studio closed the attachment.".into());
        }
        write!(output, "{reply}")
            .and_then(|_| output.flush())
            .map_err(|err| err.to_string())?;
    }
}
