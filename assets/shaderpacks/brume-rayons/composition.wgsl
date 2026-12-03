// Brume et rayons, passe 2 (pleine résolution) : brume de hauteur intégrée le long du rayon de vue,
// éclairée du côté du soleil, puis ajout des rayons de la passe 1 (fc_input).

fn densite(y: f32) -> f32 {
    // Dense sous l'altitude choisie, décroît exponentiellement au-dessus.
    return exp(-max(y - param_fog_height(), 0.0) / 16.0);
}

@fragment
fn fs_main(in: FcVertex) -> @location(0) vec4<f32> {
    var c = fc_scene_color(in.uv).rgb;
    let rayons = fc_input_color(in.uv).rgb;
    let dehors = fc_dimension() == 0 && !fc_underwater() && !fc_in_lava();
    if (dehors && !fc_is_sky(in.uv)) {
        let v = fc_view_pos(in.uv);
        let dist = length(v);
        // Intégration numérique (8 pas) de la densité le long du rayon.
        var integ = 0.0;
        for (var i = 0; i < 8; i = i + 1) {
            let t = (f32(i) + 0.5) / 8.0;
            integ = integ + densite(fc.camera_pos.y + v.y * t);
        }
        integ = integ / 8.0 * dist;
        // La brume s'efface sous terre (grottes) et s'épaissit sous la pluie.
        let surface = smoothstep(40.0, 58.0, fc.camera_pos.y);
        let k = 0.015 * param_density() * (1.0 + 1.5 * fc_rain()) * surface;
        let quantite = clamp(1.0 - exp(-integ * k), 0.0, 0.85);
        // Couleur : brouillard vanilla, éclairci en direction du soleil.
        let vd = v / max(dist, 0.0001);
        let face_soleil = pow(max(dot(vd, fc.sun_dir.xyz), 0.0), 6.0) * smoothstep(-0.05, 0.15, fc.sun_dir.y);
        let lumiere = vec3<f32>(1.0, 0.85, 0.6) * fc_sun_brightness();
        let teinte = mix(fc.fog_color.rgb, lumiere, face_soleil * 0.6);
        c = mix(c, teinte, quantite);
    }
    c = c + rayons * param_rays() * 0.9;
    return vec4<f32>(min(c, vec3<f32>(1.0)), 1.0);
}
