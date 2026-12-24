// Effect ทำงานบนภาพ RGBA แบบ premultiplied (สีคูณความทึบแล้ว) ขนาดเท่าชั้นบวกขอบ (margin) รอบด้าน
// ทุก pass อ่าน tex0 และผสมผลกับ tex1 (ภาพก่อนเข้า Effect) ด้วยความแรง fx.amount
// pass กลางทางของ Effect ที่มีหลาย pass ใช้ amount = 1 ผลจึงไม่ถูกผสม

struct Fx {
    // ขนาดของ texture ที่ทำงาน (ชั้นรวมขอบ)
    size: vec2<f32>,
    // ขนาดของชั้นเอง อยู่กึ่งกลาง texture
    inner: vec2<f32>,
    a: vec4<f32>,
    b: vec4<f32>,
    amount: f32,
    seed: f32,
    pad0: f32,
    pad1: f32,
}

struct Place {
    out_size: vec2<f32>,
    tex_size: vec2<f32>,
    center: vec2<f32>,
    scale: vec2<f32>,
    rotation: f32,
    opacity: f32,
    pad0: f32,
    pad1: f32,
}

@group(0) @binding(0) var tex0: texture_2d<f32>;
@group(0) @binding(1) var tex1: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(3) var<uniform> fx: Fx;
@group(0) @binding(3) var<uniform> place: Place;

@vertex
fn fx_vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(index & 1u) * 4.0 - 1.0;
    let y = f32(index >> 1u) * 4.0 - 1.0;
    return vec4(x, y, 0.0, 1.0);
}

fn at(t: texture_2d<f32>, p: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(t, smp, p / fx.size, 0.0);
}

fn exact(t: texture_2d<f32>, p: vec2<f32>) -> vec4<f32> {
    return textureLoad(t, vec2<i32>(p), 0);
}

fn finish(p: vec2<f32>, result: vec4<f32>) -> vec4<f32> {
    return mix(exact(tex1, p), result, fx.amount);
}

fn luma(rgb: vec3<f32>) -> f32 {
    return dot(rgb, vec3(0.2126, 0.7152, 0.0722));
}

fn unpremultiply(c: vec4<f32>) -> vec3<f32> {
    if c.a <= 0.0 {
        return vec3(0.0);
    }
    return c.rgb / c.a;
}

fn premultiply(rgb: vec3<f32>, a: f32) -> vec4<f32> {
    return vec4(clamp(rgb, vec3(0.0), vec3(1.0)) * a, a);
}

// ตัวเลขสุ่มจากตำแหน่งพิกเซลและ seed ได้ค่าเดิมทุกครั้ง Preview และ Export จึงตรงกัน
fn hash(x: u32, y: u32, seed: u32) -> f32 {
    var h = x * 1664525u + y * 22695477u + seed * 2654435769u;
    h = (h ^ (h >> 16u)) * 2246822519u;
    h = (h ^ (h >> 13u)) * 3266489917u;
    h = h ^ (h >> 16u);
    return f32(h) / 4294967295.0;
}

// a.xy ทิศทาง, a.z sigma (px)
@fragment
fn fx_blur(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let sigma = fx.a.z;
    if sigma < 0.05 {
        return finish(p, exact(tex0, p));
    }
    let reach = ceil(3.0 * sigma);
    // อย่างมาก 49 จุดต่อด้าน ภาพที่เบลอมากจึงยังเร็ว การกรองแบบ linear ช่วยให้เนียน
    let step = max(1.0, reach / 48.0);
    let count = i32(ceil(reach / step));
    var sum = vec4(0.0);
    var weight = 0.0;
    for (var i = -count; i <= count; i++) {
        let x = f32(i) * step;
        let w = exp(-(x * x) / (2.0 * sigma * sigma));
        sum += at(tex0, p + fx.a.xy * x) * w;
        weight += w;
    }
    return finish(p, sum / weight);
}

// tex0 ภาพที่เบลอแล้ว, a.x ความคม (1 = 100%)
@fragment
fn fx_sharpen(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let o = exact(tex1, p);
    let blurred = exact(tex0, p);
    let rgb = o.rgb + fx.a.x * (o.rgb - blurred.rgb);
    return finish(p, vec4(clamp(rgb, vec3(0.0), vec3(o.a)), o.a));
}

// เก็บเฉพาะส่วนที่สว่างกว่า a.x (0 ถึง 1)
@fragment
fn fx_bright(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let c = exact(tex0, p);
    let keep = smoothstep(fx.a.x, fx.a.x + 0.1, luma(unpremultiply(c)));
    return finish(p, c * keep);
}

// tex0 แสงที่เบลอแล้ว, a.x ความสว่างของแสง
@fragment
fn fx_glow(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let o = exact(tex1, p);
    let g = exact(tex0, p) * fx.a.x;
    let alpha = clamp(o.a + g.a * (1.0 - o.a), 0.0, 1.0);
    return finish(p, vec4(clamp(o.rgb + g.rgb, vec3(0.0), vec3(alpha)), alpha));
}

// รูปของเงา: ความทึบของภาพเลื่อนไป a.xy คูณความเข้ม a.z
@fragment
fn fx_shadow_shape(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let a = at(tex0, p - fx.a.xy).a * fx.a.z;
    return finish(p, vec4(0.0, 0.0, 0.0, a));
}

// tex0 เงาที่เบลอแล้ว วางไว้ใต้ภาพ
@fragment
fn fx_shadow(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let o = exact(tex1, p);
    let s = exact(tex0, p);
    return finish(p, o + s * (1.0 - o.a));
}

// a.x ความสูง, a.y ความยาวคลื่น (px), a.z เฟส (เรเดียน), a.w 1 ถ้าเป็นแนวตั้ง
@fragment
fn fx_wave(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let local = p - (fx.size - fx.inner) / 2.0;
    var q = p;
    if fx.a.w < 0.5 {
        q.y += fx.a.x * sin(6.28318530718 * local.x / fx.a.y + fx.a.z);
    } else {
        q.x += fx.a.x * sin(6.28318530718 * local.y / fx.a.y + fx.a.z);
    }
    return finish(p, at(tex0, q));
}

// a.x ปริมาณ, a.y 1 ถ้าหลายสี
@fragment
fn fx_noise(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let c = exact(tex0, p);
    let x = u32(p.x);
    let y = u32(p.y);
    let s = u32(fx.seed);
    let gray = hash(x, y, s) - 0.5;
    var n = vec3(gray);
    if fx.a.y > 0.5 {
        n = vec3(gray, hash(x, y, s + 7u) - 0.5, hash(x, y, s + 13u) - 0.5);
    }
    let rgb = c.rgb + n * fx.a.x * c.a;
    return finish(p, vec4(clamp(rgb, vec3(0.0), vec3(c.a)), c.a));
}

fn grain_at(cell: vec2<f32>, s: u32) -> f32 {
    return hash(u32(i32(cell.x) + 65536), u32(i32(cell.y) + 65536), s) - 0.5;
}

// a.x ปริมาณ, a.y ขนาดเม็ด (px) เม็ดนุ่มจากการผสมค่าสุ่มของช่องรอบข้าง
@fragment
fn fx_grain(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let c = exact(tex0, p);
    let g = p / max(fx.a.y, 0.5);
    let i = floor(g);
    let f = smoothstep(vec2(0.0), vec2(1.0), fract(g));
    let s = u32(fx.seed);
    let top = mix(grain_at(i, s), grain_at(i + vec2(1.0, 0.0), s), f.x);
    let bottom = mix(grain_at(i + vec2(0.0, 1.0), s), grain_at(i + vec2(1.0, 1.0), s), f.x);
    let n = mix(top, bottom, f.y);
    let l = luma(unpremultiply(c));
    // เกรนเห็นชัดในส่วนกลางของความสว่าง น้อยในส่วนมืดและสว่างจัด
    let weight = 4.0 * l * (1.0 - l);
    let rgb = c.rgb + n * fx.a.x * weight * c.a;
    return finish(p, vec4(clamp(rgb, vec3(0.0), vec3(c.a)), c.a));
}

// a.x ความมืด, a.y ขนาดส่วนสว่าง, a.z ความนุ่ม (0 ถึง 1)
@fragment
fn fx_vignette(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let c = exact(tex0, p);
    // 1 คือมุมของชั้น
    let d = length((p - fx.size / 2.0) / (fx.inner / 2.0)) / 1.41421356;
    let v = smoothstep(fx.a.y, fx.a.y + fx.a.z, d);
    return finish(p, vec4(c.rgb * (1.0 - fx.a.x * v), c.a));
}

// a.x ความสว่าง, a.y ความต่างสี, a.z ความอิ่มสี (-1 ถึง 1)
@fragment
fn fx_color(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let c = exact(tex0, p);
    var rgb = unpremultiply(c);
    rgb += vec3(fx.a.x * 0.5);
    rgb = (rgb - 0.5) * pow(4.0, fx.a.y) + 0.5;
    let gray = luma(rgb);
    rgb = mix(vec3(gray), rgb, 1.0 + fx.a.z);
    return finish(p, premultiply(rgb, c.a));
}

// a.x ขนาดช่อง (px) ช่องเริ่มที่มุมซ้ายบนของชั้น
@fragment
fn fx_pixelate(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let origin = (fx.size - fx.inner) / 2.0;
    let size = max(fx.a.x, 1.0);
    let cell = floor((p - origin) / size) * size + size / 2.0 + origin;
    return finish(p, at(tex0, min(cell, origin + fx.inner - 0.5)));
}

// a.x จำนวนระดับ
@fragment
fn fx_posterize(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let c = exact(tex0, p);
    let steps = max(fx.a.x - 1.0, 1.0);
    let rgb = floor(unpremultiply(c) * steps + 0.5) / steps;
    return finish(p, premultiply(rgb, c.a));
}

// a.x 1 พลิกซ้ายขวา, a.y 1 พลิกบนล่าง
@fragment
fn fx_flip(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    var q = p;
    if fx.a.x > 0.5 {
        q.x = fx.size.x - p.x;
    }
    if fx.a.y > 0.5 {
        q.y = fx.size.y - p.y;
    }
    return finish(p, exact(tex0, q));
}

// a.x ตำแหน่งกระจก (0 ถึง 1 ของชั้น), a.y ด้าน 0 ซ้ายไปขวา 1 ขวาไปซ้าย 2 บนลงล่าง 3 ล่างขึ้นบน
@fragment
fn fx_mirror(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let origin = (fx.size - fx.inner) / 2.0;
    let side = u32(fx.a.y + 0.5);
    var q = p;
    if side < 2u {
        let m = origin.x + fx.a.x * fx.inner.x;
        if (side == 0u && p.x > m) || (side == 1u && p.x < m) {
            q.x = 2.0 * m - p.x;
        }
    } else {
        let m = origin.y + fx.a.x * fx.inner.y;
        if (side == 2u && p.y > m) || (side == 3u && p.y < m) {
            q.y = 2.0 * m - p.y;
        }
    }
    return finish(p, at(tex0, q));
}

// วางชั้นที่ผ่าน Effect แล้วลงบนภาพผลลัพธ์ ด้วยตำแหน่ง ขนาด และการหมุนของคลิป

struct PlaceOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn place_vertex(@builtin(vertex_index) index: u32) -> PlaceOut {
    var corners = array<vec2<f32>, 6>(
        vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0),
        vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0),
    );
    let uv = corners[index];
    let local = (uv - vec2(0.5)) * place.tex_size * place.scale;
    let s = sin(place.rotation);
    let c = cos(place.rotation);
    let turned = vec2(local.x * c - local.y * s, local.x * s + local.y * c);
    let p = place.center + turned;
    var out: PlaceOut;
    out.position = vec4(p.x / place.out_size.x * 2.0 - 1.0, 1.0 - p.y / place.out_size.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}

@fragment
fn place_fragment(in: PlaceOut) -> @location(0) vec4<f32> {
    return textureSample(tex0, smp, in.uv) * place.opacity;
}

// ---- Transition ----
// tex0 ภาพที่กำลังไป, tex1 ภาพที่กำลังมา ขนาดเท่าภาพผลลัพธ์ทั้งคู่ แบบ premultiplied
// amount ความคืบหน้า 0..1, b.x ชนิด, b.y ทิศทาง (0 ซ้าย→ขวา 1 ขวา→ซ้าย 2 บน→ล่าง 3 ล่าง→บน), a ค่าของแต่ละชนิด

fn inside(t: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    let c = textureSampleLevel(t, smp, uv, 0.0);
    let ok = all(uv >= vec2(0.0)) && all(uv < vec2(1.0));
    return select(vec4(0.0), c, ok);
}

@fragment
fn tr_mix(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let uv = p / fx.size;
    let t = fx.amount;
    let side = i32(fx.b.y);
    let flip = side == 1 || side == 3;
    let along = select(uv.x, uv.y, side >= 2);
    let axis = select(vec2(1.0, 0.0), vec2(0.0, 1.0), side >= 2) * select(1.0, -1.0, flip);
    switch i32(fx.b.x) {
        // ผ่านสีเต็มจอ ช่วงกลางเป็นสีนั้นล้วน
        case 1: {
            let shown = select(exact(tex1, p), exact(tex0, p), t < 0.5);
            let cover = min(1.0, 1.1 * (1.0 - abs(2.0 * t - 1.0)));
            return mix(shown, vec4(fx.a.xyz, 1.0), cover);
        }
        case 2: {
            let d = select(along, 1.0 - along, flip);
            let soft = max(fx.a.x, 0.0001);
            let m = clamp((t * (1.0 + soft) - d) / soft, 0.0, 1.0);
            return mix(exact(tex0, p), exact(tex1, p), smoothstep(0.0, 1.0, m));
        }
        case 3: {
            // เลื่อนเป็นจำนวนพิกเซลเต็ม ภาพจึงคมและไม่มีรอยต่อ
            let moved = round(t * dot(abs(axis), fx.size)) / dot(abs(axis), fx.size);
            return inside(tex0, uv - axis * moved) + inside(tex1, uv + axis * (1.0 - moved));
        }
        case 4: {
            let c = uv - vec2(0.5);
            let from_ = inside(tex0, vec2(0.5) + c / (1.0 + fx.a.x * t));
            let to_ = inside(tex1, vec2(0.5) + c / (1.0 + fx.a.x * (1.0 - t)));
            return mix(from_, to_, smoothstep(0.2, 0.8, t));
        }
        default: {
            return mix(exact(tex0, p), exact(tex1, p), t);
        }
    }
}

// ---- Color ----
// ค่าทุกชุดของเฟรมอยู่ใน buffer เดียว fx.b.x คือช่องเริ่มของชุดแรก ลำดับตรงกับ Grade::write ใน grade.rs
@group(0) @binding(4) var<storage, read> grades: array<f32>;

const TABLES: u32 = 48u;
const STRIDE: u32 = 1840u;
var<private> first: u32;

fn g(i: u32) -> f32 {
    return grades[first + i];
}

fn g3(i: u32) -> vec3<f32> {
    return vec3(g(i), g(i + 1u), g(i + 2u));
}

// ส่วนที่เกินช่วง 0 ถึง 1 เลื่อนตามปลายเส้น รายละเอียดที่เกินจึงไม่หายไปก่อนถึงเครื่องมือถัดไป
fn curve(table: u32, x: f32) -> f32 {
    let inner = clamp(x, 0.0, 1.0);
    let p = inner * 255.0;
    let i = min(u32(p), 254u);
    let base = TABLES + table * 256u + i;
    return mix(g(base), g(base + 1u), p - f32(i)) + x - inner;
}

fn hue_curve(table: u32, hue: f32) -> f32 {
    let p = fract(hue) * 256.0;
    let i = u32(p) % 256u;
    let base = TABLES + table * 256u;
    return mix(g(base + i), g(base + (i + 1u) % 256u), fract(p));
}

fn hue_of(rgb: vec3<f32>) -> vec2<f32> {
    let high = max(rgb.r, max(rgb.g, rgb.b));
    let range = high - min(rgb.r, min(rgb.g, rgb.b));
    if range <= 0.00001 {
        return vec2(0.0);
    }
    var h: f32;
    if high == rgb.r {
        h = (rgb.g - rgb.b) / range;
    } else if high == rgb.g {
        h = (rgb.b - rgb.r) / range + 2.0;
    } else {
        h = (rgb.r - rgb.g) / range + 4.0;
    }
    return vec2(fract(h / 6.0), range);
}

// ลำดับ: แสง → โทน → ความสว่าง/ความต่าง → สมดุลสี → วงล้อ → ความอิ่ม → เส้นโค้ง RGB → เส้นตามสี → ขอบมืด
fn grade(input: vec3<f32>, corner: f32) -> vec3<f32> {
    var c = input * g3(0u);

    // แต่ละขั้นเป็นเส้นที่ไม่ย้อนกลับ ความสว่างจึงเรียงลำดับเดิมเสมอ
    var l = clamp(luma(c), 0.0, 1.0);
    c += g(8u) * l * l * l + g(9u) * (1.0 - l) * (1.0 - l) * (1.0 - l);
    l = clamp(luma(c), 0.0, 1.0);
    c += 6.75 * l * (1.0 - l) * (g(6u) * l + g(7u) * (1.0 - l));

    c = (c + g(3u) - 0.5) * g(4u) + 0.5;

    l = clamp(luma(c), 0.0, 1.0);
    c += g3(22u) * (1.0 - l) * (1.0 - l) + g3(25u) * 4.0 * l * (1.0 - l) * 0.5 + g3(28u) * l * l;

    c = (c + g3(10u) * (1.0 - c)) * g3(16u) + g3(19u);
    c = select(c, pow(max(c, vec3(0.0)), g3(13u)), c > vec3(0.0));

    c = mix(vec3(luma(c)), c, g(5u));

    if g(34u) > 0.5 {
        c = vec3(curve(0u, c.r), curve(0u, c.g), curve(0u, c.b));
    }
    if g(35u) > 0.5 {
        c.r = curve(1u, c.r);
    }
    if g(36u) > 0.5 {
        c.g = curve(2u, c.g);
    }
    if g(37u) > 0.5 {
        c.b = curve(3u, c.b);
    }

    if g(38u) + g(39u) + g(40u) > 0.5 {
        let hue = hue_of(c);
        // สีเทาไม่มี Hue ผลจึงค่อยๆ หายไปเมื่อสีจางลง
        let weight = smoothstep(0.0, 0.15, hue.y);
        var shift = 0.0;
        var strength = 1.0;
        var light = 1.0;
        if g(38u) > 0.5 {
            shift = (hue_curve(4u, hue.x) - 0.5) * 2.0943951 * weight;
        }
        if g(39u) > 0.5 {
            strength = mix(1.0, 2.0 * hue_curve(5u, hue.x), weight);
        }
        if g(40u) > 0.5 {
            light = mix(1.0, 0.2 + 1.6 * hue_curve(6u, hue.x), weight);
        }
        // หมุนสีรอบแกนความสว่าง ความสว่างจึงคงเดิม มุมบวกไปทางแดง → เหลือง → เขียว
        let y = luma(c);
        let cb = (c.b - y) / 1.8556;
        let cr = (c.r - y) / 1.5748;
        let co = cos(shift) * strength;
        let si = sin(shift) * strength;
        let b2 = cb * co - cr * si;
        let r2 = cb * si + cr * co;
        c = vec3(y + 1.5748 * r2, y - 0.1873243 * b2 - 0.4681243 * r2, y + 1.8556 * b2) * light;
    }

    let edge = smoothstep(g(32u), g(32u) + g(33u), corner) * g(31u);
    if edge >= 0.0 {
        c *= 1.0 - edge;
    } else {
        c += (1.0 - c) * -edge;
    }
    return c;
}

// b.x ช่องเริ่มของค่า, b.y จำนวน Color ที่ต่อกัน คิดรวดเดียวจึงไม่ปัดเศษและไม่ตัดค่าที่เกินช่วงระหว่างชุด
@fragment
fn fx_grade(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = pos.xy;
    let c = exact(tex0, p);
    let corner = length((p - fx.size / 2.0) / (fx.inner / 2.0)) / 1.41421356;
    var rgb = unpremultiply(c);
    for (var i = 0u; i < u32(fx.b.y); i++) {
        first = u32(fx.b.x) + i * STRIDE;
        rgb = mix(rgb, grade(rgb, corner), g(41u));
    }
    return finish(p, premultiply(rgb, c.a));
}
