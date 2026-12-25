//! Drawing a scene into a picture on the graphics card.

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::{Camera, Corner, Pose, Scene};

/// The colors of the picture, as they are shown.
const COLORS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// How near what is seen is. Nearer is more.
const DEPTHS: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// How many places in each dot of the picture are looked at, for smooth edges.
const SAMPLES: u32 = 4;

/// The scene is too large for the graphics card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLarge;

impl std::fmt::Display for TooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("there is more to draw than the graphics card can hold")
    }
}

impl std::error::Error for TooLarge {}

/// What is the same for all that is drawn.
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct View {
    matrix: [[f32; 4]; 4],
    camera: [f32; 4],
    light: [f32; 4],
}

/// A body on the graphics card.
#[derive(Debug)]
struct Loaded {
    corners: wgpu::Buffer,
    triangles: wgpu::Buffer,
    /// How many corners the triangles have together.
    count: u32,
    poses: wgpu::Buffer,
    copies: u32,
    is_part: bool,
}

/// What is drawn into.
#[derive(Debug)]
struct Picture {
    size: [u32; 2],
    samples: wgpu::TextureView,
    depths: wgpu::TextureView,
    colors: wgpu::Texture,
    shown: wgpu::TextureView,
}

/// Draws a scene.
#[derive(Debug)]
pub struct Renderer {
    pipeline: wgpu::RenderPipeline,
    view: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    bodies: Vec<Loaded>,
    picture: Option<Picture>,
}

impl Renderer {
    /// Loads a scene onto the graphics card.
    ///
    /// # Errors
    ///
    /// Returns [`TooLarge`] if it does not fit.
    pub fn new(device: &wgpu::Device, scene: &Scene) -> Result<Self, TooLarge> {
        let most = device.limits().max_buffer_size;
        let buffer = |bytes: &[u8], usage| {
            if bytes.len() as u64 > most {
                return Err(TooLarge);
            }
            let about = wgpu::util::BufferInitDescriptor {
                label: Some("nova_vision_body"),
                contents: bytes,
                usage,
            };
            Ok(device.create_buffer_init(&about))
        };
        let bodies = scene.bodies.iter().map(|body| {
            let count = u32::try_from(body.mesh.triangles.len() * 3).map_err(|_| TooLarge)?;
            let (corners, triangles) = (&body.mesh.corners, &body.mesh.triangles);
            Ok(Loaded {
                corners: buffer(bytemuck::cast_slice(corners), wgpu::BufferUsages::VERTEX)?,
                triangles: buffer(bytemuck::cast_slice(triangles), wgpu::BufferUsages::INDEX)?,
                count,
                poses: buffer(
                    bytemuck::cast_slice(&body.poses),
                    wgpu::BufferUsages::VERTEX,
                )?,
                copies: u32::try_from(body.poses.len()).map_err(|_| TooLarge)?,
                is_part: body.is_part,
            })
        });
        let bodies = bodies.collect::<Result<_, _>>()?;
        let view = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nova_vision_view"),
            size: size_of::<View>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pipeline = pipeline(device);
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nova_vision_view"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: view.as_entire_binding(),
            }],
        });
        Ok(Renderer {
            pipeline,
            view,
            bindings,
            bodies,
            picture: None,
        })
    }

    /// Draws the scene into a picture of a width and a height on a background
    /// of red, green and blue. It has the format
    /// [`wgpu::TextureFormat::Rgba8Unorm`] and stays the same texture until
    /// the size is another one; `true` says that it is new.
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera: &Camera,
        size: [u32; 2],
        background: [f32; 3],
        with_parts: bool,
    ) -> (&wgpu::TextureView, bool) {
        let most = device.limits().max_texture_dimension_2d;
        let size = size.map(|side| side.clamp(1, most));
        let is_new = (self.picture.as_ref()).is_none_or(|picture| picture.size != size);
        if is_new {
            // The old one goes first, as they are large.
            self.picture = None;
        }
        let picture = &*(self.picture).get_or_insert_with(|| Picture::new(device, size));
        let [x, y, z] = camera.place();
        let [light_x, light_y, light_z] = camera.light();
        let view = View {
            matrix: camera.matrix(size.map(|side| side as f32)),
            camera: [x, y, z, 1.0],
            light: [light_x, light_y, light_z, 0.0],
        };
        queue.write_buffer(&self.view, 0, bytemuck::bytes_of(&view));
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("nova_vision"),
        });
        let [red, green, blue] = background.map(f64::from);
        let clear = wgpu::Color {
            r: red,
            g: green,
            b: blue,
            a: 1.0,
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("nova_vision"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &picture.samples,
                depth_slice: None,
                resolve_target: Some(&picture.shown),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &picture.depths,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        for body in &self.bodies {
            if body.is_part && !with_parts {
                continue;
            }
            pass.set_vertex_buffer(0, body.corners.slice(..));
            pass.set_vertex_buffer(1, body.poses.slice(..));
            pass.set_index_buffer(body.triangles.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..body.count, 0, 0..body.copies);
        }
        drop(pass);
        queue.submit([encoder.finish()]);
        (&picture.shown, is_new)
    }

    /// The picture that was drawn last.
    pub fn picture(&self) -> Option<&wgpu::Texture> {
        self.picture.as_ref().map(|picture| &picture.colors)
    }
}

impl Picture {
    fn new(device: &wgpu::Device, size: [u32; 2]) -> Self {
        let texture = |samples, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("nova_vision_picture"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let view = |texture: &wgpu::Texture| texture.create_view(&Default::default());
        let drawn = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let read = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
        let colors = texture(1, COLORS, drawn | read);
        Picture {
            size,
            samples: view(&texture(SAMPLES, COLORS, drawn)),
            depths: view(&texture(SAMPLES, DEPTHS, drawn)),
            shown: view(&colors),
            colors,
        }
    }
}

fn pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("render.wgsl"));
    let corners = wgpu::VertexBufferLayout {
        array_stride: size_of::<Corner>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4],
    };
    let poses = wgpu::VertexBufferLayout {
        array_stride: size_of::<Pose>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &wgpu::vertex_attr_array![3 => Float32x4, 4 => Float32x4, 5 => Float32x4],
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("nova_vision"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("place"),
            compilation_options: Default::default(),
            buffers: &[Some(corners), Some(poses)],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTHS,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Greater),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: SAMPLES,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("paint"),
            compilation_options: Default::default(),
            targets: &[Some(COLORS.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}
