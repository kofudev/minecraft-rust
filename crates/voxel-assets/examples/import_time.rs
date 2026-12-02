//! Mesure du chargement d'un pack importé : `cargo run -p voxel-assets --release --example import_time -- <dossier>`.
fn main() {
    let root = std::env::args().nth(1).expect("dossier du pack (contenant assets/minecraft)");
    let t = std::time::Instant::now();
    let a = voxel_assets::Assets::load(&voxel_assets::LoadOptions { imported_root: Some(root.into()) });
    println!("{:?} chargé en {:.0} ms ({} textures)", a.source, t.elapsed().as_secs_f64() * 1000.0, a.textures.len());
}
