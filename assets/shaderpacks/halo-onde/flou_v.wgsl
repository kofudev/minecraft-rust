// Halo et onde, passe 3 : flou gaussien vertical (9 taps) de la passe précédente (fc_input).

@fragment
fn fs_main(in: FcVertex) -> @location(0) vec4<f32> {
    let pas = vec2<f32>(0.0, fc.resolution.w * param_radius());
    var poids = array<f32, 5>(0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
    var c = fc_input_color(in.uv).rgb * poids[0];
    for (var i = 1; i < 5; i = i + 1) {
        let d = pas * f32(i);
        c = c + fc_input_color(in.uv + d).rgb * poids[i];
        c = c + fc_input_color(in.uv - d).rgb * poids[i];
    }
    return vec4<f32>(c, 1.0);
}
