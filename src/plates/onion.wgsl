// Onion skin: the drawings before and after this one as faint tracings.

struct Trace {
    film: vec4<i32>, // where the film lies on the canvas
    part: vec4<u32>, // the part of the canvas to trace
    stride: u32,     // pixels from one row of the film to the next
    slot: u32,
    first: u32,      // the lowest film replaces what was traced before
    canvas_w: u32,
    canvas_h: u32,
}
struct Paint { lo: vec4<f32>, hi: vec4<f32>, material: vec4<f32>, latent: vec4<f32> }

@group(0) @binding(0) var<uniform> job: Trace;
@group(0) @binding(1) var<storage, read> film: array<Paint>;
@group(0) @binding(2) var<storage, read_write> marks: array<u32>;

// Rough colors of the tubes. They only have to tell shapes apart.
const TUBES = array<vec3<f32>, 8>(
    vec3<f32>(1.0, 1.0, 1.0), vec3<f32>(1.0, 0.85, 0.0),
    vec3<f32>(0.9, 0.1, 0.05), vec3<f32>(0.55, 0.0, 0.3),
    vec3<f32>(0.0, 0.1, 0.45), vec3<f32>(0.2, 0.15, 0.8),
    vec3<f32>(0.55, 0.25, 0.1), vec3<f32>(0.05, 0.05, 0.05));

@compute @workgroup_size(8, 8)
fn trace(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= job.part.zw)) { return; }
    let pixel = job.part.xy + id.xy;
    let at = (job.slot * job.canvas_h + pixel.y) * job.canvas_w + pixel.x;
    var mark = vec4<f32>(0.0);
    if (job.first == 0u) { mark = unpack4x8unorm(marks[at]); }
    let place = vec2<i32>(pixel) - job.film.xy;
    if (all(place >= vec2<i32>(0)) && all(place < job.film.zw)) {
        let paint = film[u32(place.y) * job.stride + u32(place.x)];
        let mass = dot(paint.lo, vec4<f32>(1.0)) + dot(paint.hi, vec4<f32>(1.0));
        if (mass > 0.0001) {
            var tubes = TUBES;
            var color = vec3<f32>(0.0);
            for (var tube = 0u; tube < 4u; tube++) {
                color += tubes[tube] * paint.lo[tube] + tubes[tube + 4u] * paint.hi[tube];
            }
            let cover = 1.0 - exp(-4.0 * mass);
            mark = mix(mark, vec4<f32>(color / mass, 1.0), cover);
        }
    }
    marks[at] = pack4x8unorm(mark);
}

struct Look {
    canvas_w: u32,
    canvas_h: u32,
    shown: u32,       // one bit for each slot that holds a drawing
    unused: u32,
    origin: vec2<u32>, // the canvas pixel at the corner of the target
}
@group(0) @binding(0) var<uniform> look: Look;
@group(0) @binding(1) var<storage, read> traced: array<u32>;

const BEFORE = 0u;
const AFTER = 1u;
const HERE = 2u;

@vertex
fn cover(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn mark_at(slot: u32, pixel: vec2<i32>) -> vec4<f32> {
    if ((look.shown & (1u << slot)) == 0u) { return vec4<f32>(0.0); }
    let size = vec2<i32>(vec2<u32>(look.canvas_w, look.canvas_h));
    let p = vec2<u32>(clamp(pixel, vec2<i32>(0), size - 1));
    return unpack4x8unorm(traced[(slot * look.canvas_h + p.y) * look.canvas_w + p.x]);
}

fn ghost(slot: u32, pixel: vec2<i32>, tint: vec3<f32>) -> vec4<f32> {
    let right = mark_at(slot, pixel + vec2<i32>(1, 0)) - mark_at(slot, pixel - vec2<i32>(1, 0));
    let down = mark_at(slot, pixel + vec2<i32>(0, 1)) - mark_at(slot, pixel - vec2<i32>(0, 1));
    let line = smoothstep(0.12, 0.6, length(vec2<f32>(length(right), length(down))));
    let alpha = max(0.1 * mark_at(slot, pixel).a, 0.5 * line);
    return vec4<f32>(tint * alpha, alpha);
}

// Premultiplied color as the screen stores it. This drawing covers most of its neighbors.
fn tracing(position: vec4<f32>) -> vec4<f32> {
    let pixel = vec2<i32>(look.origin + vec2<u32>(position.xy));
    let before = ghost(BEFORE, pixel, vec3<f32>(0.85, 0.2, 0.1));
    let after = ghost(AFTER, pixel, vec3<f32>(0.1, 0.2, 0.8));
    let both = before + after * (1.0 - before.a);
    return both * (1.0 - 0.8 * mark_at(HERE, pixel).a);
}

@fragment
fn for_capture(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return tracing(position);
}

// The target encodes sRGB, so undo that for the color.
@fragment
fn for_screen(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let color = tracing(position);
    let linear = select(pow((color.rgb + 0.055) / 1.055, vec3<f32>(2.4)), color.rgb / 12.92,
        color.rgb <= vec3<f32>(0.04045));
    return vec4<f32>(linear, color.a);
}
