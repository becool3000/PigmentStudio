// Input and controls. The paint itself lives in the Rust crate beside this folder.
import start, { Painter } from "./pkg/pigment_web.js";

const $ = (id) => document.getElementById(id);
const canvas = $("canvas");
const ring = $("ring");
const notice = $("notice");
const SIDE = 1024;
// The desktop's mouse pressure and its pen thresholds. Some tablets report a little
// pressure while the pen only hovers.
const MOUSE_PRESSURE = 0.65;
const PEN_STARTS = 16 / 1024;
const PEN_ENDS = 8 / 1024;

function fail(message) {
  notice.textContent = message;
  notice.hidden = false;
  document.querySelectorAll("aside button, aside input").forEach((e) => (e.disabled = true));
}

let painter;
try {
  if (!navigator.gpu) {
    throw new Error("This browser has no WebGPU. Try a current version of Chrome or Edge.");
  }
  await start();
  painter = await Painter.create(canvas);
} catch (error) {
  fail(error.message ?? String(error));
  throw error;
}

// Controls

const names = { PaletteKnife: "Palette knife", SoftMop: "Soft mop" };
let brush = 0;
const brushes = Painter.brushes().map((name, index) => {
  const button = document.createElement("button");
  button.textContent = names[name] ?? name;
  button.onclick = () => {
    painter.pick_brush(index);
    brush = index;
    showTool();
  };
  $("brushes").append(button);
  return button;
});

for (const { slot, name, rgb } of JSON.parse(Painter.pigments())) {
  const button = document.createElement("button");
  const chip = document.createElement("i");
  chip.style.background = `rgb(${rgb})`;
  button.append(chip, name);
  button.title = `Dip the brush in ${name}`;
  button.onclick = () => {
    painter.dip(slot);
    showTool();
  };
  $("pigments").append(button);
}

function showTool() {
  brushes.forEach((button, index) => button.setAttribute("aria-pressed", index === brush));
  const size = Math.round(painter.size());
  $("size").value = size;
  $("size-text").textContent = `${size} px`;
  $("load").value = painter.load();
  const shown = (painter.size() * canvas.clientWidth) / SIDE;
  ring.style.width = ring.style.height = `${shown}px`;
}

const act = (id, action) => ($(id).onclick = () => { action(); showTool(); });
act("clean", () => painter.clean_brush());
act("undo", () => painter.undo());
act("dry", () => painter.dry());
act("clear", () => painter.clear());
$("size").oninput = () => { painter.set_size(Number($("size").value)); showTool(); };
addEventListener("resize", showTool);
addEventListener("keydown", (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "z") {
    event.preventDefault();
    painter.undo();
    showTool();
  } else if (event.key === "[" || event.key === "]") {
    painter.set_size(painter.size() * (event.key === "]" ? 1.1 : 1 / 1.1));
    showTool();
  }
});

// Strokes

let active = null; // the pointer that holds the brush
let painting = false; // false while a pen touches without enough pressure
let penSeen = false;
let testing = false;

function place(event) {
  const box = canvas.getBoundingClientRect();
  const scale = SIDE / box.width;
  return [(event.clientX - box.left) * scale, (event.clientY - box.top) * scale];
}

function paint(event) {
  const pen = event.pointerType === "pen";
  const pressure = pen ? event.pressure : MOUSE_PRESSURE;
  const [x, y] = place(event);
  if (pressure <= (painting ? PEN_ENDS : PEN_STARTS)) {
    if (painting) painter.end();
    painting = false;
  } else if (painting) {
    painter.extend(x, y, pressure, event.timeStamp);
  } else {
    painter.begin(pen, x, y, pressure, event.timeStamp);
    painting = true;
  }
}

function lift(event) {
  if (event.pointerId !== active) return;
  active = null;
  painting = false;
  painter.end();
  showTool();
}

canvas.addEventListener("pointerdown", (event) => {
  penSeen ||= event.pointerType === "pen";
  // A hand that rests on the screen beside the pen does not paint.
  if (testing || active !== null || event.button !== 0) return;
  if (event.pointerType === "touch" && penSeen) return;
  event.preventDefault();
  active = event.pointerId;
  canvas.setPointerCapture(active);
  paint(event);
});
// Raw updates arrive between frames. Without them the browser holds samples back.
const move = "onpointerrawupdate" in window ? "pointerrawupdate" : "pointermove";
canvas.addEventListener(move, (event) => {
  if (event.pointerId !== active) return;
  const samples = event.getCoalescedEvents?.() ?? [];
  (samples.length ? samples : [event]).forEach(paint);
});
canvas.addEventListener("pointerup", lift);
canvas.addEventListener("pointercancel", lift);
canvas.addEventListener("lostpointercapture", lift);
canvas.addEventListener("contextmenu", (event) => event.preventDefault());

canvas.addEventListener("pointermove", (event) => {
  const [x, y] = place(event);
  const scale = canvas.clientWidth / SIDE;
  ring.hidden = event.pointerType === "touch";
  ring.style.transform = `translate(${x * scale}px, ${y * scale}px) translate(-50%, -50%)`;
});
canvas.addEventListener("pointerleave", () => (ring.hidden = true));

// Frames and timing

const percentile = (values, share) =>
  [...values].sort((a, b) => a - b)[Math.max(0, Math.ceil(values.length * share) - 1)];
let recent = [];
let test = null;

function readTimings() {
  const numbers = painter.take_timings();
  const frames = [];
  for (let i = 0; i < numbers.length; i += 3) {
    const [encode, gpu, input] = numbers.slice(i, i + 3);
    if (input >= 0) frames.push({ encode, gpu, input });
  }
  return frames;
}

function report(frames) {
  const p95 = (field) => percentile(frames.map((f) => f[field]), 0.95);
  return {
    frames: frames.length,
    inputMedian: percentile(frames.map((f) => f.input), 0.5),
    inputP95: p95("input"),
    encodeP95: p95("encode"),
    gpuP95: p95("gpu"),
  };
}

let shownAt = 0;
function frame(now) {
  requestAnimationFrame(frame);
  if (test) feedTest(now);
  painter.frame();
  const frames = readTimings();
  if (test) {
    test.frames.push(...frames);
    return;
  }
  recent = recent.concat(frames).slice(-240);
  if (active !== null && now - shownAt > 250) {
    shownAt = now;
    $("load").value = painter.load();
    if (recent.length) {
      const r = report(recent);
      $("timing").textContent =
        `From input to finished paint: ${r.inputMedian.toFixed(1)} ms.\n95 of 100 frames under ${r.inputP95.toFixed(1)} ms.`;
    }
  }
  const [problem] = painter.take_errors();
  if (problem) fail(`The graphics card reported a problem. ${problem}`);
}

// The stroke of the desktop's --benchmark: 1,200 samples in 10 seconds.
const RATE = 120;
function feedTest(now) {
  test.start ??= now;
  const ready = Math.min(Math.floor(((now - test.start) / 1000) * RATE) + 1, test.samples);
  for (; test.sent < ready; test.sent++) {
    const t = test.sent / RATE;
    const x = (0.5 + 0.38 * Math.sin(2.1 * t)) * SIDE;
    const y = (0.5 + 0.36 * Math.cos(2.9 * t)) * SIDE;
    const pressure = 0.7 + 0.25 * Math.sin(3.7 * t);
    const at = test.start + t * 1000;
    if (test.sent === 0) painter.begin(true, x, y, pressure, at);
    else painter.extend(x, y, pressure, at);
  }
  if (test.sent === test.samples) {
    painter.end();
    if (painter.is_idle()) test.finish();
  }
}

export async function benchmark(seconds = 10) {
  if (test || active !== null) return null;
  testing = true;
  $("benchmark").disabled = true;
  $("timing").textContent = "Painting the test stroke…";
  painter.seed_benchmark();
  while (!painter.is_idle()) await new Promise(requestAnimationFrame);
  painter.take_timings();
  await new Promise((finish) => {
    test = { samples: seconds * RATE, sent: 0, frames: [], finish };
  });
  const result = report(test.frames);
  test = null;
  testing = false;
  recent = [];
  $("benchmark").disabled = false;
  $("timing").textContent =
    `${result.frames} frames. From input to finished paint: ${result.inputMedian.toFixed(1)} ms.\n95 of 100 frames under ${result.inputP95.toFixed(1)} ms.`;
  showTool();
  return result;
}
$("benchmark").onclick = () => benchmark();

// The first frame waits until the browser has compiled the shaders.
const started = performance.now();
requestAnimationFrame(frame);
while (!painter.is_idle()) await new Promise(requestAnimationFrame);
notice.hidden = true;
showTool();
// For checks from the console.
window.pigment = { painter, benchmark, readyAfter: performance.now() - started };
