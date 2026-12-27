use wgpu::*;

// Re-render just the window scene for --reference, without desktop capture.
pub(super) fn capture(
    core: &mut super::WgpuRendererCore,
    scene: &super::Scene,
    frame: &Texture,
    size: super::Size<super::DevicePixels>,
    backdrop: Option<std::sync::mpsc::Sender<(u32, u32, Vec<u8>)>>,
) {
    let device = core.resources.device.clone();
    let tex = device.create_texture(&TextureDescriptor {
        label: Some("Neri reference"),
        size: frame.size(),
        format: frame.format(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        usage: TextureUsages::COPY_SRC | TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    core.render_frame(
        scene,
        &tex.create_view(&Default::default()),
        size,
        Color::TRANSPARENT,
        None,
    )
    .unwrap();
    let pitch = (tex.width() * 4).next_multiple_of(256);
    let buf = device.create_buffer(&BufferDescriptor {
        label: None,
        size: u64::from(pitch) * u64::from(tex.height()),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        tex.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: &buf,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pitch),
                rows_per_image: None,
            },
        },
        tex.size(),
    );
    core.resources.queue.submit([encoder.finish()]);
    buf.slice(..)
        .map_async(MapMode::Read, |status| status.unwrap());
    device.poll(PollType::wait_indefinitely()).unwrap();
    let bytes = buf.slice(..).get_mapped_range().expect("capture readback");
    let mut pixels = Vec::new();
    for row in bytes.chunks_exact(pitch as usize) {
        pixels.extend_from_slice(&row[..tex.width() as usize * 4]);
    }
    if matches!(
        tex.format(),
        TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb
    ) {
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
    }
    assert!(pixels.iter().any(|&v| v != 0), "empty GPU capture");
    let frame = (tex.width(), tex.height(), pixels);
    if let Some(tx) = backdrop {
        let _ = tx.send(frame);
    } else {
        let _ = crate::FRAME.set(frame);
    }
}

pub(super) struct Hyper {
    atlas: Texture,
    cover: Texture,
    uploaded: std::cell::RefCell<Option<crate::CoverFrame>>,
    field: TextureView,
    uniforms: Buffer,
    generate: RenderPipeline,
    blit: RenderPipeline,
    params: BindGroup,
    sampled: BindGroup,
    lyrics: RenderPipeline,
    sprites: BindGroup,
    rows: Buffer,
    count: std::cell::Cell<u32>,
    last: std::cell::Cell<Option<(u32, Option<[[f32; 4]; 5]>)>>,
}

// Only the player window consumes the shared lyric tiles. Secondary windows
// use GPUI text and must not allocate a second atlas or drain pending uploads.
static OWNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
impl Drop for Hyper {
    fn drop(&mut self) {
        OWNED.store(false, std::sync::atomic::Ordering::Release);
    }
}
impl Hyper {
    pub(super) fn primary(device: &Device, queue: &Queue, format: TextureFormat) -> Option<Self> {
        (!OWNED.swap(true, std::sync::atomic::Ordering::AcqRel))
            .then(|| Self::new(device, queue, format))
    }
    pub(super) fn new(device: &Device, queue: &Queue, format: TextureFormat) -> Self {
        let shader = device.create_shader_module(include_wgsl!("hyper.wgsl"));
        let pipeline = |name: &str, target: TextureFormat, depth: bool| {
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(name),
                layout: None,
                vertex: VertexState {
                    module: &shader,
                    entry_point: Some(if name == "lyric" {
                        "glyph"
                    } else {
                        "fullscreen"
                    }),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module: &shader,
                    entry_point: Some(name),
                    targets: &[Some(ColorTargetState {
                        format: target,
                        blend: (name == "lyric").then_some(BlendState::ALPHA_BLENDING),
                        write_mask: ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: depth.then_some(DepthStencilState {
                    format: super::DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(CompareFunction::Always),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let generate = pipeline("field", TextureFormat::Rgba8Unorm, false);
        let blit = pipeline("backdrop", format, true);
        let lyrics = pipeline("lyric", format, true);
        // Fixed 16:10 benchmark, 768px long edge as in the Linux player.
        let field = device
            .create_texture(&TextureDescriptor {
                label: Some("hyper"),
                size: Extent3d {
                    width: 768,
                    height: 480,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default());
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&BufferDescriptor {
            size: 96,
            label: None,
            mapped_at_creation: false,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        });
        let cover = device.create_texture(&TextureDescriptor {
            label: Some("NeriPlayer cover background"),
            size: Extent3d {
                width: 192,
                height: 192,
                depth_or_array_layers: 2,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let params = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &generate.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: BindingResource::TextureView(&cover.create_view(&Default::default())),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&sampler),
                },
            ],
        });
        let sampled = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &blit.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&field),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&sampler),
                },
            ],
        });
        let rows = device.create_buffer(&BufferDescriptor {
            label: Some("AMLL poses"),
            size: 64 * 64,
            mapped_at_creation: false,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        });
        let atlas = device.create_texture(&TextureDescriptor {
            label: Some("MiSans lyric masks"),
            size: Extent3d {
                width: 1664,
                height: 160 * 16,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            atlas.as_image_copy(),
            crate::NERI_ATLAS.get().unwrap(),
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(896 * 4),
                rows_per_image: None,
            },
            Extent3d {
                width: 896,
                height: 160 * 12,
                depth_or_array_layers: 1,
            },
        );
        let sprites = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &lyrics.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&sampler),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(&atlas.create_view(&Default::default())),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: rows.as_entire_binding(),
                },
            ],
        });
        Self {
            atlas,
            cover,
            uploaded: Default::default(),
            lyrics,
            sprites,
            rows,
            count: Default::default(),
            field,
            uniforms,
            generate,
            blit,
            params,
            sampled,
            last: Default::default(),
        }
    }
    pub(super) fn update(&self, queue: &Queue, encoder: &mut CommandEncoder) {
        for (slot, bytes) in crate::NERI_TILES.lock().unwrap().drain(..) {
            let mut dst = self.atlas.as_image_copy();
            dst.origin.y = slot as u32 * 160;
            queue.write_texture(
                dst,
                &bytes,
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(1664 * 4),
                    rows_per_image: None,
                },
                Extent3d {
                    width: 1664,
                    height: 160,
                    depth_or_array_layers: 1,
                },
            );
        }
        {
            let rows = crate::NERI_ROWS.lock().unwrap();
            assert!(rows.len() <= 64);
            self.count.set(rows.len() as u32);
            if !rows.is_empty() {
                queue.write_buffer(&self.rows, 0, bytemuck::cast_slice(&rows));
            }
        }
        let bits = crate::NERI_CLOCK.load(std::sync::atomic::Ordering::Relaxed);
        let colors = *crate::NERI_COLORS.lock().unwrap();
        let cover = crate::NERI_COVER.lock().unwrap().clone();
        if let Some(frame) = &cover {
            let mut uploaded = self.uploaded.borrow_mut();
            let old = uploaded.as_ref();
            let mut changed = false;
            for (layer, bytes, prior) in [
                (0, Some(&frame.current), old.map(|f| &f.current)),
                (
                    1,
                    frame.previous.as_ref(),
                    old.and_then(|f| f.previous.as_ref()),
                ),
            ] {
                let Some(bytes) = bytes else { continue };
                if prior.is_some_and(|p| std::sync::Arc::ptr_eq(p, bytes)) {
                    continue;
                }
                let mut dst = self.cover.as_image_copy();
                dst.origin.z = layer;
                queue.write_texture(
                    dst,
                    bytes,
                    TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(192 * 4),
                        rows_per_image: None,
                    },
                    Extent3d {
                        depth_or_array_layers: 1,
                        ..self.cover.size()
                    },
                );
                changed = true;
            }
            if !changed && old.is_some_and(|f| f.scale == frame.scale && f.opacity == frame.opacity)
            {
                return;
            }
            *uploaded = cover.clone();
            self.last.set(None);
        } else {
            self.uploaded.borrow_mut().take();
        }
        let key = Some((bits, colors));
        if cover.is_none() && self.last.replace(key) == key {
            return;
        }
        let t = f32::from_bits(bits);
        let (level, beat) = *crate::NERI_AUDIO.lock().unwrap();
        let mut data = [[0f32; 4]; 6];
        data[0] = [t, level, beat, 0.];
        if let Some(colors) = colors {
            data[0][3] = 1.;
            data[1..].copy_from_slice(&colors);
        }
        if let Some(frame) = cover {
            data[0] = [frame.scale[0], frame.scale[1], frame.opacity, 2.]
        }
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&data));
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &self.field,
                resolve_target: None,
                depth_slice: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.generate);
        pass.set_bind_group(0, &self.params, &[]);
        pass.draw(0..3, 0..1);
    }
    pub(super) fn paint(&self, pass: &mut RenderPass<'_>) {
        pass.set_pipeline(&self.blit);
        pass.set_bind_group(0, &self.sampled, &[]);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&self.lyrics);
        pass.set_bind_group(0, &self.sprites, &[]);
        pass.draw(0..6, 0..self.count.get());
    }
}
