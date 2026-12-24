//! การซ้อนภาพบนการ์ดจอ: YUV ของแต่ละชั้น → RGB บนพื้นดำ → YUV420 กลับมาที่ CPU

use crate::grade;
use crate::{Effect, EffectPass, Layer, Mix, RenderError, Result, Transition, yuv420_len};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use wgpu::util::DeviceExt;

/// การ์ดจอที่ใช้ แสดงในหน้าตรวจเครื่องและ log
#[derive(Debug, Clone)]
pub struct GpuInfo {
    pub name: String,
    pub backend: String,
    /// WARP หรือ renderer อื่นที่ทำงานด้วย CPU
    pub software: bool,
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    info: GpuInfo,
    layer_pipeline: wgpu::RenderPipeline,
    luma_pipeline: wgpu::RenderPipeline,
    chroma_pipeline: wgpu::RenderPipeline,
    layer_layout: wgpu::BindGroupLayout,
    convert_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// ภาพของชั้นแบบ RGBA สำหรับ Effect
    source_pipeline: wgpu::RenderPipeline,
    fx_layout: wgpu::BindGroupLayout,
    fx_pipelines: HashMap<Entry, wgpu::RenderPipeline>,
    place_pipeline: wgpu::RenderPipeline,
}

/// ขนาดของค่าหนึ่งชุดใน buffer ของ Effect ต้องเท่ากับการจัดเรียงที่การ์ดจอทุกรุ่นรับได้
const UNIFORM_SLOT: u64 = 256;
/// pass ของ Effect สูงสุดต่อเฟรม
const UNIFORM_SLOTS: u64 = 2048;
/// Color สูงสุดต่อเฟรม
const GRADES: usize = 256;

/// fragment shader ของ Effect แต่ละขั้น
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Entry {
    Blur,
    Sharpen,
    Bright,
    Glow,
    ShadowShape,
    Shadow,
    Wave,
    Noise,
    Grain,
    Vignette,
    Color,
    Pixelate,
    Posterize,
    Flip,
    Mirror,
    Grade,
    /// รวมสองภาพของ Transition
    Mix,
}

impl Entry {
    const ALL: [Self; 17] = [
        Self::Blur,
        Self::Sharpen,
        Self::Bright,
        Self::Glow,
        Self::ShadowShape,
        Self::Shadow,
        Self::Wave,
        Self::Noise,
        Self::Grain,
        Self::Vignette,
        Self::Color,
        Self::Pixelate,
        Self::Posterize,
        Self::Flip,
        Self::Mirror,
        Self::Grade,
        Self::Mix,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Blur => "fx_blur",
            Self::Sharpen => "fx_sharpen",
            Self::Bright => "fx_bright",
            Self::Glow => "fx_glow",
            Self::ShadowShape => "fx_shadow_shape",
            Self::Shadow => "fx_shadow",
            Self::Wave => "fx_wave",
            Self::Noise => "fx_noise",
            Self::Grain => "fx_grain",
            Self::Vignette => "fx_vignette",
            Self::Color => "fx_color",
            Self::Pixelate => "fx_pixelate",
            Self::Posterize => "fx_posterize",
            Self::Flip => "fx_flip",
            Self::Mirror => "fx_mirror",
            Self::Grade => "fx_grade",
            Self::Mix => "tr_mix",
        }
    }
}

/// หนึ่งขั้นของ Effect: อ่าน texture `tex0` ผสมกับ `tex1` ด้วย `amount` เขียนลง `out`
struct Pass {
    entry: Entry,
    tex0: usize,
    tex1: usize,
    out: usize,
    a: [f32; 4],
    amount: f32,
}

/// แปลง Effect เป็นขั้นบน texture 4 ใบ ภาพเข้าอยู่ที่ `input` คืนขั้นทั้งหมดและ texture ของผล
fn passes(fx: &EffectPass, input: usize) -> (Vec<Pass>, usize) {
    let mut free = (0..4).filter(|&i| i != input);
    let (out, t1, t2) = (
        free.next().unwrap_or(0),
        free.next().unwrap_or(0),
        free.next().unwrap_or(0),
    );
    let k = fx.intensity.clamp(0.0, 1.0);
    let step = |entry, tex0, tex1, out, a, amount| Pass {
        entry,
        tex0,
        tex1,
        out,
        a,
        amount,
    };
    let single = |entry, a| vec![step(entry, input, input, out, a, k)];
    // เบลอสองแนวจาก `from` ไป `to` ผ่าน `via` ขั้นที่สองผสมกับ `mix_with` ด้วย `amount`
    // texture ที่อ่านต้องไม่ใช่ texture ที่เขียนในขั้นเดียวกัน
    let blur = |from, via, to, sigma: [f32; 2], mix_with, amount| {
        vec![
            step(Entry::Blur, from, from, via, [1.0, 0.0, sigma[0], 0.0], 1.0),
            step(
                Entry::Blur,
                via,
                mix_with,
                to,
                [0.0, 1.0, sigma[1], 0.0],
                amount,
            ),
        ]
    };
    let flag = |b: bool| if b { 1.0 } else { 0.0 };
    let list = match fx.effect.clone() {
        Effect::Blur {
            radius,
            horizontal,
            vertical,
        } => {
            let sigma = radius.max(0.0) / 2.0;
            let pick = |on: bool| if on { sigma } else { 0.0 };
            blur(input, t1, out, [pick(horizontal), pick(vertical)], input, k)
        }
        Effect::Sharpen { amount, radius } => {
            let mut list = blur(input, t1, t2, [radius / 2.0; 2], t1, 1.0);
            list.push(step(
                Entry::Sharpen,
                t2,
                input,
                out,
                [amount, 0.0, 0.0, 0.0],
                k,
            ));
            list
        }
        Effect::Glow {
            strength,
            threshold,
            radius,
        } => {
            let mut list = vec![step(
                Entry::Bright,
                input,
                input,
                t1,
                [threshold, 0.0, 0.0, 0.0],
                1.0,
            )];
            list.extend(blur(t1, t2, t1, [radius / 2.0; 2], t2, 1.0));
            list.push(step(
                Entry::Glow,
                t1,
                input,
                out,
                [strength, 0.0, 0.0, 0.0],
                k,
            ));
            list
        }
        Effect::Shadow {
            opacity,
            dx,
            dy,
            softness,
        } => {
            let mut list = vec![step(
                Entry::ShadowShape,
                input,
                input,
                t1,
                [dx, dy, opacity, 0.0],
                1.0,
            )];
            list.extend(blur(t1, t2, t1, [softness / 2.0; 2], t2, 1.0));
            list.push(step(Entry::Shadow, t1, input, out, [0.0; 4], k));
            list
        }
        Effect::Wave {
            amplitude,
            wavelength,
            phase,
            vertical,
        } => single(
            Entry::Wave,
            [amplitude, wavelength.max(1.0), phase, flag(vertical)],
        ),
        Effect::Noise { amount, color } => single(Entry::Noise, [amount, flag(color), 0.0, 0.0]),
        Effect::Grain { amount, size } => single(Entry::Grain, [amount, size, 0.0, 0.0]),
        Effect::Vignette {
            amount,
            size,
            softness,
        } => single(Entry::Vignette, [amount, size, softness.max(0.01), 0.0]),
        Effect::BasicColor {
            brightness,
            contrast,
            saturation,
        } => single(Entry::Color, [brightness, contrast, saturation, 0.0]),
        // ความแรงของแต่ละชุดอยู่ในค่าของชุดนั้น
        Effect::Grade(_) => vec![step(Entry::Grade, input, input, out, [0.0; 4], 1.0)],
        Effect::Pixelate { size } => single(Entry::Pixelate, [size, 0.0, 0.0, 0.0]),
        Effect::Posterize { levels } => single(Entry::Posterize, [levels, 0.0, 0.0, 0.0]),
        Effect::Flip {
            horizontal,
            vertical,
        } => single(Entry::Flip, [flag(horizontal), flag(vertical), 0.0, 0.0]),
        Effect::Mirror { position, side } => {
            single(Entry::Mirror, [position, side as f32, 0.0, 0.0])
        }
    };
    (list, out)
}

const CANVAS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const ALIGN: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;

/// สร้างครั้งเดียวต่อโปรแกรม เพราะการเปิด device ใช้เวลาเป็นร้อยมิลลิวินาที
fn shared() -> Result<Arc<Gpu>> {
    static GPU: OnceLock<std::result::Result<Arc<Gpu>, String>> = OnceLock::new();
    GPU.get_or_init(|| {
        let gpu = Gpu::open().map(Arc::new);
        match &gpu {
            Ok(g) => tracing::info!(
                name = g.info.name,
                backend = g.info.backend,
                software = g.info.software,
                "graphics adapter"
            ),
            Err(e) => tracing::warn!("no graphics adapter: {e}"),
        }
        gpu.map_err(|e| e.to_string())
    })
    .clone()
    .map_err(RenderError::NoAdapter)
}

pub fn gpu_info() -> Result<GpuInfo> {
    shared().map(|g| g.info.clone())
}

impl Gpu {
    fn open() -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        // ทดสอบเส้นทางของเครื่องที่ไม่มีการ์ดจอได้ด้วย VE_GPU=warp
        let forced = std::env::var("VE_GPU").is_ok_and(|v| v.eq_ignore_ascii_case("warp"));
        let request = |fallback: bool| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: fallback,
                compatible_surface: None,
                apply_limit_buckets: false,
            }))
        };
        let adapter = if forced {
            request(true)
        } else {
            request(false).or_else(|_| request(true))
        }
        .map_err(|e| RenderError::NoAdapter(e.to_string()))?;
        let raw = adapter.get_info();
        let info = GpuInfo {
            name: raw.name.clone(),
            backend: format!("{:?}", raw.backend),
            software: raw.device_type == wgpu::DeviceType::Cpu,
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("compositor"),
            ..Default::default()
        }))
        .map_err(|e| RenderError::Device(e.to_string()))?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("compositor"),
            source: wgpu::ShaderSource::Wgsl(include_str!("compose.wgsl").into()),
        });
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layer_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("layer"),
            entries: &[
                texture(0),
                texture(1),
                texture(2),
                texture(5),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let convert_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("convert"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline = |label, layout: &wgpu::BindGroupLayout, vertex, fragment, format, blend| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let over = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        let layer_pipeline = pipeline(
            "layer",
            &layer_layout,
            "layer_vertex",
            "layer_fragment",
            CANVAS_FORMAT,
            Some(over),
        );
        let luma_pipeline = pipeline(
            "luma",
            &convert_layout,
            "full_vertex",
            "luma_fragment",
            wgpu::TextureFormat::R8Unorm,
            None,
        );
        let chroma_pipeline = pipeline(
            "chroma",
            &convert_layout,
            "full_vertex",
            "chroma_fragment",
            wgpu::TextureFormat::Rg8Unorm,
            None,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("layer"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let source_pipeline = pipeline(
            "source",
            &layer_layout,
            "full_vertex",
            "source_fragment",
            CANVAS_FORMAT,
            None,
        );

        let effects = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("effects"),
            source: wgpu::ShaderSource::Wgsl(include_str!("effects.wgsl").into()),
        });
        let fx_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("effect"),
            entries: &[
                texture(0),
                texture(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let fx_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("effect"),
            bind_group_layouts: &[Some(&fx_layout)],
            immediate_size: 0,
        });
        let fx_pipeline = |label: &str, vertex: &str, fragment: &str, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&fx_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &effects,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &effects,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: CANVAS_FORMAT,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let fx_pipelines = Entry::ALL
            .iter()
            .map(|&e| (e, fx_pipeline(e.name(), "fx_vertex", e.name(), None)))
            .collect();
        // ภาพของ Effect เป็น premultiplied แล้ว
        let premultiplied = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        let place_pipeline = fx_pipeline(
            "place",
            "place_vertex",
            "place_fragment",
            Some(premultiplied),
        );
        Ok(Self {
            device,
            queue,
            info,
            layer_pipeline,
            luma_pipeline,
            chroma_pipeline,
            layer_layout,
            convert_layout,
            sampler,
            source_pipeline,
            fx_layout,
            fx_pipelines,
            place_pipeline,
        })
    }

    fn texture(
        &self,
        label: &str,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        usage: wgpu::TextureUsages,
    ) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: extent(width, height),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }
}

fn extent(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

fn padded(bytes: u32) -> u32 {
    bytes.div_ceil(ALIGN) * ALIGN
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    out_size: [f32; 2],
    layer_size: [f32; 2],
    center: [f32; 2],
    scale: [f32; 2],
    crop_min: [f32; 2],
    crop_max: [f32; 2],
    rotation: f32,
    opacity: f32,
    /// 1 ถ้ามีความทึบรายพิกเซล
    has_alpha: f32,
    pad: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FxUniforms {
    size: [f32; 2],
    inner: [f32; 2],
    a: [f32; 4],
    b: [f32; 4],
    amount: f32,
    seed: f32,
    pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PlaceUniforms {
    out_size: [f32; 2],
    tex_size: [f32; 2],
    center: [f32; 2],
    scale: [f32; 2],
    rotation: f32,
    opacity: f32,
    pad: [f32; 2],
}

/// ค่าของ Transition สำหรับ shader: a, b และรัศมีเบลอ ณ ความคืบหน้านั้น
fn mix_values(t: &Transition) -> ([f32; 4], [f32; 4], f32) {
    let b = |kind: f32, side: u32| [kind, side as f32, 0.0, 0.0];
    match t.mix {
        Mix::Dissolve => ([0.0; 4], b(0.0, 0), 0.0),
        Mix::Dip { color: [r, g, bl] } => ([r, g, bl, 0.0], b(1.0, 0), 0.0),
        Mix::Wipe {
            direction,
            softness,
        } => ([softness, 0.0, 0.0, 0.0], b(2.0, direction), 0.0),
        Mix::Slide { direction } => ([0.0; 4], b(3.0, direction), 0.0),
        Mix::Zoom { amount } => ([amount, 0.0, 0.0, 0.0], b(4.0, 0), 0.0),
        Mix::Blur { radius } => {
            let peak = 1.0 - (2.0 * t.progress - 1.0).abs();
            ([0.0; 4], b(0.0, 0), radius * peak)
        }
    }
}

/// texture 4 ใบของขนาดหนึ่ง ใช้สลับกันระหว่างขั้นของ Effect
struct WorkSet {
    width: u32,
    height: u32,
    views: [wgpu::TextureView; 4],
}

struct LayerSlot {
    width: u32,
    height: u32,
    /// Y U V และความทึบ
    planes: [wgpu::Texture; 4],
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

/// texture ของภาพผลลัพธ์ขนาดหนึ่ง สร้างใหม่เมื่อขนาดเปลี่ยน
pub(crate) struct Frame {
    gpu: Arc<Gpu>,
    width: u32,
    height: u32,
    canvas: wgpu::TextureView,
    convert: wgpu::BindGroup,
    luma: wgpu::Texture,
    chroma: wgpu::Texture,
    readback: wgpu::Buffer,
    layers: Vec<LayerSlot>,
    work: Vec<WorkSet>,
    /// ภาพของสองฝั่งและผลของ Transition ขนาดเท่าภาพผลลัพธ์ สร้างเมื่อใช้ครั้งแรก
    pair: Option<[wgpu::TextureView; 4]>,
    /// ค่าของทุกขั้นของ Effect ในเฟรม เลือกด้วย dynamic offset
    uniforms: wgpu::Buffer,
    /// ค่าและตารางของ Color ทุกชุดในเฟรม
    grades: wgpu::Buffer,
    grade_values: Vec<f32>,
}

impl Frame {
    pub(crate) fn new(width: u32, height: u32) -> Result<Self> {
        let gpu = shared()?;
        let target = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let canvas = gpu
            .texture(
                "canvas",
                width,
                height,
                CANVAS_FORMAT,
                target | wgpu::TextureUsages::TEXTURE_BINDING,
            )
            .create_view(&Default::default());
        let copy = target | wgpu::TextureUsages::COPY_SRC;
        let luma = gpu.texture("luma", width, height, wgpu::TextureFormat::R8Unorm, copy);
        let chroma = gpu.texture(
            "chroma",
            width / 2,
            height / 2,
            wgpu::TextureFormat::Rg8Unorm,
            copy,
        );
        let convert = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("convert"),
            layout: &gpu.convert_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&canvas),
            }],
        });
        let size = u64::from(padded(width)) * u64::from(height)
            + u64::from(padded(width)) * u64::from(height / 2);
        let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let uniforms = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("effect values"),
            size: UNIFORM_SLOT * UNIFORM_SLOTS,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let grades = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("color values"),
            size: (GRADES * grade::STRIDE * size_of::<f32>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Self {
            gpu,
            width,
            height,
            canvas,
            convert,
            luma,
            chroma,
            readback,
            layers: Vec::new(),
            work: Vec::new(),
            pair: None,
            uniforms,
            grades,
            grade_values: Vec::new(),
        })
    }

    pub(crate) fn fits(&self, width: u32, height: u32) -> bool {
        (self.width, self.height) == (width, height)
    }

    fn slot(&mut self, index: usize, width: u32, height: u32) -> &LayerSlot {
        let fits = self
            .layers
            .get(index)
            .is_some_and(|s| (s.width, s.height) == (width, height));
        if !fits {
            let gpu = &self.gpu;
            let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
            let format = wgpu::TextureFormat::R8Unorm;
            let planes = [
                gpu.texture("y", width, height, format, usage),
                gpu.texture("u", width / 2, height / 2, format, usage),
                gpu.texture("v", width / 2, height / 2, format, usage),
                gpu.texture("a", width, height, format, usage),
            ];
            let uniforms = gpu
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("layer"),
                    contents: bytemuck::bytes_of(&<Uniforms as bytemuck::Zeroable>::zeroed()),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });
            let views = planes
                .each_ref()
                .map(|t| t.create_view(&Default::default()));
            let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("layer"),
                layout: &gpu.layer_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&views[0]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&views[1]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&views[2]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&gpu.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(&views[3]),
                    },
                ],
            });
            let slot = LayerSlot {
                width,
                height,
                planes,
                uniforms,
                bind,
            };
            if index < self.layers.len() {
                self.layers[index] = slot;
            } else {
                self.layers.push(slot);
            }
        }
        &self.layers[index]
    }

    /// texture ของ Effect ขนาดนี้ สร้างครั้งแรกที่ใช้ เก็บไว้ไม่เกิน 4 ขนาด
    fn work_set(&mut self, width: u32, height: u32) -> usize {
        if let Some(i) = self
            .work
            .iter()
            .position(|w| (w.width, w.height) == (width, height))
        {
            return i;
        }
        if self.work.len() >= 4 {
            self.work.remove(0);
        }
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let views = [0, 1, 2, 3].map(|_| {
            self.gpu
                .texture("effect", width, height, CANVAS_FORMAT, usage)
                .create_view(&Default::default())
        });
        self.work.push(WorkSet {
            width,
            height,
            views,
        });
        self.work.len() - 1
    }

    fn fx_bind(&self, tex0: &wgpu::TextureView, tex1: &wgpu::TextureView) -> wgpu::BindGroup {
        self.gpu
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("effect"),
                layout: &self.gpu.fx_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(tex0),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(tex1),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.gpu.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.uniforms,
                            offset: 0,
                            size: wgpu::BufferSize::new(UNIFORM_SLOT),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: self.grades.as_entire_binding(),
                    },
                ],
            })
    }

    fn pair(&mut self) -> &[wgpu::TextureView; 4] {
        let (gpu, w, h) = (&self.gpu, self.width, self.height);
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        self.pair.get_or_insert_with(|| {
            [0, 1, 2, 3].map(|_| {
                gpu.texture("transition", w, h, CANVAS_FORMAT, usage)
                    .create_view(&Default::default())
            })
        })
    }

    /// วาดชั้นเดียวพร้อม Effect ลง `target`
    fn draw(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        push: &mut impl FnMut(&[u8]) -> Result<u32>,
        layer: &Layer<'_>,
        index: usize,
        target: &wgpu::TextureView,
        load: wgpu::LoadOp<wgpu::Color>,
    ) -> Result<()> {
        let gpu = Arc::clone(&self.gpu);
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        let active: Vec<&EffectPass> = layer.active_effects().collect();
        if active.is_empty() {
            let mut pass = render_pass(encoder, target, load);
            pass.set_pipeline(&gpu.layer_pipeline);
            pass.set_bind_group(0, &self.layers[index].bind, &[]);
            pass.draw(0..6, 0..1);
            return Ok(());
        }
        let margin = layer.margin();
        let (ew, eh) = (layer.width + 2 * margin, layer.height + 2 * margin);
        let set = self.work_set(ew, eh);
        {
            let source = &self.work[set].views[0];
            let mut pass = render_pass(encoder, source, clear);
            pass.set_pipeline(&gpu.source_pipeline);
            pass.set_bind_group(0, &self.layers[index].bind, &[]);
            pass.draw(0..3, 0..1);
        }
        let mut current = 0;
        for (n, fx) in active.iter().enumerate() {
            let is_grade = |e: &EffectPass| matches!(e.effect, Effect::Grade(_));
            let mut b = [0.0; 4];
            if is_grade(fx) {
                if n > 0 && is_grade(active[n - 1]) {
                    // คิดรวมไปกับตัวแรกแล้ว
                    continue;
                }
                let start = self.grade_values.len();
                let run = active[n..].iter().take_while(|e| is_grade(e));
                let mut count = 0;
                for next in run {
                    if self.grade_values.len() >= GRADES * grade::STRIDE {
                        let reason = "too many color grades in one frame";
                        return Err(RenderError::Device(reason.into()));
                    }
                    if let Effect::Grade(grade) = &next.effect {
                        grade.write(next.intensity, &mut self.grade_values);
                        count += 1;
                    }
                }
                b = [start as f32, count as f32, 0.0, 0.0];
            }
            let (steps, result) = passes(fx, current);
            for step in steps {
                let offset = push(bytemuck::bytes_of(&FxUniforms {
                    size: [ew as f32, eh as f32],
                    inner: [layer.width as f32, layer.height as f32],
                    a: step.a,
                    b,
                    amount: step.amount,
                    // ต่างกันในแต่ละ Effect และแต่ละชั้น
                    seed: (layer
                        .seed
                        .wrapping_mul(31)
                        .wrapping_add(n as u32 * 101 + index as u32 * 7919)
                        % 16_777_216) as f32,
                    pad: [0.0; 2],
                }))?;
                let views = &self.work[set].views;
                let bind = self.fx_bind(&views[step.tex0], &views[step.tex1]);
                let mut pass = render_pass(encoder, &views[step.out], clear);
                pass.set_pipeline(&gpu.fx_pipelines[&step.entry]);
                pass.set_bind_group(0, &bind, &[offset]);
                pass.draw(0..3, 0..1);
            }
            current = result;
        }
        let p = &layer.placement;
        let offset = push(bytemuck::bytes_of(&PlaceUniforms {
            out_size: [self.width as f32, self.height as f32],
            tex_size: [ew as f32, eh as f32],
            center: [p.center_x, p.center_y],
            scale: [p.scale_x, p.scale_y],
            rotation: p.rotation.to_radians(),
            opacity: layer.opacity.clamp(0.0, 1.0),
            pad: [0.0; 2],
        }))?;
        let result = &self.work[set].views[current];
        let bind = self.fx_bind(result, result);
        let mut pass = render_pass(encoder, target, load);
        pass.set_pipeline(&gpu.place_pipeline);
        pass.set_bind_group(0, &bind, &[offset]);
        pass.draw(0..6, 0..1);
        Ok(())
    }

    /// รวมสองฝั่งใน `pair` ตาม Transition แล้วซ้อนลงภาพผลลัพธ์
    fn join(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        push: &mut impl FnMut(&[u8]) -> Result<u32>,
        transition: &Transition,
    ) -> Result<()> {
        let Some(views) = &self.pair else {
            return Ok(());
        };
        let size = [self.width as f32, self.height as f32];
        let (a, b, blur) = mix_values(transition);
        let progress = transition.progress.clamp(0.0, 1.0);
        let sigma = blur / 2.0;
        let mut steps = vec![(Entry::Mix, 0, 1, 2, a, b, progress)];
        let mut result = 2;
        if sigma >= 0.05 {
            steps.push((Entry::Blur, 2, 2, 3, [1.0, 0.0, sigma, 0.0], [0.0; 4], 1.0));
            steps.push((Entry::Blur, 3, 3, 0, [0.0, 1.0, sigma, 0.0], [0.0; 4], 1.0));
            result = 0;
        }
        for (entry, tex0, tex1, out, a, b, amount) in steps {
            let offset = push(bytemuck::bytes_of(&FxUniforms {
                size,
                inner: size,
                a,
                b,
                amount,
                seed: 0.0,
                pad: [0.0; 2],
            }))?;
            let bind = self.fx_bind(&views[tex0], &views[tex1]);
            let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
            let mut pass = render_pass(encoder, &views[out], clear);
            pass.set_pipeline(&self.gpu.fx_pipelines[&entry]);
            pass.set_bind_group(0, &bind, &[offset]);
            pass.draw(0..3, 0..1);
        }
        let offset = push(bytemuck::bytes_of(&PlaceUniforms {
            out_size: size,
            tex_size: size,
            center: [size[0] / 2.0, size[1] / 2.0],
            scale: [1.0; 2],
            rotation: 0.0,
            opacity: 1.0,
            pad: [0.0; 2],
        }))?;
        let bind = self.fx_bind(&views[result], &views[result]);
        let mut pass = render_pass(encoder, &self.canvas, wgpu::LoadOp::Load);
        pass.set_pipeline(&self.gpu.place_pipeline);
        pass.set_bind_group(0, &bind, &[offset]);
        pass.draw(0..6, 0..1);
        Ok(())
    }

    pub(crate) fn compose(
        &mut self,
        layers: &[&Layer<'_>],
        transitions: &[Transition],
        out: &mut Vec<u8>,
    ) -> Result<()> {
        let (width, height) = (self.width, self.height);
        let shared = Arc::clone(&self.gpu);
        for (index, layer) in layers.iter().enumerate() {
            let slot = self.slot(index, layer.width, layer.height);
            let (w, h) = (layer.width as usize, layer.height as usize);
            let (y, chroma) = layer.yuv.split_at(w * h);
            let (u, v) = chroma.split_at((w / 2) * (h / 2));
            let queue = &shared.queue;
            let mut planes = vec![
                (&slot.planes[0], y, w, h),
                (&slot.planes[1], u, w / 2, h / 2),
                (&slot.planes[2], v, w / 2, h / 2),
            ];
            if let Some(alpha) = layer.alpha {
                planes.push((&slot.planes[3], alpha, w, h));
            }
            for (texture, data, pw, ph) in planes {
                queue.write_texture(
                    texture.as_image_copy(),
                    data,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(pw as u32),
                        rows_per_image: None,
                    },
                    extent(pw as u32, ph as u32),
                );
            }
            let p = &layer.placement;
            let uniforms = Uniforms {
                out_size: [width as f32, height as f32],
                layer_size: [layer.width as f32, layer.height as f32],
                center: [p.center_x, p.center_y],
                scale: [p.scale_x, p.scale_y],
                crop_min: [p.crop[0], p.crop[1]],
                crop_max: [1.0 - p.crop[2], 1.0 - p.crop[3]],
                rotation: p.rotation.to_radians(),
                opacity: layer.opacity.clamp(0.0, 1.0),
                has_alpha: if layer.alpha.is_some() { 1.0 } else { 0.0 },
                // ขอบโปร่งใสรอบชั้นสำหรับ Effect
                pad: layer.margin() as f32,
            };
            queue.write_buffer(&slot.uniforms, 0, bytemuck::bytes_of(&uniforms));
        }

        let gpu = Arc::clone(&self.gpu);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        drop(render_pass(
            &mut encoder,
            &self.canvas,
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
        ));
        self.grade_values.clear();
        let mut values: Vec<u8> = Vec::new();
        let mut push = |bytes: &[u8]| -> Result<u32> {
            let offset = values.len() as u64;
            if offset >= UNIFORM_SLOT * UNIFORM_SLOTS {
                return Err(RenderError::Device(
                    "too many effect passes in one frame".into(),
                ));
            }
            values.extend_from_slice(bytes);
            values.resize((offset + UNIFORM_SLOT) as usize, 0);
            Ok(offset as u32)
        };
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        for (index, layer) in layers.iter().enumerate() {
            // ชั้นของ Transition วาดลงภาพแยกของแต่ละฝั่งก่อน
            let joined = transitions.iter().find(|t| t.has(index));
            let side = joined.map(|t| usize::from(t.to == Some(index)));
            if let Some(t) = joined {
                let views = self.pair();
                if t.last() == Some(index) && (t.from.is_none() || t.to.is_none()) {
                    // ฝั่งที่ไม่มีภาพโปร่งใสทั้งภาพ
                    let empty = usize::from(t.to.is_none());
                    drop(render_pass(&mut encoder, &views[empty], clear));
                }
            }
            let (target, load) = match (side, &self.pair) {
                (Some(side), Some(pair)) => (pair[side].clone(), clear),
                _ => (self.canvas.clone(), wgpu::LoadOp::Load),
            };
            self.draw(&mut encoder, &mut push, layer, index, &target, load)?;
            if let Some(t) = joined.filter(|t| t.last() == Some(index)) {
                self.join(&mut encoder, &mut push, t)?;
            }
        }
        if !values.is_empty() {
            gpu.queue.write_buffer(&self.uniforms, 0, &values);
        }
        if !self.grade_values.is_empty() {
            let bytes = bytemuck::cast_slice(&self.grade_values);
            gpu.queue.write_buffer(&self.grades, 0, bytes);
        }
        for (pipeline, texture) in [
            (&gpu.luma_pipeline, &self.luma),
            (&gpu.chroma_pipeline, &self.chroma),
        ] {
            let view = texture.create_view(&Default::default());
            let mut pass =
                render_pass(&mut encoder, &view, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.convert, &[]);
            pass.draw(0..3, 0..1);
        }
        let luma_rows = u64::from(padded(width)) * u64::from(height);
        for (texture, offset, row) in [
            (&self.luma, 0, padded(width)),
            (&self.chroma, luma_rows, padded(width)),
        ] {
            let size = texture.size();
            encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &self.readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset,
                        bytes_per_row: Some(row),
                        rows_per_image: None,
                    },
                },
                size,
            );
        }
        gpu.queue.submit([encoder.finish()]);

        let slice = self.readback.slice(..);
        let (done, mapped) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = done.send(r);
        });
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| RenderError::Device(e.to_string()))?;
        mapped
            .recv()
            .map_err(|e| RenderError::Device(e.to_string()))?
            .map_err(|e| RenderError::Device(e.to_string()))?;

        let start = out.len();
        out.resize(start + yuv420_len(width, height), 0);
        {
            let data = slice
                .get_mapped_range()
                .map_err(|e| RenderError::Device(e.to_string()))?;
            let frame = &mut out[start..];
            let (w, h, row) = (width as usize, height as usize, padded(width) as usize);
            for y in 0..h {
                frame[y * w..(y + 1) * w].copy_from_slice(&data[y * row..y * row + w]);
            }
            let (cw, ch) = (w / 2, h / 2);
            let (u_at, v_at) = (w * h, w * h + cw * ch);
            let chroma = &data[h * row..];
            for y in 0..ch {
                for x in 0..cw {
                    frame[u_at + y * cw + x] = chroma[y * row + 2 * x];
                    frame[v_at + y * cw + x] = chroma[y * row + 2 * x + 1];
                }
            }
        }
        self.readback.unmap();
        Ok(())
    }
}

fn render_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    view: &'a wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}
