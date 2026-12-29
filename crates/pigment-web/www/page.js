// Input and controls. The paint itself lives in the Rust crate beside this folder.
import { journal, recording } from "./journal.js";
import start, { Painter } from "./pkg/pigment_web.js";
import { brushDrawing, JAR, paintTip, swatch } from "./brushes.js";

const $ = (id) => document.getElementById(id);
const canvas = $("canvas");
const palette = $("palette");
const ring = $("ring");
const notice = $("notice");
// The desktop's mouse pressure and its pen thresholds. Some tablets report a little
// pressure while the pen only hovers.
const MOUSE_PRESSURE = 0.65;
const PEN_STARTS = 16 / 1024;
const PEN_ENDS = 8 / 1024;

function fail(message) {
  failed = true;
  notice.textContent = message + " ";
  const retry = document.createElement("a");
  retry.href = "?compact";
  retry.textContent = "Start a smaller 512 px canvas";
  notice.append(retry);
  const gallery = document.createElement("a");
  gallery.href = "portfolio.html";
  gallery.target = "_blank";
  gallery.rel = "noopener";
  gallery.textContent = "View the portfolio without WebGPU";
  notice.append(gallery);
  const reload = document.createElement("button");
  reload.textContent = "Reload this tab to recover completed strokes";
  reload.onclick = () => location.reload();
  notice.append(reload);
  notice.hidden = false;
  for (const part of [document.querySelector("header"), $("rail"), $("dock")]) part.inert = true;
}

const params = new URLSearchParams(location.search);
const demo = params.has("assets") ? "assets" : params.has("watch") ? "watch" : null;
const speedPage = new URLSearchParams(location.search).has("speed-test");
let failed = false;
let dirty = false;
addEventListener("beforeunload", event => {
  if (dirty && !speedPage) {
    event.preventDefault();
    event.returnValue = true;
  }
});
let painter, historyLog;
try {
  if (!navigator.gpu) {
    throw new Error("This browser has no WebGPU. Try a current version of Chrome or Edge.");
  }
  await start();
  painter = await Painter.create(canvas, palette, !speedPage && !demo && params.has("compact"));
  // wgpu 24 drops its WebGPU loss closure before the promise resolves.
  // Subscribe to the configured device directly where the browser exposes it.
  const device = canvas.getContext("webgpu").getConfiguration?.()?.device;
  device?.lost.then(info => {
    if (!failed) fail("Graphics device lost. " + info.message);
  });
  if (!speedPage) {
    historyLog = journal(painter,canvas.width + (demo || ""),message => {
      $("recovery").textContent = message;
      $("recovery").hidden = false;
    });
    painter = historyLog.painter;
  }
} catch (error) {
  fail(error.message ?? String(error));
  throw error;
}

// Pigments and brushes

for (const { slot, name, rgb } of JSON.parse(Painter.pigments())) {
  const button = document.createElement("button");
  button.innerHTML = swatch(rgb);
  button.append(name);
  button.title = "Dip the brush";
  button.onclick = () => {
    painter.dip(slot);
    sample(false);
    showTool();
  };
  $("pigments").append(button);
}

const names = { PaletteKnife: "Knife", SoftMop: "Soft Mop" };
let brush = 0;
const rack = Painter.brushes().map((id, index) => {
  const name = names[id] ?? id;
  const pick = () => {
    painter.pick_brush(index);
    brush = index;
    showTool();
  };
  const card = document.createElement("button");
  card.innerHTML = `${brushDrawing(id)}<span>${name}</span><small></small><span class="track"><i></i></span>`;
  card.onclick = pick;
  $("brushes").append(card);
  const entry = document.createElement("button");
  entry.textContent = name;
  entry.addEventListener("click", pick);
  $("tools").querySelector("hr").before(entry);
  return { name, card, entry, shown: "" };
});

function showTool() {
  for (const [index, { card, entry }] of rack.entries()) {
    card.setAttribute("aria-pressed", index === brush);
    entry.setAttribute("aria-pressed", index === brush);
  }
  const size = Math.round(painter.size());
  $("size").value = size;
  $("size-text").textContent = `${size} px`;
  $("undo").textContent = `Undo (${painter.undo_depth()})`;
  document.querySelectorAll('[data-do="undo"]').forEach((e) => (e.disabled = !painter.undo_depth()));
  showLoads();
  showJars();
  sizeRing();
}

// The ring is as large as the brush on the surface below it.
let ringOver = canvas;
function sizeRing() {
  const size = (painter.size() * ringOver.clientWidth) / ringOver.width;
  ring.style.width = ring.style.height = `${size}px`;
}

function showLoads() {
  const loads = painter.loads();
  const colors = painter.brush_colors();
  for (const [index, tool] of rack.entries()) {
    const percent = Math.round(loads[index] * 100);
    const [r, g, b, a] = colors.slice(index * 4);
    const color = a ? `rgb(${r} ${g} ${b})` : null;
    if (tool.shown === `${percent} ${color}`) continue;
    tool.shown = `${percent} ${color}`;
    // A clean brush can also pick up paint from the palette, without a dip.
    tool.card.querySelector("small").textContent = percent ? `${percent}%` : color ? "Picked up" : "Empty";
    const bar = tool.card.querySelector("i");
    bar.style.width = `${percent}%`;
    bar.style.background = color ?? "none";
    paintTip(tool.card, color, Math.max(loads[index], 0.12));
  }
}

// Custom jars. While `sampling` is on, the next tap on the canvas or palette fills one.

let sampling = false;
let sampleId = 0;
let filling = false; // while the graphics card looks for paint at the tapped point
function sample(on, message = on ? "Tap a color on the canvas or palette to fill a jar." : "") {
  sampleId++;
  filling = false;
  sampling = on;
  document.body.classList.toggle("sampling", on);
  document.querySelector('#mixing [data-do="sample"]').setAttribute("aria-pressed", on);
  $("jar-status").textContent = message;
}

async function fillJar(x, y) {
  const mixture = surface === palette;
  if (painter.jars().length === 64 * 4) {
    sample(false, "Custom jar shelf full (64 jars). Empty a jar to make room.");
    return;
  }
  const id = ++sampleId;
  filling = true;
  try {
    const [found] = await painter.has_paint(mixture, x, y);
    if (id !== sampleId || failed) return;
    if (!found) {
      sample(true, "There is no paint there. Tap a color to fill a jar.");
      return;
    }
  } catch {
    if (id !== sampleId) return;
    sample(true, "Could not check the paint. Try again.");
    return;
  } finally {
    if (id === sampleId) filling = false;
  }
  const slot = painter.fill_jar(mixture, x, y);
  if (slot == null) return sample(true, "Painting changed. Tap again.");
  dirty = true;
  const source = mixture ? "palette mixture" : "canvas color";
  sample(false, `Filled Jar ${slot + 1} with ${source}.`);
  showTool();
  // The narrow dock turns to the pigments, so that the new jar can be seen.
  if (!wide.matches) showTab("pigments");
  jarRows.get(slot).scrollIntoView({ block: "nearest" });
}

const jarRows = new Map();
function jarRow(slot) {
  const row = document.createElement("div");
  const dip = document.createElement("button");
  dip.innerHTML = JAR;
  dip.append(`Jar ${slot + 1}`);
  dip.title = "Dip the brush (+25% load)";
  dip.onclick = () => {
    painter.dip_jar(slot);
    sample(false);
    showTool();
  };
  const empty = document.createElement("button");
  empty.textContent = "×";
  empty.title = `Empty Jar ${slot + 1}`;
  empty.setAttribute("aria-label", empty.title);
  empty.onclick = () => {
    dirty = true;
    painter.empty_jar(slot);
    sample(false, `Emptied Jar ${slot + 1}.`);
    showTool();
  };
  row.append(dip, empty);
  return row;
}

let shownJars = "";
function showJars() {
  const jars = painter.jars();
  if (shownJars === String(jars)) return;
  shownJars = String(jars);
  const full = new Set();
  for (let i = 0; i < jars.length; i += 4) {
    const [slot, r, g, b] = jars.slice(i, i + 4);
    full.add(slot);
    if (!jarRows.has(slot)) jarRows.set(slot, jarRow(slot));
    const row = jarRows.get(slot);
    row.querySelector(".paint").setAttribute("fill", `rgb(${r} ${g} ${b})`);
    // Slots arrive in order. Moving a row that is already in place would drop its focus.
    const at = $("jars").children[full.size - 1];
    if (at !== row) $("jars").insertBefore(row, at ?? null);
  }
  for (const [slot, row] of jarRows) if (!full.has(slot)) row.remove();
  $("no-jars").hidden = full.size > 0;
}

// Actions. Buttons and menu entries name theirs in data-do.

async function save(transparent) {
  try {
    const file = new Blob([await painter.png(transparent)], { type: "image/png" });
    const link = document.createElement("a");
    link.href = URL.createObjectURL(file);
    link.download = "painting.png";
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
    $("status").textContent = "";
  } catch (error) {
    $("status").textContent = `The picture could not be saved. ${error.message ?? error}`;
  }
}

const actions = {
  paint: () => {
    $("start-options").hidden = true;
    $("status").textContent = "Your brush holds blue. Dip into yellow and mix on the palette.";
  },
  recording: () => {
    const pigments = JSON.parse(Painter.pigments());
    const blue = pigments.find(p => p.name === "Phthalo Blue").slot;
    const data = recording(historyLog.log,canvas.width,blue,painter.light());
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([JSON.stringify(data)],{type:"application/json"}));
    link.download = "painting.json";
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href),60000);
  },
  compact: () => window.open("?compact", "_blank", "noopener"),
  png: () => save(false),
  cutout: () => save(true),
  undo: () => {
    painter.undo();
    sample(false);
  },
  sample: () => sample(!sampling),
  clear: () => painter.clear(),
  "clear-palette": () => painter.clear_palette(),
  dry: () => painter.dry(),
  clean: () => painter.clean_brush(),
  "reset-light": () => {
    painter.reset_light();
    showLight();
  },
  fps: () => showHud($("hud").hidden),
  dock: () => ($("dock").hidden = !$("dock").hidden),
  benchmark: () => window.open("?speed-test", "_blank", "noopener"),
  shortcuts: () => $("shortcuts").showModal(),
  about: () => $("about").showModal(),
};
function run(action) {
  if (failed || testing || filling || speedPage || active !== null) return;
  if (["clear","clear-palette","dry","clean","undo"].includes(action)) dirty = true;
  actions[action]();
  showTool();
}

const menus = [...document.querySelectorAll("#menus details")];
const closeMenus = (except) => menus.forEach((menu) => menu !== except && (menu.open = false));
document.querySelectorAll("[data-do]").forEach((button) => (button.onclick = () => run(button.dataset.do)));
menus.forEach((menu) => {
  menu.addEventListener("click", (event) => event.target.closest("button") && closeMenus());
  // With one menu open, the others open below the pointer.
  menu.addEventListener("pointerenter", event => {
    if (event.pointerType !== "mouse") return;
    if (menus.some((other) => other.open && other !== menu)) {
      closeMenus(menu);
      menu.open = true;
    }
  });
});
addEventListener("pointerdown", (event) => closeMenus(event.target.closest?.("details")), true);
// A clicked button would keep the focus, and Space would press it again.
addEventListener("click", (event) => {
  if (event.detail > 0) event.target.closest?.("button, summary")?.blur();
});
document.querySelectorAll("#tabs button").forEach((tab) => {
  tab.onclick = () => showTab(tab.dataset.tab);
});
function showTab(name) {
  $("dock").dataset.tab = name;
  placeCare();
}
// The narrow dock keeps the brush care above the pigments too, as on the desktop.
const wide = matchMedia("(min-width: 1180px)");
function placeCare() {
  if (!wide.matches && $("dock").dataset.tab === "pigments") $("pigment-dock").prepend($("care"));
  else $("mixing").after($("care"));
}
wide.addEventListener("change", placeCare);

$("size").oninput = () => { painter.set_size(Number($("size").value)); showTool(); };
addEventListener("keydown", (event) => {
  if (failed || testing || speedPage || document.querySelector("dialog[open]")) return;
  const key = event.key.toLowerCase();
  const command = event.ctrlKey || event.metaKey;
  if (key === "escape") {
    closeMenus();
    sample(false);
  }
  else if (command && key === "z") run("undo");
  else if (command && key === "d") run("dry");
  else if (key === " " && !event.target.closest("button, summary, input")) run("dock");
  else if (key === "[" || key === "]") {
    painter.set_size(painter.size() * (key === "]" ? 1.1 : 1 / 1.1));
    showTool();
  } else return;
  event.preventDefault();
});

// Light. The pad works like the desktop's: the angle is the direction, and the height falls
// from 75 degrees in the center to 15 at the rim.

const pad = $("light");

function showLight() {
  const [angle, height] = painter.light();
  const turn = (angle * Math.PI) / 180;
  const reach = ((75 - height) / 60) * 30;
  const [x, y] = [Math.sin(turn) * reach, -Math.cos(turn) * reach];
  $("lamp").setAttribute("cx", x);
  $("lamp").setAttribute("cy", y);
  $("ray").setAttribute("x2", x);
  $("ray").setAttribute("y2", y);
  $("light-text").textContent = `${Math.round(angle)}° / ${Math.round(height)}°`;
  pad.setAttribute("aria-valuenow", Math.round(angle));
  pad.setAttribute("aria-valuetext", `From ${Math.round(angle)}°, ${Math.round(height)}° high`);
}

function aim(angle, height) {
  painter.set_light(angle, height);
  showLight();
}

function aimAt(event) {
  const box = pad.getBoundingClientRect();
  const x = event.clientX - box.left - box.width / 2;
  const y = event.clientY - box.top - box.height / 2;
  const reach = Math.hypot(x, y);
  const angle = reach > 0.5 ? (Math.atan2(x, -y) * 180) / Math.PI : painter.light()[0];
  aim(angle, 75 - 60 * Math.min(reach / 30, 1));
}

pad.addEventListener("pointerdown", (event) => {
  if (event.button !== 0) return;
  pad.setPointerCapture(event.pointerId);
  aimAt(event);
});
pad.addEventListener("pointermove", (event) => {
  if (pad.hasPointerCapture(event.pointerId)) aimAt(event);
});
pad.addEventListener("keydown", (event) => {
  const step = { ArrowLeft: [-5, 0], ArrowRight: [5, 0], ArrowUp: [0, 5], ArrowDown: [0, -5] }[event.key];
  if (!step) return;
  event.preventDefault();
  const [angle, height] = painter.light();
  aim(angle + step[0], height + step[1]);
});

// Strokes

let active = null; // the pointer that holds the brush
let surface = canvas; // what it paints on
let painting = false; // false while a pen touches without enough pressure
let activeType = "";
let testing = false;

function place(event) {
  const box = surface.getBoundingClientRect();
  return [(event.clientX - box.left) * surface.width / box.width,
          (event.clientY - box.top) * surface.height / box.height];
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
  } else if (sampling) {
    active = null;
    fillJar(x, y);
  } else {
    dirty = true;
    painter.begin(pen, surface === palette, x, y, pressure, event.timeStamp);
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

function press(event) {
  if (failed || speedPage) return;
  if (event.pointerType === "pen" && event.button === 0 && activeType === "touch" && active !== null) {
    lift({ pointerId: active });
  }
  // A hand that rests on the screen beside the pen does not paint.
  if (testing || filling || active !== null || event.button !== 0) return;
  if (event.pointerType === "touch" && $("pen-only").checked) return;
  activeType = event.pointerType;
  event.preventDefault();
  active = event.pointerId;
  surface = event.currentTarget;
  resultShown = false;
  surface.setPointerCapture(active);
  paint(event);
}

function drag(event) {
  if (event.pointerId !== active) return;
  const samples = event.getCoalescedEvents?.() ?? [];
  for (const point of samples.length ? samples : [event]) {
    if (active !== event.pointerId || filling || failed) break;
    paint(point);
  }
}

function showRing(event) {
  ringOver = event.currentTarget;
  sizeRing();
  ring.hidden = event.pointerType === "touch";
  ring.style.transform = `translate(${event.clientX}px, ${event.clientY}px) translate(-50%, -50%)`;
}

// Raw updates arrive between frames. Without them the browser holds samples back.
const move = "onpointerrawupdate" in window ? "pointerrawupdate" : "pointermove";
for (const target of [canvas, palette]) {
  target.addEventListener("pointerdown", press);
  target.addEventListener(move, drag);
  target.addEventListener("pointerup", lift);
  target.addEventListener("pointercancel", lift);
  target.addEventListener("lostpointercapture", lift);
  target.addEventListener("contextmenu", (event) => event.preventDefault());
  target.addEventListener("pointermove", showRing);
  target.addEventListener("pointerleave", () => (ring.hidden = true));
}

// Frames and timing

const percentile = (values, share) =>
  [...values].sort((a, b) => a - b)[Math.max(0, Math.ceil(values.length * share) - 1)];
let recent = [];
let test = null;
let resultShown = false; // the result of a speed test stays until the next stroke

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

function showHud(on) {
  $("hud").hidden = !on;
  $("fps").setAttribute("aria-pressed", on);
}

function writeHud(text, ms) {
  $("hud").dataset.pace = ms <= 16.7 ? "good" : ms <= 33.4 ? "fair" : "slow";
  $("hud").textContent = text;
}

let shownAt = 0;
let lastDepth = -1;
let lastFrame = 0;
let gap = 1000 / 60; // smoothed milliseconds between frames
function frame(now) {
  if (failed) return;
  requestAnimationFrame(frame);
  if (lastFrame) gap += (now - lastFrame - gap) * 0.05;
  lastFrame = now;
  if (test) feedTest(now);
  try { painter.frame(); } catch (error) {
    fail(String(error));
    return;
  }
  const [problem] = painter.take_errors();
  if (problem) return fail("Graphics error. " + problem);
  if (lastDepth !== painter.undo_depth()) {
    lastDepth = painter.undo_depth();
    showTool();
  }
  const frames = readTimings();
  if (test) {
    test.frames.push(...frames);
    return;
  }
  showLoads();
  showJars();
  recent = recent.concat(frames).slice(-240);
  if (now - shownAt > 250 && !$("hud").hidden && !resultShown) {
    shownAt = now;
    const paint = recent.length ? report(recent).inputMedian : 0;
    writeHud(
      `⚡\uFE0E ${(1000 / gap).toFixed(0)} FPS  ·  ${recent.length ? `${paint.toFixed(1)} ms from input to paint` : "paint to time a stroke"}  ·  ${canvas.width}×${canvas.height}  ·  ${rack[brush].name}`,
      Math.max(gap - 1, paint),
    );
  }

}

// The stroke of the desktop's --benchmark: 1,200 samples in 10 seconds.
const RATE = 120;
function feedTest(now) {
  test.start ??= now;
  const ready = Math.min(Math.floor(((now - test.start) / 1000) * RATE) + 1, test.samples);
  for (; test.sent < ready; test.sent++) {
    const t = test.sent / RATE;
    const x = (0.5 + 0.38 * Math.sin(2.1 * t)) * canvas.width;
    const y = (0.5 + 0.36 * Math.cos(2.9 * t)) * canvas.height;
    const pressure = 0.7 + 0.25 * Math.sin(3.7 * t);
    const at = test.start + t * 1000;
    if (test.sent === 0) painter.begin(true, false, x, y, pressure, at);
    else painter.extend(x, y, pressure, at);
  }
  if (test.sent === test.samples) {
    painter.end();
    if (painter.is_idle()) test.finish();
  }
}

export async function benchmark(seconds = 10) {
  if (!speedPage || testing || failed || active !== null) return null;
  testing = true;
  showHud(true);
  writeHud("Painting the test stroke…", 0);
  painter.seed_benchmark();
  while (!failed && !painter.is_idle()) await new Promise(requestAnimationFrame);
  if (failed) throw new Error(notice.textContent);
  painter.take_timings();
  await new Promise((finish) => {
    test = { samples: seconds * RATE, sent: 0, frames: [], finish };
  });
  const result = report(test.frames);
  test = null;
  testing = false;
  recent = [];
  resultShown = true;
  writeHud(
    `${result.frames} frames in ${seconds} s  ·  input to paint ${result.inputMedian.toFixed(1)} ms, 95 of 100 under ${result.inputP95.toFixed(1)} ms`,
    result.inputMedian,
  );
  showTool();
  return result;
}

// The first frame waits until the browser has compiled the shaders.
const started = performance.now();
requestAnimationFrame(frame);
while (!failed && !painter.is_idle()) await new Promise(requestAnimationFrame);
if (failed) throw new Error(notice.textContent);
if (historyLog) {
  document.body.inert = true;
  try {
    brush = await historyLog.restore();
    dirty = historyLog.log.length > 0;
  } catch (error) {
    fail(error.message);
    throw error;
  } finally { document.body.inert = false; }
}
notice.hidden = true;
showTool();
showLight();
// For checks from the console.
window.pigment = { painter, benchmark, readyAfter: performance.now() - started };
if (speedPage) {
  document.title = "Pigment Studio speed test";
  $("status").textContent = "Separate test canvas. Close this tab to return to your painting.";
  for (const el of [document.querySelector("header"), $("dock"), $("rail")]) el.inert = true;
  await benchmark();
}

if (demo && !speedPage && !historyLog.log.length) {
  const {study} = await import("./studies.js");
  const marks = study(demo);
  const pigments = JSON.parse(Painter.pigments());
  const controls = [$("rail"),$("dock"),$("menus"),...document.querySelectorAll("#toolbar > button")];
  let paused = false, stop = false;
  testing = true;
  controls.forEach(el => el.inert = true);
  $("start-options").hidden = true;
  $("playback").hidden = false;
  $("pause").onclick = () => {
    paused = !paused;
    $("pause").textContent = paused ? "Resume" : "Pause";
  };
  $("take").onclick = () => { stop = true; };
  try {
    let last = -1;
    for (const [i,{pigment,size,path,dry}] of marks.entries()) {
      let elapsed = 0;
      while (!stop && !failed && (paused || elapsed < 265 || !painter.is_idle())) {
        await new Promise(resolve => setTimeout(resolve,25));
        if (!paused) elapsed += 25 * parseFloat($("rate").value);
      }
      if (stop || failed) break;
      if (dry) painter.dry();
      if (pigment !== last) painter.clean_brush();
      painter.dip(pigment);
      last = pigment;
      painter.set_size(size);
      const t = performance.now();
      path.forEach(([x,y,pressure=.86],j) => {
        if (!j) painter.begin(true,false,x,y,pressure,t);
        else painter.extend(x,y,pressure,t+j*60);
      });
      painter.end();
      $("progress").textContent = (i+1)+" / "+marks.length+"   "+pigments.find(p=>p.slot===pigment).name;
      showTool();
    }
  } finally {
    testing = false;
    controls.forEach(el => el.inert = false);
    $("playback").hidden = true;
    $("start-options").hidden = false;
    $("status").textContent = demo === "assets" ? "Export transparent PNG for sprites. Windows adds normal and roughness maps." : "Add your own strokes or save a Windows recording from File.";
    showTool();
  }
}
