//! Read's heavy pictures, made off the main thread and kept: formulas
//! typeset by the engine and rasterised, figures turned into SVG and
//! rasterised at a size, picture files read from disk. Plain Rust (no
//! AppKit): the main thread asks `lookup_*`, queues what is missing with
//! `submit`, and wraps finished PNGs in images when they arrive, as GTK and
//! Windows keep theirs.
//!
//! Every stage is cached on its own inputs, so a resize re-rasterises only
//! figures (formulas do not depend on the width), a new theme re-rasterises
//! without typesetting again, and an edit typesets only the new formulas.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use resvg::{tiny_skia, usvg};
use reze_document::{FormulaImage, MathSnippet};

/// GTK and Windows draw the engine's formulas 1.19× larger to match the text.
pub const FORMULA_FIT: f64 = 1.19;
/// Hard cap on a drawn figure's pixels per side.
const MAX_PIXELS: f64 = 8192.0;
/// The most one SVG raster may decode to.
const MAX_RASTER_BYTES: f64 = 12.0 * 1024.0 * 1024.0;
/// Formulas typeset in one engine pass (the engine takes up to 128).
const FORMULA_BATCH: usize = 48;
/// Kept rasters before the oldest go (about 1,500 notes' worth of formulas
/// is far more than one window shows; the engine stage is kept longer).
const MAX_PICTURES: usize = 6000;

/// A picture ready to wrap: a PNG and its size in points.
#[derive(Debug)]
pub struct Png {
    pub png: Vec<u8>,
    pub width: f64,
    pub height: f64,
}

/// A float as a key (sizes, scales).
fn bits(value: f64) -> u64 {
    // Rounded to a hundredth of a point, so recomputed sizes still match.
    ((value * 100.0).round() as i64) as u64
}

/// One formula as drawn: its TeX, style, text size, screen scale and ink.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FormulaKey {
    pub tex: String,
    pub display: bool,
    size: u64,
    scale: u64,
    pub ink: [u8; 3],
    /// The page's text colour, for a key made by `themed`: the formula keeps
    /// its own `\color`s (see `formula_png_themed`). `None` (from `new`)
    /// flattens every pixel to `ink`, as AppKit draws.
    pub base: Option<[u8; 3]>,
}

impl FormulaKey {
    pub fn new(tex: &str, display: bool, size: f64, scale: f64, ink: [u8; 3]) -> Self {
        Self { tex: tex.to_owned(), display, size: bits(size), scale: bits(scale), ink, base: None }
    }

    /// A formula drawn as GTK draws it: the engine's default black takes
    /// `ink` when that is its only colour, else the page's text colour
    /// `base`, and explicit `\color`/`\textcolor` hues stay as written.
    /// GPUI's; AppKit still draws with `new`.
    #[allow(dead_code)]
    pub fn themed(tex: &str, display: bool, size: f64, scale: f64, ink: [u8; 3], base: [u8; 3]) -> Self {
        Self { base: Some(base), ..Self::new(tex, display, size, scale, ink) }
    }

    pub fn size(&self) -> f64 {
        self.size as i64 as f64 / 100.0
    }

    fn scale(&self) -> f64 {
        self.scale as i64 as f64 / 100.0
    }
}

/// A formula's place in its line, in points: as wide and tall as drawn,
/// reaching `descent` below the baseline.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Metrics {
    pub width: f64,
    pub height: f64,
    pub descent: f64,
}

/// Where the engine's formula sits at text `size` (as Live and Read place it).
pub fn metrics(image: &FormulaImage, size: f64) -> Metrics {
    let zoom = FORMULA_FIT * size / 18.0;
    let descent = (image.height - image.baseline.unwrap_or(image.height)) * zoom - 0.75 * zoom;
    Metrics { width: image.width * zoom, height: image.height * zoom, descent: descent.max(0.0) }
}

/// A rough place for a formula not typeset yet: about half an em a
/// character of its TeX, an em tall (display ones taller).
pub fn estimate(tex: &str, display: bool, size: f64) -> Metrics {
    let letters = tex.chars().filter(|ch| !matches!(ch, '\\' | '{' | '}' | '^' | '_' | ' ')).count().max(1) as f64;
    let width = (letters * 0.42 * size).min(if display { 30.0 * size } else { 16.0 * size });
    let height = if display { 2.0 * size } else { 1.1 * size };
    Metrics { width, height, descent: if display { 0.0 } else { 0.25 * size } }
}

/// A figure's source: a fenced block (its language, text and page look) or
/// an SVG file (its path, when it changed, and the look).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum SvgKey {
    Block { language: String, source: String, look: crate::visual::Look },
    File { path: PathBuf, stamp: Stamp, look: crate::visual::Look },
}

/// A file's modification time and length: a change draws it again.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Stamp(u128, u64);

impl Stamp {
    /// A picture inside a portable note: its data's hash and length.
    pub fn embedded(hash: u64, len: usize) -> Self {
        Self(u128::from(hash), len as u64)
    }

    pub fn of(path: &std::path::Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file)?;
        let time = meta.modified().ok().and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |since| since.as_nanos());
        Some(Self(time, meta.len()))
    }
}

/// A figure's SVG, themed, and its natural size.
#[derive(Debug)]
pub struct Svg {
    pub text: String,
    pub natural: (f64, f64),
    /// A short name for the SVG (its hash), for raster keys.
    pub id: u64,
}

/// One SVG rasterised at a size (points) for a screen scale.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct RasterKey {
    pub svg: u64,
    width: u64,
    height: u64,
    scale: u64,
}

impl RasterKey {
    pub fn new(svg: u64, size: (f64, f64), scale: f64) -> Self {
        Self { svg, width: bits(size.0), height: bits(size.1), scale: bits(scale) }
    }
}

/// A picture file's bytes, by path and stamp.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FileKey {
    pub path: PathBuf,
    pub stamp: Stamp,
}

/// Work for the drawing thread.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Job {
    Formula(FormulaKey),
    Svg(SvgKey),
    Raster(RasterKey),
    File(FileKey),
}

/// What a lookup found: the thing, that it cannot be made (the caller
/// falls back as before: code, the TeX, "[alt]"), or not yet.
#[derive(Debug)]
pub enum Got<T> {
    Ready(T),
    Failed,
    Missing,
}

impl<T> Got<T> {
    fn from(found: Option<&Option<T>>) -> Self
    where
        T: Clone,
    {
        match found {
            Some(Some(value)) => Got::Ready(value.clone()),
            Some(None) => Got::Failed,
            None => Got::Missing,
        }
    }
}

#[derive(Default)]
struct Store {
    /// The engine's formulas by TeX and style (no size or colour).
    engine: HashMap<(String, bool), Option<Arc<FormulaImage>>>,
    engine_order: VecDeque<(String, bool)>,
    formulas: HashMap<FormulaKey, Option<Arc<Png>>>,
    formula_order: VecDeque<FormulaKey>,
    formula_bytes: usize,
    svgs: HashMap<SvgKey, Option<Arc<Svg>>>,
    svg_order: VecDeque<SvgKey>,
    /// SVG texts by id, for raster jobs.
    svg_texts: HashMap<u64, Arc<Svg>>,
    rasters: HashMap<RasterKey, Option<Arc<Png>>>,
    raster_order: VecDeque<RasterKey>,
    raster_bytes: usize,
    files: HashMap<FileKey, Option<Arc<Vec<u8>>>>,
    file_order: VecDeque<FileKey>,
    file_bytes: usize,
    /// Keys looked up since they were last passed over for eviction (by
    /// hash): those get a second chance, so what is on screen stays.
    used: HashSet<u64>,
    /// Waiting, most wanted first, and the same jobs as a set.
    queue: VecDeque<Job>,
    queued: HashSet<Job>,
    /// When a page last asked for a picture or one landed (`idle_for`).
    last_activity: Option<std::time::Instant>,
}

fn insert_ordered<K: Eq + Hash + Clone, V>(map: &mut HashMap<K, V>, order: &mut VecDeque<K>, key: K, value: V) {
    if !map.contains_key(&key) {
        order.push_back(key.clone());
    }
    map.insert(key, value);
}

fn evict_half<K: Eq + Hash, V>(map: &mut HashMap<K, V>, order: &mut VecDeque<K>, limit: usize) {
    if map.len() <= limit {
        return;
    }
    let keep = limit / 2;
    while map.len() > keep {
        let Some(key) = order.pop_front() else {
            map.clear();
            break;
        };
        map.remove(&key);
    }
}

fn key_hash<K: Hash>(key: &K) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

/// Account for encoded bytes incrementally. Trim before publishing the new
/// result so even a single oversized file can be consumed by the waiting
/// page. Subsequent inserts may evict it normally.
fn insert_picture<K: Eq + Hash + Clone, V>(
    map: &mut HashMap<K, Option<V>>, order: &mut VecDeque<K>, used: &mut HashSet<u64>,
    bytes: &mut usize, limit: usize, budget: usize, size: impl Fn(&V) -> usize,
    key: K, value: Option<V>,
) {
    if let Some(old) = map.remove(&key) {
        *bytes -= old.as_ref().map_or(0, &size);
        order.retain(|queued| queued != &key);
        used.remove(&key_hash(&key));
    }
    let incoming = value.as_ref().map_or(0, &size);
    if map.len() >= limit || *bytes + incoming > budget {
        let keep = (limit * 3 / 4).saturating_sub(1);
        let keep_bytes = (budget * 3 / 4).saturating_sub(incoming);
        while map.len() > keep || *bytes > keep_bytes {
            let Some(candidate) = order.pop_front() else { break };
            // A recent lookup buys one pass. Removing the marker here
            // guarantees progress even when every entry was just used.
            if used.remove(&key_hash(&candidate)) {
                order.push_back(candidate);
                continue;
            }
            if let Some(Some(old)) = map.remove(&candidate) {
                *bytes -= size(&old);
            }
        }
    }
    *bytes += incoming;
    order.push_back(key.clone());
    map.insert(key, value);
}

/// Drop unused entries, oldest first, until the kept bytes fit `budget`.
/// In use, and kept whatever the budget: an entry `in_use` names (by its
/// `Arc`'s address: a page still shows a picture decoded from it), or one
/// someone else holds a reference to. Returns the bytes freed.
fn trim_unused<K: Eq + Hash + Clone, V>(
    map: &mut HashMap<K, Option<Arc<V>>>, order: &mut VecDeque<K>, used: &mut HashSet<u64>,
    bytes: &mut usize, budget: usize, size: impl Fn(&V) -> usize, in_use: &dyn Fn(usize) -> bool,
) -> usize {
    let mut freed = 0;
    let mut kept = VecDeque::with_capacity(order.len());
    while let Some(key) = order.pop_front() {
        let unused = *bytes > budget
            && matches!(map.get(&key), Some(Some(value)) if Arc::strong_count(value) == 1 && !in_use(Arc::as_ptr(value) as usize));
        if !unused {
            kept.push_back(key);
            continue;
        }
        if let Some(Some(old)) = map.remove(&key) {
            let gone = size(&old);
            *bytes -= gone;
            freed += gone;
        }
        used.remove(&key_hash(&key));
    }
    *order = kept;
    freed
}

/// Byte budgets for the kept pictures (encoded PNGs and file bytes).
const FORMULA_BUDGET: usize = 32 << 20;
const RASTER_BUDGET: usize = 48 << 20;
const FILE_BUDGET: usize = 48 << 20;

impl Store {
    fn trim(&mut self) {
        if self.used.len() > 4 * MAX_PICTURES {
            self.used.clear();
        }
        evict_half(&mut self.engine, &mut self.engine_order, 4 * MAX_PICTURES);
        if self.svgs.len() > 1000 {
            evict_half(&mut self.svgs, &mut self.svg_order, 1000);
            // IDs hash the rendered text. Different files or blocks can
            // share an ID, so dropping a key need not drop the last user.
            self.reindex_svgs();
        }
    }

    fn reindex_svgs(&mut self) {
        self.svg_texts.clear();
        self.svg_texts.extend(self.svgs.values().flatten().map(|svg| (svg.id, svg.clone())));
    }

    fn insert_svg(&mut self, key: SvgKey, svg: Option<Arc<Svg>>) {
        let previous = self.svgs.get(&key).and_then(|entry| entry.as_ref()).map(|svg| svg.id);
        let changed = previous.is_some() && previous != svg.as_ref().map(|svg| svg.id);
        if let Some(image) = &svg {
            self.svg_texts.insert(image.id, image.clone());
        }
        insert_ordered(&mut self.svgs, &mut self.svg_order, key, svg);
        if changed {
            self.reindex_svgs();
        }
    }

    fn done(&self, job: &Job) -> bool {
        match job {
            Job::Formula(key) => self.formulas.contains_key(key),
            Job::Svg(key) => self.svgs.contains_key(key),
            Job::Raster(key) => self.rasters.contains_key(key) || !self.svg_texts.contains_key(&key.svg),
            Job::File(key) => self.files.contains_key(key),
        }
    }
}

/// The stores' sizes, for the performance probe's memory line.
pub fn stats() -> String {
    let store = store();
    format!(
        "engine={} formulas={}/{}KB rasters={}/{}KB svgs={} files={}/{}KB",
        store.engine.len(),
        store.formulas.len(),
        store.formula_bytes / 1024,
        store.rasters.len(),
        store.raster_bytes / 1024,
        store.svgs.len(),
        store.files.len(),
        store.file_bytes / 1024,
    )
}

struct Shared {
    store: Mutex<Store>,
    wake: Condvar,
    /// Bumped whenever something lands, so the main thread knows to look.
    landed: AtomicU64,
    /// Tasks waiting for the next landing (`landed_since`).
    waiters: Mutex<Vec<std::task::Waker>>,
}

fn shared() -> &'static Shared {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    SHARED.get_or_init(|| {
        let _ = std::thread::Builder::new().name("reze-pictures".into()).spawn(work);
        Shared { store: Mutex::new(Store::default()), wake: Condvar::new(), landed: AtomicU64::new(0), waiters: Mutex::new(Vec::new()) }
    })
}

fn store() -> std::sync::MutexGuard<'static, Store> {
    shared().store.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn lookup_engine(tex: &str, display: bool) -> Got<Arc<FormulaImage>> {
    Got::from(store().engine.get(&(tex.to_owned(), display)))
}

pub fn lookup_formula(key: &FormulaKey) -> Got<Arc<Png>> {
    let mut store = store();
    store.last_activity = Some(std::time::Instant::now());
    let found = Got::from(store.formulas.get(key));
    if matches!(found, Got::Ready(_)) {
        store.used.insert(key_hash(key));
    }
    found
}

pub fn lookup_svg(key: &SvgKey) -> Got<Arc<Svg>> {
    Got::from(store().svgs.get(key))
}

pub fn lookup_raster(key: &RasterKey) -> Got<Arc<Png>> {
    let mut store = store();
    store.last_activity = Some(std::time::Instant::now());
    let found = Got::from(store.rasters.get(key));
    if matches!(found, Got::Ready(_)) {
        store.used.insert(key_hash(key));
    }
    found
}

pub fn lookup_file(key: &FileKey) -> Got<Arc<Vec<u8>>> {
    let mut store = store();
    store.last_activity = Some(std::time::Instant::now());
    let found = Got::from(store.files.get(key));
    if matches!(found, Got::Ready(_)) {
        store.used.insert(key_hash(key));
    }
    found
}

/// Queue `jobs` ahead of older ones (the newest view matters most), in
/// their order. Jobs already done or waiting are skipped.
pub fn submit(jobs: Vec<Job>) {
    let shared = shared();
    let mut store = store();
    let mut first = Vec::new();
    let mut seen = HashSet::new();
    for job in jobs {
        if store.done(&job) || !seen.insert(job.clone()) {
            continue;
        }
        store.queued.insert(job.clone());
        first.push(job);
    }
    if first.is_empty() {
        return;
    }
    // Jobs waiting already move up with the rest; the others keep their order.
    let older: Vec<Job> = store.queue.drain(..).filter(|job| !seen.contains(job)).collect();
    store.queue.extend(first);
    store.queue.extend(older);
    shared.wake.notify_one();
}

/// How many times something landed (compare with the last count seen).
pub fn landed() -> u64 {
    shared().landed.load(Ordering::Acquire)
}

/// Jobs still waiting or being drawn.
pub fn waiting() -> usize {
    store().queued.len()
}

/// A future that resolves (to the new `landed` count) once something lands
/// after `seen`, so a page waiting for pictures is woken by the drawing
/// thread instead of polling (GTK's async callbacks).
#[allow(dead_code)] // GPUI's; AppKit checks `landed` on its own timer.
pub fn landed_since(seen: u64) -> LandedSince {
    LandedSince { seen }
}

#[allow(dead_code)]
pub struct LandedSince {
    seen: u64,
}

impl std::future::Future for LandedSince {
    type Output = u64;

    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<u64> {
        let shared = shared();
        // Checked under the waiter lock: `work` bumps the count before it
        // takes this lock, so a landing is either seen here or wakes us.
        let mut waiters = shared.waiters.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = shared.landed.load(Ordering::Acquire);
        if now != self.seen {
            return std::task::Poll::Ready(now);
        }
        if !waiters.iter().any(|waiter| waiter.will_wake(cx.waker())) {
            waiters.push(cx.waker().clone());
        }
        std::task::Poll::Pending
    }
}

/// How long since a page last asked for a picture or one landed.
#[allow(dead_code)] // GPUI's idle sweep.
pub fn idle_for() -> std::time::Duration {
    store().last_activity.map_or(std::time::Duration::MAX, |at| at.elapsed())
}

/// Once Read has been idle: drop the formula rasters, figure rasters and
/// picture files no page uses, oldest first, until each store keeps at
/// most `budget` bytes (GTK's idle trim of off-screen rasters to 12 MB).
/// `in_use` names, by `Arc` address, the entries a page still shows; they
/// stay whatever their size. Returns the bytes freed.
#[allow(dead_code)] // GPUI's idle sweep.
pub fn trim_unused_to(budget: usize, in_use: &dyn Fn(usize) -> bool) -> usize {
    let mut store = store();
    let store = &mut *store;
    let mut freed = trim_unused(&mut store.formulas, &mut store.formula_order, &mut store.used, &mut store.formula_bytes, budget, |png: &Png| png.png.len(), in_use);
    freed += trim_unused(&mut store.rasters, &mut store.raster_order, &mut store.used, &mut store.raster_bytes, budget, |png: &Png| png.png.len(), in_use);
    freed += trim_unused(&mut store.files, &mut store.file_order, &mut store.used, &mut store.file_bytes, budget, |bytes: &Vec<u8>| bytes.len(), in_use);
    freed
}

/// Bytes the stores keep: formula rasters, figure rasters, picture files.
#[allow(dead_code)]
pub fn kept_bytes() -> usize {
    let store = store();
    store.formula_bytes + store.raster_bytes + store.file_bytes
}

/// Do `jobs` now, on this thread (a nested reader, the presenter, export).
pub fn run_now(jobs: Vec<Job>) {
    let formulas: Vec<FormulaKey> = jobs.iter().filter_map(|job| if let Job::Formula(key) = job { Some(key.clone()) } else { None }).collect();
    if !formulas.is_empty() {
        draw_formulas(&formulas);
    }
    for job in jobs.into_iter().filter(|job| !matches!(job, Job::Formula(_))) {
        draw(&job);
    }
}

/// The drawing thread: the next jobs, most wanted first; formulas a batch
/// at a time (one engine pass), anything else one by one.
fn work() {
    let shared = shared();
    loop {
        let batch: Vec<Job> = {
            let mut store = store();
            while store.queue.is_empty() {
                store = shared.wake.wait(store).unwrap_or_else(std::sync::PoisonError::into_inner);
            }
            let first = store.queue.pop_front().expect("a job");
            let mut batch = vec![first];
            if matches!(batch[0], Job::Formula(_)) {
                while batch.len() < FORMULA_BATCH && matches!(store.queue.front(), Some(Job::Formula(_))) {
                    batch.extend(store.queue.pop_front());
                }
            }
            batch
        };
        if let Job::Formula(_) = batch[0] {
            let keys: Vec<FormulaKey> = batch.iter().filter_map(|job| if let Job::Formula(key) = job { Some(key.clone()) } else { None }).collect();
            draw_formulas(&keys);
        } else {
            draw(&batch[0]);
        }
        {
            let mut store = store();
            for job in &batch {
                store.queued.remove(job);
            }
            store.last_activity = Some(std::time::Instant::now());
        }
        shared.landed.fetch_add(1, Ordering::AcqRel);
        let waiters = std::mem::take(&mut *shared.waiters.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        for waiter in waiters {
            waiter.wake();
        }
    }
}

/// Marks a display formula to be broken onto lines `wrap` engine points
/// wide (GTK's "Break long equations onto lines"); kept in its TeX so the
/// caches key it apart from the unbroken one.
const WRAP_MARK: char = '\u{1}';

pub fn wrapped_tex(tex: &str, wrap: f64) -> String {
    format!("{WRAP_MARK}{}{WRAP_MARK}{tex}", wrap.round() as i64)
}

fn wrap_of(tex: &str) -> Option<(f64, &str)> {
    let rest = tex.strip_prefix(WRAP_MARK)?;
    let (width, tex) = rest.split_once(WRAP_MARK)?;
    Some((width.parse().ok()?, tex))
}

/// Break the marked formulas; one that will not fit stays whole.
fn draw_wrapped(wanted: &[(String, f64, String)]) {
    for chunk in wanted.chunks(32) {
        let items: Vec<(String, f64)> = chunk.iter().map(|(_, width, tex)| (tex.clone(), *width)).collect();
        let images = reze_core::reader_plan::wrapped_formula_images(&items).unwrap_or_else(|_| chunk.iter().map(|_| None).collect());
        let mut store = store();
        for ((keyed, width, tex), image) in chunk.iter().zip(images) {
            let image = image
                .filter(|image| image.width <= width + 2.0)
                .map(Arc::new)
                .or_else(|| store.engine.get(&(tex.clone(), true)).cloned().flatten());
            let store = &mut *store;
            let engine_key = (keyed.clone(), true);
            insert_ordered(&mut store.engine, &mut store.engine_order, engine_key, image);
        }
    }
}

/// Typeset the formulas the engine has not seen, then rasterise each.
fn draw_formulas(keys: &[FormulaKey]) {
    let wrapped: Vec<(String, f64, String)> = {
        let store = store();
        keys.iter()
            .filter(|key| !store.engine.contains_key(&(key.tex.clone(), key.display)))
            .filter_map(|key| wrap_of(&key.tex).map(|(width, tex)| (key.tex.clone(), width, tex.to_owned())))
            .collect()
    };
    if !wrapped.is_empty() {
        draw_wrapped(&wrapped);
    }
    let mut unseen: Vec<MathSnippet> = {
        let store = store();
        keys.iter()
            .filter(|key| !store.engine.contains_key(&(key.tex.clone(), key.display)) && wrap_of(&key.tex).is_none())
            .map(|key| MathSnippet { tex: key.tex.clone(), display: key.display })
            .collect()
    };
    unseen.sort_by(|a, b| (&a.tex, a.display).cmp(&(&b.tex, b.display)));
    unseen.dedup_by(|a, b| a.tex == b.tex && a.display == b.display);
    let mut typeset = Vec::with_capacity(unseen.len());
    for chunk in unseen.chunks(128) {
        match reze_core::reader_plan::formula_images_partial(chunk) {
            Ok(images) => typeset.extend(images),
            Err(_) => typeset.extend(chunk.iter().map(|_| None)),
        }
    }
    {
        let mut store = store();
        for (snippet, image) in unseen.into_iter().zip(typeset) {
            let store = &mut *store;
            let engine_key = (snippet.tex, snippet.display);
            insert_ordered(&mut store.engine, &mut store.engine_order, engine_key, image.map(Arc::new));
        }
    }
    for key in keys {
        let image = match lookup_engine(&key.tex, key.display) {
            Got::Ready(image) => Some(image),
            _ => None,
        };
        let png = image
            .and_then(|image| match key.base {
                Some(base) => formula_png_themed(&image, key.size(), key.scale(), key.ink, base),
                None => formula_png(&image, key.size(), key.scale(), key.ink),
            })
            .map(Arc::new);
        let mut store = store();
        let store = &mut *store;
        insert_picture(&mut store.formulas, &mut store.formula_order, &mut store.used, &mut store.formula_bytes,
            MAX_PICTURES, FORMULA_BUDGET, |png| png.png.len(), key.clone(), png);
        store.trim();
    }
}

fn draw(job: &Job) {
    match job {
        Job::Formula(key) => draw_formulas(std::slice::from_ref(key)),
        Job::Svg(key) => {
            let svg = make_svg(key).map(Arc::new);
            let mut store = store();
            store.insert_svg(key.clone(), svg);
            store.trim();
        }
        Job::Raster(key) => {
            let Some(svg) = store().svg_texts.get(&key.svg).cloned() else { return };
            let size = (key.width as i64 as f64 / 100.0, key.height as i64 as f64 / 100.0);
            let png = svg_png(&svg.text, size, key.scale as i64 as f64 / 100.0).map(Arc::new);
            let mut store = store();
            let store = &mut *store;
            insert_picture(&mut store.rasters, &mut store.raster_order, &mut store.used, &mut store.raster_bytes,
                MAX_PICTURES / 8, RASTER_BUDGET, |png| png.png.len(), key.clone(), png);
            store.trim();
        }
        Job::File(key) => {
            let bytes = read_file(&key.path).filter(|bytes| !bytes.is_empty()).map(Arc::new);
            let mut guard = store();
            let store = &mut *guard;
            insert_picture(&mut store.files, &mut store.file_order, &mut store.used, &mut store.file_bytes,
                200, FILE_BUDGET, |bytes| bytes.len(), key.clone(), bytes);
            store.trim();
        }
    }
}

/// Pictures stored inside portable notes, by the stand-in path
/// `pictures::set_assets` gave each (their `data:` URLs).
fn embedded() -> &'static Mutex<HashMap<PathBuf, Arc<str>>> {
    static EMBEDDED: OnceLock<Mutex<HashMap<PathBuf, Arc<str>>>> = OnceLock::new();
    EMBEDDED.get_or_init(Default::default)
}

/// Keep a portable note's picture (`data:` URL) under `path`.
pub fn embed(path: PathBuf, data: Arc<str>) {
    let mut embedded = embedded().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if embedded.len() > 2048 {
        embedded.clear();
    }
    embedded.insert(path, data);
}

/// A picture's bytes: from a portable note, else the file.
fn read_file(path: &std::path::Path) -> Option<Vec<u8>> {
    let data = embedded().lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(path).cloned();
    match data {
        Some(data) => reze_portable::image_bytes(&data).ok().map(|(_, bytes)| bytes),
        None => std::fs::read(path).ok(),
    }
}

fn make_svg(key: &SvgKey) -> Option<Svg> {
    let text = match key {
        SvgKey::Block { language, source, look } => crate::visual::svg(language, source, look)?,
        SvgKey::File { path, look, .. } => crate::visual::themed(&String::from_utf8(read_file(path)?).ok()?, look),
    };
    if text.len() > 1_000_000 {
        return None;
    }
    let tree = parse(&text)?;
    let natural = (f64::from(tree.size().width()), f64::from(tree.size().height()));
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    Some(Svg { id: hasher.finish(), text, natural })
}

/// A fenced block's SVG made now, past the caches (a chart being moved).
pub fn draw_block(language: &str, source: String, look: crate::visual::Look) -> Option<Svg> {
    make_svg(&SvgKey::Block { language: language.to_owned(), source, look })
}

/// The fonts SVG labels draw with (system fonts, and outside macOS the
/// app's own faces first) and the default family: loaded once and shared by
/// every thread that parses an SVG, where each used to load its own copy.
pub fn svg_fonts() -> &'static (Arc<usvg::fontdb::Database>, String) {
    static FONTS: OnceLock<(Arc<usvg::fontdb::Database>, String)> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut fonts = usvg::fontdb::Database::new();
        #[cfg(target_os = "macos")]
        let family = {
            fonts.load_system_fonts();
            fonts.set_sans_serif_family("Helvetica Neue");
            fonts.set_serif_family("Times New Roman");
            fonts.set_monospace_family("Menlo");
            "Helvetica Neue".to_owned()
        };
        // GPUI outside macOS: use fontdb's system aliases when installed,
        // then choose a known installed family without launching fc-match.
        #[cfg(not(target_os = "macos"))]
        let family = {
            use usvg::fontdb::{Database, Family, Query};
            // GPUI's window font registry is separate from usvg. Register
            // the same faces here before consulting platform aliases, which
            // can select a symbol font for ordinary Latin labels.
            for face in crate::fonts::FONTS {
                fonts.load_font_source(usvg::fontdb::Source::Binary(Arc::new(face)));
            }
            fonts.load_system_fonts();
            // Figures often ask for "DejaVu Sans, Arial, sans-serif". Linux
            // rarely has Arial and lands on Noto Sans; Windows must too.
            #[cfg(windows)]
            {
                let arial: Vec<_> = fonts
                    .faces()
                    .filter(|face| face.families.iter().any(|(name, _)| name == "Arial"))
                    .map(|face| face.id)
                    .collect();
                arial.into_iter().for_each(|id| fonts.remove_face(id));
            }
            let pick = |fonts: &Database, generic: Family<'_>, fallbacks: &[&str]| {
                fallbacks.iter().copied().map(Family::Name)
                    .chain(std::iter::once(generic))
                    .find_map(|family| {
                        let id = fonts.query(&Query { families: &[family], ..Default::default() })?;
                        Some(fonts.face(id)?.families.first()?.0.clone())
                    })
            };
            let serif = pick(&fonts, Family::Serif, &["Noto Serif", "DejaVu Serif", "Liberation Serif"]);
            let sans = pick(&fonts, Family::SansSerif, &["Noto Sans", "DejaVu Sans", "Liberation Sans"]);
            let mono = pick(&fonts, Family::Monospace, &["JetBrains Mono", "Noto Sans Mono", "DejaVu Sans Mono", "Liberation Mono"]);
            if let Some(family) = &serif {
                fonts.set_serif_family(family.clone());
            }
            if let Some(family) = &sans {
                fonts.set_sans_serif_family(family.clone());
            }
            if let Some(family) = mono {
                fonts.set_monospace_family(family);
            }
            sans.or(serif).unwrap_or_else(|| "serif".to_owned())
        };
        (Arc::new(fonts), family)
    })
}

thread_local! {
    /// Options for SVGs with text: the shared fonts. External references
    /// in an SVG are never fetched (as in GTK).
    static OPTIONS: usvg::Options<'static> = {
        let mut options = usvg::Options::default();
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        let (fonts, family) = svg_fonts();
        options.fontdb = fonts.clone();
        options.font_family = family.clone();
        options
    };
}

/// An SVG's tree; the system fonts are loaded (once a thread) only for one
/// with text in it.
pub fn parse(svg: &str) -> Option<usvg::Tree> {
    if svg.contains("<text") {
        OPTIONS.with(|options| usvg::Tree::from_str(svg, options)).ok()
    } else {
        let mut options = usvg::Options::default();
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        usvg::Tree::from_str(svg, &options).ok()
    }
}

/// An SVG's own size, in points.
pub fn natural_size(svg: &str) -> Option<(f64, f64)> {
    if svg.len() > 1_000_000 {
        return None;
    }
    let tree = parse(svg)?;
    Some((f64::from(tree.size().width()), f64::from(tree.size().height())))
}

/// An SVG drawn at `size` points for a screen `scale`, as a PNG.
pub fn svg_png(svg: &str, size: (f64, f64), scale: f64) -> Option<Png> {
    if svg.len() > 1_000_000 || size.0 < 1.0 || size.1 < 1.0 {
        return None;
    }
    let tree = parse(svg)?;
    // At most 12 MB a picture (GTK's bound), however far the page zooms.
    let scale = scale.min((MAX_RASTER_BYTES / 4.0 / (size.0 * size.1)).sqrt()).max(1.0);
    let pixels = (size.0 * scale).ceil().clamp(1.0, MAX_PIXELS) as u32;
    let rows = (size.1 * scale).ceil().clamp(1.0, MAX_PIXELS) as u32;
    let mut bitmap = tiny_skia::Pixmap::new(pixels, rows)?;
    let zoom_x = pixels as f32 / tree.size().width();
    let zoom_y = rows as f32 / tree.size().height();
    resvg::render(&tree, tiny_skia::Transform::from_scale(zoom_x, zoom_y), &mut bitmap.as_mut());
    Some(Png { png: bitmap.encode_png().ok()?, width: size.0, height: size.1 })
}

/// A formula rasterised for text at `size` points on a `scale` screen in
/// `ink`, as a PNG the size `metrics` gives.
pub fn formula_png(image: &FormulaImage, size: f64, scale: f64, ink: [u8; 3]) -> Option<Png> {
    let place = metrics(image, size);
    let mut bitmap = formula_pixmap(&image.svg, place, scale)?;
    for pixel in bitmap.pixels_mut() {
        let alpha = pixel.alpha();
        *pixel = tiny_skia::ColorU8::from_rgba(ink[0], ink[1], ink[2], alpha).premultiply();
    }
    Some(Png { png: bitmap.encode_png().ok()?, width: place.width, height: place.height })
}

/// A formula rasterised as GTK's `formula_paintables` draws it: the SVG's
/// default black (`#000000`) is replaced before rasterising, so explicit
/// `\color{red}`/`\textcolor` hues keep their colour. A formula drawn only
/// in black takes `ink` (a link's or a callout title's colour); one with
/// colours of its own draws its black in the page's text colour `base`, as
/// GTK leaves such a formula untinted. Explicit black is the same `#000000`
/// to the engine, so it follows the theme and stays legible on dark paper.
pub fn formula_png_themed(image: &FormulaImage, size: f64, scale: f64, ink: [u8; 3], base: [u8; 3]) -> Option<Png> {
    let place = metrics(image, size);
    let svg = themed_formula_svg(&image.svg, ink, base);
    let bitmap = formula_pixmap(&svg, place, scale)?;
    Some(Png { png: bitmap.encode_png().ok()?, width: place.width, height: place.height })
}

/// A formula's SVG with the engine's default black recoloured (see
/// `formula_png_themed`).
pub fn themed_formula_svg(svg: &str, ink: [u8; 3], base: [u8; 3]) -> String {
    let paint = if only_default_ink(svg) { ink } else { base };
    svg.replace("#000000", &format!("#{:02x}{:02x}{:02x}", paint[0], paint[1], paint[2]))
}

/// Whether every six-digit hex colour in `svg` is the engine's default
/// `#000000`: GTK's `#[0-9a-fA-F]{6}\b` monochrome test, without a regex.
fn only_default_ink(svg: &str) -> bool {
    let bytes = svg.as_bytes();
    bytes.iter().enumerate().filter(|(_, byte)| **byte == b'#').all(|(at, _)| {
        let Some(hex) = bytes.get(at + 1..at + 7) else { return true };
        let bounded = !bytes.get(at + 7).is_some_and(|next| next.is_ascii_alphanumeric() || *next == b'_');
        !(bounded && hex.iter().all(u8::is_ascii_hexdigit)) || hex == b"000000".as_slice()
    })
}

/// A formula's SVG drawn at its `place` for a `scale` screen.
fn formula_pixmap(svg: &str, place: Metrics, scale: f64) -> Option<tiny_skia::Pixmap> {
    // Formulas carry no text nodes: no fonts needed.
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?;
    let pixels = (place.width * scale).ceil().max(1.0) as u32;
    let rows = (place.height * scale).ceil().max(1.0) as u32;
    let mut bitmap = tiny_skia::Pixmap::new(pixels, rows)?;
    let fit = pixels as f32 / tree.size().width();
    resvg::render(&tree, tiny_skia::Transform::from_scale(fit, fit), &mut bitmap.as_mut());
    Some(bitmap)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_zoomed_svg_raster_stays_under_twelve_megabytes() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg>"#;
        let png = svg_png(svg, (900.0, 700.0), 6.0).unwrap();
        let wide = u32::from_be_bytes(png.png[16..20].try_into().unwrap()) as f64;
        let high = u32::from_be_bytes(png.png[20..24].try_into().unwrap()) as f64;
        assert!(wide * high * 4.0 <= MAX_RASTER_BYTES + 4.0 * (wide + high), "{wide}x{high}");
        assert!(wide > 900.0 * 2.0, "still sharper than the screen: {wide}");
        let small = svg_png(svg, (100.0, 50.0), 6.0).unwrap();
        assert_eq!(u32::from_be_bytes(small.png[16..20].try_into().unwrap()), 600);
    }

    use super::*;

    #[test]
    fn keys_round_sizes_so_recomputed_ones_match() {
        let a = FormulaKey::new("x", false, 80.0 / 3.0, 2.0, [0, 0, 0]);
        let b = FormulaKey::new("x", false, 26.666_666_7, 2.0, [0, 0, 0]);
        assert_eq!(a, b);
        assert!((a.size() - 26.67).abs() < 0.01);
        assert_ne!(a, FormulaKey::new("x", true, 80.0 / 3.0, 2.0, [0, 0, 0]));
        assert_eq!(RasterKey::new(7, (100.004, 50.0), 2.0), RasterKey::new(7, (100.0, 50.0), 2.0));
    }

    #[test]
    fn estimates_grow_with_the_formula_and_stay_bounded() {
        let short = estimate("x", false, 20.0);
        let long = estimate(r"\frac{a+b+c}{d+e+f}", false, 20.0);
        assert!(long.width > short.width);
        assert!(estimate(&"x".repeat(500), false, 20.0).width <= 16.0 * 20.0);
        assert!(estimate("x", true, 20.0).height > short.height);
    }

    #[test]
    fn formulas_are_typeset_once_and_rasterised_per_look() {
        let light = FormulaKey::new(r"\alpha_{render\_cache}", false, 20.0, 2.0, [0, 0, 0]);
        let dark = FormulaKey { ink: [255, 255, 255], ..light.clone() };
        run_now(vec![Job::Formula(light.clone())]);
        let Got::Ready(image) = lookup_engine(&light.tex, false) else { panic!("typeset") };
        let Got::Ready(png) = lookup_formula(&light) else { panic!("drawn") };
        let place = metrics(&image, 20.0);
        assert!((png.width - place.width).abs() < 1e-9 && png.png.starts_with(b"\x89PNG"));
        assert!(matches!(lookup_formula(&dark), Got::Missing));
        run_now(vec![Job::Formula(dark.clone())]);
        assert!(matches!(lookup_formula(&dark), Got::Ready(_)));
    }

    /// A 20×10 formula: a red square (`\color{red}`) then a default black one.
    fn two_colour_formula() -> FormulaImage {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><path d="M0 0H10V10H0Z" fill="#ff0000"/><path d="M10 0H20V10H10Z" fill="#000000"/></svg>"##;
        FormulaImage { width: 20.0, height: 10.0, baseline: Some(8.0), svg: svg.to_owned() }
    }

    /// The straight colour at a pixel of a formula PNG.
    fn colour_at(png: &Png, x: u32, y: u32) -> [u8; 4] {
        let bitmap = tiny_skia::Pixmap::decode_png(&png.png).unwrap();
        let pixel = bitmap.pixel(x, y).unwrap().demultiply();
        [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
    }

    #[test]
    fn only_black_formulas_count_as_single_ink() {
        let plain = r##"<path fill="#000000"/><path stroke="#000000" fill="#00000000"/>"##;
        assert!(only_default_ink(plain));
        assert!(only_default_ink("<svg/>"));
        assert!(!only_default_ink(r##"<path fill="#000000"/><path fill="#FF0000"/>"##));
        assert!(!only_default_ink(r##"<path fill="#ff0000"/>"##));
        // Ids and longer runs are not colours (GTK's `\b`).
        assert!(only_default_ink(r##"<use href="#glyph1a2b3c4"/><path fill="#000000"/>"##));
    }

    #[test]
    fn recolouring_keeps_explicit_colours_and_themes_the_default_black() {
        let svg = two_colour_formula().svg;
        let dark = themed_formula_svg(&svg, [120, 200, 255], [230, 225, 229]);
        assert!(dark.contains("#ff0000"), "red kept: {dark}");
        assert!(dark.contains("#e6e1e5"), "black takes the page's text colour when the formula has its own: {dark}");
        assert!(!dark.contains("#000000") && !dark.contains("#78c8ff"));
        let plain = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><path fill="#000000"/></svg>"##;
        let tinted = themed_formula_svg(plain, [120, 200, 255], [230, 225, 229]);
        assert!(tinted.contains("#78c8ff") && !tinted.contains("#000000"), "a black-only formula takes the span ink: {tinted}");
    }

    #[test]
    fn themed_formula_rasters_keep_red_and_draw_black_legibly_on_dark_paper() {
        let image = two_colour_formula();
        // 18pt text: 1.19× the engine's size, so 24×12 pixels at 1×.
        let png = formula_png_themed(&image, 18.0, 1.0, [255, 255, 255], [230, 225, 229]).unwrap();
        assert_eq!(colour_at(&png, 3, 6), [255, 0, 0, 255], "explicit red stays red");
        let black = colour_at(&png, 20, 6);
        let want = [230u8, 225, 229, 255];
        assert!(black.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 1), "default black follows the dark theme: {black:?}");
        // AppKit's `formula_png` is unchanged: one ink everywhere.
        let flat = formula_png(&image, 18.0, 1.0, [255, 255, 255]).unwrap();
        assert_eq!(colour_at(&flat, 3, 6), [255, 255, 255, 255]);
    }

    #[test]
    fn themed_keys_are_cached_apart_from_flat_and_per_base() {
        let flat = FormulaKey::new("x", false, 18.0, 2.0, [255; 3]);
        let themed = FormulaKey::themed("x", false, 18.0, 2.0, [255; 3], [230; 3]);
        assert_ne!(flat, themed);
        assert_ne!(themed, FormulaKey::themed("x", false, 18.0, 2.0, [255; 3], [20; 3]));
        run_now(vec![Job::Formula(themed.clone())]);
        let Got::Ready(image) = lookup_engine("x", false) else { panic!("typeset") };
        assert!(only_default_ink(&image.svg), "the engine draws plain maths in #000000 only");
        assert!(matches!(lookup_formula(&themed), Got::Ready(_)));
    }

    #[test]
    fn a_broken_formula_is_remembered_as_failed() {
        let key = FormulaKey::new(r"\notARealCommandXYZ{", false, 20.0, 2.0, [0, 0, 0]);
        run_now(vec![Job::Formula(key.clone())]);
        assert!(matches!(lookup_formula(&key), Got::Failed));
    }

    #[test]
    fn the_drawing_thread_answers_submitted_jobs() {
        let key = FormulaKey::new(r"\beta_{thread}", true, 18.0, 1.0, [1, 2, 3]);
        let before = landed();
        submit(vec![Job::Formula(key.clone())]);
        let start = std::time::Instant::now();
        // It is counted a moment after it can be looked up.
        while (matches!(lookup_formula(&key), Got::Missing) || landed() == before) && start.elapsed().as_secs() < 30 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(matches!(lookup_formula(&key), Got::Ready(_)));
        assert!(landed() > before);
        // Done jobs are not queued again.
        submit(vec![Job::Formula(key)]);
        assert_eq!(store().queue.iter().filter(|job| matches!(job, Job::Formula(k) if k.tex == r"\beta_{thread}")).count(), 0);
    }

    #[test]
    fn svg_blocks_get_their_natural_size_then_rasterise_at_any_size() {
        let look = crate::visual::Look { paper: [255, 255, 255], ink: [0, 0, 0], dark: false, mode: crate::visual::Mode::Auto };
        let key = SvgKey::Block { language: "svg".into(), source: r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20"/></svg>"#.into(), look };
        run_now(vec![Job::Svg(key.clone())]);
        let Got::Ready(svg) = lookup_svg(&key) else { panic!("svg") };
        assert_eq!(svg.natural, (40.0, 20.0));
        let raster = RasterKey::new(svg.id, (80.0, 40.0), 2.0);
        run_now(vec![Job::Raster(raster.clone())]);
        let Got::Ready(png) = lookup_raster(&raster) else { panic!("raster") };
        assert_eq!((png.width, png.height), (80.0, 40.0));
    }

    #[test]
    fn svg_index_survives_fifo_eviction_of_an_identical_source() {
        let mut cache = Store::default();
        let look = crate::visual::Look { paper: [255; 3], ink: [0; 3], dark: false, mode: crate::visual::Mode::Auto };
        let key = |i: usize| SvgKey::Block { language: "svg".into(), source: i.to_string(), look };
        let image = |id| Some(Arc::new(Svg { id, text: id.to_string(), natural: (1.0, 1.0) }));
        for i in 0..=1000 {
            cache.insert_svg(key(i), image(if i == 1000 { 0 } else { i as u64 }));
        }
        cache.trim();
        assert_eq!(cache.svg_texts.len(), 500);
        assert!(!cache.svg_texts.contains_key(&1));
        assert!(cache.svg_texts.contains_key(&0));
        cache.insert_svg(key(1000), None);
        assert!(!cache.svg_texts.contains_key(&0));
        assert_eq!(cache.svg_order.len(), cache.svgs.len());
    }

    #[test]
    fn eviction_keeps_recent_entries_instead_of_clearing_all() {
        let mut map = HashMap::new();
        let mut order = VecDeque::new();
        for i in 0..7 {
            insert_ordered(&mut map, &mut order, i, i * 10);
        }
        // Re-inserting an existing key must not duplicate it in the FIFO queue.
        insert_ordered(&mut map, &mut order, 6, 600);
        assert_eq!(order.len(), 7);
        evict_half(&mut map, &mut order, 6);
        assert_eq!(map.len(), 3);
        assert!(!map.contains_key(&0) && !map.contains_key(&3));
        assert_eq!(map.get(&4), Some(&40));
        assert_eq!(map.get(&6), Some(&600));
    }

    #[test]
    fn byte_budget_evicts_least_recently_used_and_spares_looked_up_entries() {
        let mut map: HashMap<u32, Option<Vec<u8>>> = HashMap::new();
        let mut order = VecDeque::new();
        let mut used = HashSet::new();
        let mut bytes = 0;
        for i in 0..5 {
            if i == 4 { used.insert(key_hash(&0u32)); }
            insert_picture(&mut map, &mut order, &mut used, &mut bytes, 100, 400, Vec::len, i, Some(vec![0; 100]));
        }
        assert_eq!(bytes, 300);
        assert!(map.contains_key(&0), "looked-up entry kept");
        assert!(!map.contains_key(&1), "oldest unused entry evicted");
        assert!(map.contains_key(&4), "newest kept");
        insert_picture(&mut map, &mut order, &mut used, &mut bytes, 100, 400, Vec::len, 4, Some(vec![0; 65]));
        assert_eq!(bytes, 265);
        assert_eq!(order.len(), map.len());
        insert_picture(&mut map, &mut order, &mut used, &mut bytes, 100, 400, Vec::len, 5, Some(vec![0; 501]));
        assert_eq!(bytes, 501);
        assert!(map.contains_key(&5));
        insert_picture(&mut map, &mut order, &mut used, &mut bytes, 100, 400, Vec::len, 6, None);
        assert_eq!(bytes, 0);
        assert!(!map.contains_key(&5));
    }

    #[test]
    fn an_idle_trim_drops_only_unused_pictures_oldest_first() {
        let mut map: HashMap<u32, Option<Arc<Vec<u8>>>> = HashMap::new();
        let mut order = VecDeque::new();
        let mut used = HashSet::new();
        let mut bytes = 0;
        let held = Arc::new(vec![0u8; 400]);
        let shown = Arc::new(vec![0u8; 20]);
        let shown_at = Arc::as_ptr(&shown) as usize;
        let entries = [
            (1, Some(Arc::new(vec![0u8; 100]))),
            (2, Some(held.clone())),
            (3, None),
            (6, Some(shown)),
            (4, Some(Arc::new(vec![0u8; 300]))),
            (5, Some(Arc::new(vec![0u8; 50]))),
        ];
        for (key, value) in entries {
            bytes += value.as_ref().map_or(0, |value| value.len());
            order.push_back(key);
            map.insert(key, value);
        }
        used.insert(key_hash(&1u32));
        let size = |value: &Vec<u8>| value.len();
        let on_page = |address: usize| address == shown_at;
        // 870 kept, 500 allowed: the oldest unused (1, 4) go; 2 is held,
        // 6 is on a page, 3 failed (no bytes), and 5 fits once the budget is met.
        assert_eq!(trim_unused(&mut map, &mut order, &mut used, &mut bytes, 500, size, &on_page), 400);
        assert_eq!(bytes, 470);
        assert_eq!(order, VecDeque::from([2, 3, 6, 5]));
        assert!(used.is_empty(), "a dropped key leaves no second-chance mark");
        assert_eq!(trim_unused(&mut map, &mut order, &mut used, &mut bytes, 500, size, &on_page), 0, "within budget");
        // Once nothing holds or shows them, they can go too.
        drop(held);
        assert_eq!(trim_unused(&mut map, &mut order, &mut used, &mut bytes, 0, size, &on_page), 450);
        assert_eq!(bytes, 20);
        assert_eq!(order, VecDeque::from([3, 6]));
        assert_eq!(trim_unused(&mut map, &mut order, &mut used, &mut bytes, 0, size, &|_| false), 20);
        assert_eq!(bytes, 0);
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn a_landing_wakes_its_waiter() {
        use std::future::Future;
        use std::task::{Context, Poll, Wake, Waker};
        struct Flag(std::sync::atomic::AtomicBool);
        impl Wake for Flag {
            fn wake(self: Arc<Self>) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let flag = Arc::new(Flag(std::sync::atomic::AtomicBool::new(false)));
        let waker = Waker::from(flag.clone());
        let mut cx = Context::from_waker(&waker);
        let seen = landed();
        let mut waiting = landed_since(seen.wrapping_sub(1));
        assert!(matches!(std::pin::Pin::new(&mut waiting).poll(&mut cx), Poll::Ready(_)), "already landed");
        // A real landing: a job the drawing thread finishes.
        let mut waiting = landed_since(landed());
        let first = std::pin::Pin::new(&mut waiting).poll(&mut cx);
        if first.is_pending() {
            submit(vec![Job::File(FileKey { path: PathBuf::from("/nonexistent/reze-test.png"), stamp: Stamp::embedded(7, 0) })]);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !flag.0.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(flag.0.load(Ordering::SeqCst), "the drawing thread woke the waiter");
        }
        assert!(matches!(std::pin::Pin::new(&mut waiting).poll(&mut cx), Poll::Ready(_)));
    }
}
