const works = {
  match: ["The Last Match", "Short film  /  22 s  /  Sound",
    "A traveler takes shelter in a blizzard. One match remains.",
    "Six shots painted in oils on Windows. Each new drawing carries forward the previous one as snow sweeps across the frame and the flame lights the traveler’s face."],
  train: ["Last Train Home I", "Agent timelapse  /  11,286 strokes",
    "Watch the platform emerge from the fog, from the first broad washes to the last flecks of snow.",
    "This timelapse uses 301 captures from the Windows recording. Scrub through the painted passes or try the editable flower study below."],
  flight: ["First Flight", "Animated painting  /  24 frames",
    "A white bird lifts over the marsh in the last light of day.",
    "Watch the wing shapes against the still water. This short loop plays continuously until paused."],
  assets: ["The Marsh Road", "Two oil loops  /  20 fps",
    "A ship’s lantern swings from its ring as a gust moves through the reeds. Step through the brushwork to see the flame lean and the dragonfly hover.",
    "Each transparent sheet holds one 1.6-second loop. Slice 256 × 256 cells, eight across and four down. Read left to right with no spacing or margin."]
};
const $ = id => document.getElementById(id);
const video = $("film");
const play = $("play");
const speed = $("speed").querySelector("select");
const reduced = matchMedia("(prefers-reduced-motion: reduce)");

let frame = 0, timer;
function showFrame(n) {
  frame = (n + 32) % 32;
  $("sprites").style.setProperty("--x", -256 * (frame % 8) + "px");
  $("sprites").style.setProperty("--y", -256 * Math.floor(frame / 8) + "px");
  $("frame").textContent = (frame + 1) + " / 32";
}
function pauseLoops(paused) {
  clearInterval(timer);
  timer = paused ? null : setInterval(() => showFrame(frame + 1),1000 / (20 * Number(speed.value)));
  $("toggle").textContent = paused ? "Play loops" : "Pause loops";
}
$("toggle").onclick = () => pauseLoops(Boolean(timer));
$("prev").onclick = () => { pauseLoops(true); showFrame(frame - 1); };
$("next").onclick = () => { pauseLoops(true); showFrame(frame + 1); };
$("background").onclick = () => {
  const light = $("sprites").classList.toggle("light");
  $("background").setAttribute("aria-pressed",String(light));
};
function selectWork() {
  const hash = location.hash.slice(1);
  const id = Object.hasOwn(works,hash) ? hash : "match";
  const sheet = id === "assets";
  for (const link of document.querySelectorAll("#choices a")) {
    if (link.hash === "#"+id) link.setAttribute("aria-current","page");
    else link.removeAttribute("aria-current");
  }
  for (const [i,key] of ["title","spec","story","method"].entries()) $(key).textContent = works[id][i];
  document.title = works[id][0]+" · Pigment Studio";
  video.pause();
  video.hidden = play.hidden = sheet;
  $("loops").hidden = $("downloads").hidden = !sheet;
  $("live").hidden = sheet;
  $("error").hidden = true;
  speed.value = "1";
  showFrame(0);
  pauseLoops(reduced.matches || !sheet);
  video.removeAttribute("src");
  video.removeAttribute("poster");
  if (!sheet) {
    video.poster = "portfolio/"+id+".webp";
    video.src = $("direct").href = "portfolio/"+id+".mp4";
    video.loop = id === "flight";
    video.setAttribute("aria-label",works[id][0]);
    video.defaultPlaybackRate = video.playbackRate = 1;
    play.textContent = "Play";
  }
  video.load();

}
video.onplay = () => { play.textContent = "Pause"; };
video.onpause = () => { play.textContent = "Play"; };
video.onerror = () => { if (video.hasAttribute("src")) $("error").hidden = false; };
play.onclick = async () => {
  if (!video.paused) return video.pause();
  try { await video.play(); }
  catch (e) { if (e.name !== "AbortError") $("error").hidden = false; }
};
speed.onchange = () => {
  if (video.hidden) pauseLoops(!timer);
  else video.playbackRate = Number(speed.value);
};
window.addEventListener("hashchange",selectWork);
selectWork();
