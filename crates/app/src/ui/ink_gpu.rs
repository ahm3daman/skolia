//! Ink painted by its own small pipeline, inside egui's render pass (ADR-0011): egui cannot
//! multiply a marker over the page, and would darken a see-through stroke wherever it overlaps
//! itself. Each stroke gets its own depth, so every pixel of it is blended only once.

use std::sync::{Arc, OnceLock};

use eframe::egui::{self, Rect};
use eframe::egui_wgpu::{
    Callback, CallbackResources, CallbackTrait, RenderState, ScreenDescriptor,
};
use eframe::wgpu;
use eframe::wgpu::util::{BufferInitDescriptor, DeviceExt};

use crate::ink_state::Mesh;

/// What the window must be created with for these pipelines.
pub const DEPTH_BITS: u8 = 32;
/// Samples a pixel, which is what smooths the edges of a stroke.
pub const SAMPLES: u16 = 4;
/// Each stroke lies this much nearer than the one before.
const DEPTH_STEP: f32 = 1e-6;
/// Floats for each stroke: the transform's two rows, the colour and the depth.
const STROKE_FLOATS: usize = 3 + 3 + 4 + 1;

const SHADER: &str = "
struct Out { @builtin(position) position: vec4f, @location(0) color: vec4f }

@vertex fn vs(
    @location(0) point: vec2f,
    @location(1) x: vec3f,
    @location(2) y: vec3f,
    @location(3) color: vec4f,
    @location(4) depth: f32,
) -> Out {
    let p = vec3f(point, 1.0);
    return Out(vec4f(dot(x, p), dot(y, p), depth, 1.0), color);
}

@fragment fn fs(o: Out) -> @location(0) vec4f {
    return o.color;
}
";

/// How a stroke's colour meets the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Blend {
    /// Laid over it.
    Normal,
    /// Multiplied into it, so black text stays black.
    Multiply,
    /// What a multiplied marker becomes on a dark page, whose text is this grey level.
    Dark(f32),
}

/// One stroke to paint: its colour is premultiplied by its opacity.
pub struct Draw {
    pub mesh: Arc<Mesh>,
    pub color: [f32; 4],
    pub blend: Blend,
}

/// The pipelines, in `Blend`'s order.
struct InkGpu([wgpu::RenderPipeline; 3]);

/// Builds the pipelines; once, when the window is created.
pub fn install(render_state: &RenderState) {
    let device = &render_state.device;
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("ink"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor::default());
    let pipeline = |color: wgpu::BlendComponent| {
        let point = wgpu::vertex_attr_array![0 => Float32x2];
        let stroke = wgpu::vertex_attr_array![
            1 => Float32x3, 2 => Float32x3, 3 => Float32x4, 4 => Float32
        ];
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ink"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs",
                compilation_options: Default::default(),
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: 8,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &point,
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: 4 * STROKE_FLOATS as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &stroke,
                    },
                ],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: u32::from(SAMPLES),
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: render_state.target_format,
                    blend: Some(wgpu::BlendState {
                        color,
                        // The window's own alpha is left as it is.
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        })
    };
    let over = |src_factor, dst_factor| wgpu::BlendComponent {
        src_factor,
        dst_factor,
        operation: wgpu::BlendOperation::Add,
    };
    use wgpu::BlendFactor::{Constant, Dst, One, OneMinusSrc, OneMinusSrcAlpha};
    let pipelines = InkGpu([
        pipeline(over(One, OneMinusSrcAlpha)),
        pipeline(over(Dst, OneMinusSrcAlpha)),
        pipeline(over(Constant, OneMinusSrc)),
    ]);
    let mut renderer = render_state.renderer.write();
    renderer.callback_resources.insert(pipelines);
}

/// Paints `draws` in order. `transform` takes page points to the window's clip space, and
/// `screen` is the whole window.
pub fn paint(painter: &egui::Painter, screen: Rect, transform: [[f32; 3]; 2], draws: Vec<Draw>) {
    if !draws.is_empty() {
        painter.add(Callback::new_paint_callback(
            screen,
            Strokes {
                transform,
                draws,
                instances: OnceLock::new(),
            },
        ));
    }
}

struct Strokes {
    transform: [[f32; 3]; 2],
    draws: Vec<Draw>,
    instances: OnceLock<wgpu::Buffer>,
}

fn bytes(floats: impl Iterator<Item = f32>) -> Vec<u8> {
    floats.flat_map(f32::to_le_bytes).collect()
}

fn vertex_buffer(device: &wgpu::Device, contents: &[u8]) -> wgpu::Buffer {
    device.create_buffer_init(&BufferInitDescriptor {
        label: Some("ink"),
        contents,
        usage: wgpu::BufferUsages::VERTEX,
    })
}

impl CallbackTrait for Strokes {
    fn prepare(
        &self,
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        _resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        for draw in &self.draws {
            draw.mesh.buffer.get_or_init(|| {
                vertex_buffer(device, &bytes(draw.mesh.corners.iter().flatten().copied()))
            });
        }
        let [x, y] = self.transform;
        let strokes = self.draws.iter().enumerate().flat_map(|(i, draw)| {
            let depth = 1.0 - (i + 1) as f32 * DEPTH_STEP;
            x.into_iter().chain(y).chain(draw.color).chain([depth])
        });
        self.instances
            .get_or_init(|| vertex_buffer(device, &bytes(strokes)));
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let (Some(InkGpu(pipelines)), Some(instances)) =
            (resources.get::<InkGpu>(), self.instances.get())
        else {
            return;
        };
        pass.set_vertex_buffer(1, instances.slice(..));
        for (i, draw) in (0u32..).zip(&self.draws) {
            let Some(buffer) = draw.mesh.buffer.get() else {
                continue;
            };
            let pipeline = match draw.blend {
                Blend::Normal => &pipelines[0],
                Blend::Multiply => &pipelines[1],
                Blend::Dark(text) => {
                    let text = f64::from(text);
                    pass.set_blend_constant(wgpu::Color {
                        r: text,
                        g: text,
                        b: text,
                        a: 1.0,
                    });
                    &pipelines[2]
                }
            };
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..draw.mesh.corners.len() as u32, i..i + 1);
        }
    }
}
