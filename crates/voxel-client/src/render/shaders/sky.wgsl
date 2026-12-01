// Ciel vanilla 1.16.5 : plan de ciel à +16 blocs (couleur du ciel, brouillard linéaire 0..distance),
// plan sombre du vide à -4 sous y=63, puis objets célestes (soleil, lune, étoiles, lever/coucher).

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    fog_color: vec4<f32>,
    fog: vec4<f32>,
    sky_color: vec4<f32>,
    misc: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;

struct FsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vi: u32) -> FsOut {
    var o: FsOut;
    let uv = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    let p = uv * 2.0 - 1.0;
    o.clip = vec4<f32>(p, 0.0, 1.0);
    o.ndc = p;
    return o;
}

@fragment
fn fs_sky_plane(i: FsOut) -> @location(0) vec4<f32> {
    let far = g.inv_view_proj * vec4<f32>(i.ndc, 0.0001, 1.0);
    let dir = normalize(far.xyz / far.w);
    var color = g.fog_color.rgb;
    let fog_end = max(g.misc.x, 1.0);
    if (g.fog.z < 0.5 && g.fog.y <= 1.0) {
        // Dans la lave : le ciel est entièrement dans le brouillard.
        return vec4<f32>(color, 1.0);
    }
    if (dir.y > 0.0) {
        // Plan de ciel (skyVBO) : quads de -384 à 448 à y = +16.
        let t = 16.0 / dir.y;
        let hit = dir * t;
        if (hit.x >= -384.0 && hit.x <= 448.0 && hit.z >= -384.0 && hit.z <= 448.0) {
            var f = clamp(t / fog_end, 0.0, 1.0);
            if (g.fog.z > 0.5) {
                let d = g.fog.w * t;
                f = 1.0 - exp(-d * d);
            }
            color = mix(g.sky_color.rgb, g.fog_color.rgb, f);
        }
    } else if (g.misc.y < 0.0 && dir.y < 0.0) {
        // sky2VBO : plan noir à y = -4 quand l'œil est sous y = 63.
        let t = -4.0 / dir.y;
        let hit = dir * t;
        if (hit.x >= -448.0 && hit.x <= 384.0 && hit.z >= -384.0 && hit.z <= 448.0) {
            let f = clamp(t / fog_end, 0.0, 1.0);
            color = mix(vec3<f32>(0.0), g.fog_color.rgb, f);
        }
    }
    return vec4<f32>(color, 1.0);
}

// Objets célestes : position (relative à l'œil), UV, couleur RGBA.
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var tex_sampler: sampler;

struct OIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct OOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_object(v: OIn) -> OOut {
    var o: OOut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    return o;
}

@fragment
fn fs_object(i: OOut) -> @location(0) vec4<f32> {
    return textureSample(tex, tex_sampler, i.uv) * i.color;
}

// Nuages (renderClouds 1.16.5) : texture environment/clouds en répétition, test alpha 0.1,
// brouillard du terrain. Rendu « fancy » en deux passes (profondeur puis couleur).
fn cloud_fog(c: vec3<f32>, dist: f32) -> vec3<f32> {
    var f: f32;
    if (g.fog.z > 0.5) {
        let d = g.fog.w * dist;
        f = 1.0 - exp(-d * d);
    } else {
        f = clamp((dist - g.fog.x) / max(g.fog.y - g.fog.x, 0.0001), 0.0, 1.0);
    }
    return mix(c, g.fog_color.rgb, f);
}

struct CloudOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) dist: f32,
};

@vertex
fn vs_cloud(v: OIn) -> CloudOut {
    var o: CloudOut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    o.dist = length(v.pos);
    return o;
}

@fragment
fn fs_cloud(i: CloudOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, tex_sampler, i.uv) * i.color;
    if (c.a <= 0.1) {
        discard;
    }
    return vec4<f32>(cloud_fog(c.rgb, i.dist), c.a);
}
