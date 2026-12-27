struct Params { rect:vec4f, sigma:f32, corner:f32, opacity:f32, saturation:f32, clip:vec4f }
@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var linear_sampler:sampler;
@group(0) @binding(2) var<uniform> p:Params;
@group(0) @binding(3) var blurred:texture_2d<f32>;
struct V { @builtin(position) pos:vec4f, @location(0) uv:vec2f }
@vertex fn fullscreen(@builtin(vertex_index) i:u32)->V {
    let uv=vec2f(f32((i<<1u)&2u),f32(i&2u));
    return V(vec4f(uv*vec2f(2,-2)+vec2f(-1,1),0,1),uv);
}
fn sample_at(uv:vec2f)->vec4f {
    return textureSampleLevel(source,linear_sampler,uv,0.);
}
@fragment fn reduce(v:V)->@location(0) vec4f {
    let d=1./vec2f(textureDimensions(source));
    var total=vec4f(0.);
    for(var i=0;i<16;i++){
        total+=sample_at(v.uv+(vec2f(f32(i%4),f32(i/4))*2.-3.)*d);
    }
    return total/16.;
}
fn gaussian(uv:vec2f,axis:vec2f)->vec4f {
    let d=axis/vec2f(textureDimensions(source))*(p.sigma/32.);
    var total=sample_at(uv);
    var norm=1.;
    for(var i=1;i<=12;i++){
        let weight=exp(-f32(i*i)/32.);
        total+=(sample_at(uv+d*f32(i))+sample_at(uv-d*f32(i)))*weight;
        norm+=2.*weight;
    }
    return total/norm;
}
@fragment fn horizontal(v:V)->@location(0) vec4f {return gaussian(v.uv,vec2f(1,0));}
@fragment fn vertical(v:V)->@location(0) vec4f {return gaussian(v.uv,vec2f(0,1));}
@fragment fn composite(v:V)->@location(0) vec4f {
    let raw=textureLoad(source,vec2i(v.pos.xy),0);
    let half_size=p.rect.zw*.5;
    let q=abs(v.pos.xy-p.rect.xy-half_size)-half_size+p.corner;
    let dist=length(max(q,vec2f(0.)))+min(max(q.x,q.y),0.)-p.corner;
    if(dist>=.5 || any(v.pos.xy<p.clip.xy) || any(v.pos.xy>=p.clip.xy+p.clip.zw)){return raw;}
    let b=textureSampleLevel(blurred,linear_sampler,v.uv,0.);
    let y=dot(b.rgb,vec3f(.213,.715,.072));
    return mix(raw,vec4f(clamp(mix(vec3f(y),b.rgb,p.saturation),vec3f(0.),vec3f(b.a)),b.a),
               clamp(.5-dist,0.,1.)*p.opacity);
}
