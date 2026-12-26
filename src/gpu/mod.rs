//! Optional `wgpu` headless GPU compute acceleration tier (`--features gpu`).
//! Accelerates ultra-large Gaussian/backdrop blurs, 4K/8K color grading + 3D LUT tetrahedral
//! interpolation, vignette, and film grain via WGSL compute shaders on Metal / Vulkan / DX12.

#[cfg(feature = "gpu")]
mod imp {
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::sync::OnceLock;

    use crate::canvas::Canvas;
    use crate::filter::EdgeMode;
    use crate::grading::ColorGrade;

    static BACKEND_PREF: AtomicU8 = AtomicU8::new(0); // 0=Auto, 1=Cpu, 2=Gpu

    pub fn set_backend_mode(mode: super::BackendMode) {
        let v = match mode {
            super::BackendMode::Auto => 0,
            super::BackendMode::Cpu => 1,
            super::BackendMode::Gpu => 2,
        };
        BACKEND_PREF.store(v, Ordering::Relaxed);
    }

    pub fn backend_mode() -> super::BackendMode {
        match BACKEND_PREF.load(Ordering::Relaxed) {
            1 => super::BackendMode::Cpu,
            2 => super::BackendMode::Gpu,
            _ => super::BackendMode::Auto,
        }
    }

    struct GpuEngine {
        device: wgpu::Device,
        queue: wgpu::Queue,
        blur_pipeline: wgpu::ComputePipeline,
        blur_bgl: wgpu::BindGroupLayout,
        grade_pipeline: wgpu::ComputePipeline,
        grade_bgl: wgpu::BindGroupLayout,
        mesh_pipeline: wgpu::ComputePipeline,
        mesh_bgl: wgpu::BindGroupLayout,
        adapter_name: String,
    }

    static GPU_ENGINE: OnceLock<Option<GpuEngine>> = OnceLock::new();

    const BLUR_WGSL: &str = r#"
struct BlurParams {
    width: u32,
    height: u32,
    radius: i32,
    axis: u32,       // 0 = horizontal, 1 = vertical
    edge_clamp: u32, // 1 = clamp, 0 = zero
    step: i32,       // sampling stride (1 for exact box pass)
    _pad0: u32,
    _pad1: u32,
};

@group(0) @binding(0) var<uniform> params: BlurParams;
@group(0) @binding(1) var<storage, read> src_buf: array<u32>;
@group(0) @binding(2) var<storage, read_write> dst_buf: array<u32>;

fn unpack_rgba(p: u32) -> vec4<f32> {
    return vec4<f32>(
        f32(p & 255u),
        f32((p >> 8u) & 255u),
        f32((p >> 16u) & 255u),
        f32((p >> 24u) & 255u)
    );
}

fn pack_rgba(v: vec4<f32>) -> u32 {
    let c = clamp(v + vec4<f32>(0.5), vec4<f32>(0.0), vec4<f32>(255.0));
    return u32(c.x) | (u32(c.y) << 8u) | (u32(c.z) << 16u) | (u32(c.w) << 24u);
}

@compute @workgroup_size(16, 16, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    let w = i32(params.width);
    let h = i32(params.height);
    if (x >= w || y >= h) {
        return;
    }

    let r = params.radius;
    let st = max(params.step, 1);
    var acc = vec4<f32>(0.0);
    var wsum = 0.0;

    for (var i = -r; i <= r; i = i + 1) {
        let sx = select(x, x + i * st, params.axis == 0u);
        let sy = select(y + i * st, y, params.axis == 0u);
        let oob = sx < 0 || sx >= w || sy < 0 || sy >= h;
        wsum = wsum + 1.0;
        if (!oob) {
            let idx = u32(sy * w + sx);
            acc = acc + unpack_rgba(src_buf[idx]);
        } else if (params.edge_clamp == 1u) {
            let cx = clamp(sx, 0, w - 1);
            let cy = clamp(sy, 0, h - 1);
            let idx = u32(cy * w + cx);
            acc = acc + unpack_rgba(src_buf[idx]);
        }
    }

    let out_idx = u32(y * w + x);
    dst_buf[out_idx] = pack_rgba(acc / max(wsum, 1.0));
}
"#;

    const GRADE_WGSL: &str = r#"
struct GradeParams {
    width: u32,
    height: u32,
    lut_size: u32,
    flags: u32,       // bit0=lut, bit1=vignette, bit2=grain, bit3=levels, bit4=grain_mono
    exposure_mul: f32,
    brightness: f32,
    contrast_fac: f32,
    saturation: f32,
    vibrance: f32,
    temperature: f32,
    tint: f32,
    lut_intensity: f32,
    vig_strength: f32,
    vig_radius: f32,
    vig_softness: f32,
    grain_amount: f32,
    vig_r: f32,
    vig_g: f32,
    vig_b: f32,
    grain_size: f32,
    lv_in_black: f32,
    lv_gamma: f32,
    lv_in_white: f32,
    lv_out_black: f32,
    lv_out_white: f32,
    grain_seed: u32,
    _pad0: u32,
    _pad1: u32,
};

@group(0) @binding(0) var<uniform> gp: GradeParams;
@group(0) @binding(1) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(2) var<storage, read> lut_table: array<vec4<f32>>;

fn hash_u01(x: u32, y: u32, seed: u32) -> f32 {
    var h = x * 374761393u + y * 668265263u + seed * 1442695041u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return f32(h & 16777215u) / 16777215.0;
}

fn tri_noise(x: u32, y: u32, seed: u32) -> f32 {
    return hash_u01(x, y, seed) - hash_u01(x + 17u, y + 31u, seed + 7919u);
}

fn lut_at(r: u32, g: u32, b: u32, sz: u32) -> vec3<f32> {
    return lut_table[(b * sz + g) * sz + r].xyz;
}

fn sample_lut_tetra(rgb: vec3<f32>, sz: u32) -> vec3<f32> {
    let n = f32(sz - 1u);
    let rn = clamp(rgb.x, 0.0, 1.0) * n;
    let gn = clamp(rgb.y, 0.0, 1.0) * n;
    let bn = clamp(rgb.z, 0.0, 1.0) * n;
    let r0 = min(u32(floor(rn)), sz - 1u);
    let g0 = min(u32(floor(gn)), sz - 1u);
    let b0 = min(u32(floor(bn)), sz - 1u);
    let r1 = min(r0 + 1u, sz - 1u);
    let g1 = min(g0 + 1u, sz - 1u);
    let b1 = min(b0 + 1u, sz - 1u);
    let fr = rn - f32(r0);
    let fg = gn - f32(g0);
    let fb = bn - f32(b0);

    let c000 = lut_at(r0, g0, b0, sz);
    let c111 = lut_at(r1, g1, b1, sz);
    var c1: vec3<f32>;
    var c2: vec3<f32>;
    var w1: f32;
    var w2: f32;
    var w3: f32;

    if (fr >= fg) {
        if (fg >= fb) {
            c1 = lut_at(r1, g0, b0, sz); c2 = lut_at(r1, g1, b0, sz);
            w1 = fr - fg; w2 = fg - fb; w3 = fb;
        } else if (fr >= fb) {
            c1 = lut_at(r1, g0, b0, sz); c2 = lut_at(r1, g0, b1, sz);
            w1 = fr - fb; w2 = fb - fg; w3 = fg;
        } else {
            c1 = lut_at(r0, g0, b1, sz); c2 = lut_at(r1, g0, b1, sz);
            w1 = fb - fr; w2 = fr - fg; w3 = fg;
        }
    } else if (fb > fg) {
        c1 = lut_at(r0, g0, b1, sz); c2 = lut_at(r0, g1, b1, sz);
        w1 = fb - fg; w2 = fg - fr; w3 = fr;
    } else if (fb > fr) {
        c1 = lut_at(r0, g1, b0, sz); c2 = lut_at(r0, g1, b1, sz);
        w1 = fg - fb; w2 = fb - fr; w3 = fr;
    } else {
        c1 = lut_at(r0, g1, b0, sz); c2 = lut_at(r1, g1, b0, sz);
        w1 = fg - fr; w2 = fr - fb; w3 = fb;
    }
    let w0 = 1.0 - w1 - w2 - w3;
    return clamp(w0 * c000 + w1 * c1 + w2 * c2 + w3 * c111, vec3<f32>(0.0), vec3<f32>(1.0));
}

@compute @workgroup_size(16, 16, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = gid.x;
    let y = gid.y;
    if (x >= gp.width || y >= gp.height) {
        return;
    }
    let idx = y * gp.width + x;
    let p = pixels[idx];
    let a8 = (p >> 24u) & 255u;
    if (a8 == 0u) {
        return;
    }
    let af = f32(a8) / 255.0;
    let inv_a = 1.0 / af;
    var r = (f32(p & 255u) / 255.0) * inv_a;
    var g = (f32((p >> 8u) & 255u) / 255.0) * inv_a;
    var b = (f32((p >> 16u) & 255u) / 255.0) * inv_a;

    r = (r * gp.exposure_mul + gp.brightness - 0.5) * gp.contrast_fac + 0.5;
    g = (g * gp.exposure_mul + gp.brightness - 0.5) * gp.contrast_fac + 0.5;
    b = (b * gp.exposure_mul + gp.brightness - 0.5) * gp.contrast_fac + 0.5;

    if ((gp.flags & 8u) != 0u) {
        let span = max(gp.lv_in_white - gp.lv_in_black, 0.0001);
        let ig = 1.0 / clamp(gp.lv_gamma, 0.1, 10.0);
        let os = gp.lv_out_white - gp.lv_out_black;
        r = gp.lv_out_black + pow(clamp((r - gp.lv_in_black) / span, 0.0, 1.0), ig) * os;
        g = gp.lv_out_black + pow(clamp((g - gp.lv_in_black) / span, 0.0, 1.0), ig) * os;
        b = gp.lv_out_black + pow(clamp((b - gp.lv_in_black) / span, 0.0, 1.0), ig) * os;
    }

    r = r + gp.temperature * 0.14 + gp.tint * 0.05;
    g = g - gp.tint * 0.08;
    b = b - gp.temperature * 0.14 + gp.tint * 0.05;

    let l0 = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    r = l0 + (r - l0) * gp.saturation;
    g = l0 + (g - l0) * gp.saturation;
    b = l0 + (b - l0) * gp.saturation;

    if (abs(gp.vibrance) > 0.0001) {
        let cur_sat = max(r, max(g, b)) - min(r, min(g, b));
        let boost = 1.0 + gp.vibrance * (1.0 - cur_sat);
        let l1 = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        r = l1 + (r - l1) * boost;
        g = l1 + (g - l1) * boost;
        b = l1 + (b - l1) * boost;
    }

    var rgb = clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0));

    if ((gp.flags & 1u) != 0u && gp.lut_size >= 2u) {
        let graded = sample_lut_tetra(rgb, gp.lut_size);
        rgb = mix(rgb, graded, clamp(gp.lut_intensity, 0.0, 1.0));
    }

    if ((gp.flags & 2u) != 0u) {
        let nx = ((f32(x) + 0.5) / f32(gp.width)) * 2.0 - 1.0;
        let ny = ((f32(y) + 0.5) / f32(gp.height)) * 2.0 - 1.0;
        let dist = sqrt(nx * nx + ny * ny);
        let t = clamp((dist - gp.vig_radius) / max(gp.vig_softness, 0.05), 0.0, 1.0);
        let sm = t * t * (3.0 - 2.0 * t);
        let m = clamp(sm * gp.vig_strength, 0.0, 1.0);
        rgb = mix(rgb, vec3<f32>(gp.vig_r, gp.vig_g, gp.vig_b), m);
    }

    if ((gp.flags & 4u) != 0u && gp.grain_amount > 0.0001) {
        let sc = max(gp.grain_size, 0.5);
        let gx = u32(floor(f32(x) / sc));
        let gy = u32(floor(f32(y) / sc));
        let l = 0.2126 * rgb.x + 0.7152 * rgb.y + 0.0722 * rgb.z;
        let wt = min(0.35 + 2.6 * l * (1.0 - l), 1.0) * gp.grain_amount;
        if ((gp.flags & 16u) != 0u) {
            let n = tri_noise(gx, gy, gp.grain_seed) * wt;
            rgb = rgb + vec3<f32>(n);
        } else {
            rgb.x = rgb.x + tri_noise(gx, gy, gp.grain_seed) * wt;
            rgb.y = rgb.y + tri_noise(gx, gy, gp.grain_seed + 1013u) * wt;
            rgb.z = rgb.z + tri_noise(gx, gy, gp.grain_seed + 2027u) * wt;
        }
    }

    let c = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * af * 255.0 + vec3<f32>(0.5);
    let r8 = u32(clamp(c.x, 0.0, 255.0));
    let g8 = u32(clamp(c.y, 0.0, 255.0));
    let b8 = u32(clamp(c.z, 0.0, 255.0));
    pixels[idx] = r8 | (g8 << 8u) | (b8 << 16u) | (a8 << 24u);
}
"#;

    const MESH_WGSL: &str = r#"
struct MeshParams {
    width: u32,
    height: u32,
    point_count: u32,
    _pad: u32,
    base_rgba: vec4<f32>,
};

struct MeshPt {
    pos_rad: vec4<f32>, // x, y, radius, _
    rgba: vec4<f32>,    // r, g, b, a
};

@group(0) @binding(0) var<uniform> mp: MeshParams;
@group(0) @binding(1) var<storage, read> pts: array<MeshPt>;
@group(0) @binding(2) var<storage, read_write> out_px: array<u32>;

@compute @workgroup_size(16, 16, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = gid.x;
    let y = gid.y;
    if (x >= mp.width || y >= mp.height) {
        return;
    }
    let nx = (f32(x) + 0.5) / f32(mp.width);
    let ny = (f32(y) + 0.5) / f32(mp.height);
    let ba = mp.base_rgba.w;
    var acc = vec4<f32>(mp.base_rgba.xyz * ba, ba);

    for (var i = 0u; i < mp.point_count; i = i + 1u) {
        let pt = pts[i];
        let dx = nx - pt.pos_rad.x;
        let dy = ny - pt.pos_rad.y;
        let rad = max(pt.pos_rad.z, 0.05);
        let d2 = (dx * dx + dy * dy) / (rad * rad);
        if (d2 < 6.0) {
            let w = exp(-d2 * 1.65) * pt.rgba.w;
            let inv = 1.0 - w;
            acc.x = pt.rgba.x * w + acc.x * inv;
            acc.y = pt.rgba.y * w + acc.y * inv;
            acc.z = pt.rgba.z * w + acc.z * inv;
            acc.w = min(w + acc.w * inv, 1.0);
        }
    }

    let ign = fract(52.982918 * fract(0.06711056 * f32(x) + 0.00583715 * f32(y)));
    let d = (ign - 0.5) * 0.9;
    let a8 = u32(clamp(acc.w * 255.0 + 0.5, 0.0, 255.0));
    let r8 = min(u32(clamp(acc.x * 255.0 + d + 0.5, 0.0, 255.0)), a8);
    let g8 = min(u32(clamp(acc.y * 255.0 + d + 0.5, 0.0, 255.0)), a8);
    let b8 = min(u32(clamp(acc.z * 255.0 + d + 0.5, 0.0, 255.0)), a8);
    out_px[y * mp.width + x] = r8 | (g8 << 8u) | (b8 << 16u) | (a8 << 24u);
}
"#;

    fn get_engine() -> Option<&'static GpuEngine> {
        GPU_ENGINE
            .get_or_init(|| pollster::block_on(init_gpu_engine()))
            .as_ref()
    }

    async fn init_gpu_engine() -> Option<GpuEngine> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await?;
        let adapter_name = adapter.get_info().name;
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("vernis-gpu"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
                    memory_hints: wgpu::MemoryHints::Performance,
                },
                None,
            )
            .await
            .ok()?;

        let blur_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vernis-blur"),
            source: wgpu::ShaderSource::Wgsl(BLUR_WGSL.into()),
        });
        let blur_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blur-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let blur_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blur-pl"),
            bind_group_layouts: &[&blur_bgl],
            push_constant_ranges: &[],
        });
        let blur_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("blur-cp"),
            layout: Some(&blur_pl),
            module: &blur_shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let grade_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vernis-grade"),
            source: wgpu::ShaderSource::Wgsl(GRADE_WGSL.into()),
        });
        let grade_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("grade-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let grade_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("grade-pl"),
            bind_group_layouts: &[&grade_bgl],
            push_constant_ranges: &[],
        });
        let grade_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("grade-cp"),
            layout: Some(&grade_pl),
            module: &grade_shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let mesh_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vernis-mesh"),
            source: wgpu::ShaderSource::Wgsl(MESH_WGSL.into()),
        });
        let mesh_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let mesh_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh-pl"),
            bind_group_layouts: &[&mesh_bgl],
            push_constant_ranges: &[],
        });
        let mesh_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("mesh-cp"),
            layout: Some(&mesh_pl),
            module: &mesh_shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

        Some(GpuEngine {
            device,
            queue,
            blur_pipeline,
            blur_bgl,
            grade_pipeline,
            grade_bgl,
            mesh_pipeline,
            mesh_bgl,
            adapter_name,
        })
    }

    pub fn adapter_info() -> Option<String> {
        get_engine().map(|e| e.adapter_name.clone())
    }

    /// Runs 3-pass separable GPU Gaussian blur (with automatic strided kernel for giant radii > 32px)
    /// when canvas size / blur radius benefits from GPU parallelism. Returns `true` if handled on GPU.
    pub fn try_gaussian_blur(canvas: &mut Canvas, sigma: f32, edge: EdgeMode) -> bool {
        let mode = backend_mode();
        if mode == super::BackendMode::Cpu {
            return false;
        }
        let pixels = (canvas.width as usize) * (canvas.height as usize);
        if mode == super::BackendMode::Auto && pixels < 600_000 && sigma < 24.0 {
            return false;
        }
        let Some(eng) = get_engine() else {
            return false;
        };

        let byte_len = canvas.data.len() as u64;
        if byte_len == 0 {
            return true;
        }

        let buf_a = eng.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("blur-a"),
            size: byte_len,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let buf_b = eng.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("blur-b"),
            size: byte_len,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        eng.queue.write_buffer(&buf_a, 0, &canvas.data);

        // Compute Kovesi 3-pass box radius; for giant radii (> 28), fold into stepped taps so
        // every thread stays O(<= 32) taps even for 150px 8K blurs!
        let ideal_r = ((sigma * sigma * 4.0 + 0.333).sqrt() * 0.5).round().max(1.0) as i32;
        let step = ((ideal_r as f32) / 20.0).ceil().max(1.0) as i32;
        let r = (ideal_r / step).max(1);
        let edge_flag = if edge == EdgeMode::Clamp { 1u32 } else { 0u32 };

        let uniform_h = make_blur_uniform(canvas.width, canvas.height, r, 0, edge_flag, step);
        let uniform_v = make_blur_uniform(canvas.width, canvas.height, r, 1, edge_flag, step);
        let ubuf_h = eng.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uh"),
            size: uniform_h.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ubuf_v = eng.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uv"),
            size: uniform_v.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        eng.queue.write_buffer(&ubuf_h, 0, &uniform_h);
        eng.queue.write_buffer(&ubuf_v, 0, &uniform_v);

        let bg_h = eng.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bg-h"),
            layout: &eng.blur_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: ubuf_h.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: buf_a.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: buf_b.as_entire_binding() },
            ],
        });
        let bg_v = eng.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bg-v"),
            layout: &eng.blur_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: ubuf_v.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: buf_b.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: buf_a.as_entire_binding() },
            ],
        });

        let readback = eng.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("blur-rb"),
            size: byte_len,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let wg_x = canvas.width.div_ceil(16);
        let wg_y = canvas.height.div_ceil(16);
        let mut enc = eng.device.create_command_encoder(&Default::default());
        for _ in 0..3 {
            {
                let mut cp = enc.begin_compute_pass(&Default::default());
                cp.set_pipeline(&eng.blur_pipeline);
                cp.set_bind_group(0, &bg_h, &[]);
                cp.dispatch_workgroups(wg_x, wg_y, 1);
            }
            {
                let mut cp = enc.begin_compute_pass(&Default::default());
                cp.set_pipeline(&eng.blur_pipeline);
                cp.set_bind_group(0, &bg_v, &[]);
                cp.dispatch_workgroups(wg_x, wg_y, 1);
            }
        }
        enc.copy_buffer_to_buffer(&buf_a, 0, &readback, 0, byte_len);
        eng.queue.submit(Some(enc.finish()));

        read_buffer_blocking(&eng.device, &readback, &mut canvas.data)
    }

    /// Runs full-canvas GPU color grading + 3D LUT tetrahedral interpolation + vignette + film grain.
    pub fn try_color_grade(canvas: &mut Canvas, grade: &ColorGrade) -> bool {
        let mode = backend_mode();
        if mode == super::BackendMode::Cpu
            || grade.is_noop()
            || grade.duotone.is_some()
            || grade.hue_rotate_deg.abs() > 1e-3
        {
            return false;
        }
        let pixels = (canvas.width as usize) * (canvas.height as usize);
        if mode == super::BackendMode::Auto && pixels < 1_200_000 {
            return false;
        }
        let Some(eng) = get_engine() else {
            return false;
        };

        let byte_len = canvas.data.len() as u64;
        if byte_len == 0 {
            return true;
        }

        let px_buf = eng.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grade-px"),
            size: byte_len,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        eng.queue.write_buffer(&px_buf, 0, &canvas.data);

        // Pack 3D LUT entries as vec4<f32> (16 bytes each)
        let mut lut_bytes = Vec::new();
        let mut lut_size = 0u32;
        let mut lut_intensity = 0.0f32;
        let mut flags = 0u32;
        if let Some((lut, intensity)) = &grade.lut {
            flags |= 1;
            lut_size = lut.size as u32;
            lut_intensity = *intensity;
            lut_bytes.reserve(lut.table.len() * 16);
            for &[r, g, b] in &lut.table {
                lut_bytes.extend_from_slice(&r.to_le_bytes());
                lut_bytes.extend_from_slice(&g.to_le_bytes());
                lut_bytes.extend_from_slice(&b.to_le_bytes());
                lut_bytes.extend_from_slice(&0.0f32.to_le_bytes());
            }
        } else {
            lut_bytes.resize(16, 0);
        }

        let lut_buf = eng.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grade-lut"),
            size: lut_bytes.len() as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        eng.queue.write_buffer(&lut_buf, 0, &lut_bytes);

        let (vs, vr, vsoft, vcol) = if let Some(v) = &grade.vignette {
            flags |= 2;
            (v.strength, v.radius, v.softness, v.color)
        } else {
            (0.0, 0.5, 0.5, crate::color::Color::BLACK)
        };
        let (ga, gs, gseed) = if let Some(g) = &grade.grain {
            flags |= 4;
            if g.monochrome {
                flags |= 16;
            }
            (g.amount, g.size, g.seed)
        } else {
            (0.0, 1.0, 42)
        };
        let lv = if let Some(l) = &grade.levels {
            flags |= 8;
            *l
        } else {
            crate::grading::LevelsSpec::default()
        };

        let exposure_mul = 2.0f32.powf(grade.exposure);
        let contrast_fac = if grade.contrast >= 0.0 {
            1.0 + grade.contrast * 1.5
        } else {
            (1.0 + grade.contrast).max(0.0)
        };

        let mut u = Vec::with_capacity(112);
        let push_u32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
        let push_f32 = |v: &mut Vec<u8>, x: f32| v.extend_from_slice(&x.to_le_bytes());
        push_u32(&mut u, canvas.width);
        push_u32(&mut u, canvas.height);
        push_u32(&mut u, lut_size);
        push_u32(&mut u, flags);
        push_f32(&mut u, exposure_mul);
        push_f32(&mut u, grade.brightness);
        push_f32(&mut u, contrast_fac);
        push_f32(&mut u, grade.saturation.unwrap_or(1.0));
        push_f32(&mut u, grade.vibrance);
        push_f32(&mut u, grade.temperature);
        push_f32(&mut u, grade.tint);
        push_f32(&mut u, lut_intensity);
        push_f32(&mut u, vs);
        push_f32(&mut u, vr);
        push_f32(&mut u, vsoft);
        push_f32(&mut u, ga);
        push_f32(&mut u, vcol.r);
        push_f32(&mut u, vcol.g);
        push_f32(&mut u, vcol.b);
        push_f32(&mut u, gs);
        push_f32(&mut u, lv.in_black);
        push_f32(&mut u, lv.gamma);
        push_f32(&mut u, lv.in_white);
        push_f32(&mut u, lv.out_black);
        push_f32(&mut u, lv.out_white);
        push_u32(&mut u, gseed);
        push_u32(&mut u, 0);
        push_u32(&mut u, 0);

        let ubuf = eng.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grade-u"),
            size: u.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        eng.queue.write_buffer(&ubuf, 0, &u);

        let bg = eng.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("grade-bg"),
            layout: &eng.grade_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: px_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: lut_buf.as_entire_binding() },
            ],
        });

        let readback = eng.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grade-rb"),
            size: byte_len,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut enc = eng.device.create_command_encoder(&Default::default());
        {
            let mut cp = enc.begin_compute_pass(&Default::default());
            cp.set_pipeline(&eng.grade_pipeline);
            cp.set_bind_group(0, &bg, &[]);
            cp.dispatch_workgroups(canvas.width.div_ceil(16), canvas.height.div_ceil(16), 1);
        }
        enc.copy_buffer_to_buffer(&px_buf, 0, &readback, 0, byte_len);
        eng.queue.submit(Some(enc.finish()));

        read_buffer_blocking(&eng.device, &readback, &mut canvas.data)
    }

    /// Renders a multi-point Aurora MeshGradient full-canvas background on GPU (blazing fast at 4K/8K!).
    pub fn try_render_mesh_bg(
        canvas: &mut Canvas,
        base: crate::color::Color,
        points: &[crate::paint::MeshPoint],
    ) -> bool {
        let mode = backend_mode();
        if mode == super::BackendMode::Cpu {
            return false;
        }
        let pixels = (canvas.width as usize) * (canvas.height as usize);
        if mode == super::BackendMode::Auto && pixels < 1_500_000 {
            return false;
        }
        let Some(eng) = get_engine() else {
            return false;
        };
        let byte_len = canvas.data.len() as u64;
        if byte_len == 0 {
            return true;
        }

        let mut u = Vec::with_capacity(32);
        u.extend_from_slice(&canvas.width.to_le_bytes());
        u.extend_from_slice(&canvas.height.to_le_bytes());
        u.extend_from_slice(&(points.len() as u32).to_le_bytes());
        u.extend_from_slice(&0u32.to_le_bytes());
        u.extend_from_slice(&base.r.to_le_bytes());
        u.extend_from_slice(&base.g.to_le_bytes());
        u.extend_from_slice(&base.b.to_le_bytes());
        u.extend_from_slice(&base.a.to_le_bytes());

        let mut pt_bytes = Vec::with_capacity(points.len().max(1) * 32);
        if points.is_empty() {
            pt_bytes.resize(32, 0);
        } else {
            for p in points {
                pt_bytes.extend_from_slice(&p.x.to_le_bytes());
                pt_bytes.extend_from_slice(&p.y.to_le_bytes());
                pt_bytes.extend_from_slice(&p.radius.to_le_bytes());
                pt_bytes.extend_from_slice(&0.0f32.to_le_bytes());
                pt_bytes.extend_from_slice(&p.color.r.to_le_bytes());
                pt_bytes.extend_from_slice(&p.color.g.to_le_bytes());
                pt_bytes.extend_from_slice(&p.color.b.to_le_bytes());
                pt_bytes.extend_from_slice(&p.color.a.to_le_bytes());
            }
        }

        let ubuf = eng.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh-u"),
            size: u.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pbuf = eng.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh-pts"),
            size: pt_bytes.len() as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let out_buf = eng.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh-out"),
            size: byte_len,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback = eng.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh-rb"),
            size: byte_len,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        eng.queue.write_buffer(&ubuf, 0, &u);
        eng.queue.write_buffer(&pbuf, 0, &pt_bytes);

        let bg = eng.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mesh-bg"),
            layout: &eng.mesh_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: pbuf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: out_buf.as_entire_binding() },
            ],
        });

        let mut enc = eng.device.create_command_encoder(&Default::default());
        {
            let mut cp = enc.begin_compute_pass(&Default::default());
            cp.set_pipeline(&eng.mesh_pipeline);
            cp.set_bind_group(0, &bg, &[]);
            cp.dispatch_workgroups(canvas.width.div_ceil(16), canvas.height.div_ceil(16), 1);
        }
        enc.copy_buffer_to_buffer(&out_buf, 0, &readback, 0, byte_len);
        eng.queue.submit(Some(enc.finish()));

        read_buffer_blocking(&eng.device, &readback, &mut canvas.data)
    }

    fn make_blur_uniform(w: u32, h: u32, r: i32, axis: u32, edge: u32, step: i32) -> [u8; 32] {
        let mut out = [0u8; 32];
        out[0..4].copy_from_slice(&w.to_le_bytes());
        out[4..8].copy_from_slice(&h.to_le_bytes());
        out[8..12].copy_from_slice(&r.to_le_bytes());
        out[12..16].copy_from_slice(&axis.to_le_bytes());
        out[16..20].copy_from_slice(&edge.to_le_bytes());
        out[20..24].copy_from_slice(&step.to_le_bytes());
        out
    }

    fn read_buffer_blocking(device: &wgpu::Device, readback: &wgpu::Buffer, dst: &mut [u8]) -> bool {
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        device.poll(wgpu::Maintain::Wait);
        if rx.recv().ok().and_then(Result::ok).is_some() {
            let mapped = slice.get_mapped_range();
            dst.copy_from_slice(&mapped);
            drop(mapped);
            readback.unmap();
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackendMode {
    #[default]
    Auto,
    Cpu,
    Gpu,
}

#[cfg(feature = "gpu")]
pub use imp::{
    adapter_info, backend_mode, set_backend_mode, try_color_grade, try_gaussian_blur,
    try_render_mesh_bg,
};

#[cfg(not(feature = "gpu"))]
pub fn set_backend_mode(_mode: BackendMode) {}

#[cfg(not(feature = "gpu"))]
pub fn backend_mode() -> BackendMode {
    BackendMode::Cpu
}

#[cfg(not(feature = "gpu"))]
pub fn adapter_info() -> Option<String> {
    None
}

#[cfg(not(feature = "gpu"))]
pub fn try_gaussian_blur(
    _canvas: &mut crate::canvas::Canvas,
    _sigma: f32,
    _edge: crate::filter::EdgeMode,
) -> bool {
    false
}

#[cfg(not(feature = "gpu"))]
pub fn try_color_grade(
    _canvas: &mut crate::canvas::Canvas,
    _grade: &crate::grading::ColorGrade,
) -> bool {
    false
}

#[cfg(not(feature = "gpu"))]
pub fn try_render_mesh_bg(
    _canvas: &mut crate::canvas::Canvas,
    _base: crate::color::Color,
    _points: &[crate::paint::MeshPoint],
) -> bool {
    false
}

#[cfg(all(test, feature = "gpu"))]
mod tests {
    use super::*;
    use crate::canvas::Canvas;
    use crate::color::Color;
    use crate::filter::EdgeMode;
    use crate::grading::{apply_color_grade, ColorGrade, Lut3D, VignetteSpec};
    use std::sync::Arc;

    #[test]
    fn test_gpu_vs_cpu_grade_and_blur_parity() {
        let mut cpu = Canvas::filled(256, 256, Color::from_rgb8(110, 145, 195));
        let mut gpu = cpu.clone();
        let lut = Arc::new(Lut3D::from_preset("kodak-portra").unwrap());
        let grade = ColorGrade {
            contrast: 0.15,
            saturation: Some(1.15),
            vignette: Some(VignetteSpec::default()),
            lut: Some((lut, 0.75)),
            ..Default::default()
        };

        set_backend_mode(BackendMode::Cpu);
        apply_color_grade(&mut cpu, &grade);

        set_backend_mode(BackendMode::Gpu);
        assert!(try_color_grade(&mut gpu, &grade));
        set_backend_mode(BackendMode::Auto);

        let max_diff = cpu
            .data
            .iter()
            .zip(gpu.data.iter())
            .map(|(&a, &b)| (a as i32 - b as i32).abs())
            .max()
            .unwrap_or(0);
        assert!(max_diff <= 2, "GPU vs CPU grade max channel diff = {max_diff}");

        let mut blur_c = Canvas::filled(256, 256, Color::BLACK);
        for y in 96..160 {
            for x in 96..160 {
                blur_c.set_pixel(x, y, Color::WHITE.to_premul_rgba8());
            }
        }
        set_backend_mode(BackendMode::Gpu);
        assert!(try_gaussian_blur(&mut blur_c, 24.0, EdgeMode::Clamp));
        set_backend_mode(BackendMode::Auto);
        assert!(blur_c.get_pixel(88, 128).r > 10);
    }
}
