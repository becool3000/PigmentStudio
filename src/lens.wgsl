// The camera's lens: lays sheets of paint enlarged and shifted by parts of a pixel.
//
// Wet paint is stored as amounts, so in-between values are amounts too, and the optics that
// follow stay the same as for paint laid in place.

struct Paint { lo: vec4<f32>, hi: vec4<f32>, material: vec4<f32>, latent: vec4<f32> }
struct Ground { r0: vec4<u32>, r1: vec4<u32>, r2: vec4<u32>, r3: vec4<u32> }

struct Job {
    sheet: vec4<i32>,  // where the sheet lies on its plate
    part: vec4<u32>,   // the part of the picture to fill
    origin: vec2<f32>, // the point of the plate that shows at `to`
    to: vec2<f32>,
    scale: f32,
    from_stride: u32,  // pixels from one row to the next
    to_stride: u32,
    stretch: u32,      // the board goes on past its edge
}

@group(0) @binding(0) var<uniform> job: Job;
@group(0) @binding(1) var<storage, read> film: array<Paint>;
@group(0) @binding(2) var<storage, read_write> canvas: array<Paint>;

struct Spot { first: vec2<i32>, x: vec4<f32>, y: vec4<f32>, share: vec2<f32> }

// Catmull-Rom. It keeps brush marks crisp, and values between pixels don't pump during slow
// moves the way plain averages do.
fn curve(t: f32) -> vec4<f32> {
    let t2 = t * t;
    let t3 = t2 * t;
    return 0.5 * vec4<f32>(-t3 + 2.0 * t2 - t, 3.0 * t3 - 5.0 * t2 + 2.0,
        -3.0 * t3 + 4.0 * t2 + t, t3 - t2);
}

fn spot(pixel: vec2<u32>) -> Spot {
    let at = job.origin + (vec2<f32>(pixel) + vec2<f32>(0.5) - job.to) / job.scale
        - vec2<f32>(job.sheet.xy) - vec2<f32>(0.5);
    let base = floor(at);
    let share = at - base;
    return Spot(vec2<i32>(base) - vec2<i32>(1), curve(share.x), curve(share.y), share);
}

fn on_sheet(place: vec2<i32>) -> vec2<i32> {
    return clamp(place, vec2<i32>(0), job.sheet.zw - vec2<i32>(1));
}

fn at_sheet(place: vec2<i32>) -> u32 {
    return u32(place.y) * job.from_stride + u32(place.x);
}

fn target_pixel(id: vec2<u32>) -> vec2<u32> { return job.part.xy + id; }
fn target_at(pixel: vec2<u32>) -> u32 { return pixel.y * job.to_stride + pixel.x; }

fn film_at(place: vec2<i32>) -> mat4x4<f32> {
    let inside = on_sheet(place);
    if (job.stretch == 0u && any(inside != place)) { return mat4x4<f32>(); }
    let paint = film[at_sheet(inside)];
    return mat4x4<f32>(paint.lo, paint.hi, paint.material, paint.latent);
}

@compute @workgroup_size(8, 8)
fn lay_film(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= job.part.zw)) { return; }
    let pixel = target_pixel(id.xy);
    let here = spot(pixel);
    var sum = mat4x4<f32>();
    var least = mat4x4<f32>();
    var most = mat4x4<f32>();
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            let paint = film_at(here.first + vec2<i32>(x, y));
            sum += paint * (here.x[x] * here.y[y]);
            // The four nearest pixels bound the result, so there is never less than no paint.
            if (x == 1 && y == 1) {
                least = paint;
                most = paint;
            } else if ((x == 1 || x == 2) && (y == 1 || y == 2)) {
                least = mat4x4<f32>(min(least[0], paint[0]), min(least[1], paint[1]),
                    min(least[2], paint[2]), min(least[3], paint[3]));
                most = mat4x4<f32>(max(most[0], paint[0]), max(most[1], paint[1]),
                    max(most[2], paint[2]), max(most[3], paint[3]));
            }
        }
    }
    canvas[target_at(pixel)] = Paint(clamp(sum[0], least[0], most[0]),
        clamp(sum[1], least[1], most[1]), clamp(sum[2], least[2], most[2]),
        clamp(sum[3], least[3], most[3]));
}

// The dried paint of the board: its amounts for relief, and the color it reflects.
@group(0) @binding(1) var<storage, read> dried: array<Paint>;
@group(0) @binding(2) var<storage, read_write> dry_canvas: array<Paint>;
@group(0) @binding(3) var<storage, read> color: array<Ground>;
@group(0) @binding(4) var<storage, read_write> dry_substrate: array<Ground>;

fn mass(paint: Paint) -> f32 { return dot(paint.lo + paint.hi, vec4<f32>(1.0)); }

// Finish and metals of a dried pixel, as paint.wgsl packs them.
fn surface(dry: Paint) -> vec4<f32> {
    if (dry.material.z < 0.0) {
        let pair = vec2<f32>(-dry.material.z - 1.0, dry.material.w);
        let finish = floor(pair / 4096.0);
        return vec4<f32>(finish, pair - finish * 4096.0) / 4095.0;
    }
    if (dry.material.w >= 1.0) {
        return vec4<f32>(dry.material.z, dry.material.w - 1.0, 0.0, 0.0);
    }
    return vec4<f32>(dry.material.xy / max(mass(dry), 0.000001), 0.0, 0.0);
}

fn low(word: vec4<u32>) -> vec4<f32> { return vec4<f32>(word & vec4<u32>(0xffffu)); }
fn high(word: vec4<u32>) -> vec4<f32> { return vec4<f32>(word >> vec4<u32>(16u)); }
fn lows(ground: Ground) -> mat4x4<f32> {
    return mat4x4<f32>(low(ground.r0), low(ground.r1), low(ground.r2), low(ground.r3));
}
fn highs(ground: Ground) -> mat4x4<f32> {
    return mat4x4<f32>(high(ground.r0), high(ground.r1), high(ground.r2), high(ground.r3));
}
fn words(low: vec4<f32>, high: vec4<f32>) -> vec4<u32> {
    let most = vec4<f32>(65535.0);
    let zero = vec4<f32>(0.0);
    return vec4<u32>(clamp(round(low), zero, most))
        | (vec4<u32>(clamp(round(high), zero, most)) << vec4<u32>(16u));
}

@compute @workgroup_size(8, 8)
fn lay_ground(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= job.part.zw)) { return; }
    let pixel = target_pixel(id.xy);
    let here = spot(pixel);
    var lo = vec4<f32>(0.0);
    var hi = vec4<f32>(0.0);
    var gloss = vec2<f32>(0.0);
    var latent = vec4<f32>(0.0);
    var low_sum = mat4x4<f32>();
    var high_sum = mat4x4<f32>();
    var finish = vec4<f32>(0.0);
    var weight = 0.0;
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            let source = at_sheet(on_sheet(here.first + vec2<i32>(x, y)));
            let share = here.x[x] * here.y[y];
            let paint = dried[source];
            lo += paint.lo * share;
            hi += paint.hi * share;
            gloss += paint.material.xy * share;
            latent += paint.latent * share;
            let ground = color[source];
            low_sum += lows(ground) * share;
            high_sum += highs(ground) * share;
            // Finishes are kept for each amount of paint, so the thicker paint counts more.
            let near = max(vec2<f32>(0.0), vec2<f32>(1.0)
                - abs(vec2<f32>(f32(x - 1), f32(y - 1)) - here.share));
            let counts = near.x * near.y * mass(paint);
            finish += surface(paint) * counts;
            weight += counts;
        }
    }
    let nothing = vec4<f32>(0.0);
    var dry = Paint(max(lo, nothing), max(hi, nothing),
        vec4<f32>(max(gloss, vec2<f32>(0.0)), 0.0, 0.0), max(latent, nothing));
    if (weight > 0.000001 && mass(dry) > 0.000001) {
        finish = clamp(finish / weight, nothing, vec4<f32>(1.0));
        dry.material = vec4<f32>(dry.material.xy, finish.x, 1.0 + finish.y);
        if (any(finish.zw > vec2<f32>(0.00012))) {
            let pair = round(finish.xy * 4095.0) * 4096.0 + round(finish.zw * 4095.0);
            dry.material = vec4<f32>(dry.material.xy, -1.0 - pair.x, pair.y);
        }
    } else {
        dry = Paint(nothing, nothing, nothing, nothing);
    }
    let at = target_at(pixel);
    dry_canvas[at] = dry;
    var ground = Ground(words(low_sum[0], high_sum[0]), words(low_sum[1], high_sum[1]),
        words(low_sum[2], high_sum[2]), words(low_sum[3], high_sum[3]));
    // The last half word holds the directions of metal flakes, which can't be mixed.
    let nearest = here.first + vec2<i32>(1) + vec2<i32>(round(here.share));
    let flakes = color[at_sheet(on_sheet(nearest))].r3.w & 0xffff0000u;
    ground.r3.w = (ground.r3.w & 0xffffu) | flakes;
    dry_substrate[at] = ground;
}

@group(0) @binding(1) var<storage, read> charcoal: array<f32>;
@group(0) @binding(2) var<storage, read_write> sketch: array<f32>;

@compute @workgroup_size(8, 8)
fn lay_sketch(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= job.part.zw)) { return; }
    let pixel = target_pixel(id.xy);
    let here = spot(pixel);
    var sum = 0.0;
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            let source = at_sheet(on_sheet(here.first + vec2<i32>(x, y)));
            sum += charcoal[source] * here.x[x] * here.y[y];
        }
    }
    sketch[target_at(pixel)] = clamp(sum, 0.0, 1.0);
}
