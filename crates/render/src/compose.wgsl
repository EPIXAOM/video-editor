// ภาพเข้าและออกเป็น BT.709 ช่วงจำกัด (16-235) เหมือน FFmpeg

struct Uniforms {
    out_size: vec2<f32>,
    layer_size: vec2<f32>,
    center: vec2<f32>,
    scale: vec2<f32>,
    crop_min: vec2<f32>,
    crop_max: vec2<f32>,
    rotation: f32,
    opacity: f32,
    has_alpha: f32,
    pad: f32,
}

@group(0) @binding(0) var plane_y: texture_2d<f32>;
@group(0) @binding(1) var plane_u: texture_2d<f32>;
@group(0) @binding(2) var plane_v: texture_2d<f32>;
@group(0) @binding(3) var linear: sampler;
@group(0) @binding(4) var<uniform> u: Uniforms;
@group(0) @binding(5) var plane_a: texture_2d<f32>;

struct LayerOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn layer_vertex(@builtin(vertex_index) index: u32) -> LayerOut {
    var corners = array<vec2<f32>, 6>(
        vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0),
        vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0),
    );
    let uv = mix(u.crop_min, u.crop_max, corners[index]);
    // ระยะจากกึ่งกลางของภาพเต็ม ส่วนที่ตัดออกจึงหายไปโดยภาพไม่เลื่อน
    let local = (uv - vec2(0.5)) * u.layer_size * u.scale;
    let s = sin(u.rotation);
    let c = cos(u.rotation);
    // แกน y ชี้ลง มุมบวกจึงหมุนตามเข็มนาฬิกาบนจอ
    let turned = vec2(local.x * c - local.y * s, local.x * s + local.y * c);
    let p = u.center + turned;
    var out: LayerOut;
    out.position = vec4(p.x / u.out_size.x * 2.0 - 1.0, 1.0 - p.y / u.out_size.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}

@fragment
fn layer_fragment(in: LayerOut) -> @location(0) vec4<f32> {
    let y = (textureSample(plane_y, linear, in.uv).r * 255.0 - 16.0) / 219.0;
    let cb = (textureSample(plane_u, linear, in.uv).r * 255.0 - 128.0) / 224.0;
    let cr = (textureSample(plane_v, linear, in.uv).r * 255.0 - 128.0) / 224.0;
    let rgb = vec3(y + 1.5748 * cr, y - 0.1873 * cb - 0.4681 * cr, y + 1.8556 * cb);
    let alpha = mix(1.0, textureSample(plane_a, linear, in.uv).r, u.has_alpha);
    return vec4(clamp(rgb, vec3(0.0), vec3(1.0)), u.opacity * alpha);
}

@group(0) @binding(0) var canvas: texture_2d<f32>;

@vertex
fn full_vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // สามเหลี่ยมเดียวคลุมทั้งภาพ
    let x = f32(index & 1u) * 4.0 - 1.0;
    let y = f32(index >> 1u) * 4.0 - 1.0;
    return vec4(x, y, 0.0, 1.0);
}

const KR: f32 = 0.2126;
const KB: f32 = 0.0722;

fn luma(rgb: vec3<f32>) -> f32 {
    return KR * rgb.r + (1.0 - KR - KB) * rgb.g + KB * rgb.b;
}

@fragment
fn luma_fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let rgb = textureLoad(canvas, vec2<i32>(position.xy), 0).rgb;
    return vec4((16.0 + 219.0 * luma(rgb)) / 255.0, 0.0, 0.0, 1.0);
}

@fragment
fn chroma_fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(position.xy) * 2;
    let rgb = (textureLoad(canvas, p, 0).rgb + textureLoad(canvas, p + vec2(1, 0), 0).rgb
        + textureLoad(canvas, p + vec2(0, 1), 0).rgb + textureLoad(canvas, p + vec2(1, 1), 0).rgb) / 4.0;
    let y = luma(rgb);
    let cb = (rgb.b - y) / (2.0 * (1.0 - KB));
    let cr = (rgb.r - y) / (2.0 * (1.0 - KR));
    return vec4((128.0 + 224.0 * cb) / 255.0, (128.0 + 224.0 * cr) / 255.0, 0.0, 1.0);
}

// ภาพของชั้นสำหรับ Effect: RGBA แบบ premultiplied ขนาดชั้นบวกขอบโปร่งใส u.pad พิกเซลรอบด้าน
// ส่วนที่ตัดขอบ (crop) โปร่งใส Effect อย่างเงาจึงเห็นรูปหลังตัดแล้ว
@fragment
fn source_fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = (position.xy - vec2(u.pad)) / u.layer_size;
    let y = (textureSampleLevel(plane_y, linear, uv, 0.0).r * 255.0 - 16.0) / 219.0;
    let cb = (textureSampleLevel(plane_u, linear, uv, 0.0).r * 255.0 - 128.0) / 224.0;
    let cr = (textureSampleLevel(plane_v, linear, uv, 0.0).r * 255.0 - 128.0) / 224.0;
    let rgb = clamp(vec3(y + 1.5748 * cr, y - 0.1873 * cb - 0.4681 * cr, y + 1.8556 * cb), vec3(0.0), vec3(1.0));
    var alpha = mix(1.0, textureSampleLevel(plane_a, linear, uv, 0.0).r, u.has_alpha);
    if any(uv < u.crop_min) || any(uv > u.crop_max) {
        alpha = 0.0;
    }
    return vec4(rgb * alpha, alpha);
}
