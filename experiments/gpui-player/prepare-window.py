"""Window-local UI scale for GPUI 0.3. Preserve the compositor's surface size."""
from pathlib import Path
import shutil
import sys

src = next((Path.home()/".cargo/registry/src").glob("*/gpui-0.3.0"))
dst = Path(sys.argv[1])
if not (dst/"Cargo.toml").exists():
    shutil.copytree(src, dst, dirs_exist_ok=True)
file = Path("src/window.rs")
text = (src/file).read_text()

def replace(old, new):
    global text
    assert text.count(old) == 1, old
    text = text.replace(old, new)

replace("    last_atlas_scale_factor: f32,", """    ui_zoom: f32,
    next_zoom: f32,
    last_atlas_scale_factor: f32,""")
replace("last_atlas_scale_factor: scale_factor,", """ui_zoom: 1.,
            next_zoom: 1.,
            last_atlas_scale_factor: scale_factor,""")
replace("let scale_factor = self.platform_window.scale_factor();",
        "let scale_factor = self.platform_window.scale_factor() * self.ui_zoom;")
for field, getter in [("viewport_size", "content_size"), ("mouse_position", "mouse_position")]:
    expr = f"self.{field} = self.platform_window.{getter}()"
    replace(expr+";", expr+".map(|v| v / self.ui_zoom);")

draw = "pub fn draw(&mut self, cx: &mut App) -> ArenaClearNeeded {"
replace(draw, draw+"""
        if self.ui_zoom != self.next_zoom {
            self.ui_zoom = self.next_zoom;
            self.bounds_changed(cx);
        }""")
anchor = "    pub fn scale_factor(&self) -> f32 {\n        self.scale_factor\n    }"
replace(anchor, anchor+"""

    /// Request a new logical viewport at the next frame boundary.
    pub fn request_ui_zoom(&mut self, zoom: f32) {
        if self.next_zoom != zoom {
            self.next_zoom = zoom;
            self.request_animation_frame();
        }
    }

    /// Unscaled compositor size for responsive zoom limits.
    pub fn unzoomed_size(&self) -> Size<Pixels> {
        self.platform_window.content_size()
    }

    /// Logical to compositor coordinate conversion.
    pub fn ui_zoom(&self) -> f32 { self.ui_zoom }
""")
event = "pub fn dispatch_event(&mut self, event: PlatformInput, cx: &mut App) -> DispatchEventResult {"
replace(event, event+"""
        let mut event = event;
        if self.ui_zoom != 1. {
            let logical = |p: Point<Pixels>| p.map(|v| v / self.ui_zoom);
            match &mut event {
                PlatformInput::MouseMove(e) => e.position = logical(e.position),
                PlatformInput::MouseDown(e) => e.position = logical(e.position),
                PlatformInput::MouseUp(e) => e.position = logical(e.position),
                PlatformInput::MousePressure(e) => e.position = logical(e.position),
                PlatformInput::Pinch(e) => e.position = logical(e.position),
                PlatformInput::Touch(e) => {
                    e.position = logical(e.position);
                    e.predicted_position = e.predicted_position.map(logical);
                }
                PlatformInput::Scroll(e) => {
                    e.position = logical(e.position);
                    if let crate::ScrollDelta::Pixels(d) = &mut e.delta { *d = logical(*d); }
                }
                PlatformInput::FileDrop(FileDropEvent::Entered {position, ..}
                    | FileDropEvent::Pending {position}
                    | FileDropEvent::Submit {position}) => *position = logical(*position),
                _ => {}
            }
        }""")
def save():
    if (dst/file).read_text() != text:
        (dst/file).write_text(text)

# Keep layout in logical pixels. Use the same composed pose during hit testing
# and drawing, converting only translations to device pixels at paint time.
replace("    ui_zoom: f32,", """    pub(crate) block_pose: TransformationMatrix,
    ui_zoom: f32,""")
replace("ui_zoom: 1.,", "block_pose: TransformationMatrix::unit(), ui_zoom: 1.,")
replace(anchor, anchor+"""
    /// Map a layout point through all enclosing visual transforms.
    pub fn visual_point(&self, p: Point<Pixels>) -> Point<Pixels> { self.block_pose.apply(p) }
    /// Transform vector geometry before curve subdivision and tile binning.
    pub fn visual_path(&self, path: &mut crate::PathBuilder) {
        let m = self.block_pose;
        if m != TransformationMatrix::unit() {
            let [[a,b],[c,d]] = m.rotation_scale;
            path.transform(crate::Transform::new(a,c,b,d,m.translation[0],m.translation[1]));
        }
    }
    fn device_pose(&self) -> TransformationMatrix {
        let mut m = self.block_pose;
        m.translation = m.translation.map(|v| v * self.scale_factor());
        m
    }
""")
replace("pub struct Hitbox {", "pub struct Hitbox {\n    pose: TransformationMatrix,")
replace("let hitbox = Hitbox {", "let hitbox = Hitbox { pose: self.block_pose,")
replace("""            let bounds = hitbox.bounds.intersect(&hitbox.content_mask.bounds);
            if bounds.contains(&position) {""", """            let m = hitbox.pose;
            let local = if m == TransformationMatrix::unit() { position } else {
                let [[a,b],[c,d]] = m.rotation_scale;
                let det = a*d-b*c;
                if det.abs() < 1e-10 { continue; }
                let x = position.x.0-m.translation[0];
                let y = position.y.0-m.translation[1];
                crate::point(crate::px((d*x-b*y)/det),crate::px((a*y-c*x)/det))
            };
            if hitbox.bounds.contains(&local) && hitbox.content_mask.bounds.contains(&position) {""")
replace("pub fn paint_quad(&mut self, quad: PaintQuad) {", """pub fn paint_quad(&mut self, quad: PaintQuad) {
        self.paint_backdrop_quad(quad, 0., 1.);
    }
    /// Paint a foreground tint over a live backdrop, with sigma in logical pixels.
    pub fn paint_backdrop_quad(&mut self, quad: PaintQuad, sigma: f32, saturation: f32) {""")
replace("let quad = Quad {", """let quad = Quad { transformation: self.device_pose(), pose_pad: [
            (sigma*self.scale_factor()).to_bits(),
            (opacity.to_bits() & 0xffff0000) | (saturation.to_bits() >> 16)
        ],""")
replace("if has_background && is_rectangle {", "if quad.transformation != TransformationMatrix::unit() || quad.pose_pad[0]!=0 || (has_background && is_rectangle) {")
text = text.replace("insert_primitive(PolychromeSprite {", "insert_primitive(PolychromeSprite { transformation: self.device_pose(), pose_pad: [0;2],")
text = text.replace("transformation: TransformationMatrix::unit(),", "transformation: self.device_pose(),")
save()

file = Path("src/scene.rs")
text = (src/file).read_text()
for name in ("Quad", "PolychromeSprite"):
    end = text.index("\n}", text.index(f"pub struct {name} {{"))
    text = text[:end] + "\n    pub transformation: TransformationMatrix,\n    pub pose_pad: [u32;2]," + text[end:]
replace("Primitive::SubpixelSprite(sprite) => sprite.transformation,", """Primitive::SubpixelSprite(sprite) => sprite.transformation,
            Primitive::Quad(q) => q.transformation,
            Primitive::PolychromeSprite(s) => s.transformation,""")
replace("fn quad(x: f32) -> Quad {\n        Quad {", "fn quad(x: f32) -> Quad {\n        Quad { transformation: Default::default(), pose_pad: [0;2],")
save()

file = Path("src/elements/div.rs")
text = (src/file).read_text()
replace("pub struct Div {", "pub struct Div {\n    pose: Option<[f32; 4]>,")
replace("prepaint_order_fn: None,", "pose: None, prepaint_order_fn: None,")
replace("impl Div {", """impl Div {
    /// Center-origin translate/rotate/scale without changing box layout.
    pub fn visual_pose(mut self, pose: [f32;4]) -> Self { self.pose = Some(pose); self }
    fn enter_pose(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        if let Some([x,y,angle,k]) = self.pose {
            let p = bounds.center();
            let (s,c) = angle.to_radians().sin_cos();
            let (a,b) = (c*k,s*k);
            window.block_pose = window.block_pose.compose(crate::TransformationMatrix {
                rotation_scale: [[a,-b],[b,a]],
                translation: [x+p.x.0-a*p.x.0+b*p.y.0, y+p.y.0-b*p.x.0-a*p.y.0]
            });
        }
    }
""")
for start, end in [("fn prepaint(", "    #[cfg_attr"), ("fn paint(", "\n}")]:
    i = text.index("        let image_cache = self", text.index(start, text.index("impl Element for Div {")))
    j = text.rindex("\n    }", i, text.index(end,i))
    text = text[:i] + """        let previous = window.block_pose;
        self.enter_pose(bounds,window);
        let result = (|| {
""" + text[i:j] + """
        })();
        window.block_pose = previous;
        result""" + text[j:]
save()
