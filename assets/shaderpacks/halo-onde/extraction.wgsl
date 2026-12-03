// Halo et onde, passe 1 (demi-résolution) : extraction des zones lumineuses avec un genou doux.

@fragment
fn fs_main(in: FcVertex) -> @location(0) vec4<f32> {
    // Moyenne de 4 échantillons décalés d'un demi-texel de la scène (réduction propre).
    let o = fc.scene_size.zw * 0.5;
    var c = fc_scene_color(in.uv + vec2<f32>(-o.x, -o.y)).rgb;
    c = c + fc_scene_color(in.uv + vec2<f32>(o.x, -o.y)).rgb;
    c = c + fc_scene_color(in.uv + vec2<f32>(-o.x, o.y)).rgb;
    c = c + fc_scene_color(in.uv + vec2<f32>(o.x, o.y)).rgb;
    c = c * 0.25;
    let seuil = param_threshold();
    let l = fc_luma(c);
    let genou = 0.15;
    let x = clamp(l - seuil + genou, 0.0, 2.0 * genou);
    let doux = x * x / (4.0 * genou + 0.00001);
    let gain = max(doux, l - seuil) / max(l, 0.0001);
    return vec4<f32>(c * gain, 1.0);
}
