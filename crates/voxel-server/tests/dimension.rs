//! Transfert de dimension réel : `/dimension` (serveur intégré), Respawn + chunks + PlayerPosition,
//! portail de retour créé puis retrouvé, plateforme de l'End, mort dans le Nether.
use glam::DVec3;
use rustc_hash::FxHashMap;
use std::time::{Duration, Instant};
use voxel_core::{registry, BlockPos, Chunk, ChunkPos, Dimension, GameMode};
use voxel_net::{C2S, S2C};
use voxel_server::{start_integrated, ClientLink, WorldSettings};

struct Client {
    link: ClientLink,
    dim: Dimension,
    chunks: FxHashMap<ChunkPos, Chunk>,
    pos: DVec3,
    respawns: Vec<Dimension>,
    logged: bool,
}

impl Client {
    fn handle(&mut self, m: S2C) {
        match m {
            S2C::Login(l) => {
                self.pos = l.pos;
                self.dim = l.dimension;
                self.logged = true;
            }
            S2C::Respawn { dimension, .. } => {
                self.dim = dimension;
                self.chunks.clear();
                self.respawns.push(dimension);
            }
            S2C::ChunkData { pos, data } => {
                let raw = lz4_flex::decompress_size_prepended(&data).expect("lz4");
                self.chunks.insert(pos, Chunk::decode(pos, &raw).expect("chunk"));
            }
            S2C::UnloadChunk { pos } => {
                self.chunks.remove(&pos);
            }
            S2C::PlayerPosition { pos, teleport_id, .. } => {
                self.pos = pos;
                let _ = self.link.tx.send(C2S::TeleportAck { id: teleport_id });
            }
            _ => {}
        }
    }
    fn wait(&mut self, secs: u64, pred: impl Fn(&Client) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            if let Ok(m) = self.link.rx.recv_timeout(Duration::from_millis(20)) {
                self.handle(m);
            }
            if pred(self) {
                return true;
            }
        }
        pred(self)
    }
    fn block(&self, p: BlockPos) -> Option<u16> {
        self.chunks.get(&p.chunk()).map(|c| c.get_at(p))
    }
    fn go(&mut self, name: &str) -> bool {
        let n = self.respawns.len();
        self.link.tx.send(C2S::Chat { text: format!("/dimension {name}") }).unwrap();
        let ok = self.wait(40, |c| c.respawns.len() > n && c.chunks.contains_key(&ChunkPos::from_world(c.pos)));
        if !ok {
            eprintln!("go {name}: respawns={:?} dim={:?} pos={:?} chunks={}", self.respawns, self.dim, self.pos, self.chunks.len());
        }
        ok
    }
}

#[test]
fn dimension_transfers_portals_and_end_platform() {
    let dir = std::env::temp_dir().join(format!("fc-dim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = WorldSettings {
        name: "Dim".into(),
        seed: Some(777),
        game_mode: GameMode::Creative,
        username: "Eve".into(),
        view_distance: 3,
        ..Default::default()
    };
    let (srv, link) = start_integrated(&dir, settings).expect("solo");
    let mut c = Client { link, dim: Dimension::Overworld, chunks: FxHashMap::default(), pos: DVec3::ZERO, respawns: vec![], logged: false };
    assert!(c.wait(20, |c| c.logged));
    assert!(c.wait(60, |c| c.chunks.contains_key(&ChunkPos::from_world(c.pos))));
    let ow_start = c.pos;

    // Overworld -> Nether : Respawn, chunks de la nouvelle dimension, position convertie (÷8).
    assert!(c.go("the_nether"), "arrivée dans le Nether");
    assert_eq!(c.dim, Dimension::Nether);
    let portal = registry().default_state("nether_portal");
    let nether_in = BlockPos::from_vec(c.pos);
    assert!((c.pos.x - ow_start.x / 8.0).abs() < 40.0 && (c.pos.z - ow_start.z / 8.0).abs() < 40.0, "{:?} vs {:?}", c.pos, ow_start);
    let in_portal = (0..2).any(|y| {
        [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dz)| {
            c.block(nether_in.offset(*dx, y, *dz)).map(|s| registry().block_id_of(s) == registry().block_id_of(portal)).unwrap_or(false)
        })
    });
    assert!(in_portal, "arrivée dans un portail créé");
    let nether_pos = c.pos;

    // Nether -> Overworld : un portail est créé près de x*8.
    assert!(c.go("overworld"));
    assert_eq!(c.dim, Dimension::Overworld);
    // Retour dans le Nether : le portail créé est retrouvé (même position d'arrivée).
    assert!(c.go("the_nether"));
    assert!((c.pos - nether_pos).length() < 0.01, "portail retrouvé : {:?} vs {:?}", c.pos, nether_pos);

    // End : plateforme d'obsidienne 5x5 en (100,49,0) pour un joueur (`ServerPlayerEntity.func_242110_a`),
    // 3 blocs d'air au-dessus, arrivée en (100.5, 50, 0.5).
    assert!(c.go("the_end"));
    assert_eq!(c.dim, Dimension::End);
    assert!((c.pos.x - 100.5).abs() < 0.01 && (c.pos.z - 0.5).abs() < 0.01);
    assert!(c.wait(30, |c| c.block(BlockPos::new(98, 49, -2)).is_some() && c.block(BlockPos::new(102, 49, 2)).is_some()));
    let obs = registry().default_state("obsidian");
    for x in 98..=102 {
        for z in -2..=2 {
            assert_eq!(c.block(BlockPos::new(x, 49, z)), Some(obs), "{x},{z}");
            for y in 50..=52 {
                assert_eq!(c.block(BlockPos::new(x, y, z)), Some(0));
            }
        }
    }
    // Retour par /dimension overworld puis mort dans le Nether -> réapparition en Overworld.
    assert!(c.go("the_nether"));
    c.link.tx.send(C2S::Chat { text: "/kill".into() }).unwrap();
    assert!(c.wait(10, |_| false) || true);
    let n = c.respawns.len();
    c.link.tx.send(C2S::Respawn).unwrap();
    assert!(c.wait(60, |c| c.respawns.len() > n && c.chunks.contains_key(&ChunkPos::from_world(c.pos))));
    assert_eq!(c.dim, Dimension::Overworld);
    drop(c);
    srv.shutdown().expect("arrêt");
    assert!(dir.join("DIM-1").join("poi.json").exists(), "index de portails persisté");
    assert!(dir.join("DIM-1").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
