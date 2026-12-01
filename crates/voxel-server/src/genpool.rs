//! Chargement/génération asynchrone des chunks sur un pool de threads borné.
//!
//! File priorisée par distance aux joueurs ; les demandes obsolètes sont annulées (retirées de
//! l'ensemble « voulu » et ignorées au dépilage). Les chunks sauvegardés sont relus depuis les
//! régions ; un chunk corrompu est journalisé puis régénéré.
use crate::storage::RegionStore;
use crossbeam_channel::{unbounded, Receiver, Sender};
use rustc_hash::FxHashMap;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use voxel_core::{Chunk, ChunkPos, Dimension};
use voxel_world::ChunkGenerator;

type Key = (Dimension, ChunkPos);

pub struct GenResult {
    pub dim: Dimension,
    pub chunk: Box<Chunk>,
    pub from_disk: bool,
}

struct Queue {
    heap: BinaryHeap<Reverse<(i64, u64, Dimension, ChunkPos)>>,
    wanted: FxHashMap<Key, i64>,
    seq: u64,
    stop: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    cv: Condvar,
    gens: FxHashMap<Dimension, Arc<dyn ChunkGenerator>>,
    stores: FxHashMap<Dimension, Arc<RegionStore>>,
}

pub struct GenPool {
    shared: Arc<Shared>,
    pub results: Receiver<GenResult>,
    threads: Vec<JoinHandle<()>>,
}

impl GenPool {
    pub fn new(
        gens: FxHashMap<Dimension, Arc<dyn ChunkGenerator>>,
        stores: FxHashMap<Dimension, Arc<RegionStore>>,
        threads: usize,
    ) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue { heap: BinaryHeap::new(), wanted: FxHashMap::default(), seq: 0, stop: false }),
            cv: Condvar::new(),
            gens,
            stores,
        });
        let (tx, rx) = unbounded();
        let threads = (0..threads.max(1))
            .map(|i| {
                let s = shared.clone();
                let tx = tx.clone();
                std::thread::Builder::new().name(format!("chunkgen-{i}")).spawn(move || worker(s, tx)).expect("thread de génération")
            })
            .collect();
        Self { shared, results: rx, threads }
    }

    /// Remplace l'ensemble des chunks voulus pour `dim` (priorité = distance², plus petit d'abord).
    pub fn set_wanted(&self, dim: Dimension, wanted: &[(ChunkPos, i64)]) {
        let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.wanted.retain(|k, _| k.0 != dim);
        for &(pos, prio) in wanted {
            q.wanted.insert((dim, pos), prio);
        }
        // Reconstruction du tas (quelques centaines d'entrées).
        let mut entries: Vec<(Key, i64)> = q.wanted.iter().map(|(k, p)| (*k, *p)).collect();
        entries.sort_by_key(|e| e.1);
        q.heap.clear();
        for (k, p) in entries {
            q.seq += 1;
            let seq = q.seq;
            q.heap.push(Reverse((p, seq, k.0, k.1)));
        }
        drop(q);
        self.shared.cv.notify_all();
    }

    pub fn pending(&self) -> usize {
        self.shared.queue.lock().map(|q| q.wanted.len()).unwrap_or(0)
    }

    pub fn generator(&self, dim: Dimension) -> Option<&Arc<dyn ChunkGenerator>> {
        self.shared.gens.get(&dim)
    }
}

impl Drop for GenPool {
    fn drop(&mut self) {
        if let Ok(mut q) = self.shared.queue.lock() {
            q.stop = true;
            q.wanted.clear();
            q.heap.clear();
        }
        self.shared.cv.notify_all();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn worker(s: Arc<Shared>, tx: Sender<GenResult>) {
    loop {
        let job = {
            let mut q = s.queue.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if q.stop {
                    return;
                }
                if let Some(Reverse((prio, _, dim, pos))) = q.heap.pop() {
                    // Demande obsolète (annulée ou repriorisée) : ignorée.
                    if q.wanted.get(&(dim, pos)) == Some(&prio) {
                        q.wanted.remove(&(dim, pos));
                        break (dim, pos);
                    }
                    continue;
                }
                q = s.cv.wait(q).unwrap_or_else(|e| e.into_inner());
            }
        };
        let (dim, pos) = job;
        let mut from_disk = false;
        let mut chunk = None;
        if let Some(store) = s.stores.get(&dim) {
            match store.load(pos) {
                Ok(Some(c)) => {
                    chunk = Some(c);
                    from_disk = true;
                }
                Ok(None) => {}
                Err(e) => log::error!("chunk {pos} ({}) illisible : {e} — régénération", dim.name()),
            }
        }
        let chunk = match chunk {
            Some(c) => c,
            None => match s.gens.get(&dim) {
                Some(g) => {
                    let g = g.clone();
                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| g.generate(pos))) {
                        Ok(c) => c,
                        Err(_) => {
                            log::error!("le générateur a paniqué sur {pos} : chunk vide");
                            Chunk::new(pos)
                        }
                    }
                }
                None => Chunk::new(pos),
            },
        };
        if tx.send(GenResult { dim, chunk: Box::new(chunk), from_disk }).is_err() {
            return;
        }
    }
}
