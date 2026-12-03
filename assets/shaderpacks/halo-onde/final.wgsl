// Halo et onde, passe 4 (finale) : ondulation sous l'eau, ajout du halo (fc_input) et vignette.

@fragment
fn fs_main(in: FcVertex) -> @location(0) vec4<f32> {
    var uv = in.uv;
    if (fc_underwater()) {
        // Deux ondes croisées qui avancent avec le temps ; bords atténués pour ne pas lire hors image.
        let t = fc_time();
        let bord = smoothstep(0.0, 0.06, min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y)));
        let a = 0.0035 * param_wave() * bord;
        uv = uv + a * vec2<f32>(sin(uv.y * 38.0 + t * 2.1), cos(uv.x * 31.0 + t * 1.7));
    }
    var c = fc_scene_color(uv).rgb;
    let halo = fc_input_color(uv).rgb;
    // Addition « écran » : éclaircit sans brûler les blancs.
    c = 1.0 - (1.0 - c) * (1.0 - halo * param_bloom());
    // Vignette elliptique douce.
    let p = (in.uv - 0.5) * vec2<f32>(fc.scene_size.x * fc.scene_size.w, 1.0);
    let v = 1.0 - param_vignette() * smoothstep(0.35, 1.0, length(p) * 1.25);
    c = c * v;
    if (fc_underwater()) {
        // Léger reflet bleu-vert qui ondule.
        c = c * (0.94 + 0.06 * sin(fc_time() * 1.3 + uv.y * 9.0)) * vec3<f32>(0.92, 1.0, 1.04);
    }
    return vec4<f32>(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
