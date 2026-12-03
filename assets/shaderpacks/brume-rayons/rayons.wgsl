// Brume et rayons, passe 1 (demi-résolution) : rayons de soleil par diffusion radiale à l'écran.
// Chaque pixel marche vers la position du soleil à l'écran et compte les pixels de ciel
// (profondeur nulle) rencontrés : le relief masque la lumière et dessine des faisceaux.

fn couleur_soleil(hauteur: f32) -> vec3<f32> {
    // Orangé au lever/coucher, blanc chaud à midi.
    return mix(vec3<f32>(1.0, 0.55, 0.25), vec3<f32>(1.0, 0.93, 0.78), smoothstep(0.0, 0.45, hauteur));
}

@fragment
fn fs_main(in: FcVertex) -> @location(0) vec4<f32> {
    if (fc_dimension() != 0 || fc_underwater() || fc_in_lava()) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    var dir = fc.sun_dir.xyz;
    var force = 1.0;
    var teinte = couleur_soleil(dir.y);
    if (dir.y < -0.05) {
        // La nuit : faibles rayons bleutés de la lune (opposée au soleil).
        dir = -dir;
        force = 0.18;
        teinte = vec3<f32>(0.55, 0.65, 1.0);
    }
    let s = fc_project_dir(dir);
    if (s.z <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let n = 40;
    let pas = (s.xy - in.uv) * param_ray_length() / f32(n);
    var uv = in.uv;
    var somme = 0.0;
    var poids = 1.0;
    var total = 0.0;
    for (var i = 0; i < n; i = i + 1) {
        uv = uv + pas;
        let dedans = all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0));
        let ciel = select(0.0, 1.0, dedans && fc_is_sky(uv));
        somme = somme + ciel * poids;
        total = total + poids;
        poids = poids * 0.96;
    }
    var r = somme / max(total, 0.0001);
    // Atténuation avec la distance au soleil à l'écran (rapport d'aspect corrigé).
    let aspect = fc.scene_size.x * fc.scene_size.w;
    let d = length((in.uv - s.xy) * vec2<f32>(aspect, 1.0));
    r = r * exp(-d * 1.6);
    // Soleil sous l'horizon, pluie : moins de rayons.
    let horizon = smoothstep(-0.05, 0.12, dir.y);
    r = r * force * horizon * (1.0 - 0.85 * fc_rain()) * max(fc_sun_brightness(), 0.25);
    return vec4<f32>(teinte * r, 1.0);
}
