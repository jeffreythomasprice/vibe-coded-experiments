//! Draws quads from atlas pages with wgpu.

use std::ops::Range;
use std::sync::Arc;

use atlas::BundleManifest;
use bytemuck::{Pod, Zeroable};
use glam::{Vec2, vec2};
use web_sys::ImageBitmap;
use winit::dpi::PhysicalSize;
use winit::window::Window;

use super::{Camera, Color, Paint, Quad, SpriteTable};

const CLEAR_COLOR: wgpu::Color = wgpu::Color {
    r: 0.04,
    g: 0.04,
    b: 0.06,
    a: 1.0,
};

/// Neither the page textures nor the surface convert from sRGB, so colors pass through
/// unchanged. WebGPU canvases offer no sRGB format anyway.
const PAGE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

const INITIAL_CAPACITY: usize = 1024;

#[derive(Debug, thiserror::Error)]
pub enum RendererError {
    #[error("failed to create a surface: {0}")]
    CreateSurface(#[from] wgpu::CreateSurfaceError),
    #[error("no suitable GPU adapter: {0}")]
    RequestAdapter(#[from] wgpu::RequestAdapterError),
    #[error("failed to open the GPU device: {0}")]
    RequestDevice(#[from] wgpu::RequestDeviceError),
    #[error("the adapter cannot draw to this surface")]
    UnsupportedSurface,
    #[error("atlas page {file} is {width}x{height}, more than this GPU's {max}")]
    PageTooLarge {
        file: String,
        width: u32,
        height: u32,
        max: u32,
    },
}

/// A downloaded bundle, its pages decoded but not yet on the GPU.
pub struct LoadedBundle {
    pub manifest: BundleManifest,
    /// One per page of the manifest.
    pub images: Vec<ImageBitmap>,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    x_axis: [f32; 2],
    y_axis: [f32; 2],
    translation: [f32; 2],
    uv_min: [f32; 2],
    uv_size: [f32; 2],
    color: Color,
    cut: [f32; 2],
    flags: u32,
}

/// Matching those in `sprite.wgsl`.
const SILHOUETTE: u32 = 1;
const HOLLOW: u32 = 2;

impl From<&Quad> for Instance {
    fn from(quad: &Quad) -> Self {
        let (flags, cut) = match quad.paint {
            Paint::Image => (0, Vec2::ZERO),
            Paint::Silhouette => (SILHOUETTE, Vec2::ZERO),
            Paint::Rim(cut) => (SILHOUETTE | HOLLOW, cut),
        };
        Self {
            cut: cut.to_array(),
            flags,
            x_axis: quad.transform.matrix2.x_axis.to_array(),
            y_axis: quad.transform.matrix2.y_axis.to_array(),
            translation: quad.transform.translation.to_array(),
            uv_min: quad.uv_min.to_array(),
            uv_size: quad.uv_size.to_array(),
            color: quad.color,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    top_left: [f32; 2],
    scale: [f32; 2],
}

/// A camera's place on the GPU.
struct View {
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

fn view(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> View {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("camera"),
        size: size_of::<CameraUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("camera"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    });
    View { buffer, bind_group }
}

/// Quads drawn with one camera.
pub struct Scene<'a> {
    pub quads: &'a [Quad],
    pub camera: Camera,
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    /// One per scene.
    views: [View; 2],
    page_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pages: Vec<wgpu::BindGroup>,
    instances: wgpu::Buffer,
    sprites: SpriteTable,
}

impl Renderer {
    /// `force_gl` skips WebGPU, to try the fallback.
    pub async fn new(window: Arc<Window>, force_gl: bool) -> Result<Self, RendererError> {
        let size = window.inner_size();
        let backends = if force_gl {
            wgpu::Backends::GL
        } else {
            wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL
        };
        // Falls back to WebGL2 where WebGPU is missing.
        let instance = wgpu::util::new_instance_with_webgpu_detection(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        })
        .await;
        let surface = instance.create_surface(window)?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await?;
        tracing::debug!(info = ?adapter.get_info(), "selected adapter");
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("device"),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await?;

        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or(RendererError::UnsupportedSurface)?;
        let formats = surface.get_capabilities(&adapter).formats;
        if let Some(format) = formats.into_iter().find(|format| !format.is_srgb()) {
            config.format = format;
        }
        surface.configure(&device, &config);

        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let page_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("page layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let views = [view(&device, &camera_layout), view(&device, &camera_layout)];
        // Nearest: pixel art.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
        let pipeline = sprite_pipeline(&device, config.format, &camera_layout, &page_layout);
        let instances = instance_buffer(&device, INITIAL_CAPACITY);
        tracing::debug!(format = ?config.format, "renderer ready");

        Ok(Self {
            surface,
            device,
            queue,
            config,
            pipeline,
            views,
            page_layout,
            sampler,
            pages: Vec::new(),
            instances,
            sprites: SpriteTable::default(),
        })
    }

    pub fn sprites(&self) -> &SpriteTable {
        &self.sprites
    }

    pub fn sprites_mut(&mut self) -> &mut SpriteTable {
        &mut self.sprites
    }

    /// Uploads a bundle's pages and makes its sprites and fonts drawable.
    pub fn add_bundle(&mut self, bundle: LoadedBundle) -> Result<(), RendererError> {
        let max = self.device.limits().max_texture_dimension_2d;
        // Check first, so a bad bundle leaves no pages behind.
        if let Some(page) = bundle
            .manifest
            .pages
            .iter()
            .find(|page| page.width > max || page.height > max)
        {
            return Err(RendererError::PageTooLarge {
                file: page.file.clone(),
                width: page.width,
                height: page.height,
                max,
            });
        }
        for (page, image) in bundle.manifest.pages.iter().zip(bundle.images) {
            let size = wgpu::Extent3d {
                width: page.width,
                height: page.height,
                depth_or_array_layers: 1,
            };
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(&page.file),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: PAGE_FORMAT,
                // Copying from an image requires a render attachment.
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            self.queue.copy_external_image_to_texture(
                &wgpu::CopyExternalImageSourceInfo {
                    source: wgpu::ExternalImageSource::ImageBitmap(image),
                    origin: wgpu::Origin2d::ZERO,
                    flip_y: false,
                },
                wgpu::CopyExternalImageDestInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                    color_space: wgpu::PredefinedColorSpace::Srgb,
                    premultiplied_alpha: false,
                },
                size,
            );
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.pages
                .push(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(&page.file),
                    layout: &self.page_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                }));
        }
        self.sprites.install(&bundle.manifest);
        Ok(())
    }

    /// The size of the drawing surface in device pixels.
    pub fn viewport(&self) -> Vec2 {
        vec2(self.config.width as f32, self.config.height as f32)
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        let max = self.device.limits().max_texture_dimension_2d;
        self.config.width = size.width.clamp(1, max);
        self.config.height = size.height.clamp(1, max);
        self.surface.configure(&self.device, &self.config);
    }

    /// Writes the cameras and instances for this frame.
    fn upload(&mut self, scenes: &[Scene<'_>; 2]) {
        let viewport = self.viewport();
        for (scene, view) in scenes.iter().zip(&self.views) {
            let uniform = CameraUniform {
                top_left: scene.camera.top_left(viewport).to_array(),
                scale: (2.0 * scene.camera.zoom / viewport).to_array(),
            };
            self.queue
                .write_buffer(&view.buffer, 0, bytemuck::bytes_of(&uniform));
        }

        let instances: Vec<Instance> = scenes
            .iter()
            .flat_map(|scene| scene.quads)
            .map(Instance::from)
            .collect();
        let bytes: &[u8] = bytemuck::cast_slice(&instances);
        if bytes.len() as u64 > self.instances.size() {
            self.instances = instance_buffer(&self.device, instances.len().next_power_of_two());
        }
        self.queue.write_buffer(&self.instances, 0, bytes);
    }

    /// Draws the scenes, each over the last, and their quads in order. Returns `false` if
    /// the surface had to be reconfigured and nothing was drawn.
    pub fn render(&mut self, scenes: &[Scene<'_>; 2]) -> bool {
        use wgpu::CurrentSurfaceTexture as Current;

        let frame = match self.surface.get_current_texture() {
            Current::Success(frame) => frame,
            Current::Suboptimal(frame) => {
                drop(frame);
                self.surface.configure(&self.device, &self.config);
                return false;
            }
            Current::Outdated | Current::Lost => {
                self.surface.configure(&self.device, &self.config);
                return false;
            }
            other => {
                tracing::debug!(status = ?other, "skipping frame");
                return true;
            }
        };

        self.upload(scenes);
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(CLEAR_COLOR),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, self.instances.slice(..));
            let mut first = 0;
            for (scene, view) in scenes.iter().zip(&self.views) {
                pass.set_bind_group(0, &view.bind_group, &[]);
                for (page, range) in batches(scene.quads) {
                    if let Some(bind_group) = self.pages.get(page) {
                        pass.set_bind_group(1, bind_group, &[]);
                        pass.draw(0..6, range.start + first..range.end + first);
                    }
                }
                first += scene.quads.len() as u32;
            }
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        true
    }
}

/// Runs of consecutive quads on the same page: one draw call each.
fn batches(quads: &[Quad]) -> impl Iterator<Item = (usize, Range<u32>)> {
    let mut start = 0;
    quads.chunk_by(|a, b| a.page == b.page).map(move |chunk| {
        let range = start..start + chunk.len() as u32;
        start = range.end;
        (chunk[0].page, range)
    })
}

fn instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("instances"),
        size: (capacity * size_of::<Instance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn sprite_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    camera_layout: &wgpu::BindGroupLayout,
    page_layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("sprite.wgsl"));
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("sprite pipeline layout"),
        bind_group_layouts: &[Some(camera_layout), Some(page_layout)],
        immediate_size: 0,
    });
    let attributes = wgpu::vertex_attr_array![
        0 => Float32x2,
        1 => Float32x2,
        2 => Float32x2,
        3 => Float32x2,
        4 => Float32x2,
        5 => Unorm8x4,
        6 => Float32x2,
        7 => Uint32,
    ];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sprite pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Instance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}
