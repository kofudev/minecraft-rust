// Terrain : texture d'atlas × couleur de sommet (teinte, ombrage, AO) × lightmap, puis brouillard
// (fixed-function vanilla 1.16.5 : linéaire, ou EXP2 sous l'eau).

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    fog_color: vec4<f32>,
    // x = début, y = fin, z = mode (0 linéaire, 1 exp2), w = densité
    fog: vec4<f32>,
    sky_color: vec4<f32>,
    // x = distance de fin du brouillard du ciel, y = hauteur œil - 63 (vide), z = temps (s), w = alpha test
    misc: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var atlas: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;
@group(1) @binding(2) var lightmap: texture_2d<f32>;
@group(1) @binding(3) var lightmap_sampler: sampler;

struct VIn {
    @location(0) pos: vec4<i32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) light: vec4<u32>,
    @location(4) origin: vec3<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) lm: vec2<f32>,
    @location(3) dist: f32,
};

@vertex
fn vs_main(v: VIn) -> VOut {
    var o: VOut;
    let p = vec3<f32>(v.pos.xyz) / 1024.0 + v.origin;
    o.clip = g.view_proj * vec4<f32>(p, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    // Coordonnées de lightmap vanilla : (lumière×16 + 8) / 256.
    o.lm = (vec2<f32>(v.light.xy) + 8.0) / 256.0;
    o.dist = length(p);
    return o;
}

fn apply_fog(c: vec4<f32>, dist: f32) -> vec4<f32> {
    var f: f32;
    if (g.fog.z > 0.5) {
        let d = g.fog.w * dist;
        f = 1.0 - exp(-d * d);
    } else {
        f = clamp((dist - g.fog.x) / max(g.fog.y - g.fog.x, 0.0001), 0.0, 1.0);
    }
    return vec4<f32>(mix(c.rgb, g.fog_color.rgb, f), c.a);
}

fn shade(tex: vec4<f32>, i: VOut) -> vec4<f32> {
    let lm = textureSample(lightmap, lightmap_sampler, i.lm);
    return tex * i.color * vec4<f32>(lm.rgb, 1.0);
}

@fragment
fn fs_solid(i: VOut) -> @location(0) vec4<f32> {
    let c = shade(textureSample(atlas, atlas_sampler, i.uv), i);
    return apply_fog(vec4<f32>(c.rgb, 1.0), i.dist);
}

@fragment
fn fs_cutout_mipped(i: VOut) -> @location(0) vec4<f32> {
    let c = shade(textureSample(atlas, atlas_sampler, i.uv), i);
    if (c.a < 0.5) {
        discard;
    }
    return apply_fog(vec4<f32>(c.rgb, 1.0), i.dist);
}

@fragment
fn fs_cutout(i: VOut) -> @location(0) vec4<f32> {
    let c = shade(textureSampleLevel(atlas, atlas_sampler, i.uv, 0.0), i);
    if (c.a < 0.5) {
        discard;
    }
    return apply_fog(vec4<f32>(c.rgb, 1.0), i.dist);
}

@fragment
fn fs_translucent(i: VOut) -> @location(0) vec4<f32> {
    let c = shade(textureSample(atlas, atlas_sampler, i.uv), i);
    if (c.a < 0.004) {
        discard;
    }
    return apply_fog(c, i.dist);
}
