"""Add a background pass to an isolated copy, never to the shared Cargo cache."""
from pathlib import Path
import sys
import shutil

dst = Path(sys.argv[1])
src = next((Path.home()/".cargo/registry/src").glob("*/gpui_renderer_wgpu-0.3.0"))
shutil.copytree(src, dst, dirs_exist_ok=True)

def inject(file, anchor, replacement):
    path = dst/"src"/file
    text = path.read_text()
    assert text.count(anchor) == 1, anchor
    path.write_text(text.replace(anchor, replacement))

inject("wgpu_context.rs","fn record(&self, error: String) {",'''fn record(&self, error: String) {
        static FIRST: std::sync::Once = std::sync::Once::new();
        FIRST.call_once(|| eprintln!("GPU error: {error}"));''')
inject("gpui_renderer_wgpu.rs", "mod wgpu_renderer;", """mod wgpu_renderer;
pub static NERI_CLOCK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static DISC: std::sync::Mutex<Option<[f32;4]>> = std::sync::Mutex::new(None);
pub static NERI_AUDIO: std::sync::Mutex<(f32,f32)> = std::sync::Mutex::new((0.,0.));
pub static NERI_COLORS: std::sync::Mutex<Option<[[f32;4];5]>> = std::sync::Mutex::new(None);
#[derive(Clone)]
pub struct CoverFrame {
    pub current: std::sync::Arc<Vec<u8>>,
    pub previous: Option<std::sync::Arc<Vec<u8>>>,
    pub scale: [f32;2],
    pub opacity: f32,
}
pub static NERI_COVER: std::sync::Mutex<Option<CoverFrame>> = std::sync::Mutex::new(None);
pub static NERI_ATLAS: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
pub static NERI_TILES: std::sync::Mutex<Vec<(usize, Vec<u8>)>> = std::sync::Mutex::new(Vec::new());
pub static CAPTURE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static BACKDROP: std::sync::Mutex<Option<std::sync::mpsc::Sender<(u32,u32,Vec<u8>)>>> = std::sync::Mutex::new(None);
pub static FRAME: std::sync::OnceLock<(u32,u32,Vec<u8>)> = std::sync::OnceLock::new();
pub static NERI_ROWS: std::sync::Mutex<Vec<[f32;16]>> = std::sync::Mutex::new(Vec::new());""")
inject("wgpu_renderer.rs", "struct WgpuRendererCore {", """mod hyper;
struct WgpuRendererCore {
    hyper: Option<hyper::Hyper>,""")
# Keep the atlas tile immutable. Pass the label's rotation through the spare
# word of the matching primary-window sprite only.
inject("wgpu_renderer.rs", "&scene.polychrome_sprites,", """&{
                    let mut sprites=std::borrow::Cow::Borrowed(scene.polychrome_sprites.as_slice());
                    if self.hyper.is_some() && let Some([x,y,size,angle])=*crate::DISC.lock().unwrap() {
                        for sprite in sprites.to_mut() {
                            let b=sprite.bounds;
                            if (b.origin.x.0-x).abs()<2. && (b.origin.y.0-y).abs()<2.
                                && (b.size.width.0-size).abs()<2. && (b.size.height.0-size).abs()<2. {
                                sprite.pad=angle.to_bits();
                            }
                        }
                    }
                    sprites
                },""")
inject("shaders.wgsl", """    out.tile_position = to_tile_position(clipped.unit_vertex, sprite.tile);
    let simple = !has_rounded_corners(sprite.corner_radii)""", """    var uv = clipped.unit_vertex;
    if (sprite.pad != 0u) {
        let angle = bitcast<f32>(sprite.pad);
        let c = cos(angle);
        let s = sin(angle);
        uv = mat2x2f(c,-s,s,c) * (uv - vec2f(0.5)) + vec2f(0.5);
    }
    out.tile_position = to_tile_position(uv, sprite.tile);
    let simple = !has_rounded_corners(sprite.corner_radii)""")
inject("wgpu_renderer.rs", "resources: WgpuResources {", """hyper: hyper::Hyper::primary(&device, &queue, target_format),
            resources: WgpuResources {""")
inject("wgpu_renderer.rs", 'label: Some("main_encoder"),\n                });',
       '''label: Some("main_encoder"),
                });
        if let Some(hyper) = &self.hyper { hyper.update(&self.resources.queue, &mut encoder); }''')
anchor = "pass.set_bind_group(0, &self.resources().globals_bind_group, &[]);"
inject("wgpu_renderer.rs", anchor, "if let Some(hyper) = &self.hyper { hyper.paint(&mut pass); }\n            " + anchor)
anchor = "core.resources.queue.present(frame);"
inject("wgpu_renderer.rs",anchor, """if core.hyper.is_some() {
            let backdrop = crate::BACKDROP.lock().unwrap().take();
            if backdrop.is_some() || crate::CAPTURE.swap(false, std::sync::atomic::Ordering::Relaxed) {
                hyper::capture(core,scene,&frame.texture,size,backdrop);
            }
        }
        """ + anchor)
folder = dst/"src/wgpu_renderer"
shader = dst/"src/shaders.wgsl"
code = shader.read_text()
for record, varying, loc, obj in [("Quad","QuadVarying",5,"quad"), ("PolychromeSprite","PolySpriteVarying",3,"sprite")]:
    end = code.index("\n}", code.index("struct "+record+" {"))
    code = code[:end] + "\n    transformation: TransformationMatrix,\n    pose_pad: vec2u," + code[end:]
    end = code.index("\n}", code.index("struct "+varying+" {"))
    code = code[:end] + f"""
    @location({loc}) local: vec2f,
    @location({loc+1}) clip: vec4f,""" + code[end:]
    old = f"""    let clipped = clip_to_mask(unit_vertex, {obj}.bounds, {obj}.content_mask);
    out.position = to_device_position_impl(clipped.position);"""
    code = code.replace(old, f"""    let m = {obj}.transformation;
    let plain = all(m.rotation_scale[0] == vec2f(1.,0.)) && all(m.translation == vec2f(0.));
    let clipped = clip_to_mask(unit_vertex, {obj}.bounds, {obj}.content_mask);
    let uv0 = select(unit_vertex, clipped.unit_vertex, plain);
    let local = select(unit_vertex * {obj}.bounds.size + {obj}.bounds.origin, clipped.position, plain);
    let screen = transpose(m.rotation_scale) * local + m.translation;
    out.local = local;
    out.clip = distance_from_clip_rect_impl(screen, {obj}.content_mask);
    out.position = to_device_position_impl(screen);""", 1)
    start = code.index("{",code.index("input: "+varying))+1
    end = code.index("\n}",start)
    code = code[:start] + "\n    if (any(input.clip < vec4f(0.0))) { discard; }" + code[start:end].replace("input.position.xy","input.local") + code[end:]
code = code.replace("var uv = clipped.unit_vertex;", "var uv = uv0;")
# The early depth-only path clips axis-aligned rectangles before rasterization.
code = code.replace("return quad.background.tag == 0u", """return all(quad.transformation.rotation_scale[0] == vec2f(1.,0.))
        && all(quad.transformation.translation == vec2f(0.))
        && quad.background.tag == 0u""")
shader.write_text(code)
web = dst/"src/shaders_webgl.wgsl"
code = web.read_text().replace("instance_id * 10u;", "instance_id * 12u;")
code = code.replace("    return Quad(", """    var pose = instance_cursor(instance_id * 48u + 40u);
    return Quad(""").replace("Edges(values9.x, values9.y, values9.z, values9.w),",
    "Edges(values9.x, values9.y, values9.z, values9.w), read_transformation(&pose), vec2u(0u),")
i = code.index("fn load_poly_sprite")
web.write_text(code[:i]+code[i:].replace("* 24u","* 32u").replace("read_corners(&cursor),","read_corners(&cursor), read_transformation(&cursor), vec2u(0u),"))
inject("wgpu_renderer.rs","::<Quad>(), 40 * 4","::<Quad>(), 48 * 4")
inject("wgpu_renderer.rs","::<PolychromeSprite>(), 24 * 4","::<PolychromeSprite>(), 32 * 4")
for anchor in ("\n        Quad {\n", "let quad = Quad {\n"):
    inject("wgpu_renderer.rs",anchor,anchor+"            transformation: Default::default(), pose_pad: [0;2],\n")
folder.mkdir(exist_ok=True)
for name in ("hyper.rs", "hyper.wgsl", "glass.rs", "glass.wgsl"):
    shutil.copyfile(Path("src")/name, folder/name)

# Split before the tinted foreground. Opaque prepasses must obey the same
# boundary, otherwise foreground rectangles contaminate the backdrop.
inject("wgpu_renderer.rs","mod hyper;", "mod hyper;\nmod glass;")
inject("wgpu_renderer.rs","hyper: Option<hyper::Hyper>,","hyper: Option<hyper::Hyper>,\n    glass: Option<glass::Glass>,\n    glass_format: wgpu::TextureFormat,")
inject("wgpu_renderer.rs","hyper: hyper::Hyper::primary","glass: None, glass_format: target_format,\n            hyper: hyper::Hyper::primary")
inject("wgpu_renderer.rs","        self.ensure_depth_texture(size);","""        self.ensure_depth_texture(size);
        let mut layers=scene.quads.iter().enumerate().filter(|(_,q)|q.pose_pad[0]!=0);
        let mut next=layers.next();
        let split=next.map_or(scene.quads.len(),|(i,_)|i);
        if next.is_some() {
            let dims=[size.width.0 as u32,size.height.0 as u32];
            let count=1+layers.clone().count();
            if self.glass.as_ref().is_none_or(|g|g.size!=dims || g.capacity<count){
                self.glass=Some(glass::Glass::new(&self.resources.device,self.glass_format,dims,count.max(8).next_power_of_two()));
            }
        }
        let mut side=0;
        let mut layer_index=0;
        let glass=self.glass.as_ref().filter(|_|split<scene.quads.len());""")
inject("wgpu_renderer.rs","view: frame_view,","view: glass.map_or(frame_view,|g|&g.scene[0]),")
# vs_opaque_quad maps instance i to quad_count - 1 - i (front to back).
inject("wgpu_renderer.rs","instance_range(0..scene.quads.len()),","instance_range(scene.quads.len()-split..scene.quads.len()),")
inject("wgpu_renderer.rs","                        quad_cursor += range.len() as u32;","""                        quad_cursor += range.len() as u32;
                        let mut range=range;
                        while let Some((split,q))=next.filter(|(i,_)|range.contains(i)) {
                            if range.start<split {
                                self.draw_instances(&instance_bindings.quads,&self.resources().pipelines.quads,
                                    instance_range(range.start..split),&mut pass);
                            }
                            drop(pass);
                            let g=glass.unwrap();
                            next=layers.next();
                            let end=next.map_or(scene.quads.len(),|(i,_)|i);
                            let b=q.bounds;
                            let c=q.content_mask.bounds;
                            let params=[b.origin.x.0,b.origin.y.0,b.size.width.0,b.size.height.0,
                                f32::from_bits(q.pose_pad[0]), q.corner_radii.top_left.0,
                                f32::from_bits(q.pose_pad[1]&0xffff0000), f32::from_bits(q.pose_pad[1]<<16),
                                c.origin.x.0,c.origin.y.0,c.size.width.0,c.size.height.0];
                            g.blur(&self.resources.queue,&mut encoder,side,layer_index,params);
                            layer_index+=1;
                            pass=encoder.begin_render_pass(&wgpu::RenderPassDescriptor{
                                label:Some("glass foreground"),
                                color_attachments:&[Some(wgpu::RenderPassColorAttachment{
                                    view:if next.is_some(){&g.scene[1-side]}else{frame_view},resolve_target:None,ops:wgpu::Operations::default(),depth_slice:None
                                })],
                                depth_stencil_attachment:Some(wgpu::RenderPassDepthStencilAttachment{
                                    view:depth_view,depth_ops:Some(wgpu::Operations{load:wgpu::LoadOp::Clear(0.),store:wgpu::StoreOp::Discard}),stencil_ops:None
                                }),..Default::default()
                            });
                            g.composite(&mut pass,side);
                            side=1-side;
                            pass.set_bind_group(0,&self.resources().globals_bind_group,&[]);
                            self.draw_instances(&instance_bindings.quads,&self.resources().pipelines.opaque_quads,
                                instance_range(scene.quads.len()-end..scene.quads.len()-split),&mut pass);
                            range.start=split;
                        }""")
