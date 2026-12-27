// Dark mode, opaque palette extracted by the Vue player for the fixture cover.
// Port of src/shaders/hyperBackground.frag. UVs in field() use GL orientation.
struct Params { audio: vec4f, palette: array<vec4f,5> }
@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var image: texture_2d<f32>;
@group(0) @binding(2) var linear_filter: sampler;
@group(0) @binding(5) var cover_image: texture_2d_array<f32>;
struct Vertex {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
}
@vertex fn fullscreen(@builtin(vertex_index) i: u32) -> Vertex {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Vertex(vec4f(uv * vec2f(2,-2) + vec2f(-1,1), 0, 1), uv);
}
@fragment fn backdrop(v: Vertex) -> @location(0) vec4f {
    return textureSample(image,linear_filter,v.uv);
}
@fragment fn field(v: Vertex) -> @location(0) vec4f {
    let signal = params.audio;
    if signal.w > 1.5 {
        let uv = (v.uv-0.5)*signal.xy+0.5;
        let current = textureSampleLevel(cover_image,linear_filter,uv,0,0.);
        if signal.z >= 1. { return current; }
        return mix(textureSampleLevel(cover_image,linear_filter,uv,1,0.),current,signal.z);
    }
    let t = signal.x;
    let level = signal.y;
    let beat = signal.z;
    let motion = saturate(0.42 * level + 0.82 * beat);
    let pulse = 0.68 * level + 0.32 * beat;
    let p = vec2f(v.uv.x, 1.0 - v.uv.y);
    let d = p - 0.5;
    var uv = d / (1.0 + 0.024 * level + 0.105 * beat) + 0.5;
    let wave = sin((p.y + t * 0.12) * 6.2832) * cos((p.x - t * 0.10) * 6.2832);
    let radial = sin((length(d) * 5.5 - t * 0.18) * 6.2832);
    let ribbon = sin((dot(p,vec2f(1.7,2.3)) - t * 0.12) * 6.2832);
    uv += beat * 0.011 * vec2f(wave, -wave);
    uv += beat * 0.0085 * normalize(d + 0.0001) * radial;
    uv += motion * 0.0062 * vec2f(ribbon, -ribbon * 0.75);
    uv += motion * 0.006 * vec2f(sin(t * 1.9), cos(t * 1.6));
    let points = array(vec3f(0.52,0.48,0.90), vec3f(0.14,0.32,0.72),
        vec3f(0.92,0.28,0.76), vec3f(0.24,0.88,0.78), vec3f(0.86,0.86,0.82));
    let colors = array(vec3f(62,49,65), vec3f(218,118,52), vec3f(206,125,74),
        vec3f(95,67,57), vec3f(154,95,66));
    let offset = 0.1 + 0.022 * level + 0.108 * beat;
    var total = vec3f(0);
    var sum = 0.0;
    for (var i = 0; i < 5; i++) {
        let point = points[i];
        let x = point.x + sin(t + point.y) * offset;
        let y = point.y + cos(t + x) * offset;
        let center = vec2f(x,y);
        let delta = uv - (center + normalize(center - 0.4999) * beat * 0.118);
        let radius = point.z * (1.0 + 0.045 * level + 0.220 * beat);
        let w = 1.0 / (1.0 + dot(delta,delta) / (radius * radius) * 9.3);
        total += select(colors[i], params.palette[i].rgb, signal.w > 0.0) * w * w;
        sum += w * w;
    }
    let c = total / (sum * 255.0);
    // Preserve hue by scaling chroma relative to the brightest channel.
    let value = max(max(c.r,c.g),c.b);
    let chroma = value - min(min(c.r,c.g),c.b);
    let sat = min(chroma / value * (1.16 + 0.06 * pulse) + 0.030 * pulse * 0.24,
        mix(0.66,0.82,smoothstep(0.34,0.74,value)));
    let light = saturate((value - 0.5) * (1.26 + 0.06 * pulse) + 0.5 + 0.018 * pulse);
    var rgb = light * (1.0 - (value - c) * sat / max(chroma,1e-6));
    rgb = saturate((rgb - 0.010 * pulse * 0.095097) * mix(0.68,1.10,smoothstep(0.10,0.92,p.y)));
    let noise = fract(52.9829189 * fract(dot(p * vec2f(768,480),vec2f(0.06711056,0.00583715))));
    rgb = saturate(rgb + (noise - 0.5) * (5.0 / 255.0));
    // Composite NowPlaying.scss .np-ambient-glow over the 80% canvas.
    let tint = params.palette[1].rgb/255.0;
    let primary = select(vec3f(237,197,171)/255.0,mix(tint,vec3f(1),0.58),signal.w>0.0);
    let container = select(vec3f(240,221,209)/255.0,mix(tint,vec3f(1),0.76),signal.w>0.0);
    let a = length((v.uv - vec2f(0.28,0.24))/vec2f(0.70,0.58));
    let b = length((v.uv - vec2f(0.78,0.78))/vec2f(0.62,0.54));
    let e = length((v.uv - vec2f(0.55,0.48))/vec2f(0.48,0.40));
    let aa = mix(0.38,0.16,saturate(a/0.38))*saturate((0.68-a)/0.30);
    let ab = mix(0.30,0.12,saturate(b/0.42))*saturate((0.72-b)/0.30);
    let ac = 0.1*saturate(1.0-e/0.70);
    let base = vec3f(53,48,54)/255.0;
    let under = mix(base,rgb,0.80);
    let glow = mix(mix(mix(under,primary,ac),container,ab),primary,aa);
    return vec4f(mix(under,glow,0.48),1);
}

struct Pose {
    rect: vec4f,
    tile: vec4f,
    alpha: vec4f,
    mask: vec4f,
}
@group(0) @binding(3) var masks: texture_2d<f32>;
@group(0) @binding(4) var<uniform> poses: array<Pose,64>;
struct Glyph {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    @location(1) coord: vec2f,
    @location(2) @interpolate(flat) alpha: vec4f,
    @location(3) @interpolate(flat) blur: f32,
    @location(4) secondary: f32,
}
@vertex fn glyph(@builtin(vertex_index) i:u32, @builtin(instance_index) j:u32) -> Glyph {
    let corners = array(vec2f(0,0),vec2f(1,0),vec2f(0,1),vec2f(1,0),vec2f(1,1),vec2f(0,1));
    let unit = corners[i];
    let r = poses[j];
    let p = r.rect.xy + unit*r.rect.zw;
    let uv = (r.tile.xy + unit*r.tile.zw)/vec2f(832,1280);
    return Glyph(vec4f(p*vec2f(2,-2)+vec2f(-1,1),0,1),uv,
        vec2f(unit.x*r.tile.z, (p.y-r.mask.x)/r.mask.y),r.alpha,r.mask.z,
        unit.y-select(2.0,r.mask.w,r.mask.w>0.0));
}
@fragment fn lyric(v:Glyph) -> @location(0) vec4f {
    // RGBA = unfiltered, 3px, 4.5px, 5px Gaussian alpha masks.
    let m = textureSample(masks,linear_filter,v.uv);
    let b = v.blur;
    let coverage = mix(mix(mix(m.r,m.g,saturate(b/3.0)),m.b,saturate((b-3.0)/1.5)),
        m.a,saturate((b-4.5)*2.0));
    let fade = saturate(min(v.coord.y/0.10,(0.94-v.coord.y)/0.22));
    let light = mix(v.alpha.y,v.alpha.x,select(saturate(0.5+(v.alpha.z-v.coord.x)/26.5),1.0,v.secondary>=0.0));
    return vec4f(1,1,1,fade*light*(coverage+(1.0-coverage)*v.alpha.w*m.g));
}
