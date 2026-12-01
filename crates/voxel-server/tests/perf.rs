//! Mesure de la durée de tick (exécuter en release) :
//! `cargo test -p voxel-server --release --test perf -- --ignored --nocapture`
use rustc_hash::FxHashMap;
use std::time::Instant;
use voxel_core::{Chunk, ChunkPos, GameMode};
use voxel_game::physics::{tick_player, Abilities, MoveInput, PlayerBody};
use voxel_net::{C2S, S2C};
use voxel_server::{ClientLink, Server, ServerOptions, WorldSettings};

struct Bot {
    link: ClientLink,
    world: FxHashMap<ChunkPos, Chunk>,
    body: Option<PlayerBody>,
    yaw: f32,
}

impl Bot {
    fn step(&mut self) {
        while let Ok(m) = self.link.rx.try_recv() {
            match m {
                S2C::Login(l) => {
                    let mut b = PlayerBody::new(l.pos);
                    b.yaw = self.yaw;
                    self.body = Some(b);
                }
                S2C::ChunkData { pos, data } => {
                    if let Ok(raw) = lz4_flex::decompress_size_prepended(&data) {
                        if let Ok(c) = Chunk::decode(pos, &raw) {
                            self.world.insert(pos, c);
                        }
                    }
                }
                S2C::UnloadChunk { pos } => {
                    self.world.remove(&pos);
                }
                S2C::BlockUpdate { pos, state } => {
                    if let Some(c) = self.world.get_mut(&pos.chunk()) {
                        c.set_at(pos, state);
                    }
                }
                S2C::PlayerPosition { pos, teleport_id, .. } => {
                    if let Some(b) = self.body.as_mut() {
                        b.pos = pos;
                        b.vel = glam::DVec3::ZERO;
                    }
                    let _ = self.link.tx.send(C2S::TeleportAck { id: teleport_id });
                }
                _ => {}
            }
        }
        let Some(b) = self.body.as_mut() else { return };
        if !self.world.contains_key(&ChunkPos::from_world(b.pos)) {
            return;
        }
        let input = MoveInput { forward: 1.0, jump: b.horizontal_collision, ..Default::default() };
        let mut ab = Abilities::default();
        tick_player(&self.world, b, &input, &mut ab);
        let _ = self.link.tx.send(C2S::Move { pos: b.pos, yaw: b.yaw, pitch: 0.0, on_ground: b.on_ground });
    }
}

fn measure(players: usize) -> (f64, f64, f64, usize) {
    let dir = std::env::temp_dir().join(format!("fc-perf-{players}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let settings = WorldSettings { seed: Some(20261201), game_mode: GameMode::Survival, ..Default::default() };
    let opts = ServerOptions { view_distance: 8, ..Default::default() };
    let mut srv = Server::open(&dir, &settings, opts).unwrap();
    let mut bots: Vec<Bot> = (0..players)
        .map(|i| Bot {
            link: srv.connect_local(&format!("Bot{i}"), 8).unwrap(),
            world: FxHashMap::default(),
            body: None,
            yaw: 270.0 - i as f32 * 90.0,
        })
        .collect();
    // Chargement initial (génération asynchrone) : 15 s simulées au rythme réel.
    let warm = Instant::now();
    for _ in 0..300 {
        let t = Instant::now();
        srv.tick_once();
        for b in &mut bots {
            b.step();
        }
        let e = t.elapsed();
        if e < std::time::Duration::from_millis(50) {
            std::thread::sleep(std::time::Duration::from_millis(50) - e);
        }
    }
    let _ = warm;
    srv.stats.durations_us.clear();
    // 60 s de marche (1200 ticks) à 20 Hz réels.
    for _ in 0..1200 {
        let t = Instant::now();
        srv.tick_once();
        for b in &mut bots {
            b.step();
        }
        let e = t.elapsed();
        if e < std::time::Duration::from_millis(50) {
            std::thread::sleep(std::time::Duration::from_millis(50) - e);
        }
    }
    let (p50, p95, max) = srv.stats.percentiles();
    let loaded = srv.level(voxel_core::Dimension::Overworld).map(|l| l.chunks.len()).unwrap_or(0);
    drop(bots);
    srv.shutdown();
    drop(srv);
    let _ = std::fs::remove_dir_all(&dir);
    (p50, p95, max, loaded)
}

#[test]
#[ignore]
fn tick_time_one_and_two_players() {
    for n in [1, 2] {
        let (p50, p95, max, loaded) = measure(n);
        println!("PERF joueurs={n} vue=8 marche 60 s : tick p50={p50:.3} ms p95={p95:.3} ms max={max:.3} ms, chunks chargés={loaded}");
        assert!(p95 < 50.0, "p95 doit rester sous 50 ms");
    }
}
