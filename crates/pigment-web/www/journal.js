// A tab-local log of completed actions. Persist only the new action on pen lift.
const tools = new Set(["pick_brush","set_size","set_light","reset_light"]);
const edits = new Set(["dip","dip_jar","empty_jar","clean_brush","dry","clear","clear_palette","fill_jar"]);
// Undo applies to paint edits only. Resolve it before replay so a different
// GPU submission cadence cannot evict a checkpoint needed by a later undo.
export function committed(log) {
  const result = [], indices = [];
  for (const entry of log) {
    const op = entry[0];
    if (op === "undo") {
      if (!indices.length) throw Error("Missing undo target");
      result[indices.pop()] = null;
    } else {
      if (edits.has(op) || op === "stroke") indices.push(result.length);
      result.push(entry);
    }
  }
  return result.filter(Boolean);
}

export function journal(raw, side, warn) {
  const key = "pigment-v1-" + side + "-";
  const log = [];
  let pending, stored = 0, available = true;
  function storageError() {
    available = false;
    warn("Tab recovery unavailable. Export your strokes before leaving.");
  }
  function append(entry) {
    log.push(entry);
    if (!available) return;
    try {
      sessionStorage.setItem(key+stored,JSON.stringify(entry));
      sessionStorage.setItem(key+"count",String(++stored));
    } catch { storageError(); }
  }
  function finish() {
    if (pending) append(pending);
    pending = null;
  }
  const painter = new Proxy(raw, {
    get(target, op) {
      const fn = target[op];
      if (typeof fn !== "function") return fn;
      if (op === "begin") return (...args) => {
        const size = target.size();
        fn.apply(target,args);
        finish();
        pending = ["stroke",size,args,[]];
      };
      if (op === "extend") return (...args) => {
        fn.apply(target,args);
        pending?.[3].push(args);
      };
      if (op === "end") return () => { target.end(); finish(); };
      if (!tools.has(op) && !edits.has(op) && op !== "undo") return fn.bind(target);
      return (...args) => {
        const before = target.undo_depth();
        const result = fn.apply(target,args);
        if (op === "fill_jar" && result == null) return result;
        if (op === "undo" && !before) return result;
        if (op !== "set_size" && !op.includes("light")) finish();
        append(op === "fill_jar" ? [op,...args,result] : [op,...args]);
        return result;
      };
    }
  });
  async function restore() {
    let count;
    try { count = Number(sessionStorage.getItem(key+"count")); }
    catch { storageError(); return 0; }
    let brush = 0;
    for (;stored<count;stored++) {
      log.push(JSON.parse(sessionStorage.getItem(key+stored)));
    }
    for (const entry of committed(log)) {
      const [op,...args] = entry;
      if (op === "stroke") {
        const [size,start,moves] = args;
        const previous = raw.size();
        raw.set_size(size);
        raw.begin(...start);
        for (const move of moves) raw.extend(...move);
        raw.end();
        raw.set_size(previous);
      } else if (op === "fill_jar") {
        const slot = args.pop();
        await raw.has_paint(...args);
        if (raw.fill_jar(...args) !== slot) throw Error("Cannot recover mixed jar");
      } else if (tools.has(op) || edits.has(op) || op === "undo") {
        if (op === "pick_brush") brush = args[0];
        raw[op](...args);
      } else throw Error("Unknown saved action");
      raw.frame();
      while (!raw.is_idle()) {
        await new Promise(requestAnimationFrame);
        raw.frame();
        const errors=raw.take_errors();
        if (errors.length) throw Error(errors.join(" "));
      }
    }
    return brush;
  }
  return {painter,restore,log};
}

export function recording(log, side, blue, light) {
  const events = [];
  const brushes = ["round","flat","filbert","fan","palette_knife","soft_mop"];
  const flags = ["round_pressure","bristle_sweep","filbert_sweep","fan_sweep","knife_sweep","mop_sweep"];
  let index = 0;
  const service = (kind,params) => events.push({type:"service",brush:brushes[index],action:{kind,...params}});
  for (let i=0;i<2;i++) service("dip_rack",{slot:blue});
  const surface = palette => palette ? "palette" : "canvas";
  for (const [op,a,b,c,d] of committed(log)) {
    switch(op) {
      case "pick_brush": index = a; break;
      case "dip": service("dip_rack",{slot:a}); break;
      case "dip_jar": service("dip_custom",{slot:a}); break;
      case "clean_brush": service("wipe",{fraction:0}); break;
      case "fill_jar": events.push({type:"save_swatch",slot:d,surface:surface(a),x:Math.trunc(b),y:Math.trunc(c)}); break;
      case "empty_jar": events.push({type:"remove_swatch",slot:a}); break;
      case "clear": case "clear_palette": events.push({type:"clear",surface:surface(op==="clear_palette")}); break;
      case "dry": events.push({type:"dry_canvas"}); break;
      case "stroke": {
        const sample = ([x,y,pressure,t]) => ({x,y,pressure,timestamp_ms:Math.trunc(t)});
        events.push({type:"stroke",brush:brushes[index],diameter:a,surface:surface(b[1]),
          auto_follow:!b[1],[flags[index]]:true,samples:[sample(b.slice(2)),...c.map(sample)]});
        break;
      }
    }
  }
  return {format:"pigment-studio-recording-v3",canvas_width:side,canvas_height:side,
    lighting:{enabled:true,impasto_depth:1,canvas_weave:.35,specular_sheen:1,
      light_angle_deg:light[0],light_elevation_deg:light[1],neural_gloss:true},events};
}
