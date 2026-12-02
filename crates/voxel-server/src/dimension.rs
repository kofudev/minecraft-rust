//! Changement de dimension côté serveur : file de transferts en attente de chargement des chunks de
//! destination (jetons de chunk), recherche/création du portail, plateforme de l'End, `S2C::Respawn`
//! puis flux de chunks de la nouvelle dimension. Persistance de l'index de portails (`poi.json`).
//!
//! Retour de l'End : le portail de sortie n'existe pas (pas de dragon) ; on revient par la mort
//! (réapparition en Overworld) ou par `/dimension overworld`.
use crate::server::{respawn_point, Server};
use std::path::Path;
use voxel_core::glam::DVec3;
use voxel_core::{BlockPos, ChunkPos, Dimension};
use voxel_game::portal::{self, PortalIndex, PortalKind, PortalRect, PortalRequest};
use voxel_net::{EntityId, S2C};

/// Transfert en cours pour un joueur.
pub struct Pending {
    pub id: EntityId,
    pub req: PortalRequest,
    pub since: u64,
}

enum Step {
    Wait,
    Done,
}

/// Délai maximal d'attente des chunks (ticks) avant abandon.
const TIMEOUT: u64 = 1200;

pub fn load_poi(dir: &Path, dim: Dimension) -> PortalIndex {
    let path = crate::storage::dimension_dir(dir, dim).join("poi.json");
    match std::fs::read(&path) {
        Ok(b) => match serde_json::from_slice::<Vec<[i32; 3]>>(&b) {
            Ok(l) => PortalIndex::from_list(&l),
            Err(e) => {
                log::error!("{} illisible ({e}) : index de portails vide", path.display());
                PortalIndex::default()
            }
        },
        Err(_) => PortalIndex::default(),
    }
}

pub fn save_poi(dir: &Path, dim: Dimension, idx: &PortalIndex) {
    let d = crate::storage::dimension_dir(dir, dim);
    let path = d.join("poi.json");
    if idx.is_empty() && !path.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(&d);
    match serde_json::to_vec(&idx.to_list()) {
        Ok(data) => {
            if let Err(e) = crate::storage::write_atomic(&path, &data) {
                log::error!("poi.json : {e}");
            }
        }
        Err(e) => log::error!("poi.json : {e}"),
    }
}

impl Server {
    /// Prend les demandes des joueurs et fait avancer les transferts.
    pub(crate) fn process_portals(&mut self) {
        for s in &self.sessions {
            if let Some(req) = s.p.portal.request {
                if !self.transfers.iter().any(|t| t.id == s.p.id) {
                    self.transfers.push(Pending { id: s.p.id, req, since: self.tick });
                }
            }
        }
        let list = std::mem::take(&mut self.transfers);
        for t in list {
            let Some(si) = self.sessions.iter().position(|s| s.p.id == t.id) else { continue };
            if self.sessions[si].p.portal.request.is_none() {
                continue;
            }
            if self.tick.saturating_sub(t.since) > TIMEOUT {
                log::warn!("transfert de dimension abandonné (chunks non chargés)");
                self.sessions[si].p.portal.request = None;
                continue;
            }
            if matches!(self.step(si, &t), Step::Wait) {
                self.transfers.push(t);
            }
        }
    }

    /// Réserve les chunks `cs` de `dim` ; vrai si tous sont déjà chargés.
    fn want(&mut self, dim: Dimension, cs: &[ChunkPos]) -> bool {
        let tick = self.tick;
        let Some(w) = self.worlds.get_mut(&dim) else { return false };
        let mut all = true;
        for cp in cs {
            if !w.level.chunks.contains_key(cp) {
                all = false;
            }
            if w.tickets.insert(*cp, tick + 60).is_none() && !w.level.chunks.contains_key(cp) {
                w.wanted_dirty = true;
            }
        }
        all
    }

    fn step(&mut self, si: usize, t: &Pending) -> Step {
        let (src, pos, yaw, dead) = {
            let p = &self.sessions[si].p;
            (p.dimension, p.body.pos, p.body.yaw, p.dead)
        };
        let dest = t.req.dest;
        if dest == src && !dead {
            self.sessions[si].p.portal.request = None;
            return Step::Done;
        }
        // Retour en Overworld depuis l'End / réapparition : point d'apparition du joueur.
        if dest == Dimension::Overworld && (dead || src == Dimension::End || t.req.kind == PortalKind::Respawn) {
            let target = self.sessions[si].p.spawn.unwrap_or_else(|| self.meta.spawn_pos());
            if !self.want(Dimension::Overworld, &portal::chunk_box(target, 4)) {
                return Step::Wait;
            }
            let spawn = respawn_point(&self.worlds[&Dimension::Overworld].level, &self.sessions[si].p, &self.meta);
            if dead {
                let p = &mut self.sessions[si].p;
                p.dimension = Dimension::Overworld;
                p.portal = Default::default();
                p.respawn(spawn);
                self.reset_stream(si, src, Dimension::Overworld);
            } else {
                self.finish(si, src, dest, spawn, yaw);
            }
            return Step::Done;
        }
        if dest == Dimension::End {
            if !self.want(Dimension::End, &portal::chunk_box(portal::END_SPAWN, 6)) {
                return Step::Wait;
            }
            portal::make_end_platform(&mut self.worlds.get_mut(&Dimension::End).unwrap().level);
            let at = DVec3::new(portal::END_SPAWN.x as f64 + 0.5, portal::END_SPAWN.y as f64, portal::END_SPAWN.z as f64 + 0.5);
            self.finish(si, src, dest, at, 90.0);
            return Step::Done;
        }
        // Overworld <-> Nether.
        let target = portal::convert_coords(src, dest, pos);
        let radius = portal::search_radius(dest);
        let rect: PortalRect = loop {
            let cand = self.worlds[&dest].level.portals.nearest(target, radius);
            match cand {
                Some(c) => {
                    if !self.want(dest, &portal::chunk_box(c, 24)) {
                        return Step::Wait;
                    }
                    let level = &mut self.worlds.get_mut(&dest).unwrap().level;
                    match portal::rect_around(level, c) {
                        Some(r) => break r,
                        None => level.portals.remove(c),
                    }
                }
                None => {
                    if !self.want(dest, &portal::creation_chunks(target)) {
                        return Step::Wait;
                    }
                    let level = &mut self.worlds.get_mut(&dest).unwrap().level;
                    match portal::create_portal(level, target, t.req.axis) {
                        Some(r) => break r,
                        None => {
                            self.sessions[si].p.portal.request = None;
                            return Step::Done;
                        }
                    }
                }
            }
        };
        let yaw = if rect.axis != t.req.axis { yaw + 90.0 } else { yaw };
        self.finish(si, src, dest, rect.arrival(), yaw);
        Step::Done
    }

    fn finish(&mut self, si: usize, src: Dimension, dest: Dimension, at: DVec3, yaw: f32) {
        self.sessions[si].p.change_dimension(dest, at, yaw);
        self.reset_stream(si, src, dest);
        log::info!("{} : {} -> {} en {:.1} {:.1} {:.1}", self.sessions[si].p.name, src.name(), dest.name(), at.x, at.y, at.z);
    }

    /// Le flux de chunks / d'entités repart de zéro dans la dimension d'arrivée.
    fn reset_stream(&mut self, si: usize, src: Dimension, dest: Dimension) {
        let (rain, thunder) = if dest == Dimension::Overworld {
            (if self.meta.raining { 1.0 } else { 0.0 }, if self.meta.thundering { 1.0 } else { 0.0 })
        } else {
            (0.0, 0.0)
        };
        let (age, day) = self.worlds.get(&dest).map(|w| (w.level.time, w.level.day_time)).unwrap_or((0, 0));
        let s = &mut self.sessions[si];
        s.sent.clear();
        s.center = None;
        s.tracked.clear();
        s.last_broadcast = (DVec3::NAN, 0.0, 0.0);
        s.p.out.push(S2C::Weather { rain, thunder });
        s.p.out.push(S2C::Time { world_age: age, day_time: day });
        // Respawn doit précéder les chunks de la nouvelle dimension (envoyés directement).
        for m in s.p.out.drain(..) {
            if !s.conn.send(m) {
                s.kick.get_or_insert_with(|| "Client trop lent".into());
                break;
            }
        }
        for d in [src, dest] {
            if let Some(w) = self.worlds.get_mut(&d) {
                w.wanted_dirty = true;
            }
        }
    }
}

/// Position du bloc sous les pieds (utilitaire de test).
pub fn feet_block(p: DVec3) -> BlockPos {
    BlockPos::from_vec(p)
}
