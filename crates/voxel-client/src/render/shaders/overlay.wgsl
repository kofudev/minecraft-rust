// Contour du bloc visé (lignes épaisses en espace écran) et étapes de casse (décalque multiplicatif).

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    fog_color: vec4<f32>,
    fog: vec4<f32>,
    sky_color: vec4<f32>,
    misc: vec4<f32>,
    // largeur, hauteur, 1/largeur, 1/hauteur
    viewport: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;

struct LIn {
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    // x = côté (-1/1), y = extrémité (0 = a, 1 = b), z = demi-largeur en pixels,
    // w = alpha (< 1 : noir translucide) ou 1 + couleur (1 rouge, 2 jaune, 3 bleu, 4 blanc) pour le debug F3
    @location(2) p: vec4<f32>,
};

struct LOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) alpha: f32,
    @location(1) color: vec3<f32>,
};

@vertex
fn vs_line(v: LIn) -> LOut {
    // VIEW_OFFSET_Z_LAYERING vanilla : légère mise à l'échelle vers la caméra.
    var ca = g.view_proj * vec4<f32>(v.a * 0.99975586, 1.0);
    var cb = g.view_proj * vec4<f32>(v.b * 0.99975586, 1.0);
    let eps = 0.06;
    if (ca.w < eps) {
        ca = mix(ca, cb, (eps - ca.w) / (cb.w - ca.w));
    }
    if (cb.w < eps) {
        cb = mix(cb, ca, (eps - cb.w) / (ca.w - cb.w));
    }
    let sa = ca.xy / ca.w * g.viewport.xy;
    let sb = cb.xy / cb.w * g.viewport.xy;
    var dir = sb - sa;
    if (length(dir) < 1e-4) {
        dir = vec2<f32>(1.0, 0.0);
    }
    let n = normalize(vec2<f32>(-dir.y, dir.x));
    let c = select(ca, cb, v.p.y > 0.5);
    var o: LOut;
    let off = n * v.p.x * v.p.z * 2.0 * g.viewport.zw * c.w;
    o.clip = vec4<f32>(c.xy + off, c.z, c.w);
    if (v.p.w >= 1.0) {
        let k = i32(v.p.w);
        o.alpha = 1.0;
        o.color = select(select(select(vec3<f32>(1.0, 1.0, 1.0), vec3<f32>(0.25, 0.25, 1.0), k == 3), vec3<f32>(1.0, 1.0, 0.0), k == 2), vec3<f32>(1.0, 0.0, 0.0), k == 1);
    } else {
        o.alpha = v.p.w;
        o.color = vec3<f32>(0.0, 0.0, 0.0);
    }
    return o;
}

@fragment
fn fs_line(i: LOut) -> @location(0) vec4<f32> {
    return vec4<f32>(i.color, i.alpha);
}

@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var tex_sampler: sampler;

struct CIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

struct COut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_crumble(v: CIn) -> COut {
    var o: COut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.uv = v.uv;
    return o;
}

@fragment
fn fs_crumble(i: COut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, tex_sampler, i.uv);
    if (c.a < 0.004) {
        discard;
    }
    return c;
}
