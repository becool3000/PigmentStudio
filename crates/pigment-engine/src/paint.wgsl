struct Dab {
    bounds: vec4<u32>,
    brush: vec4<f32>,
    axis: vec4<f32>,
    mode: vec4<u32>, // operation, brush index, pigment or source x, source y
    tubes: vec4<u32>, // one-based palette recipe
    sweep: vec4<f32>, // brush displacement, end radius and end pressure
}
struct Pigments { lo: vec4<f32>, hi: vec4<f32>, material: vec4<f32>, latent: vec4<f32> }
struct Band { k0: vec4<f32>, k1: vec4<f32>, s0: vec4<f32>, s1: vec4<f32>, xyz: vec4<f32> }
struct AutoFlow { recipe: Pigments, enabled: u32, pad0: u32, pad1: u32, pad2: u32 }
struct BrushState {
    loads: array<Pigments, 14>,
    transfer: array<Pigments, 3>,
    slots: array<u32, 8>,
    placement_ok: u32,
    canvas_w: u32,
    canvas_h: u32,
    atlas_w: u32,
    flow: array<AutoFlow, 6>,
}
@group(0) @binding(0) var<storage, read_write> canvas: array<Pigments>;
@group(0) @binding(1) var<storage, read_write> state: BrushState;
@group(0) @binding(2) var<uniform> dab: Dab;
@group(0) @binding(3) var output: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(4) var<storage, read> bands: array<Band>;
@group(0) @binding(5) var<storage, read_write> ink_step: array<vec2<f32>>;
@group(0) @binding(6) var<storage, read_write> ink_canvas: array<vec2<f32>>;
@group(0) @binding(7) var<storage, read_write> dry_canvas: array<Pigments>;

struct DrySubstrate {
    r0: vec4<u32>,
    r1: vec4<u32>,
    r2: vec4<u32>,
    r3: vec4<u32>,
};

@group(0) @binding(8) var<storage, read_write> dry_substrate: array<DrySubstrate>;
@group(0) @binding(9) var<storage, read_write> reference_layer: array<u32>;
@group(0) @binding(10) var<storage, read_write> sketch_canvas: array<f32>;
@group(0) @binding(11) var<storage, read_write> paint_step: array<Pigments>;
var<workgroup> sampled: array<Pigments, 64>;
var<workgroup> weights: array<f32, 64>;
var<workgroup> occupied: array<atomic<u32>, 8>;

fn zero() -> Pigments { return Pigments(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0)); }
fn add(a: Pigments, b: Pigments) -> Pigments { return Pigments(a.lo + b.lo, a.hi + b.hi, a.material + b.material, a.latent + b.latent); }
fn scale(a: Pigments, s: f32) -> Pigments { return Pigments(a.lo * s, a.hi * s, a.material * s, a.latent * s); }
fn amount(a: Pigments) -> f32 { return dot(a.lo, vec4<f32>(1.0)) + dot(a.hi, vec4<f32>(1.0)); }
fn sheen_profile(paint: Pigments) -> vec2<f32> {
    let mass = amount(paint);
    if (mass <= 0.000001) { return vec2<f32>(0.42, 0.53); }
    return clamp(paint.material.xy / mass, vec2<f32>(0.0), vec2<f32>(1.0));
}
// Estimate how much the film hides its substrate at the middle spectral band.
fn finish_coverage(wet: Pigments) -> f32 {
    let band = bands[15];
    let clear_mica = min(wet.lo.w, wet.latent.x);
    let k = max(0.0, dot(wet.lo, band.k0) + dot(wet.hi, band.k1) - clear_mica * band.k0.w);
    let s = max(0.0, dot(wet.lo, band.s0) + dot(wet.hi, band.s1) - clear_mica * band.s0.w);
    let u = sqrt(k * (k + 2.0 * s));
    // Kubelka–Munk reflectance difference over ideal white and black.
    let t = tanh(u);
    var km_cover = 0.0;
    if (u < 0.00001) {
        km_cover = clamp(s / (1.0 + s), 0.0, 1.0);
    } else {
        let black = s * t / (u + (k + s) * t);
        let white = (u - k * t) / (u + k * t);
        km_cover = clamp(1.0 - (white - black), 0.0, 1.0);
    }
    return max(km_cover, clamp(wet.latent.x * 0.85, 0.0, 1.0));
}

// Wet zw carry gold and silver mass. Dry pixels only need the visible surface.
// Negative z marks two 12+12 bit pairs, exactly representable in f32.
fn metal_fraction(p: Pigments) -> vec2<f32> {
    let m = max(p.material.zw, vec2<f32>(0.0));
    return m / max(max(amount(p), m.x+m.y), 0.000001);
}
fn packed_surface(dry: Pigments) -> vec2<f32> {
    return vec2<f32>(-dry.material.z - 1.0, dry.material.w);
}
fn visible_metals(wet: Pigments, dry: Pigments) -> vec2<f32> {
    let top = metal_fraction(wet);
    if (amount(dry) <= 0.000001) { return top; }
    var base = vec2<f32>(0.0);
    if (dry.material.z < 0.0) {
        let pair = packed_surface(dry);
        base = (pair - floor(pair / 4096.0)*4096.0) / 4095.0;
    }
    if (amount(wet) <= 0.000001) { return base; }
    return mix(base, top, finish_coverage(wet));
}

fn dry_finish(dry: Pigments) -> vec2<f32> {
    if (dry.material.z < 0.0) { return floor(packed_surface(dry) / 4096.0) / 4095.0; }
    // Older saves have zero in both spare floats. Offset roughness marks a resolved finish.
    if (dry.material.w >= 1.0) { return vec2<f32>(dry.material.z, dry.material.w - 1.0); }
    return sheen_profile(dry);
}

fn visible_finish(wet: Pigments, dry: Pigments) -> vec2<f32> {
    if (amount(dry) <= 0.000001) { return sheen_profile(wet); }
    if (amount(wet) <= 0.000001) { return dry_finish(dry); }
    return mix(dry_finish(dry), sheen_profile(wet), finish_coverage(wet));
}

fn mica_fraction(p: Pigments) -> f32 {
    let a = amount(p);
    return select(0.0, clamp(p.latent.x / a, 0.0, 1.0), a > 0.000001);
}
fn mica_thickness(p: Pigments) -> f32 {
    return select(0.5, clamp(p.latent.y / p.latent.x, 0.0, 1.0), p.latent.x > 0.000001);
}
fn visible_mica(wet: Pigments, dry: Pigments) -> vec2<f32> {
    let top_f = mica_fraction(wet);
    let top_t = mica_thickness(wet);
    if (amount(dry) <= 0.000001) { return vec2<f32>(top_f, top_t); }
    let base_f = mica_fraction(dry);
    let base_t = mica_thickness(dry);
    if (amount(wet) <= 0.000001) { return vec2<f32>(base_f, base_t); }
    let cover = finish_coverage(wet);
    let f = mix(base_f, top_f, cover);
    let wb = base_f * (1.0 - cover);
    let wt = top_f * cover;
    let t = select(0.5, (base_t * wb + top_t * wt) / (wb + wt), wb + wt > 0.000001);
    return vec2<f32>(f, t);
}

fn pure(id: u32, mass: f32) -> Pigments {
    let ids = vec4<u32>(id);
    return Pigments(
        select(vec4<f32>(0.0), vec4<f32>(mass), ids == vec4<u32>(0u, 1u, 2u, 3u)),
        select(vec4<f32>(0.0), vec4<f32>(mass), ids == vec4<u32>(4u, 5u, 6u, 7u)),
        vec4<f32>(0.42 * mass, 0.53 * mass, 0.0, 0.0),
        vec4<f32>(0.0)
    );
}
fn cw() -> u32 { return select(state.canvas_w, 1024u, state.canvas_w == 0u); }
fn ch() -> u32 { return select(state.canvas_h, 1024u, state.canvas_h == 0u); }
fn aw() -> u32 { return select(state.atlas_w, 1024u, state.atlas_w == 0u); }
fn index(pixel: vec2<u32>) -> u32 { return pixel.y * aw() + pixel.x; }
fn cindex(pixel: vec2<u32>) -> u32 { return pixel.y * cw() + pixel.x; }

fn wrap_canvas_pixel(raw: vec2<u32>, wrap: bool) -> vec2<u32> {
    return select(raw, vec2<u32>(raw.x % cw(), raw.y % ch()), wrap);
}

fn tip_delta(pixel: vec2<u32>) -> vec2<f32> {
    var delta = vec2<f32>(pixel) + vec2<f32>(0.5) - dab.brush.xy;
    if (dab.mode.w != 0u) {
        let size = vec2<f32>(f32(cw()), f32(ch()));
        delta = delta - round(delta / size) * size;
    }
    return delta;
}

fn filbert_contact(across: f32, along: f32, pressure: f32, tooth: f32) -> f32 {
    let oval = vec2<f32>(across, along / 0.52);
    let edge = 1.0 - smoothstep(0.22, 1.0, dot(oval, oval));
    let rhythm = (across + 1.0) * 4.2 + 0.18 * sin(across * 8.0);
    let groove = smoothstep(0.07, 0.29, abs(fract(rhythm) - 0.5));
    let bristles = mix(mix(0.43, 0.76, pressure), 1.0, groove);
    let light_contact = mix(0.28, 1.0, tooth);
    let contact = mix(light_contact * 0.26, 1.0, smoothstep(0.06, 0.56, pressure));
    return edge * bristles * contact;
}

fn fan_contact(across: f32, along: f32, pressure: f32, tooth: f32) -> f32 {
    let spread = smoothstep(0.10, 0.88, pressure);
    let tuft_phase = (across + 1.0) * 4.5 + 0.11 * sin(across * 6.0);
    let gap = abs(fract(tuft_phase) - 0.5);
    let half_width = mix(0.16, 0.51, spread);
    let tuft = 1.0 - smoothstep(half_width - 0.12, half_width + 0.02, gap);
    let overlap = mix(0.0, 0.62, spread);
    let arc = along + 0.22 * across * across;
    let depth = mix(0.20, 0.29, pressure);
    let edge = (1.0 - smoothstep(0.84, 1.0, abs(across))) * (1.0 - smoothstep(0.16, 1.0, abs(arc) / depth));
    let contact = mix(0.24, 1.0, smoothstep(0.04, 0.64, pressure));
    let grain = mix(mix(0.64, 1.0, tooth), 1.0, spread);
    return edge * mix(tuft, 1.0, overlap) * contact * grain;
}

// The major axis runs along the path. Diameter still defines its full length.
fn directional_mop_contact(p: vec2<f32>, across_axis: vec2<f32>) -> f32 {
    let across = dot(p, across_axis) / 0.48;
    let along = dot(p, vec2<f32>(-across_axis.y, across_axis.x));
    return 1.0 - smoothstep(0.15, 1.0, length(vec2<f32>(across, along)));
}

fn tip(pixel: vec2<u32>) -> vec2<f32> {
    let p = tip_delta(pixel) / dab.brush.z;
    let profile = dab.mode.z;
    if (profile == 0u) {
        let contact = select(1.0, dab.axis.w, dab.axis.w > 0.0);
        var q = p;
        if (dab.axis.z > 1.01) {
            let local = vec2<f32>(dot(p, dab.axis.xy), dot(p, vec2<f32>(-dab.axis.y, dab.axis.x)));
            q = vec2<f32>(local.x / dab.axis.z, local.y);
        }
        return vec2<f32>((1.0 - smoothstep(0.3, 1.0, length(q))) * contact, 0.0);
    }
    if (profile == 5u) {
        // Soft Mop: wide, feathered radial blender
        return vec2<f32>(1.0 - smoothstep(0.15, 1.0, length(p)), 0.0);
    }

    if (profile == 6u) {
        return vec2<f32>(directional_mop_contact(p, dab.axis.xy), 0.0);
    }

    let local = vec2<f32>(dot(p, dab.axis.xy), dot(p, vec2<f32>(-dab.axis.y, dab.axis.x)));
    let width = mix(select(0.83, 0.70, profile == 2u && dab.axis.w > 0.0), 1.0, dab.brush.w);
    let across = local.x / width;
    let group = clamp(floor((across + 1.0) * 1.5), 0.0, 2.0);
    let furrow = smoothstep(0.08, 0.28, min(fract((across + 1.0) * 4.5), 1.0 - fract((across + 1.0) * 4.5)));

    let weave_tooth = clamp((cos(f32(pixel.x) * 1.9635) - cos(f32(pixel.y) * 1.9635)) * 0.5 + 0.5, 0.0, 1.0);
    let dry_skip = smoothstep(0.0, 0.28, dab.axis.z);
    let tooth_mask = mix(smoothstep(0.35, 0.72, weave_tooth), 1.0, dry_skip);

    if (profile == 4u) {
        // Palette Knife: crisp steel blade edge with trailing ridge bias
        let along = abs(local.y) / 0.22;
        let across_edge = 1.0 - smoothstep(0.86, 1.0, abs(across));
        let square = min(across_edge, 1.0 - smoothstep(0.86, 1.0, along));
        // Give consecutive moving dabs a gradual overlap along the travel axis.
        let continuous = across_edge * (1.0 - smoothstep(0.18, 1.0, along));
        let blade = select(square, continuous, dab.axis.w > 0.0);
        let ridge = 0.85 + 0.15 * smoothstep(-0.22, 0.22, -local.y);
        return vec2<f32>(blade * ridge, group);
    }

    if (profile == 2u) {
        // Filbert: almond/oval tip with soft tapered corners and bristle grooves
        if (dab.axis.w > 0.0) {
            return vec2<f32>(filbert_contact(across, local.y, dab.brush.w, smoothstep(0.3, 0.83, weave_tooth)), group);
        }
        let edge = length(vec2<f32>(across, local.y / 0.52));
        let shape = 1.0 - smoothstep(0.55, 1.0, edge);
        let bristles = 0.58 + 0.42 * furrow;
        return vec2<f32>(shape * bristles * tooth_mask, group);
    }

    if (profile == 3u) {
        // Fan Brush: curved arc of 9 separated bristle tufts
        if (dab.axis.w > 0.0) {
            return vec2<f32>(fan_contact(across, local.y, dab.brush.w, smoothstep(0.3, 0.83, weave_tooth)), group);
        }
        let arc_y = local.y + 0.22 * across * across;
        let edge = max(abs(across), abs(arc_y) / 0.26);
        let shape = 1.0 - smoothstep(0.65, 1.0, edge);
        let tuft = pow(abs(sin(across * 14.137)), mix(2.2, 0.75, dab.brush.w));
        return vec2<f32>(shape * tuft * tooth_mask, group);
    }

    // Upgraded Hog-Bristle Flat: crisp corners + persistent deep bristle furrows
    let edge = max(abs(across), abs(local.y) / 0.36);
    let ridge = mix(0.42 + 0.58 * furrow, 0.72 + 0.28 * furrow, dab.brush.w);
    return vec2<f32>((1.0 - smoothstep(0.76, 1.0, edge)) * ridge * tooth_mask, group);
}

fn sweep_distance() -> f32 {
    return length(dab.sweep.xy) / (0.125 * (dab.brush.z + dab.sweep.z));
}

fn hog_bristle_contact(across: f32, along: f32, pressure: f32, tooth: f32) -> f32 {
    let clumps = (across + 1.0) * 4.6 + 0.23 * sin(across * 8.7);
    let gap = abs(fract(clumps) - 0.5);
    let bundle = 1.0 - smoothstep(0.22, 0.48, gap);
    let stiffness = 0.07 + 0.17 * (0.5 + 0.5 * sin(floor(clumps) * 2.4));
    let light_touch = bundle * smoothstep(stiffness, stiffness + 0.24, pressure + 0.10 * tooth);
    let full_contact = mix(0.68, 1.0, bundle);
    let bristles = mix(light_touch * mix(0.20, 1.0, tooth), full_contact, smoothstep(0.20, 0.68, pressure));
    let edge = (1.0 - smoothstep(0.82, 1.0, abs(across))) * (1.0 - smoothstep(0.18, 1.0, abs(along) / 0.36));
    return edge * bristles;
}

// Integrate directional contact over a short segment. Each quadrature
// point contributes to the lanes it crosses, so turning keeps the split load.
fn moving_contact(delta: vec2<f32>, t: f32, tooth: f32) -> vec3<f32> {
    let p = (delta - (t - 0.5) * dab.sweep.xy) / mix(dab.brush.z, dab.sweep.z, t);
    let pressure = mix(dab.brush.w, dab.sweep.w, t);
    if (dab.mode.z == 0u) {
        let rp = clamp((pressure - 0.015) / 0.735, 0.0, 1.0);
        let rc = 0.08 + 0.92 * rp * rp * (3.0 - 2.0 * rp);
        let c = (1.0 - smoothstep(0.3, 1.0, length(p))) * rc;
        return vec3<f32>(c, 0.0, 0.0);
    }
    if (dab.mode.z == 5u) {
        let c = 1.0 - smoothstep(0.15, 1.0, length(p));
        return vec3<f32>(c, 0.0, 0.0);
    }
    let axis = normalize(mix(dab.axis.xy, dab.axis.zw, t));
    if (dab.mode.z == 6u) {
        return vec3<f32>(directional_mop_contact(p, axis), 0.0, 0.0);
    }
    let filbert = dab.mode.z == 2u;
    let across = dot(p, axis) / mix(select(0.83, 0.70, filbert), 1.0, pressure);
    let along = dot(p, vec2<f32>(-axis.y, axis.x));
    let flat = dab.mode.z == 1u;
    let fan = dab.mode.z == 3u;
    var contact: f32;
    if (flat) {
        contact = hog_bristle_contact(across, along, pressure, tooth);
    } else if (filbert) {
        contact = filbert_contact(across, along, pressure, tooth);
    } else if (fan) {
        contact = fan_contact(across, along, pressure, tooth);
    } else {
        let sides = 1.0 - smoothstep(0.86, 1.0, abs(across));
        let travel = 1.0 - smoothstep(0.18, 1.0, abs(along) / 0.22);
        let ridge = 0.85 + 0.15 * smoothstep(-0.22, 0.22, -along);
        contact = sides * travel * ridge;
    }
    let blend = select(0.05, 0.10, flat || filbert || fan);
    let center = smoothstep(-0.33 - blend, -0.33 + blend, across);
    let far = smoothstep(0.33 - blend, 0.33 + blend, across);
    return vec3<f32>(1.0 - center, center - far, far) * contact;
}

fn swept_exposure(pixel: vec2<u32>) -> vec3<f32> {
    let delta = tip_delta(pixel);
    var tooth = 1.0;
    if (dab.mode.z == 1u || dab.mode.z == 2u || dab.mode.z == 3u) {
        let weave = (cos(f32(pixel.x) * 1.9635) - cos(f32(pixel.y) * 1.9635)) * 0.5 + 0.5;
        tooth = smoothstep(0.3, 0.83, weave);
    }
    let ends = moving_contact(delta, 0.0694318, tooth) + moving_contact(delta, 0.9305682, tooth);
    let middle = moving_contact(delta, 0.3300095, tooth) + moving_contact(delta, 0.6699905, tooth);
    return (ends * 0.1739274 + middle * 0.3260726) * sweep_distance();
}

fn pickup_rate(rate: f32, exposure: f32) -> f32 {
    if (dab.sweep.z > 0.0) {
        return 1.0 - pow(1.0 - rate, exposure);
    }
    return rate * exposure;
}

fn base_pickup_rate() -> f32 {
    let pressure = select(dab.brush.w, 0.5 * (dab.brush.w + dab.sweep.w), dab.sweep.z > 0.0);
    var canvas_rate = mix(0.075, 0.23, pressure);
    if (dab.mode.z == 4u) {
        canvas_rate = mix(0.45, 0.80, pressure);
    } else if (dab.mode.z == 5u || dab.mode.z == 6u) {
        canvas_rate = mix(0.28, 0.52, pressure);
    }
    let palette_rate = mix(0.16, 0.43, pressure);
    return select(canvas_rate, palette_rate, dab.brush.y >= f32(ch()));
}

fn tuned_pickup_rate(base: f32) -> f32 {
    let scale = select(1.0, bitcast<f32>(dab.tubes.x), dab.tubes.z != 0u);
    return min(base * scale, 0.95);
}

// XYZ are the original laydown weights. W is the pickup coefficient per unit
// weight, shared by gather and apply so each lane removes exactly what it lifts.
fn swept_transfer(pixel: vec2<u32>, base: f32, tuned: f32) -> vec4<f32> {
    let exposure = swept_exposure(pixel);
    let total = dot(exposure, vec3<f32>(1.0));
    let unit = pickup_rate(base, 1.0);
    let lifted = pickup_rate(base, total);
    let weights = exposure * (lifted / (max(total, 0.00000001) * unit));
    if (tuned == base || lifted <= 0.0) {
        return vec4<f32>(weights, unit);
    }
    let weight = dot(weights, vec3<f32>(1.0));
    return vec4<f32>(weights, pickup_rate(tuned, total) / max(weight, 0.00000001));
}

@compute @workgroup_size(64)
fn gather(@builtin(local_invocation_index) i: u32, @builtin(workgroup_id) work: vec3<u32>) {
    let group = work.x;
    let count = dab.bounds.z * dab.bounds.w;
    let base = base_pickup_rate();
    let tuned = tuned_pickup_rate(base);
    var paint = zero();
    var area = 0.0;
    for (var k = i; k < count; k += 64u) {
        let pixel = wrap_canvas_pixel(
            dab.bounds.xy + vec2<u32>(k % dab.bounds.z, k / dab.bounds.z),
            dab.mode.w != 0u
        );
        if (dab.sweep.z > 0.0) {
            let transfer = swept_transfer(pixel, base, tuned);
            let lane = transfer[group];
            if (lane > 0.0) {
                paint = add(paint, scale(canvas[index(pixel)], transfer.w * lane));
                area += lane;
            }
        } else {
            let footprint = tip(pixel);
            if (u32(footprint.y) == group && footprint.x > 0.0) {
                paint = add(paint, scale(canvas[index(pixel)], pickup_rate(tuned, footprint.x)));
                area += footprint.x;
            }
        }
    }
    sampled[i] = paint;
    weights[i] = area;
    workgroupBarrier();
    for (var step = 32u; step > 0u; step >>= 1u) {
        if (i < step) {
            sampled[i] = add(sampled[i], sampled[i + step]);
            weights[i] += weights[i + step];
        }
        workgroupBarrier();
    }
    if (i == 0u) {
        let load_index = dab.mode.y + group;
        let area_sum = weights[0];
        let flow = state.flow[(dab.mode.y + 2u) / 3u];
        let feed = flow.recipe;
        let capacity = select(61333.333, 184000.0, dab.mode.y == 0u || dab.mode.y == 13u);
        let feeding = flow.enabled != 0u && amount(feed) > 0.0 && area_sum > 0.0;
        var load = state.loads[load_index];
        if (feeding) {
            load = add(load, scale(feed, max(0.0, capacity - amount(load))));
        }
        let mixed = add(load, sampled[0]);
        let pressure = select(dab.brush.w, 0.5 * (dab.brush.w + dab.sweep.w), dab.sweep.z > 0.0);
        let laydown = select(1.0, bitcast<f32>(dab.tubes.y), dab.tubes.z != 0u);
        let deposit_rate = laydown * select(
            mix(0.085, 0.25, pressure),
            mix(0.14, 0.38, pressure),
            dab.mode.z == 4u
        );
        var load_fraction = laydown * mix(0.045, 0.12, pressure);
        if (dab.sweep.z > 0.0) {
            load_fraction = 1.0 - pow(1.0 - load_fraction, sweep_distance());
        }
        let deposit = min(area_sum * deposit_rate, amount(mixed) * load_fraction);
        let used_fraction = deposit / max(amount(mixed), 0.00000001);
        var remaining = scale(mixed, 1.0 - used_fraction);
        if (feeding) {
            // This is paint supplied externally by Auto Flow. Canvas pickup and
            // deposition remain conservative; incoming supply replaces only lost load.
            remaining = add(remaining, scale(feed, max(0.0, capacity - amount(remaining))));
        }
        state.loads[load_index] = remaining;
        state.transfer[group] = scale(mixed, used_fraction / max(area_sum, 0.00000001));
    }
}

@compute @workgroup_size(64)
fn choose_slots(@builtin(local_invocation_index) lane: u32) {
    if (lane < 8u) { atomicStore(&occupied[lane], 0u); }
    workgroupBarrier();
    for (var i = lane; i < 32768u; i += 64u) {
        let x = i % 512u;
        let y = i / 512u + ch();
        let relative = vec2<f32>(vec2<u32>(x % 64u, y - ch())) + vec2<f32>(0.5) - vec2<f32>(32.0);
        if (dot(relative, relative) < 361.0 && amount(canvas[index(vec2<u32>(x, y))]) > 0.003) {
            atomicStore(&occupied[x / 64u], 1u);
        }
    }
    workgroupBarrier();
    if (lane == 0u) {
        var required = 0u;
        for (var i = 0u; i < 4u; i++) {
            required += select(0u, 1u, dab.tubes[i] != 0u);
        }
        for (var i = 0u; i < 8u; i++) { state.slots[i] = 0u; }
        state.placement_ok = 0u;
        var span = 0u;
        for (var i = 0u; i < 8u; i++) {
            if (atomicLoad(&occupied[i]) != 0u) {
                span = 0u;
                continue;
            }
            span++;
            if (span == required) {
                for (var j = 0u; j < required; j++) {
                    state.slots[i + 1u - required + j] = dab.tubes[j];
                }
                state.placement_ok = 1u;
                break;
            }
        }
    }
}

fn srgb(linear: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(linear, vec3<f32>(1.0 / 2.4)) - 0.055,
                  12.92 * linear, linear <= vec3<f32>(0.0031308));
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4)),
                  c / 12.92, c <= vec3<f32>(0.04045));
}

fn diffuse_reflectance(r: f32) -> f32 {
    return 0.4 * r / max(1.0 - 0.60 * r, 0.00001);
}

fn xyz_to_linear_rgb(xyz: vec3<f32>) -> vec3<f32> {
    return clamp(vec3<f32>(
        dot(xyz, vec3<f32>(3.2404542, -1.5371385, -0.4985314)),
        dot(xyz, vec3<f32>(-0.969266, 1.8760108, 0.041556)),
        dot(xyz, vec3<f32>(0.0556434, -0.2040259, 1.0572252))
    ), vec3<f32>(0.0), vec3<f32>(1.0));
}

// The wet film follows K-M over black. For a stack with dried paint, use the
// combined pigment as an estimate because the dry substrate stores one backing.
fn paint_over_black(paint: Pigments) -> vec3<f32> {
    if (amount(paint) <= 0.00001) { return vec3<f32>(0.0); }
    var xyz = vec3<f32>(0.0);
    for (var i = 0u; i < 31u; i++) {
        let band = bands[i];
        let k_tot = dot(paint.lo, band.k0) + dot(paint.hi, band.k1);
        let s_tot = dot(paint.lo, band.s0) + dot(paint.hi, band.s1);
        let s_safe = max(s_tot, 0.000001);
        let r = k_tot / s_safe;
        let a = 1.0 + r;
        let b = sqrt(r * (r + 2.0));
        let r_inf = 1.0 / (a + b);
        let u = sqrt(k_tot * (k_tot + 2.0 * s_tot));
        let e2 = exp(-2.0 * u);

        let r_int_b = clamp((r_inf * (1.0 - e2)) / max(1.0 - e2 * r_inf * r_inf, 0.00001), 0.0, 1.0);
        xyz += diffuse_reflectance(r_int_b) * band.xyz.xyz;
    }
    return xyz_to_linear_rgb(xyz);
}

fn composite_linear_color(wet: Pigments, at: u32, is_canvas: bool) -> vec3<f32> {
    let wet_total = amount(wet);
    if (!is_canvas && wet_total <= 0.00001) { return vec3<f32>(1.0); }

    var sub: DrySubstrate;
    var words: array<u32, 16>;
    if (is_canvas) {
        sub = dry_substrate[cindex(vec2<u32>(at % aw(), at / aw()))];
        if (wet_total <= 0.00001
            && all(sub.r0 == vec4<u32>(0xFFFFFFFFu))
            && all(sub.r1 == vec4<u32>(0xFFFFFFFFu))
            && all(sub.r2 == vec4<u32>(0xFFFFFFFFu))
            && all(sub.r3 == vec4<u32>(0xFFFFFFFFu))) {
            return vec3<f32>(1.0);
        }
        words = array<u32, 16>(
            sub.r0.x, sub.r0.y, sub.r0.z, sub.r0.w,
            sub.r1.x, sub.r1.y, sub.r1.z, sub.r1.w,
            sub.r2.x, sub.r2.y, sub.r2.z, sub.r2.w,
            sub.r3.x, sub.r3.y, sub.r3.z, sub.r3.w
        );
    }

    var xyz = vec3<f32>(0.0);
    for (var w = 0u; w < 16u; w++) {
        var r_sub2 = vec2<f32>(1.0);
        if (is_canvas) {
            r_sub2 = unpack2x16unorm(words[w]);
        }
        for (var c = 0u; c < 2u; c++) {
            let i = w * 2u + c;
            if (i >= 31u) { break; }
            let band = bands[i];
            let r_sub = r_sub2[c];
            var r_int = r_sub;
            if (wet_total > 0.00001) {
                let clear_mica = min(wet.lo.w, wet.latent.x);
                let k_wet = max(0.0, dot(wet.lo, band.k0) + dot(wet.hi, band.k1) - clear_mica * band.k0.w);
                let s_wet = max(0.0, dot(wet.lo, band.s0) + dot(wet.hi, band.s1) - clear_mica * band.s0.w);
                let s_safe = max(s_wet, 0.000001);
                let r = k_wet / s_safe;
                let a = 1.0 + r;
                let b = sqrt(r * (r + 2.0));
                let r_inf = 1.0 / (a + b);
                let u = sqrt(k_wet * (k_wet + 2.0 * s_wet));
                let e2 = exp(-2.0 * u);

                let denom = max(1.0 - r_sub * r_inf, 0.00001);
                let d_val = (r_inf - r_sub) / denom;
                let d_denom = max(1.0 - e2 * r_inf * d_val, 0.00001);
                r_int = clamp((r_inf - e2 * d_val) / d_denom, 0.0, 1.0);
            }

            // Saunderson surface boundary correction (SPEX diffuse body reflectance)
            xyz += diffuse_reflectance(r_int) * band.xyz.xyz;
        }
    }
    return xyz_to_linear_rgb(xyz);
}

// The unused 32nd spectral half-word stores wet and cured axial directions.
// 255 means unoriented (including legacy white padding). Opposite strokes agree.
fn flake_angle(axis: vec2<f32>) -> u32 {
    let turns = fract(atan2(axis.y, axis.x) / 3.14159265);
    return min(254u,u32(turns * 255.0));
}

fn visible_axis(word: u32, wet: Pigments, dry: Pigments) -> u32 {
    var top = (word >> 16u) & 255u;
    // A glass film carries its own axis even when it has no board substrate.
    // Doubled angles interpolate across the axial 0/180 degree seam.
    if (dot(wet.latent.zw, wet.latent.zw) > 1e-12) {
        let angle = atan2(wet.latent.w, wet.latent.z);
        top = u32(round(fract(angle / 6.28318531) * 255.0)) % 255u;
    }
    let ground = word >> 24u;
    if (dry.material.z >= 0.0 && dry.latent.x <= 0.000001) { return top; }
    if (amount(wet) <= 0.000001) { return ground; }
    let cover = finish_coverage(wet);
    let m = metal_fraction(wet);
    let d = visible_metals(zero(),dry);
    let mw = m.x + m.y + mica_fraction(wet);
    let md = d.x + d.y + mica_fraction(dry);
    return select(ground, top, cover * mw > (1.0 - cover) * md);
}

@compute @workgroup_size(8, 8)
fn apply(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= dab.bounds.zw)) { return; }
    let wrap = dab.mode.w != 0u && (dab.mode.x == 0u || dab.mode.x == 9u || dab.mode.x == 15u || dab.mode.x == 18u);
    let pixel = wrap_canvas_pixel(dab.bounds.xy + id.xy, wrap);
    let at = index(pixel);
    var paint = canvas[at];
    if (dab.mode.x == 0u) {
        let base = base_pickup_rate();
        let tuned = tuned_pickup_rate(base);
        var contact = 0.0;
        if (dab.sweep.z > 0.0) {
            let transfer = swept_transfer(pixel, base, tuned);
            let weights = transfer.xyz;
            let w = dot(weights, vec3<f32>(1.0));
            if (w <= 0.0) { return; }
            contact = w;
            let transferred = add(scale(state.transfer[0], weights.x), scale(state.transfer[1], weights.y));
            let deposited = add(transferred, scale(state.transfer[2], weights.z));
            paint = add(scale(paint, max(0.0, 1.0 - transfer.w * w)), deposited);
        } else {
            let footprint = tip(pixel);
            let w = footprint.x;
            if (w <= 0.0) { return; }
            contact = w;
            paint = add(scale(paint, 1.0 - pickup_rate(tuned, w)), scale(state.transfer[u32(footprint.y)], w));
        }
        if (pixel.y < ch() && pixel.x < cw() && contact > 0.015 && paint.material.z + paint.material.w + paint.latent.x > 0.000001) {
            var axis = 255u;
            if (dot(dab.sweep.xy,dab.sweep.xy) > 0.000001) {
                axis = flake_angle(dab.sweep.xy);
            } else if (dab.tubes.w > 0u) {
                axis = min(254u,dab.tubes.w-1u);
            } else if (dab.mode.z != 0u) {
                axis = flake_angle(vec2<f32>(-dab.axis.y,dab.axis.x));
            }
            let cat = cindex(pixel);
            let old = dry_substrate[cat].r3.w;
            if (axis != 255u || amount(canvas[at]) < 0.000001) {
                dry_substrate[cat].r3.w = (old & 0xff00ffffu) | (axis << 16u);
                let theta = f32(axis) * (6.28318531 / 255.0);
                let weight = select(amount(paint), 0.0, axis == 255u);
                paint.latent.z = weight * cos(theta);
                paint.latent.w = weight * sin(theta);
            }
        }
        canvas[at] = paint;
    } else if (dab.mode.x == 20u) {
        // A stencil supplies fresh oil without borrowing a brush or disturbing its load.
        var mass = 3.0;
        if (dab.sweep.x > 0.0) {
            let p = vec2<f32>(pixel);
            let along = dot(p, dab.sweep.zy);
            let across = dot(p, vec2<f32>(-dab.sweep.y, dab.sweep.z));
            let groove = across + 1.4 * sin(along * 0.063 + across * 0.12);
            mass = dab.sweep.x * (1.0 + 0.32*sin(groove*2.7) + 0.24*sin(groove*0.72));
        }
        let fresh = Pigments(dab.brush, dab.axis, vec4<f32>(0.42,0.53,0.0,0.0), vec4<f32>(0.0));
        canvas[at] = add(paint, scale(fresh, mass));
    } else if (dab.mode.x == 2u) {
            let tube = state.slots[pixel.x / 64u];
            if (tube == 0u) { return; }
            let delta = vec2<f32>(vec2<u32>(pixel.x % 64u, pixel.y - ch())) + vec2<f32>(0.5) - vec2<f32>(32.0);
            let weight = 1.0 - smoothstep(11.0, 19.0, length(delta));
            if (weight == 0.0) { return; }
            if (tube < 100u) {
                paint = add(paint, pure(tube - 1u, 45.0 * weight));
            } else if (tube < 200u) {
                let custom_slot = tube - 100u;
                let source_paint = canvas[index(vec2<u32>(544u + custom_slot, ch()))];
                let src_amt = amount(source_paint);
                if (src_amt > 0.0001) {
                    paint = add(paint, scale(source_paint, (45.0 * weight) / src_amt));
                }
            } else {
                let rack_slot = tube - 200u;
                let source_paint = canvas[index(vec2<u32>(608u + rack_slot, ch()))];
                let src_amt = amount(source_paint);
                if (src_amt > 0.0001) {
                    paint = add(paint, scale(source_paint, (45.0 * weight) / src_amt));
                }
            }
            canvas[at] = paint;
        } else if (dab.mode.x == 3u) {
            paint = canvas[index(dab.mode.zw)];
            if (dab.mode.w < ch() && dab.mode.z < cw()) {
                let ground = dry_canvas[cindex(dab.mode.zw)];
                let metals = visible_metals(paint, ground);
                paint = add(paint, ground);
                paint.material = vec4<f32>(paint.material.xy, metals * amount(paint));
            }
            canvas[at] = paint;
        } else if (dab.mode.x == 4u || dab.mode.x == 1u) {
            paint = zero();
            canvas[at] = paint;
            if (pixel.y < ch() && pixel.x < cw()) {
                let cat = cindex(pixel);
                // The shown stack of glass plates shares its ink with the painting.
                if (dab.mode.z == 0u) { ink_canvas[cat] = vec2<f32>(0.0); }
                dry_canvas[cat] = zero();
                dry_substrate[cat] = DrySubstrate(
                    vec4<u32>(0xFFFFFFFFu),
                    vec4<u32>(0xFFFFFFFFu),
                    vec4<u32>(0xFFFFFFFFu),
                    vec4<u32>(0xFFFFFFFFu)
                );
            }
        } else if (dab.mode.x == 14u) {
            if (pixel.y < ch() && pixel.x < cw()) {
                let cat = cindex(pixel);
                let wet = canvas[at];
                let wet_total = amount(wet);
                if (wet_total > 0.00001) {
                    let sub = dry_substrate[cat];
                    let words = array<u32, 16>(
                        sub.r0.x, sub.r0.y, sub.r0.z, sub.r0.w,
                        sub.r1.x, sub.r1.y, sub.r1.z, sub.r1.w,
                        sub.r2.x, sub.r2.y, sub.r2.z, sub.r2.w,
                        sub.r3.x, sub.r3.y, sub.r3.z, sub.r3.w
                    );
                    var new_words: array<u32, 16>;
                    for (var w = 0u; w < 16u; w++) {
                        let r_sub2 = unpack2x16unorm(words[w]);
                        var r_new2 = vec2<f32>(1.0);
                        for (var c = 0u; c < 2u; c++) {
                            let i = w * 2u + c;
                            if (i >= 31u) {
                                r_new2[c] = 1.0;
                                continue;
                            }
                            let band = bands[i];
                            let r_sub = r_sub2[c];
                            let clear_mica = min(wet.lo.w, wet.latent.x);
                            let k_wet = max(0.0, dot(wet.lo, band.k0) + dot(wet.hi, band.k1) - clear_mica * band.k0.w);
                            let s_wet = max(0.0, dot(wet.lo, band.s0) + dot(wet.hi, band.s1) - clear_mica * band.s0.w);
                            let s_safe = max(s_wet, 0.000001);
                            let r = k_wet / s_safe;
                            let a = 1.0 + r;
                            let b = sqrt(r * (r + 2.0));
                            let r_inf = 1.0 / (a + b);
                            let u = sqrt(k_wet * (k_wet + 2.0 * s_wet));
                            let e2 = exp(-2.0 * u);

                            let denom = max(1.0 - r_sub * r_inf, 0.00001);
                            let d_val = (r_inf - r_sub) / denom;
                            let d_denom = max(1.0 - e2 * r_inf * d_val, 0.00001);
                            r_new2[c] = clamp((r_inf - e2 * d_val) / d_denom, 0.0, 1.0);
                        }
                        new_words[w] = pack2x16unorm(r_new2);
                    }
                    let cat = cindex(pixel);
                    let axis = visible_axis(sub.r3.w,wet,dry_canvas[cat]);
                    new_words[15] = (new_words[15] & 0xffffu) | 0x00ff0000u | (axis << 24u);
                    dry_substrate[cat] = DrySubstrate(
                        vec4<u32>(new_words[0], new_words[1], new_words[2], new_words[3]),
                        vec4<u32>(new_words[4], new_words[5], new_words[6], new_words[7]),
                        vec4<u32>(new_words[8], new_words[9], new_words[10], new_words[11]),
                        vec4<u32>(new_words[12], new_words[13], new_words[14], new_words[15])
                    );
                }
                let dry = dry_canvas[cat];
                var combined = add(dry, wet);
                if (wet_total > 0.000001) {
                    let finish = visible_finish(wet, dry);
                    let metals = visible_metals(wet, dry);
                    let mica = visible_mica(wet, dry);
                    let total = amount(combined);
                    combined.material = vec4<f32>(combined.material.xy, finish.x, 1.0 + finish.y);
                    if (any(metals > vec2<f32>(0.00012))) {
                        let pair = round(finish * 4095.0) * 4096.0 + round(metals * 4095.0);
                        combined.material = vec4<f32>(combined.material.xy, -1.0 - pair.x, pair.y);
                    }
                    combined.latent = vec4<f32>(mica.x * total, mica.y * mica.x * total, 0.0, 0.0);
                }
                dry_canvas[cat] = combined;
                canvas[at] = zero();
            }
        } else if (dab.mode.x == 13u) {
            paint = Pigments(
                vec4<f32>(dab.brush.x, dab.brush.y, dab.brush.z, dab.brush.w),
                vec4<f32>(dab.axis.x, dab.axis.y, dab.axis.z, dab.axis.w),
                vec4<f32>(dab.sweep.xy * (dot(dab.brush, vec4<f32>(1.0)) + dot(dab.axis, vec4<f32>(1.0))), 0.0, 0.0),
                vec4<f32>(0.0)
            );
            canvas[at] = paint;
        } else if (dab.mode.x == 15u) {
            if (pixel.y < ch() && pixel.x < cw()) {
                let cat = cindex(pixel);
                var delta = vec2<f32>(pixel) + vec2<f32>(0.5) - dab.brush.xy;
                if (dab.mode.w != 0u) {
                    let size = vec2<f32>(f32(cw()), f32(ch()));
                    delta = delta - round(delta / size) * size;
                }
                let dist = length(delta) / max(dab.brush.z, 0.5);
                let falloff = 1.0 - smoothstep(0.25, 1.0, dist);
                if (falloff > 0.0) {
                    let fx = f32(pixel.x) * 1.9635;
                    let fy = f32(pixel.y) * 1.9635;
                    let tooth = 0.55 + 0.45 * clamp((cos(fx) - cos(fy)) * 0.5 + 0.5, 0.0, 1.0);
                    let pressure = dab.brush.w;
                    let grain = mix(tooth, 1.0, pressure * 0.65);
                    if (dab.axis.x >= 0.0) {
                        let deposit = falloff * grain * pressure * 0.45;
                        sketch_canvas[cat] = clamp(sketch_canvas[cat] + deposit * (1.0 - sketch_canvas[cat] * 0.6), 0.0, 1.0);
                    } else {
                        let erase = falloff * (0.35 + 0.65 * pressure);
                        sketch_canvas[cat] = max(0.0, sketch_canvas[cat] * (1.0 - erase));
                    }
                }
            }
        } else if (dab.mode.x == 16u) {
            if (pixel.y < ch() && pixel.x < cw()) {
                sketch_canvas[cindex(pixel)] = 0.0;
            }
        } else if (dab.mode.x == 17u) {
            if (pixel.y < ch() && pixel.x < cw()) {
                reference_layer[cindex(pixel)] = 0u;
            }
        } else if (dab.mode.x == 7u) {
            let stripe = (pixel.x / 79u + pixel.y / 103u) % 3u;
            paint = pure(stripe + 1u, 0.23);
            canvas[at] = paint;
        }
    else if (dab.mode.x == 9u) {
        if (pixel.y < ch() && pixel.x < cw()) {
            let cat = cindex(pixel);
            let p = length(vec2<f32>(pixel) + vec2<f32>(0.5) - dab.brush.xy) / dab.brush.z;
            let w = 1.0 - smoothstep(0.26, 1.0, p);
            let pressure = dab.brush.w;
            let flood = smoothstep(0.56, 0.98, pressure);
            let dark = w * mix(0.12, 0.37, pressure);
            let wet = w * flood * select(0.020, 0.37, dab.mode.z != 0u);
            ink_canvas[cat] = ink_canvas[cat] + vec2<f32>(dark, wet);
        }
    } else if (dab.mode.x == 10u) {
        if (pixel.y < ch() && pixel.x < cw()) {
            let cat = cindex(pixel);
            ink_canvas[cat] = ink_step[cat];
        }
    } else if (dab.mode.x == 18u) {
        if (pixel.y < ch() && pixel.x < cw()) {
            canvas[at] = paint_step[cindex(pixel)];
        }
    }
}

fn gravity_micro_noise(pos: vec2<i32>) -> f32 {
    let n = u32(pos.x) * 374761393u + u32(pos.y) * 668265263u;
    let h = (n ^ (n >> 13u)) * 1274126177u;
    return f32((h ^ (h >> 16u)) & 1023u) / 1023.0;
}

fn paint_outflow_frac(pos: vec2<i32>, strength: f32, viscosity: f32) -> f32 {
    let w = i32(cw());
    let h = i32(ch());
    if (pos.x < 0 || pos.x >= w || pos.y < 0 || pos.y >= h) {
        return 0.0;
    }
    let p_at = index(vec2<u32>(pos));
    let mass = amount(canvas[p_at]);
    if (mass <= 1e-6) {
        return 0.0;
    }
    // Self-arresting Bingham-plastic yield stress:
    // Viscosity = 1.0 (Heavy Oil) holds normal strokes (~0.55); lower values drip and arrest as they thin.
    let v = clamp(viscosity, 0.0, 1.0);
    let yield_thresh = 0.002 + 0.55 * v * v;
    let excess = max(mass - yield_thresh, 0.0);
    if (excess <= 0.0) {
        return 0.0;
    }
    // Subtle non-periodic grain (±3%) prevents robotic symmetry without periodic waffle ripples.
    let micro = 0.97 + 0.06 * gravity_micro_noise(pos);
    let flow_rate = clamp(strength * (1.0 - v * 0.85) * 0.48 * micro, 0.0, 0.65);
    return clamp((excess / mass) * flow_rate, 0.0, 0.55);
}

@compute @workgroup_size(8, 8)
fn flow_paint(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= dab.bounds.zw)) { return; }
    let pixel = dab.bounds.xy + id.xy;
    let w = cw();
    let h = ch();
    if (pixel.x >= w || pixel.y >= h) { return; }
    let wi = i32(w);
    let hi = i32(h);
    let pos = vec2<i32>(pixel);
    let at = index(pixel);
    let cat = cindex(pixel);

    let gx = dab.axis.x;
    let gy = dab.axis.y;
    let strength = dab.brush.x;
    let viscosity = dab.brush.y;

    let dx = select(-1, 1, gx >= 0.0);
    let dy = select(-1, 1, gy >= 0.0);
    let wx = abs(gx);
    let wy = abs(gy);
    let w_sum = max(wx + wy, 1e-5);
    let fx = wx / w_sum;
    let fy = wy / w_sum;

    let cur = canvas[at];
    let out_frac = paint_outflow_frac(pos, strength, viscosity);
    let can_x = select(0.0, 1.0, (pos.x + dx) >= 0 && (pos.x + dx) < wi);
    let can_y = select(0.0, 1.0, (pos.y + dy) >= 0 && (pos.y + dy) < hi);
    var next_paint = scale(cur, max(1.0 - out_frac * (fx * can_x + fy * can_y), 0.0));

    let src_x = pos - vec2<i32>(dx, 0);
    if (src_x.x >= 0 && src_x.x < wi && fx > 0.0) {
        let f = paint_outflow_frac(src_x, strength, viscosity) * fx;
        if (f > 0.0) {
            next_paint = add(next_paint, scale(canvas[index(vec2<u32>(src_x))], f));
        }
    }
    let src_y = pos - vec2<i32>(0, dy);
    if (src_y.y >= 0 && src_y.y < hi && fy > 0.0) {
        let f = paint_outflow_frac(src_y, strength, viscosity) * fy;
        if (f > 0.0) {
            next_paint = add(next_paint, scale(canvas[index(vec2<u32>(src_y))], f));
        }
    }
    paint_step[cat] = next_paint;
}

fn runoff(wet: f32, y: u32) -> f32 {
    return select(max(wet - 0.11, 0.0) * 0.82, 0.0, y + 1u >= ch());
}

@compute @workgroup_size(8, 8)
fn flow_ink(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= dab.bounds.zw)) { return; }
    let pixel = dab.bounds.xy + id.xy;
    let w = cw();
    if (pixel.x >= w || pixel.y >= ch()) { return; }
    let cat = cindex(pixel);
    let previous = ink_canvas[cat];
    var wet = previous.y - runoff(previous.y, pixel.y);
    if (pixel.y > 0u) {
        wet += runoff(ink_canvas[cat - w].y, pixel.y - 1u);
    }
    let absorb = min(wet, wet * 0.035 + 0.006);
    ink_step[cat] = vec2<f32>(previous.x + absorb, max(wet - absorb, 0.0));
}

fn surface_height(pos: vec2<u32>, impasto_scale: f32, weave_scale: f32) -> f32 {
    let p_at = index(pos);
    let wet_mass = amount(canvas[p_at]);
    let dry_mass = amount(dry_canvas[cindex(pos)]);
    let total_mass = wet_mass + dry_mass;

    // 1. Primed linen canvas weave texture
    // Sinusoidal interlaced warp & weft threads (period ~3.2 px)
    let fx = f32(pos.x) * 1.9635;
    let fy = f32(pos.y) * 1.9635;
    let warp = cos(fx);
    let weft = cos(fy);
    let cross = sin(fx) * sin(fy);
    let weave_pattern = (warp - weft + cross * 0.5) * 0.5;

    // Weave is prominent in unpainted gesso ground, and diminishes as paint fills the weave
    let weave_suppression = exp(-2.2 * total_mass);
    let h_weave = weave_pattern * weave_scale * 0.12 * weave_suppression;

    // 2. Physical paint volume & bristle ridges
    let h_paint = sqrt(total_mass * 1.2) * impasto_scale * 0.35;

    return h_weave + h_paint;
}

fn wrap_coord(v: i32, limit: u32, wrap: bool) -> u32 {
    let li = i32(limit);
    if (wrap) {
        return u32(((v % li) + li) % li);
    }
    return u32(clamp(v, 0, li - 1));
}

fn smoothed_surface_height(pixel: vec2<u32>, impasto_scale: f32, wrap: bool) -> f32 {
    let w = cw();
    let h = ch();
    var acc = 0.0;
    for (var dy: i32 = -2; dy <= 2; dy = dy + 1) {
        let sy = wrap_coord(i32(pixel.y) + dy, h, wrap);
        for (var dx: i32 = -2; dx <= 2; dx = dx + 1) {
            let sx = wrap_coord(i32(pixel.x) + dx, w, wrap);
            acc = acc + surface_height(vec2<u32>(sx, sy), impasto_scale, 0.0);
        }
    }
    return acc / 25.0;
}

fn sample_export_height(pixel: vec2<u32>, impasto_scale: f32, weave_scale: f32, wrap: bool, smooth_h: bool) -> f32 {
    if (smooth_h) {
        return smoothed_surface_height(pixel, impasto_scale, wrap);
    }
    return surface_height(pixel, impasto_scale, weave_scale);
}

fn compute_surface_normal(pixel: vec2<u32>, impasto_scale: f32, weave_scale: f32, wrap: bool, smooth_h: bool) -> vec3<f32> {
    let px = pixel.x;
    let py = pixel.y;
    let w = cw();
    let h = ch();
    let left_x = select(select(px - 1u, 0u, px == 0u), (px + w - 1u) % w, wrap);
    let right_x = select(select(px + 1u, w - 1u, px >= w - 1u), (px + 1u) % w, wrap);
    let up_y = select(select(py - 1u, 0u, py == 0u), (py + h - 1u) % h, wrap);
    let down_y = select(select(py + 1u, h - 1u, py >= h - 1u), (py + 1u) % h, wrap);

    let h_L = sample_export_height(vec2<u32>(left_x, py), impasto_scale, weave_scale, wrap, smooth_h);
    let h_R = sample_export_height(vec2<u32>(right_x, py), impasto_scale, weave_scale, wrap, smooth_h);
    let h_U = sample_export_height(vec2<u32>(px, up_y), impasto_scale, weave_scale, wrap, smooth_h);
    let h_D = sample_export_height(vec2<u32>(px, down_y), impasto_scale, weave_scale, wrap, smooth_h);

    let dh_dx = (h_R - h_L) * 3.5;
    let dh_dy = (h_D - h_U) * 3.5;

    return normalize(vec3<f32>(-dh_dx, -dh_dy, 1.0));
}

// Hand-authored weights for a 3 -> 4 -> 2 ReLU network. Outputs are specular
// strength and a coefficient for perceptual roughness. The network has no light inputs.
fn neural_gloss(wet: f32, dry: f32, normal_z: f32) -> vec2<f32> {
    let features = vec3<f32>(min(wet, 1.0), min(dry, 1.0), 1.0 - normal_z);
    let hidden = max(vec4<f32>(
        dot(features, vec3<f32>(2.0, 0.0, 0.0)),
        dot(features, vec3<f32>(0.0, 0.8, 0.0)),
        dot(features, vec3<f32>(0.0, 0.0, 2.0)),
        dot(features, vec3<f32>(1.0, -0.5, 0.0)) - 0.25
    ), vec4<f32>(0.0));
    return vec2<f32>(
        dot(hidden, vec4<f32>(0.85, 0.35, 0.0, -0.3)),
        dot(hidden, vec4<f32>(0.18, -0.10, -0.15, 0.15)) + 0.15
    );
}

fn oil_specular(n: vec3<f32>, l: vec3<f32>, v: vec3<f32>, h: vec3<f32>,
                roughness: f32, fresnel: f32) -> f32 {
    let nl = max(dot(n, l), 0.0);
    let nv = max(dot(n, v), 0.0);
    if (nl <= 0.0 || nv <= 0.0) { return 0.0; }
    let nh = max(dot(n, h), 0.0);
    let alpha2 = roughness * roughness * roughness * roughness;
    let d = nh * nh * (alpha2 - 1.0) + 1.0;
    let distribution = alpha2 / (3.14159265 * d * d);
    let gv = nl * sqrt(nv * nv * (1.0 - alpha2) + alpha2);
    let gl = nv * sqrt(nl * nl * (1.0 - alpha2) + alpha2);
    return distribution * fresnel * nl * 0.5 / max(gv + gl, 0.00001);
}

fn room_texel(x: i32, y: i32, level: u32) -> vec3<f32> {
    let sx = u32(((x % 128) + 128) % 128);
    let sy = u32(clamp(y, 0, 63));
    return bands[31u + level * 8192u + sy * 128u + sx].xyz.xyz;
}

fn room_level(uv: vec2<f32>, level: u32) -> vec3<f32> {
    let p = uv * vec2<f32>(128.0, 64.0) - vec2<f32>(0.5);
    let base = vec2<i32>(floor(p));
    let f = fract(p);
    return mix(mix(room_texel(base.x, base.y, level), room_texel(base.x+1, base.y, level), f.x),
        mix(room_texel(base.x, base.y+1, level), room_texel(base.x+1, base.y+1, level), f.x), f.y);
}

// Generated by calibration/train_flakes.py.
// BEGIN trained flakes
fn neural_flakes(x: vec4<f32>) -> f32 {
    var sum = 0.0;
    sum += dot(max(vec4<f32>(0.0), vec4<f32>(
        dot(x, vec4<f32>(-0.75768312, 0.06536558, -0.08632401, 0.81806685)),
        dot(x, vec4<f32>(-0.58884500, 0.33114663, -0.96694581, -0.63579370)),
        dot(x, vec4<f32>(1.76042648, 1.14716715, -0.21344840, -0.40067628)),
        dot(x, vec4<f32>(-0.62791659, -0.25516932, -0.80569779, -0.30852585))
    )), vec4<f32>(0.35771815, -0.03622558, 0.76655945, -0.36195653));
    sum += dot(max(vec4<f32>(0.0), vec4<f32>(
        dot(x, vec4<f32>(-1.66098713, 0.68477991, 0.21529825, -0.05009848)),
        dot(x, vec4<f32>(-0.82551019, 0.02308068, -1.21048287, -0.07540004)),
        dot(x, vec4<f32>(-0.25376414, -0.80638768, -1.95984177, -0.00227918)),
        dot(x, vec4<f32>(0.52172630, 1.02353250, 0.56235315, -0.28983618))
    )), vec4<f32>(-0.64300330, 0.02315605, 0.04372638, -0.47593015));
    sum += dot(max(vec4<f32>(0.0), vec4<f32>(
        dot(x, vec4<f32>(-0.50612270, 0.07782378, 0.03027701, 0.47482779)),
        dot(x, vec4<f32>(-0.84370488, -1.11859586, -0.41907598, -0.05939321)),
        dot(x, vec4<f32>(-1.21510230, 0.98871555, -0.00095547, -0.34814760)),
        dot(x, vec4<f32>(-0.31748239, -1.94797676, 0.10640450, 0.22358107))
    )), vec4<f32>(0.15457360, 0.39789043, 0.37354930, -0.33864401));
    sum += dot(max(vec4<f32>(0.0), vec4<f32>(
        dot(x, vec4<f32>(-0.30157500, -0.54271037, -1.40849612, 0.01522087)),
        dot(x, vec4<f32>(-1.12446925, -1.09525933, 0.44249759, 0.44865953)),
        dot(x, vec4<f32>(-1.90236361, 0.14254193, 0.44976071, 0.31709279)),
        dot(x, vec4<f32>(1.68710760, 0.96454787, -1.07250351, 0.39168632))
    )), vec4<f32>(0.21720867, 0.40328595, 0.33034495, -0.45996370));
    return clamp(sum, 0.0, 0.97);
}
// END trained flakes

// Generated by calibration/train_mica.py.
// BEGIN trained mica
fn neural_mica(x: vec4<f32>) -> vec3<f32> {
    let a0 = max(vec4<f32>(0.0), vec4<f32>(
        dot(x, vec4<f32>(-0.38138889, 1.11316507, 0.19629628, -0.36960582)),
        dot(x, vec4<f32>(0.13732286, 0.27194770, -0.87422260, 0.45681452)),
        dot(x, vec4<f32>(0.24687394, -0.43338572, 0.58881664, -1.06670468)),
        dot(x, vec4<f32>(-1.39393945, -0.72372683, -0.32717354, -0.32757689))
    ));
    let a1 = max(vec4<f32>(0.0), vec4<f32>(
        dot(x, vec4<f32>(-0.27345617, -0.76667232, -0.39496519, 1.23417969)),
        dot(x, vec4<f32>(-0.49026654, 0.20553642, -0.51981044, -0.53426002)),
        dot(x, vec4<f32>(-0.51016227, -0.39985336, 0.01585374, -0.04674669)),
        dot(x, vec4<f32>(1.14405925, 0.23742234, -0.57941345, 0.22443528))
    ));
    let a2 = max(vec4<f32>(0.0), vec4<f32>(
        dot(x, vec4<f32>(0.13221276, -0.89790319, -0.72639315, -0.32657891)),
        dot(x, vec4<f32>(0.33071305, 0.24140813, -0.85428565, -0.34456418)),
        dot(x, vec4<f32>(-0.83143878, -0.84138609, -1.00834008, 1.11474634)),
        dot(x, vec4<f32>(-0.33877125, -0.02086611, -0.23830824, -0.38552922))
    ));
    let a3 = max(vec4<f32>(0.0), vec4<f32>(
        dot(x, vec4<f32>(-1.54302199, -0.58190464, 0.64405805, 0.59713948)),
        dot(x, vec4<f32>(0.16070205, 0.74211283, -0.02811616, -0.97526473)),
        dot(x, vec4<f32>(0.72718184, -0.14196863, -1.24223805, -0.74743814)),
        dot(x, vec4<f32>(-0.94937882, -0.42365420, -0.20313168, -0.30968743))
    ));
    let a4 = max(vec4<f32>(0.0), vec4<f32>(
        dot(x, vec4<f32>(-1.34086894, -0.37901345, 0.42622921, 0.78647465)),
        dot(x, vec4<f32>(-2.20047837, 0.01839998, -0.74830902, 0.59030338)),
        dot(x, vec4<f32>(0.43372466, 0.87388969, 0.81943551, -1.29226947)),
        dot(x, vec4<f32>(1.29548386, 1.64155724, 0.28202538, -0.68693464))
    ));
    let a5 = max(vec4<f32>(0.0), vec4<f32>(
        dot(x, vec4<f32>(-0.51662251, -2.47604816, 0.27085543, 0.94752744)),
        dot(x, vec4<f32>(-0.31891232, 0.38214554, -0.42215216, -0.82892029)),
        dot(x, vec4<f32>(-0.15814861, -1.08519370, 0.96211461, 0.34739390)),
        dot(x, vec4<f32>(1.09798350, 0.41472269, 0.82547427, -0.00992869))
    ));
    var sum = vec3<f32>(0.0);
    let b0 = max(vec4<f32>(0.0), vec4<f32>(
        dot(a0, vec4<f32>(0.73146644, 0.38563055, 0.09982392, 0.05039567)) + dot(a1, vec4<f32>(0.54682078, 0.18579000, 0.10199541, 0.01145318)) + dot(a2, vec4<f32>(-0.12401060, 0.07677629, -0.56213183, -0.32939766)) + dot(a3, vec4<f32>(0.01312740, 0.05941005, 0.26623689, -0.04565862)) + dot(a4, vec4<f32>(-1.24011767, 0.04065584, 0.23349222, -0.31422544)) + dot(a5, vec4<f32>(-2.87951297, 0.04427477, 0.71371970, -0.06991509)) + 0.08622624,
        dot(a0, vec4<f32>(0.19507215, 0.13891343, -0.52429796, -0.37627261)) + dot(a1, vec4<f32>(-0.34898437, -0.38218848, -0.07021273, -0.26315727)) + dot(a2, vec4<f32>(0.17988258, 0.36879182, -1.69455307, 0.29811267)) + dot(a3, vec4<f32>(0.65206102, -0.04635847, 0.09351920, -0.21615279)) + dot(a4, vec4<f32>(0.36179390, 1.48928449, -1.69808626, 0.71192834)) + dot(a5, vec4<f32>(0.59847508, 0.08547370, -0.17168113, -0.16444977)) + 0.05095297,
        dot(a0, vec4<f32>(-0.49223846, -0.97826797, -0.07908265, -0.09784622)) + dot(a1, vec4<f32>(-0.18310073, -0.93392203, -0.55155480, -0.22704356)) + dot(a2, vec4<f32>(0.40740182, -0.27086359, -0.27798813, 0.57129959)) + dot(a3, vec4<f32>(-0.05471941, -0.47961704, -0.28145357, 0.07830344)) + dot(a4, vec4<f32>(-0.36609136, -0.73537923, -0.05412025, 0.05154332)) + dot(a5, vec4<f32>(-1.20576787, -0.73539350, -0.03519860, -0.12133422)) + -0.25393237,
        dot(a0, vec4<f32>(0.03659187, 0.30691829, -0.30537210, -0.27733576)) + dot(a1, vec4<f32>(-0.39111848, 0.18633872, -0.02850084, -0.11851288)) + dot(a2, vec4<f32>(-0.19347142, 0.03021239, -0.05642077, 0.19867623)) + dot(a3, vec4<f32>(-0.49913477, 0.06398920, 0.15424039, -0.30436309)) + dot(a4, vec4<f32>(-0.48772594, -0.07768898, 0.15688873, -0.61783652)) + dot(a5, vec4<f32>(-0.10088265, 0.87042743, -0.45054814, -0.26275606)) + -0.44349679
    ));
    sum += b0[0] * vec3<f32>(0.01306737, 0.26422104, -0.14820080);
    sum += b0[1] * vec3<f32>(0.09866579, 0.68353030, -0.23164783);
    sum += b0[2] * vec3<f32>(-0.31111125, -0.06211292, 0.30486940);
    sum += b0[3] * vec3<f32>(-0.04514410, 0.12146315, -0.16279294);
    let b1 = max(vec4<f32>(0.0), vec4<f32>(
        dot(a0, vec4<f32>(0.38816537, -0.23258909, 0.00178918, 0.31196738)) + dot(a1, vec4<f32>(-1.28539806, -0.02880290, -0.22464553, 0.25944780)) + dot(a2, vec4<f32>(0.12064854, -0.54303331, -1.64681544, -0.04795290)) + dot(a3, vec4<f32>(0.67012248, -0.34915410, -0.21978086, 0.09896867)) + dot(a4, vec4<f32>(0.51173160, 2.94241645, -1.02656907, 0.73848314)) + dot(a5, vec4<f32>(1.08728505, 0.43140722, 0.04073322, -0.54412951)) + 0.04000045,
        dot(a0, vec4<f32>(-0.37422253, -0.46307523, 0.28193758, 0.80100840)) + dot(a1, vec4<f32>(-0.66832771, 0.49542518, 0.14972558, -0.22108052)) + dot(a2, vec4<f32>(-0.60429447, 0.19257584, 0.42646655, 0.69725739)) + dot(a3, vec4<f32>(-0.02426889, 0.43801071, 0.12627323, 0.29655061)) + dot(a4, vec4<f32>(-0.71871576, -0.55724362, -0.18789286, 0.20169338)) + dot(a5, vec4<f32>(-0.58268316, 0.53925222, -0.21901671, 0.00023410)) + -0.32045963,
        dot(a0, vec4<f32>(-0.62597481, -0.62724752, 0.03723683, -0.17665712)) + dot(a1, vec4<f32>(-0.28060674, 0.15035307, 0.23546546, -0.29241620)) + dot(a2, vec4<f32>(-0.65770746, 0.06652397, -0.63353653, -0.25656702)) + dot(a3, vec4<f32>(-0.28819082, 0.15265712, 0.34026941, -0.20689762)) + dot(a4, vec4<f32>(-0.04562851, -0.43342585, -0.05286760, -1.06284896)) + dot(a5, vec4<f32>(-0.11975652, 0.29845202, 0.12067333, 0.15493994)) + -0.22751121,
        dot(a0, vec4<f32>(0.30077693, -0.31330846, -0.64391797, 0.34098055)) + dot(a1, vec4<f32>(0.14154754, 0.04492578, -0.11189278, -0.19415808)) + dot(a2, vec4<f32>(-0.95250437, -0.04946451, -0.62144521, -0.40647373)) + dot(a3, vec4<f32>(-0.45793498, -0.33558144, -0.06172269, -0.03015277)) + dot(a4, vec4<f32>(-0.03002778, -0.37489133, -0.09816813, -0.12700520)) + dot(a5, vec4<f32>(-0.13117563, -0.18018453, -0.75559574, -0.06849322)) + -0.24407159
    ));
    sum += b1[0] * vec3<f32>(0.62957342, -0.09484950, -0.10195916);
    sum += b1[1] * vec3<f32>(-0.01536266, -0.17933619, -0.09629984);
    sum += b1[2] * vec3<f32>(-0.06393666, 0.23333393, -0.21904768);
    sum += b1[3] * vec3<f32>(0.16120301, -0.17751295, -0.23609333);
    let b2 = max(vec4<f32>(0.0), vec4<f32>(
        dot(a0, vec4<f32>(0.18077193, -1.27495380, -0.14165261, -0.81614180)) + dot(a1, vec4<f32>(0.50530984, 0.13369222, -0.11659948, -0.17055194)) + dot(a2, vec4<f32>(-0.22555798, -0.94938348, -0.36073586, 0.20766192)) + dot(a3, vec4<f32>(0.53443836, 0.50881817, -0.33762256, -0.16608359)) + dot(a4, vec4<f32>(0.41463750, 0.81443335, -0.45527842, -0.11112319)) + dot(a5, vec4<f32>(1.03387728, 0.04472181, 0.58595282, 0.45949259)) + -0.18422409,
        dot(a0, vec4<f32>(-0.22287324, 0.06664761, 0.27721110, -0.44371164)) + dot(a1, vec4<f32>(-0.29725883, 0.04755364, 0.07735922, -0.27581627)) + dot(a2, vec4<f32>(0.15203288, -0.67750537, -0.44995521, -0.50792925)) + dot(a3, vec4<f32>(-0.81646070, 0.19496312, -0.01703001, 0.27692428)) + dot(a4, vec4<f32>(-0.20365788, -0.10854690, 0.29312114, 0.32097266)) + dot(a5, vec4<f32>(0.38698578, -0.17196144, -0.12716319, -0.63348908)) + -0.25374516,
        dot(a0, vec4<f32>(-0.38455087, 0.18302271, -0.20473262, -0.28864035)) + dot(a1, vec4<f32>(-0.14238066, -0.31553154, 0.28601179, -0.25404633)) + dot(a2, vec4<f32>(0.23282863, -0.45143997, -0.07652228, 0.46530598)) + dot(a3, vec4<f32>(-0.29231912, -0.32601385, -0.19540109, 0.18992712)) + dot(a4, vec4<f32>(0.05916973, -0.51356130, -0.17649855, -0.44069383)) + dot(a5, vec4<f32>(0.52271261, -0.11866078, -0.19235879, -0.19232453)) + -0.23780671,
        dot(a0, vec4<f32>(0.07038766, 0.25128744, 0.20883497, 0.63356001)) + dot(a1, vec4<f32>(0.59759999, -0.72176931, -0.60308667, -0.21425643)) + dot(a2, vec4<f32>(-0.34294453, -0.15804256, 0.02520302, 0.06296025)) + dot(a3, vec4<f32>(0.16715957, -0.37404446, -0.28077796, -0.28489039)) + dot(a4, vec4<f32>(-0.11277797, 0.11758875, -0.80533927, 0.91603317)) + dot(a5, vec4<f32>(-0.91241429, -0.13062784, 0.73706327, -0.63073560)) + -0.27891504
    ));
    sum += b2[0] * vec3<f32>(0.02961347, 0.32400258, 0.87669895);
    sum += b2[1] * vec3<f32>(0.05805970, 0.12568206, 0.21709215);
    sum += b2[2] * vec3<f32>(0.26709639, -0.04119829, -0.12491203);
    sum += b2[3] * vec3<f32>(-0.16456213, -0.86065734, 0.92235461);
    let b3 = max(vec4<f32>(0.0), vec4<f32>(
        dot(a0, vec4<f32>(-0.21701288, -0.09303505, -0.24978529, -0.17717952)) + dot(a1, vec4<f32>(-0.57651518, -0.22577578, -0.57745317, -0.41309991)) + dot(a2, vec4<f32>(0.16667950, 0.81626943, -0.11041571, 0.35624362)) + dot(a3, vec4<f32>(-0.29629844, 0.16371901, -0.17635920, -0.26807322)) + dot(a4, vec4<f32>(-0.28281535, 0.66223524, -0.11546696, -0.23597459)) + dot(a5, vec4<f32>(0.41470695, 0.31119853, -0.01000599, 0.35196976)) + 0.00000000,
        dot(a0, vec4<f32>(-0.95198459, -0.06435406, -0.39236149, 0.17208861)) + dot(a1, vec4<f32>(-0.49358678, 0.45457438, 0.27057468, 0.14467379)) + dot(a2, vec4<f32>(0.41511840, 0.25614182, -0.09785812, -0.06734797)) + dot(a3, vec4<f32>(0.28434488, -0.40175143, 0.04767932, -0.09638709)) + dot(a4, vec4<f32>(0.03654828, 0.41468974, 0.47984748, -0.96472388)) + dot(a5, vec4<f32>(-0.09677294, -0.19620067, 0.05799663, -0.03311713)) + 0.00000000,
        dot(a0, vec4<f32>(-0.16314581, -0.40748593, -0.06007516, -0.12525032)) + dot(a1, vec4<f32>(-0.40384086, -0.16451055, 0.02617842, -1.41760975)) + dot(a2, vec4<f32>(-0.39813811, -0.36107313, 0.35405348, 0.47774689)) + dot(a3, vec4<f32>(0.02804048, 0.10374318, -0.29750404, -0.04164911)) + dot(a4, vec4<f32>(-0.66685195, 0.38753166, -0.17507788, -0.03618925)) + dot(a5, vec4<f32>(0.07037006, -0.06254003, -0.39429403, -0.14094591)) + -0.29669047,
        dot(a0, vec4<f32>(-0.11262057, -0.51426281, -0.67056745, -0.42589241)) + dot(a1, vec4<f32>(-0.32077788, -0.06281783, 0.27794599, -0.12957464)) + dot(a2, vec4<f32>(-0.31766798, -0.01410273, -0.29654052, 0.04225037)) + dot(a3, vec4<f32>(-0.26164918, 0.29815533, 0.45825180, 0.17962270)) + dot(a4, vec4<f32>(-0.03304435, 0.07016502, -0.31072717, -0.48217314)) + dot(a5, vec4<f32>(-0.04269201, -0.20850103, 0.32910482, 0.18943553)) + 0.00000000
    ));
    sum += b3[0] * vec3<f32>(-0.15201688, 0.04088725, -0.00534386);
    sum += b3[1] * vec3<f32>(0.03712358, -0.17698076, -0.19751171);
    sum += b3[2] * vec3<f32>(0.22237253, -0.06247225, -0.04466202);
    sum += b3[3] * vec3<f32>(-0.20890129, 0.07212162, 0.06388575);
    let b4 = max(vec4<f32>(0.0), vec4<f32>(
        dot(a0, vec4<f32>(-1.80818268, -0.33021627, -0.14134851, -0.01627493)) + dot(a1, vec4<f32>(0.70367808, -0.46365488, 0.21464791, 0.48992962)) + dot(a2, vec4<f32>(-0.49592778, -0.24991574, 0.33153825, -0.13738592)) + dot(a3, vec4<f32>(0.70037331, 0.24698782, 0.72147266, 0.11291237)) + dot(a4, vec4<f32>(0.51621495, 0.64913037, 0.13514315, -0.27635313)) + dot(a5, vec4<f32>(-0.84148071, -0.15826140, -0.21657950, -0.34592447)) + 0.02112055,
        dot(a0, vec4<f32>(0.44052009, 0.29237164, 0.02399281, -0.35587377)) + dot(a1, vec4<f32>(0.46127879, 0.65444971, 0.36377159, -1.30464671)) + dot(a2, vec4<f32>(-0.59553400, 0.93408006, 0.18005260, 0.37401680)) + dot(a3, vec4<f32>(0.53200844, -0.26344960, -0.10810020, 0.31960761)) + dot(a4, vec4<f32>(0.58280078, -0.61665153, -0.19296983, 0.43812244)) + dot(a5, vec4<f32>(-2.66121098, -0.03801358, 0.36695811, -0.94247964)) + 0.01722440,
        dot(a0, vec4<f32>(-0.42209742, -0.29310557, -0.30687737, 0.03545600)) + dot(a1, vec4<f32>(-0.79043232, 0.53784022, 0.42862449, -0.01515204)) + dot(a2, vec4<f32>(-0.04359408, -1.01621437, 0.05658042, -0.07879894)) + dot(a3, vec4<f32>(-0.40273485, 0.45880657, -0.48640681, -0.07975482)) + dot(a4, vec4<f32>(0.54542757, -0.78012981, 0.15768956, -0.60923880)) + dot(a5, vec4<f32>(-0.55107365, 0.00267596, -1.05347410, 0.01912063)) + -0.25398845,
        dot(a0, vec4<f32>(-1.25418112, 0.07214404, 0.06287131, 0.07643177)) + dot(a1, vec4<f32>(0.29073932, 0.03663536, -0.14810108, -1.47908421)) + dot(a2, vec4<f32>(-0.19172255, 0.05339422, -1.32397233, 0.25529404)) + dot(a3, vec4<f32>(0.49554556, -0.20692862, -0.08096253, 0.08151127)) + dot(a4, vec4<f32>(0.64946638, 1.29178648, -0.37974510, -0.69147812)) + dot(a5, vec4<f32>(0.28580712, -0.04141549, -0.59427880, 0.26853991)) + -0.04952623
    ));
    sum += b4[0] * vec3<f32>(0.56675527, 0.27084920, -0.32897075);
    sum += b4[1] * vec3<f32>(0.35649533, 0.25193108, 0.23076890);
    sum += b4[2] * vec3<f32>(-0.03666389, 0.25455096, 0.38460903);
    sum += b4[3] * vec3<f32>(0.22850432, 0.55695511, 0.51461353);
    let b5 = max(vec4<f32>(0.0), vec4<f32>(
        dot(a0, vec4<f32>(-0.61072023, -0.67863579, -0.05673494, -0.05538974)) + dot(a1, vec4<f32>(-0.42542612, 0.94399219, 0.81163296, -0.35721063)) + dot(a2, vec4<f32>(-0.15347438, -0.40134688, -0.45364452, 0.01695209)) + dot(a3, vec4<f32>(-0.08310257, -0.32784517, 0.30262942, 0.39220410)) + dot(a4, vec4<f32>(-0.19251761, -1.11772641, -0.29617398, -0.44125499)) + dot(a5, vec4<f32>(-0.72006705, 0.47804507, -0.28253442, 0.17248902)) + -0.51009740,
        dot(a0, vec4<f32>(-0.26071697, -0.20365052, 0.47971476, 0.35207269)) + dot(a1, vec4<f32>(-0.25090450, -0.38462516, 0.17781610, 0.34393825)) + dot(a2, vec4<f32>(-0.11516467, 0.06181421, -0.52863251, 0.22059461)) + dot(a3, vec4<f32>(-0.08101566, -0.68176832, -0.29948170, 0.07848020)) + dot(a4, vec4<f32>(-0.06881578, 0.04087096, -0.36207093, -0.24599711)) + dot(a5, vec4<f32>(0.36892453, -0.43413502, -0.69567276, -0.43239070)) + -0.25288757,
        dot(a0, vec4<f32>(0.55055737, 0.37710980, 0.07830980, -0.00117730)) + dot(a1, vec4<f32>(0.01907221, 0.44454828, 0.16027788, -1.59671165)) + dot(a2, vec4<f32>(0.47049867, 0.06585895, -6.09077393, 0.35006639)) + dot(a3, vec4<f32>(0.73092414, -0.21904220, -0.76767032, -0.23976511)) + dot(a4, vec4<f32>(0.54613940, -1.74390395, 0.87785425, -0.34306253)) + dot(a5, vec4<f32>(0.03520804, 0.16518949, -0.28843619, -0.86516384)) + 0.22655532,
        dot(a0, vec4<f32>(-0.57211738, -0.28045973, -0.31575499, 0.19549102)) + dot(a1, vec4<f32>(-0.28325914, 0.02853544, -0.53740222, 0.18245810)) + dot(a2, vec4<f32>(0.10177308, 0.07406263, -0.78671644, 0.20172414)) + dot(a3, vec4<f32>(-0.48090265, -0.13162319, 0.00123108, -0.14843290)) + dot(a4, vec4<f32>(-0.25299172, -0.54586295, -0.25130559, 0.03709821)) + dot(a5, vec4<f32>(-0.65580889, -0.49448709, -0.30382051, -0.29040202)) + -0.25803392
    ));
    sum += b5[0] * vec3<f32>(0.00195031, -0.11838484, -0.05775490);
    sum += b5[1] * vec3<f32>(0.00833750, 0.02313476, 0.03241778);
    sum += b5[2] * vec3<f32>(0.04558421, -0.01857464, 0.59398343);
    sum += b5[3] * vec3<f32>(0.02959270, -0.15535793, -0.22011568);
    return clamp(sum, vec3<f32>(0.0), vec3<f32>(1.0));
}
// END trained mica

fn eval_mica(cosine: f32, thick: f32) -> vec3<f32> {
    let c = clamp(cosine, 0.0, 1.0);
    let c1 = sqrt(max(0.000001, 1.0 - 0.36491464 * (1.0 - c * c)));
    return neural_mica(vec4<f32>(c, thick, c1 * thick, 1.0));
}

// Palette, brush and feed chips have no view vector. Use a fixed studio highlight.
fn metal_chip(p: Pigments, base: vec3<f32>) -> vec3<f32> {
    var out = base;
    let total = amount(p);
    if (any(p.material.zw > vec2<f32>(0.0))) {
        let m = metal_fraction(p);
        let f = min(1.0, m.x + m.y) * min(1.0, total * 1.5);
        let lit = mix(metal_fresnel(1u, 1.0), metal_fresnel(2u, 1.0), m.y / max(0.000001, m.x + m.y));
        out = mix(out, lit * 0.78, f);
    }
    if (p.latent.x > 0.000001) {
        let mf = mica_fraction(p) * min(1.0, total * 1.5);
        let mt = eval_mica(0.85, mica_thickness(p));
        out = mix(out, out * 0.55 + mt * 0.75, mf);
    }
    return out;
}

// Deterministic microsurface sample in paint coordinates. Narrow longitudinal
// slopes and wider transverse slopes give a brushed, directional reflection.
fn flake_sample(pixel: vec2<u32>, axis: u32, n: vec3<f32>) -> vec4<f32> {
    var h = pixel.x + 65537u * pixel.y + 0x9e3779b9u;
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    h = h ^ (h >> 16u);
    let r = vec3<f32>(vec3<u32>(h,h >> 10u,h >> 20u) & vec3<u32>(1023u)) / 1023.0;
    let angle = select((f32(axis)+0.5)/255.0, r.z, axis==255u)*3.14159265;
    let tangent = vec2<f32>(cos(angle),sin(angle));
    let slope = (r.xy-0.5)*vec2<f32>(0.065,0.36);
    let offset = tangent*slope.x + vec2<f32>(-tangent.y,tangent.x)*slope.y;
    return vec4<f32>(normalize(n+vec3<f32>(offset,0.0)),r.z);
}

fn studio_environment(ray: vec3<f32>, roughness: f32) -> vec3<f32> {
    let uv = vec2<f32>(atan2(ray.x, ray.z) / 6.2831853 + 0.5,
        acos(clamp(ray.y, -1.0, 1.0)) / 3.14159265);
    let lod = clamp(roughness, 0.0, 1.0) * 5.0;
    let lower = u32(floor(lod));
    return mix(room_level(uv, lower), room_level(uv, min(lower+1u, 5u)), fract(lod));
}

// D65-integrated conductor reflectance, indexed by cosine of incidence.
fn metal_fresnel(metal: u32, cosine: f32) -> vec3<f32> {
    let t = clamp(cosine, 0.0, 1.0) * 128.0;
    let i = min(u32(t), 127u);
    let base = 31u + 6u * 8192u + (metal - 1u) * 129u + i;
    return xyz_to_linear_rgb(mix(bands[base].xyz.xyz, bands[base+1u].xyz.xyz, t - f32(i)));
}

struct SurfaceMaterial {
    strength: f32,
    roughness: f32,
    normal: vec3<f32>,
}

// Bare primed ground reads as a matte surface in exported roughness maps.
const GROUND_ROUGHNESS: f32 = 0.85;

// Reflection material of the painted surface at a pixel: the stored paint strength and
// roughness (with the optional bounded neural adjustment) and the filtered reflection
// normal. Lighting and the exported roughness and specular maps share this so they agree.
fn surface_material(pixel: vec2<u32>, wet_paint: Pigments, dry_paint: Pigments,
                    impasto_scale: f32, weave_scale: f32, wrap: bool, neural: bool) -> SurfaceMaterial {
    let total_amt = amount(wet_paint) + amount(dry_paint);
    let material = visible_finish(wet_paint, dry_paint);
    let reflection_N = compute_surface_normal(pixel, impasto_scale,
        weave_scale * (1.0 - smoothstep(0.025, 0.22, total_amt)), wrap, false);
    var roughness = clamp(material.y, 0.12, 1.0);
    var strength = material.x;
    if (neural && total_amt > 0.002) {
        let predicted = neural_gloss(total_amt, 0.0, reflection_N.z);
        if (all(abs(predicted) <= vec2<f32>(4.0))) {
            // Bounded research adjustment around the stored material.
            roughness = clamp(roughness - 0.04 * predicted.y, 0.12, 1.0);
            strength *= clamp(0.9 + 0.1 * predicted.x, 0.85, 1.05);
        }
    }
    return SurfaceMaterial(strength, roughness, reflection_N);
}

@compute @workgroup_size(8, 8)
fn display(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= dab.bounds.zw)) { return; }
    let output_pixel = dab.bounds.xy + id.xy;
    var pixel = output_pixel;
    if ((dab.mode.w & 64u) != 0u) {
        let canvas_size = vec2<u32>(cw(), ch());
        pixel = min((id.xy * canvas_size + canvas_size / 2u) / dab.bounds.zw, canvas_size - 1u);
    }
    let at = index(pixel);
    let wet_paint = canvas[at];
    let is_canvas = pixel.y < ch() && pixel.x < cw();
    let cat = select(0u, cindex(pixel), is_canvas);
    let export_mode = select(0u, dab.mode.z, is_canvas);
    let wrap = (dab.mode.w & 1u) != 0u;
    let smooth_h = (dab.mode.w & 4u) != 0u;
    let gl_normals = (dab.mode.w & 8u) != 0u;

    if (export_mode == 2u) {
        let h = sample_export_height(pixel, dab.brush.x, dab.brush.y, wrap, smooth_h);
        let h_norm = clamp((h + 0.15) / 1.15, 0.0, 1.0);
        textureStore(output, vec2<i32>(output_pixel), vec4<f32>(vec3<f32>(h_norm), 1.0));
        return;
    }
    if (export_mode == 3u) {
        let N = compute_surface_normal(pixel, dab.brush.x, dab.brush.y, wrap, smooth_h);
        let n_out = select(N, vec3<f32>(N.x, -N.y, N.z), gl_normals);
        textureStore(output, vec2<i32>(output_pixel), vec4<f32>(n_out * 0.5 + vec3<f32>(0.5), 1.0));
        return;
    }
    if (export_mode == 4u || export_mode == 5u) {
        // Roughness (4) and specular intensity (5) maps, weighted by paint coverage the
        // same way the lighting is, so thin paint fades toward the bare ground.
        let dry_paint = dry_canvas[cat];
        let coverage = min((amount(wet_paint) + amount(dry_paint)) * 1.5, 1.0);
        let surface = surface_material(pixel, wet_paint, dry_paint, dab.brush.x, dab.brush.y,
            wrap, (dab.mode.w & 16u) != 0u);
        let roughness_map = mix(GROUND_ROUGHNESS, surface.roughness, coverage);
        let specular_map = surface.strength * coverage;
        let value = clamp(select(specular_map, roughness_map, export_mode == 4u), 0.0, 1.0);
        textureStore(output, vec2<i32>(output_pixel), vec4<f32>(vec3<f32>(value), 1.0));
        return;
    }

    // Reflection inspection never composites the spectral body color.
    let reflections_only = is_canvas && dab.mode.y != 0u && (dab.mode.w & 32u) != 0u;
    var color = vec3<f32>(0.0);
    if (!reflections_only) {
        color = composite_linear_color(wet_paint, at, is_canvas);
    }
    if (is_canvas) {
        let ink_data = ink_canvas[cat];
        let ink = 1.0 - exp(-(ink_data.x + ink_data.y) * 3.8);
        let ink_color = srgb_to_linear(vec3<f32>(0.024, 0.031, 0.048));
        var diffuse_factor = 1.0;
        var sheen = vec3<f32>(0.0);

        // 3D Impasto Relief & Studio Raking Light
        if (dab.mode.y != 0u) {
            let impasto_scale = dab.brush.x;
            let weave_scale = dab.brush.y;
            let sheen_scale = dab.brush.z;
            let L = normalize(dab.axis.xyz);
            let center_V = select(vec3<f32>(0.0, 0.0, 1.0), dab.sweep.xyz, dab.sweep.w == 1.0);
            let local = vec2<f32>(pixel) + vec2<f32>(0.5) - vec2<f32>(f32(cw()), f32(ch())) * 0.5;
            let camera_distance = 1.6 * f32(max(cw(), ch()));
            let V = normalize(center_V * camera_distance - vec3<f32>(local, 0.0));
            let N = compute_surface_normal(pixel, impasto_scale, weave_scale, (dab.mode.w & 1u) != 0u, false);

            // Diffuse illumination under raking light
            let NdotL = dot(N, L);
            let ambient = 0.65;
            let direct = 0.45;
            diffuse_factor = ambient + direct * clamp(NdotL, -0.2, 1.0);

            let dry_paint = dry_canvas[cat];
            let total_amt = amount(wet_paint) + amount(dry_paint);
            let coverage = min(total_amt * 1.5, 1.0);
            // Bare linen still receives raking light, but has no oil reflections.
            if (coverage > 0.0) {
                let surface = surface_material(pixel, wet_paint, dry_paint, impasto_scale, weave_scale,
                    wrap, (dab.mode.w & 16u) != 0u);
                let reflection_N = surface.normal;
                let roughness = surface.roughness;
                let strength = surface.strength;
                let H = normalize(L + V);
                let F0 = 0.04;
                let fresnel = F0 + (1.0 - F0) * pow(1.0 - max(dot(V, H), 0.0), 5.0);
                let direct_specular = oil_specular(reflection_N, L, V, H, roughness, fresnel);
                let reflected_view = reflect(-V, reflection_N);
                let encoded_right = bitcast<vec3<f32>>(dab.tubes.xyz);
                let camera_right = select(vec3<f32>(1.0,0.0,0.0), encoded_right, dot(encoded_right,encoded_right) > 0.5);
                let camera_down = cross(center_V, camera_right);
                let room_ray = normalize(vec3<f32>(dot(reflected_view, camera_right),
                    dot(reflected_view, camera_down), dot(reflected_view, center_V)));
                let radiance = studio_environment(room_ray, roughness);
                let nv = clamp(dot(reflection_N, V), 0.0, 1.0);
                // GGX-prefiltered room radiance, with roughness limiting grazing response.
                let environment_fresnel = F0 + (max(1.0 - roughness, F0) - F0) * pow(1.0 - nv, 5.0);
                sheen = coverage * strength * sheen_scale *
                    (radiance * environment_fresnel + direct_specular * vec3<f32>(1.0,0.98,0.95));
                // Bound HDR reflection before the existing display conversion.
                sheen = sheen / (vec3<f32>(1.0) + sheen);
                let preview_mode = dab.tubes.w & 255u;
                var metals = vec2<f32>(0.0);
                if (preview_mode == 1u || preview_mode == 2u) {
                    metals = select(vec2<f32>(0.0,1.0),vec2<f32>(1.0,0.0),preview_mode == 1u);
                } else if (preview_mode == 0u && (any(wet_paint.material.zw > vec2<f32>(0.0)) || dry_paint.material.z < 0.0)) {
                    metals = visible_metals(wet_paint, dry_paint);
                }
                var mica_frac = 0.0;
                var mica_thick = 0.5;
                if (preview_mode == 3u) {
                    mica_frac = 1.0;
                    mica_thick = f32((dab.tubes.w >> 8u) & 255u) / 255.0;
                } else if (preview_mode == 0u && (wet_paint.latent.x > 0.000001 || dry_paint.latent.x > 0.000001)) {
                    let vm = visible_mica(wet_paint, dry_paint);
                    mica_frac = vm.x;
                    mica_thick = vm.y;
                }
                if (mica_frac > 0.0) {
                    let vh = dot(V, H);
                    let direct_mica = oil_specular(reflection_N, L, V, H, roughness, 1.0);
                    let tint_env = eval_mica(nv, mica_thick);
                    let tint_dir = eval_mica(vh, mica_thick);
                    let reflected = sheen_scale * (
                        radiance * tint_env
                        + direct_mica * tint_dir * vec3<f32>(1.0, 0.98, 0.95));
                    let peak = max(reflected.r, max(reflected.g, reflected.b));
                    var mica_glaze = reflected / (1.0 + peak);
                    let axis = visible_axis(dry_substrate[cat].r3.w, wet_paint, dry_paint);
                    let flake = flake_sample(pixel, axis, reflection_N);
                    let ray = reflect(-V, flake.xyz);
                    let world = vec3<f32>(dot(ray, camera_right), dot(ray, camera_down), dot(ray, center_V));
                    let grain = clamp(roughness * 0.55, 0.12, 0.45);
                    let flake_direct = oil_specular(flake.xyz, L, V, H, grain, 1.0);
                    let light = studio_environment(world, grain) + vec3<f32>(flake_direct);
                    let sparkle = light * tint_env * sheen_scale;
                    let response = sparkle / (1.0 + max(sparkle.r, max(sparkle.g, sparkle.b)));
                    mica_glaze = mix(mica_glaze, response, (0.20 + 0.45 * flake.w) * (1.0 - roughness));
                    sheen = mix(sheen, coverage * mica_glaze, 0.95 * mica_frac);
                    diffuse_factor *= 1.0 - coverage * mica_frac * (0.45 + 0.35 * max(tint_env.r, max(tint_env.g, tint_env.b)));
                }
                let fraction = min(1.0, metals.x + metals.y);
                if (fraction > 0.0) {
                    let weight = metals.y / (metals.x + metals.y);
                    let vh = dot(V,H);
                    let direct_metal = oil_specular(reflection_N,L,V,H,roughness,1.0);
                    let reflected = sheen_scale * (
                        radiance * mix(metal_fresnel(1u,nv),metal_fresnel(2u,nv),weight)
                        + direct_metal * mix(metal_fresnel(1u,vh),metal_fresnel(2u,vh),weight) * vec3<f32>(1.0,0.98,0.95));
                    let peak = max(reflected.r, max(reflected.g, reflected.b));
                    var metallic = reflected / (1.0 + peak);
                    if (preview_mode == 0u) {
                        let axis = visible_axis(dry_substrate[cat].r3.w,wet_paint,dry_paint);
                        let flake = flake_sample(pixel,axis,reflection_N);
                        let ray = reflect(-V,flake.xyz);
                        let world = vec3<f32>(dot(ray,camera_right),dot(ray,camera_down),dot(ray,center_V));
                        let grain = clamp(roughness*0.55,0.12,0.45);
                        var flake_direct = oil_specular(flake.xyz,L,V,H,grain,1.0);
                        // Keep individual glints. Approximate the unresolved population
                        // in the brush frame only for front-lit, oriented metal.
                        let nh = dot(reflection_N,H);
                        if ((dab.mode.w & 16u) != 0u && axis != 255u && nh > 0.0 &&
                            dot(reflection_N,L) > 0.0 && nv > 0.0 && dot(flake.xyz,L) > 0.0 && dot(flake.xyz,V) > 0.0) {
                            let angle = (f32(axis)+0.5)*3.14159265/255.0;
                            let stroke = vec3<f32>(cos(angle),sin(angle),0.0);
                            let along = normalize(stroke-reflection_N*dot(stroke,reflection_N));
                            let across = cross(reflection_N,along);
                            let slopes = abs(vec2<f32>(dot(H,along),dot(H,across)))/max(nh,0.0001);
                            // Fade out before the edge of the training domain.
                            let blend = 0.65*(1.0-smoothstep(0.55,0.75,max(slopes.x,slopes.y)));
                            if (blend > 0.0) {
                                let avg = neural_flakes(vec4<f32>(slopes/0.75,(grain-0.12)/0.33,1.0));
                                flake_direct = mix(flake_direct,avg/(1.0-avg),blend);
                            }
                        }
                        let light = studio_environment(world,grain) + vec3<f32>(flake_direct);
                        let tint = mix(metal_fresnel(1u,nv),metal_fresnel(2u,nv),weight);
                        let sparkle = light * tint * sheen_scale;
                        let response = sparkle / (1.0 + max(sparkle.r,max(sparkle.g,sparkle.b)));
                        metallic = mix(metallic,response,(0.20+0.45*flake.w)*(1.0-roughness));
                    }
                    sheen = mix(sheen, coverage * metallic, fraction);
                    diffuse_factor *= 1.0 - coverage * fraction;
                }
            }
            if (reflections_only) {
                textureStore(output, vec2<i32>(output_pixel), vec4<f32>(srgb(clamp(sheen, vec3<f32>(0.0), vec3<f32>(1.0))),1.0));
                return;
            }

        }
        let over_white = mix(color, ink_color, ink);
        color = clamp(over_white * diffuse_factor + sheen, vec3<f32>(0.0), vec3<f32>(1.0));

        // Composite 3-layer stack: Reference -> Sketch -> Paint
        let sketch_opacity = dab.brush.w;
        let ref_opacity = dab.axis.w;
        let hide_paint = (dab.mode.w & 2u) != 0u;
        let sketch_val = select(0.0, clamp(sketch_canvas[cat] * sketch_opacity, 0.0, 1.0), sketch_opacity > 0.001);
        let ref_rgba = select(vec4<f32>(0.0), unpack4x8unorm(reference_layer[cat]), ref_opacity > 0.001);
        let ref_val = ref_rgba.a * ref_opacity;
        if (export_mode == 1u || ref_val > 0.001 || sketch_val > 0.001 || hide_paint) {
            let combined = add(wet_paint, dry_canvas[cat]);
            let has_paint = amount(combined) > 0.00001 || ink > 0.0001;
            if (export_mode == 1u && !has_paint) {
                textureStore(output, vec2<i32>(output_pixel), vec4<f32>(0.0));
                return;
            }
            // Keep the existing reference and charcoal opacity response. Once
            // composed, their backdrop enters the paint optics in linear RGB.
            let reference = mix(vec3<f32>(1.0), ref_rgba.rgb, ref_val);
            let bg = srgb_to_linear(mix(reference, vec3<f32>(0.11, 0.105, 0.10), sketch_val));
            if (export_mode != 1u && (hide_paint || !has_paint)) {
                color = bg;
            } else {
                let over_black = min(mix(paint_over_black(combined), ink_color, ink), over_white);
                let response = over_white - over_black;
                if (export_mode == 1u) {
                    // Preserve the white-backed appearance. A single PNG alpha
                    // cannot transmit each channel independently or subtract light.
                    // At very low alpha (<0.05), stabilize un-premultiply so edge
                    // pixels don't lift warm/bright over dark backgrounds.
                    let white_headroom = min(color.r, min(color.g, color.b));
                    let transmission = min(dot(response, vec3<f32>(1.0 / 3.0)), white_headroom);
                    let alpha = 1.0 - transmission;
                    let fg_unpremul = clamp((color - transmission) / max(alpha, 0.04), vec3<f32>(0.0), vec3<f32>(1.0));
                    let edge_t = smoothstep(0.02, 0.12, alpha);
                    let foreground = mix(over_black, fg_unpremul, edge_t);
                    textureStore(output, vec2<i32>(output_pixel), vec4<f32>(srgb(foreground), alpha));
                    return;
                }
                let backed = over_black + response * bg;
                color = clamp(backed * diffuse_factor + sheen, vec3<f32>(0.0), vec3<f32>(1.0));
            }
        }
    }
    if (!is_canvas) { color = metal_chip(wet_paint,color); }
    textureStore(output, vec2<i32>(output_pixel), vec4<f32>(srgb(color), 1.0));
}

fn incoming_service_paint(paint: Pigments) -> Pigments {
    var result = paint;
    // Unit mass carrier recipes supply conventional color and opacity for the K-M layer.
    if (dab.sweep.w == 1.0) {
        result = add(scale(pure(0u,1.0),0.65),scale(pure(5u,1.0),0.35));
        result.material = vec4<f32>(1.0,0.20,1.0,0.0);
    } else if (dab.sweep.w == 2.0) {
        result = add(scale(pure(3u,1.0),0.95),scale(pure(7u,1.0),0.05));
        result.material = vec4<f32>(1.0,0.20,0.0,1.0);
    } else if (dab.sweep.w >= 3.0) {
        let thick = select(select(0.63333333, 0.43333333, dab.sweep.w == 4.0), 0.23333333, dab.sweep.w == 3.0);
        result = pure(3u, 1.0);
        result.material = vec4<f32>(1.0, 0.16, 0.0, 0.0);
        result.latent = vec4<f32>(1.0, thick, 0.0, 0.0);
    }
    if (dab.sweep.z == 1.0) {
        result.material = vec4<f32>(dab.sweep.xy * amount(result), result.material.zw);
    }
    return result;
}

@compute @workgroup_size(4)
fn service(@builtin(local_invocation_index) lane: u32) {
    let first = dab.mode.y;
    let single = first == 0u || first == 13u;
    let count = select(3u, 1u, single);
    if (dab.mode.x == 6u && dab.mode.z == 1u && lane < 3u) {
        var stain = vec4<f32>(0.0);
        if (lane < count) {
            let paint = state.loads[first + lane];
            let mass = amount(paint);
            let removed = mass * (1.0 - dab.brush.w);
            if (removed > 0.00001) {
                let alpha = clamp(removed / select(6133.333, 18400.0, single) * 0.92, 0.0, 0.92);
                let color = srgb(metal_chip(scale(paint, 2.0 / mass), composite_linear_color(scale(paint, 2.0 / mass), 0u, false)));
                stain = vec4<f32>(color * alpha, alpha);
            }
        }
        let stain_lane = select(lane, (lane + 1u) % 3u, single);
        textureStore(output, vec2<i32>(i32(704u + stain_lane), i32(ch() + 1u)), stain);
    }
    if (lane >= count) { return; }
    if ((dab.mode.x == 5u || dab.mode.x == 6u || dab.mode.x == 11u || dab.mode.x == 12u) && dab.mode.w != 0u && lane + 1u != dab.mode.w) { return; }
    let i = first + lane;
    let flow_index = (first + 2u) / 3u;
    let capacity = select(61333.333, 184000.0, single);
    if (dab.mode.x == 19u) {
        if (lane == 0u) { state.flow[flow_index].enabled = dab.mode.z; }
        if (dab.mode.z != 0u) {
            let feed = state.flow[flow_index].recipe;
            state.loads[i] = add(state.loads[i], scale(feed, max(0.0, capacity - amount(state.loads[i]))));
        }
        return;
    }
    var supply = zero();
    if (dab.mode.x == 5u) {
        supply = incoming_service_paint(pure(dab.mode.z, 1.0));
        state.loads[i] = add(state.loads[i], scale(supply, dab.brush.w / f32(count)));
        let capacity = select(61333.3, 184000.0, single);
        let cur = amount(state.loads[i]);
        if (cur > capacity) {
            state.loads[i] = scale(state.loads[i], capacity / cur);
        }
    } else if (dab.mode.x == 11u) {
        let source_paint = incoming_service_paint(canvas[index(vec2<u32>(544u + dab.mode.z, ch()))]);
        let src_amt = amount(source_paint);
        supply = scale(source_paint, 1.0 / max(src_amt, 0.0001));
        if (src_amt > 0.0001) {
            let added = scale(source_paint, (dab.brush.w / f32(count)) / src_amt);
            state.loads[i] = add(state.loads[i], added);
        }
        let capacity = select(61333.3, 184000.0, single);
        let cur = amount(state.loads[i]);
        if (cur > capacity) {
            state.loads[i] = scale(state.loads[i], capacity / cur);
        }
    } else if (dab.mode.x == 12u) {
        let source_paint = incoming_service_paint(canvas[index(vec2<u32>(608u + dab.mode.z, ch()))]);
        let src_amt = amount(source_paint);
        supply = scale(source_paint, 1.0 / max(src_amt, 0.0001));
        if (src_amt > 0.0001) {
            let added = scale(source_paint, (dab.brush.w / f32(count)) / src_amt);
            state.loads[i] = add(state.loads[i], added);
        }
        let capacity = select(61333.3, 184000.0, single);
        let cur = amount(state.loads[i]);
        if (cur > capacity) {
            state.loads[i] = scale(state.loads[i], capacity / cur);
        }
    } else {
        state.loads[i] = scale(state.loads[i], dab.brush.w);
    }
    if (amount(supply) > 0.0) {
        if (lane == 0u || dab.mode.w == lane + 1u) {
            state.flow[flow_index].recipe = supply;
        }
        if (state.flow[flow_index].enabled != 0u) {
            state.loads[i] = add(state.loads[i], scale(supply, max(0.0, capacity - amount(state.loads[i]))));
        }
    }
}

@compute @workgroup_size(16)
fn preview(@builtin(local_invocation_index) lane: u32) {
    if (lane >= 14u) { return; }
    if (lane < 6u) {
        let feed = state.flow[lane].recipe;
        var color = vec4<f32>(0.0);
        if (amount(feed) > 0.0) {
            color = vec4<f32>(srgb(metal_chip(scale(feed, 2.0), composite_linear_color(scale(feed, 2.0), 0u, false))), 1.0);
        }
        textureStore(output, vec2<i32>(532 + i32(lane), i32(ch())), color);
    }
    let paint = state.loads[lane];
    let mass = amount(paint);
    var swatch = vec4<f32>(0.0);
    if (mass > 0.00001) {
        // The UI shows load by the size of the painted area. Its colour sample is opaque.
        swatch = vec4<f32>(srgb(metal_chip(scale(paint, 2.0 / mass), composite_linear_color(scale(paint, 2.0 / mass), 0u, false))), 1.0);
    }
    textureStore(output, vec2<i32>(512 + i32(lane), i32(ch())), swatch);
    // Three 64-step meters in the unused atlas area beside the mixing palette.
    if (lane >= 1u && lane <= 3u) {
        let load = clamp(mass / 61333.333, 0.0, 1.0);
        for (var x = 0u; x < 64u; x += 1u) {
            let coverage = clamp(load * 64.0 - f32(x), 0.0, 1.0);
            textureStore(output, vec2<i32>(i32(640u + x), i32(ch() + lane)),
                vec4<f32>(swatch.rgb * coverage, coverage));
        }
    }
    if (lane == 0u && dab.mode.x == 2u) {
        textureStore(output, vec2<i32>(528, i32(ch())), vec4<f32>(f32(state.placement_ok), 0.0, 0.0, 1.0));
    }
}
