//! Pictures decoded at the size they are shown, never the whole art: two worker threads decode, the window keeps a
//! fixed-size cache (least recently used goes first). Big pictures (the backgrounds) are not kept after they are
//! painted: their pixels already live in the visual's surface.

use crate::gfx::Pix;
use crate::state::AppState;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Cache budget for decoded pictures (covers, icons, thumbnails).
const BUDGET: usize = 24 * 1024 * 1024;
static BIG: Mutex<()> = Mutex::new(());
/// Pictures bigger than this are handed over once and not kept.
const KEEP_MAX: usize = 2 * 1024 * 1024;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    /// the art address (http://art.localhost/<id>/<kind>?v=..), the same the page used
    pub src: String,
    pub w: u32,
    pub h: u32,
    /// true: cover-fit (crop to fill); false: contain
    pub cover: bool,
    /// vertical focus of the crop, in thousandths (object-position: center 30% = 300)
    pub fy: u16,
}

impl Key {
    pub fn new(src: &str, w: u32, h: u32, cover: bool, fy: f32) -> Key {
        Key { src: src.to_string(), w: w.max(1), h: h.max(1), cover, fy: (fy.clamp(0.0, 1.0) * 1000.0) as u16 }
    }
}

struct Job {
    key: Key,
}

pub struct Images {
    cache: HashMap<Key, (Arc<Pix>, u64)>,
    once: HashMap<Key, Arc<Pix>>,
    failed: HashSet<Key>,
    pending: HashSet<Key>,
    bytes: usize,
    tick: u64,
    tx: Sender<Job>,
}

/// The file behind an art address (the same rules as art::serve: only what the art module resolved for a game).
pub fn art_file(st: &AppState, src: &str) -> Option<PathBuf> {
    let path = src.strip_prefix("http://art.localhost/")?;
    let path = path.split('?').next()?;
    let mut parts = path.splitn(3, '/');
    let id = urlencoding::decode(parts.next()?).ok()?.into_owned();
    let kind = parts.next()?;
    if id == crate::art::PICK {
        return st.picked.lock().unwrap().get(kind).filter(|p| crate::art::is_image(p)).cloned();
    }
    if kind == "opt" {
        let n: usize = parts.next()?.parse().ok()?;
        return st.art.options(&id).get(n).map(|o| o.thumb.clone());
    }
    if crate::art::KINDS.contains(&kind) {
        return st.game(&id).and_then(|g| crate::art::resolve(&g, &st.meta(&id), kind));
    }
    None
}

impl Images {
    /// `done` runs on the worker with each result; it must hand it to the window thread.
    pub fn new(st: Arc<AppState>, done: impl Fn(Key, Option<Pix>) + Send + Sync + 'static) -> Images {
        let (tx, rx) = channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        let done = Arc::new(done);
        for i in 0..2 {
            let rx: Arc<Mutex<Receiver<Job>>> = rx.clone();
            let st = st.clone();
            let done = done.clone();
            std::thread::Builder::new()
                .name(format!("acervo-img{i}"))
                .spawn(move || loop {
                    let job = { rx.lock().unwrap().recv() };
                    let Ok(job) = job else { return };
                    let k = job.key;
                    // a big picture (a background) is decoded whole before it shrinks: one at a time, so the two
                    // workers never hold two of them at once
                    let _big = (k.w as u64 * k.h as u64 > 1_000_000).then(|| BIG.lock().unwrap_or_else(|e| e.into_inner()));
                    let px = art_file(&st, &k.src).and_then(|p| crate::gfx::decode(&p, k.w, k.h, k.cover, k.fy as f32 / 1000.0));
                    done(k, px);
                })
                .expect("image thread");
        }
        Images { cache: HashMap::new(), once: HashMap::new(), failed: HashSet::new(), pending: HashSet::new(), bytes: 0, tick: 0, tx }
    }

    /// The picture if it is ready; otherwise it is asked for (once) and arrives later through `arrived`.
    pub fn get(&mut self, key: &Key) -> Option<Arc<Pix>> {
        self.tick += 1;
        if let Some((p, t)) = self.cache.get_mut(key) {
            *t = self.tick;
            return Some(p.clone());
        }
        if let Some(p) = self.once.get(key) {
            return Some(p.clone());
        }
        if self.failed.contains(key) {
            return None;
        }
        if self.pending.insert(key.clone()) {
            let _ = self.tx.send(Job { key: key.clone() });
        }
        None
    }

    /// Whether any picture is still being decoded.
    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn is_pending(&self, key: &Key) -> bool {
        self.pending.contains(key)
    }

    pub fn failed(&self, key: &Key) -> bool {
        self.failed.contains(key)
    }

    pub fn arrived(&mut self, key: Key, px: Option<Pix>) {
        self.pending.remove(&key);
        let Some(px) = px else {
            self.failed.insert(key);
            return;
        };
        let size = px.bytes();
        let px = Arc::new(px);
        if size > KEEP_MAX {
            self.once.insert(key, px);
            return;
        }
        self.tick += 1;
        self.bytes += size;
        self.cache.insert(key, (px, self.tick));
        while self.bytes > BUDGET && self.cache.len() > 1 {
            let Some(old) = self.cache.iter().min_by_key(|(_, (_, t))| *t).map(|(k, _)| k.clone()) else { break };
            if let Some((p, _)) = self.cache.remove(&old) {
                self.bytes -= p.bytes();
            }
        }
    }

    /// Big pictures are let go once painted.
    pub fn release_once(&mut self) {
        self.once.clear();
    }

    /// An art file changed: everything is decoded again when asked.
    pub fn forget(&mut self) {
        self.cache.clear();
        self.once.clear();
        self.failed.clear();
        self.bytes = 0;
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }
}
