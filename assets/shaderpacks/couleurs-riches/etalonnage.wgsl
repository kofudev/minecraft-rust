// Couleurs riches : étalonnage filmique en une seule passe (pack d'exemple original de Ferrocube).
// Entrées utilisées : fc_scene (image du monde), paramètres param_*().

// Courbe filmique : approximation rationnelle de la courbe ACES (K. Narkowicz, 2015).
fn courbe_filmique(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: FcVertex) -> @location(0) vec4<f32> {
    let scene = fc_scene_color(in.uv).rgb;
    // L'image du jeu est en « gamma » : on repasse en linéaire pour exposer et compresser.
    var lin = pow(max(scene, vec3<f32>(0.0)), vec3<f32>(2.2)) * param_exposure() * 1.6;
    lin = courbe_filmique(lin);
    var c = pow(lin, vec3<f32>(1.0 / 2.2));
    // Contraste autour du gris moyen.
    c = (c - vec3<f32>(0.5)) * param_contrast() + vec3<f32>(0.5);
    // Saturation (luminance conservée).
    let l = fc_luma(c);
    c = mix(vec3<f32>(l), c, param_saturation());
    // Virage : hautes lumières chaudes, ombres légèrement bleutées.
    let w = param_warmth();
    let hautes = smoothstep(0.35, 1.0, l);
    c = c + w * (hautes * vec3<f32>(0.06, 0.02, -0.05) + (1.0 - hautes) * vec3<f32>(-0.02, 0.0, 0.035));
    return vec4<f32>(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
