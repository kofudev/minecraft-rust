// Entités : texture × couleur × lightmap × éclairage diffus de niveau (RenderHelper 1.16.5 :
// 2 lumières directionnelles, puissance 0.6, ambiante 0.4), surimpression rouge de dégâts, brouillard.

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    fog_color: vec4<f32>,
    fog: vec4<f32>,
    sky_color: vec4<f32>,
    misc: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var tex_sampler: sampler;
@group(2) @binding(0) var lightmap: texture_2d<f32>;
@group(2) @binding(1) var lightmap_sampler: sampler;

struct EIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) normal: vec4<f32>,
    @location(4) light: vec4<u32>,
};

struct EOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) lm: vec2<f32>,
    @location(3) diffuse: f32,
    @location(4) dist: f32,
    @location(5) @interpolate(flat) hurt: u32,
};

@vertex
fn vs_main(v: EIn) -> EOut {
    var o: EOut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    o.lm = (vec2<f32>(v.light.xy) + 8.0) / 256.0;
    var d = 1.0;
    let n = v.normal.xyz;
    if (dot(n, n) > 0.25) {
        let l0 = normalize(vec3<f32>(0.2, 1.0, -0.7));
        let l1 = normalize(vec3<f32>(-0.2, 1.0, 0.7));
        let nn = normalize(n);
        d = min(1.0, (max(0.0, dot(nn, l0)) + max(0.0, dot(nn, l1))) * 0.6 + 0.4);
    }
    o.diffuse = d;
    o.dist = length(v.pos);
    o.hurt = v.light.z;
    return o;
}

fn fog(c: vec3<f32>, dist: f32) -> vec3<f32> {
    var f: f32;
    if (g.fog.z > 0.5) {
        let d = g.fog.w * dist;
        f = 1.0 - exp(-d * d);
    } else {
        f = clamp((dist - g.fog.x) / max(g.fog.y - g.fog.x, 0.0001), 0.0, 1.0);
    }
    return mix(c, g.fog_color.rgb, f);
}

fn shade(i: EOut) -> vec4<f32> {
    var c = textureSample(tex, tex_sampler, i.uv) * i.color;
    if (i.hurt == 1u) {
        c = vec4<f32>(mix(vec3<f32>(1.0, 0.0, 0.0), c.rgb, 0.7), c.a);
    }
    let lm = textureSample(lightmap, lightmap_sampler, i.lm).rgb;
    return vec4<f32>(c.rgb * i.diffuse * lm, c.a);
}

@fragment
fn fs_cutout(i: EOut) -> @location(0) vec4<f32> {
    let c = shade(i);
    if (c.a < 0.1) {
        discard;
    }
    return vec4<f32>(fog(c.rgb, i.dist), 1.0);
}

@fragment
fn fs_translucent(i: EOut) -> @location(0) vec4<f32> {
    let c = shade(i);
    if (c.a < 0.004) {
        discard;
    }
    return vec4<f32>(fog(c.rgb, i.dist), c.a);
}
