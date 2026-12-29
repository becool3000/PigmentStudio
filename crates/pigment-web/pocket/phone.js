import start,{Painter} from "./pkg/pigment_web.js";
import {journal} from "./journal.js";
const $ = selector => document.querySelector(selector);
const canvas = $("canvas");
const status = $("#status");
const dialog = $("dialog");
let install, pointer = null, painter;
$("#more").onclick = () => { if(pointer===null) dialog.showModal(); };
window.addEventListener("beforeinstallprompt",e=>{e.preventDefault();install=e;});
$("#install").onclick = async () => {
  if (!install) return alert("Use your browser’s Install or Add to Home Screen option. On iPhone, use Safari’s Share menu.");
  const request=install;
  install=null;
  await request.prompt();
};
if ("serviceWorker" in navigator) {
  navigator.serviceWorker.register("./sw.js").then(()=>navigator.serviceWorker.ready)
    .then(()=>$("#offline").textContent="Pocket 0.7.5 · Available offline")
    .catch(()=>$("#offline").textContent="Offline storage unavailable");
}
function fail(error) {
  status.textContent=error.message || String(error);
  $("footer").inert=true;
  canvas.inert=true;
  $("#undo").disabled=$("#clear").disabled=$("#save").disabled=true;
}
function finish(e) {
  if(pointer===null || (e && e.pointerId!==pointer)) return;
  pointer=null;
  painter.end();
}
function sample(e,begin) {
  const r=canvas.getBoundingClientRect();
  const pen=e.pointerType==="pen";
  const pressure=pen?e.pressure:.65;
  if(pen && pressure<.01) return finish(e);
  const point=[(e.clientX-r.left)*canvas.width/r.width,(e.clientY-r.top)*canvas.height/r.height,pressure,e.timeStamp];
  if(begin) painter.begin(pen,false,...point);
  else painter.extend(...point);
}
async function boot(){
  if(!navigator.gpu) throw Error("Pocket needs WebGPU. Open in a compatible browser over HTTPS or localhost.");
  await start();
  const raw=await Painter.create(canvas,document.createElement("canvas"),true);
  const session=journal(raw,"pocket075",message=>$("#offline").textContent=message);
  raw.set_size(32);
  await session.restore();
  painter=session.painter;
  const pigments=JSON.parse(Painter.pigments());
  for(const slot of [1,4,2,7,0,3]){
    const {name,rgb}=pigments.find(p=>p.slot===slot);
    const button=document.createElement("button");
    button.title=name;
    button.setAttribute("aria-label",name);
    button.style.backgroundColor="rgb("+rgb.join(",")+")";
    button.onclick=()=>{
      if(pointer!==null)return;
      painter.dip(slot);
      status.textContent=name;
    };
    $("#colors").append(button);
  }
  const size=$("input");
  size.value=painter.size();
  $("output").value=size.value+" px";
  size.oninput=()=>{ $("output").value=size.value+" px"; };
  size.onchange=()=>{finish();painter.set_size(+size.value);};
  $("#undo").onclick=()=>{finish();painter.undo();status.textContent="";};
  $("#clean").onclick=()=>{finish();painter.clean_brush();status.textContent="Brush clean · Dip into a color";};
  $("#clear").onclick=()=>{if(confirm("Clear the painting?")) painter.clear();};
  $("#save").onclick=async()=>{
    try {
      const a=document.createElement("a");
      a.href=URL.createObjectURL(new Blob([await painter.png(false)],{type:"image/png"}));
      a.download="Pocket-"+Date.now()+".png";
      a.click();
      setTimeout(()=>URL.revokeObjectURL(a.href),60000);
    }catch{status.textContent="Could not save PNG. Try again.";}
  };
  canvas.onpointerdown=e=>{
    if(pointer!==null || e.button!==0)return;
    e.preventDefault();
    canvas.setPointerCapture(e.pointerId);
    pointer=e.pointerId;
    status.textContent="";
    sample(e,true);
  };
  canvas.onpointermove=e=>{
    const batch=e.getCoalescedEvents?.();
    for(const item of batch?.length?batch:[e]) if(pointer===item.pointerId) sample(item,false);
  };
  canvas.onpointercancel=canvas.onlostpointercapture=canvas.onpointerup=finish;
  window.addEventListener("blur",()=>finish());
  canvas.oncontextmenu=e=>e.preventDefault();
  canvas.getContext("webgpu").getConfiguration?.()?.device.lost.then(()=>fail("Graphics device lost. Reload to restore completed strokes."));
  $("footer").inert=false;
  $("#clear").disabled=$("#save").disabled=false;
  status.textContent=session.log.length?"":"Tap a color to load your brush";
  let previous="";
  function draw(){
    try {
      painter.frame();
      painter.take_timings();
      const [error]=painter.take_errors();
      if(error)throw Error(error);
      const depth=painter.undo_depth();
      const [r,g,b,a]=painter.brush_colors();
      const load=Math.round(painter.loads()[0]*100);
      const state=[depth,r,g,b,a,load].join();
      if(state!==previous){
        previous=state;
        $("#undo").disabled=!depth;
        $("#tip").style.backgroundColor=a?"rgb("+[r,g,b].join()+")":"transparent";
        $("#tip").title="Brush load "+load+"%";
      }
      requestAnimationFrame(draw);
    }catch(error){fail(error);}
  }
  draw();
}
boot().catch(fail);
