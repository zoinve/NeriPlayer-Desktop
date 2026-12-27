use wgpu::*;
struct Stage(RenderPipeline, [BindGroup; 2], TextureView);
pub(super) struct Glass {
    pub size: [u32; 2],
    pub scene: [TextureView; 2],
    params: Buffer,
    upload: Buffer,
    pub capacity: usize,
    stages: [Stage; 3],
    output: Stage,
}
impl Glass {
    pub fn new(device: &Device, format: TextureFormat, size: [u32; 2], capacity: usize) -> Self {
        let texture = |scale: u32| {
            device
                .create_texture(&TextureDescriptor {
                    label: Some("live backdrop"),
                    size: Extent3d {
                        width: size[0].div_ceil(scale),
                        height: size[1].div_ceil(scale),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format,
                    usage: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        let scene = [texture(1), texture(1)];
        let a = texture(8);
        let b = texture(8);
        let params = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 48,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let module = device.create_shader_module(include_wgsl!("glass.wgsl"));
        let stage = |name: &str, src: &TextureView, dst: &TextureView| {
            let final_pass = name == "composite";
            let pipe = device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(name),
                layout: None,
                vertex: VertexState {
                    module: &module,
                    entry_point: Some("fullscreen"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module: &module,
                    entry_point: Some(name),
                    targets: &[Some(format.into())],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
                depth_stencil: final_pass.then_some(DepthStencilState {
                    format: super::DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(CompareFunction::Always),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
            });
            let groups = std::array::from_fn(|side| {
                let src = if final_pass || name == "reduce" {
                    &scene[side]
                } else {
                    src
                };
                let entries = [
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(src),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(&sampler),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: params.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: BindingResource::TextureView(&a),
                    },
                ];
                device.create_bind_group(&BindGroupDescriptor {
                    label: Some(name),
                    layout: &pipe.get_bind_group_layout(0),
                    entries: &entries[..if final_pass {
                        4
                    } else if name == "reduce" {
                        2
                    } else {
                        3
                    }],
                })
            });
            Stage(pipe, groups, dst.clone())
        };
        let stages = [
            stage("reduce", &scene[0], &a),
            stage("horizontal", &a, &b),
            stage("vertical", &b, &a),
        ];
        let output = stage("composite", &scene[0], &scene[0]);
        Self {
            capacity,
            upload: device.create_buffer(&BufferDescriptor {
                label: Some("glass layer parameters"),
                size: capacity as u64 * 48,
                usage: BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            size,
            scene,
            params,
            stages,
            output,
        }
    }
    pub fn blur(
        &self,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        side: usize,
        index: u64,
        params: [f32; 12],
    ) {
        // Encoder-ordered writes: queue.write_buffer would give all layers the last rectangle.
        queue.write_buffer(&self.upload, index * 48, bytemuck::cast_slice(&params));
        encoder.copy_buffer_to_buffer(&self.upload, index * 48, &self.params, 0, 48);
        for Stage(pipe, bind, view) in &self.stages {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("glass blur"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: Operations::default(),
                    depth_slice: None,
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &bind[side], &[]);
            pass.draw(0..3, 0..1);
        }
    }
    pub fn composite(&self, pass: &mut RenderPass<'_>, side: usize) {
        pass.set_pipeline(&self.output.0);
        pass.set_bind_group(0, &self.output.1[side], &[]);
        pass.draw(0..3, 0..1);
    }
}
