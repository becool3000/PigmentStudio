// The brushes of the desktop's rack, with the outlines from src/workbench_art.rs.
const HANDLE = "2,12 7,10.5 22,11 31,12 31,18 16,19 6,18.7 2,17 1,15";
const BRASS = "rgb(181 127 64)";
const STEEL = "rgb(156 165 166)";
// Outline, color and ferrule of the tip, then how its bristles spread, end and round off.
const TIPS = {
  Round: ["32,10.8 39,9.7 45,10 51,11.4 60,14.9 51,18.5 44,20 38,20.2 32,19.3", "rgb(171 128 86)", BRASS, 3.3, 59, 8],
  Flat: ["32,9.5 53,7.7 58,8 58,22 53,22.3 32,20.5", "rgb(193 159 114)", STEEL, 6.1, 57.5, 0],
  Filbert: ["32,9 48,8 53,8.7 57,11 59,15 57,19 53,21.3 48,22 32,21", "rgb(183 136 91)", STEEL, 6, 58, 6],
  Fan: ["32,11.5 53,2.5 57,5.3 59.5,9.6 60.5,15 59.5,20.4 57,24.7 53,27.5 32,18.5", "rgb(188 151 107)", BRASS, 10.8, 60, 6],
  PaletteKnife: ["35,12 46,7.5 54,7 60,9.5 57.5,13 48,19.8 37,21 34,18", "rgb(154 168 174)"],
  SoftMop: ["32,10 39,5.7 46,4.6 52,6 56,9.8 57,15 56,20.2 52,24 46,25.4 39,24.3 32,20", "rgb(222 215 194)", BRASS, 9, 56.6, 10],
};

const shaded = (points, color) =>
  `<polygon points="${points}" fill="${color}"/><polygon points="${points}" fill="url(#shade)" stroke="#0007" stroke-width=".6"/>`;

/** Inline SVG of a brush. `paintTip` colors it. */
export function brushDrawing(name) {
  const [tip, color, ferrule, spread, end, taper] = TIPS[name];
  let detail = "";
  if (ferrule) {
    const top = Number(tip.split(" ")[0].split(",")[1]);
    for (let i = 0; i < 11; i++) {
      const offset = (i - 5) / 5;
      const start = name === "Fan" ? 38 + 4 * Math.abs(offset) : 34;
      const x = end - taper * offset ** 2;
      const y = offset * spread;
      detail += `<polyline points="${start},${15 + offset * 2.9} ${(start + x) / 2},${15 + y * 0.78} ${x},${15 + y}" fill="none" stroke="${i % 3 ? "#fff" : "#000"}" stroke-opacity="${i % 3 ? 0.28 : 0.4}" stroke-width=".46"/>`;
    }
    detail += shaded(`23,11.3 34,${top - 0.7} 34,${30.7 - top} 23,19`, ferrule);
  } else {
    detail = `<path d="M37 13 55 8.9" stroke="#dadada" stroke-width=".9"/><path d="M27 15 36.5 17.5" stroke="rgb(106 120 126)" stroke-width="3"/>`;
  }
  // The paint covers the bristles from their end, as far as the brush is loaded.
  return `<svg viewBox="0 0 75 30" aria-hidden="true"><defs>
    <linearGradient id="shade" x2="0" y2="1"><stop stop-color="#fff" stop-opacity=".22"/><stop offset=".5" stop-opacity="0"/><stop offset="1" stop-opacity=".4"/></linearGradient>
    <clipPath id="tip-${name}"><polygon points="${tip}"/></clipPath></defs>
    <g transform="scale(1.2 1)">${shaded(HANDLE, "rgb(141 85 43)")}${shaded(tip, color)}${detail}<rect class="paint" y="0" height="30" x="61" width="0" clip-path="url(#tip-${name})"/></g></svg>`;
}

export function paintTip(drawing, color, share) {
  const paint = drawing.querySelector(".paint");
  const width = color ? 27 * share : 0;
  paint.setAttribute("x", 61 - width);
  paint.setAttribute("width", width);
  paint.setAttribute("fill", color ?? "none");
}

/** A glass jar with a lid. The paint is `.paint`. */
export const JAR = `<svg viewBox="0 0 40 36" width="27" height="24" aria-hidden="true">
  <rect x="5" y="31" width="30" height="4" rx="2" fill="#111"/>
  <rect x="3.5" y="9.5" width="33" height="23" rx="4" fill="rgb(56 57 57)" stroke="rgb(113 119 116)"/>
  <path d="M5.5 14V28" stroke="rgb(145 150 143)"/><path d="M8 31H32" stroke="rgb(96 99 95)"/>
  <rect x="7" y="12" width="27" height="18" rx="1" fill="#171717"/><rect class="paint" x="8" y="13" width="25" height="16"/>
  <rect x="6.5" y="2.5" width="27" height="7.5" rx="2" fill="rgb(49 48 46)" stroke="rgb(109 103 93)"/>
  <path d="M9 4H31" stroke="rgb(124 115 100)"/><path d="M11 5.5V8.5M15.5 5.5V8.5M20 5.5V8.5M24.5 5.5V8.5M29 5.5V8.5" stroke="rgb(83 79 71)"/></svg>`;

/** The desktop's swatch: flat color with a few pale bristle marks. */
export const swatch = (rgb) =>
  `<svg viewBox="0 0 35 23" width="35" height="23" aria-hidden="true"><rect width="35" height="23" fill="rgb(${rgb})"/><path d="M3.5 15.6 19.6 3.7M5.6 18.9 25.6 3.7M11.9 20 30.5 6M18.2 19.8 32.2 9" stroke="#fff" stroke-opacity=".125" stroke-width=".7"/></svg>`;
