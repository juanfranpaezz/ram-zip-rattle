//! ctxarena: arena de contextos de agentes en RAM.
//! Bloques cortados por contenido (CDC), dedup por blake3 en un pool compartido, compresion por bloque
//! (zstd/lz4), copy-on-write, prefijos compartidos (system prompt + tools), fork barato y freeze de colas.
//! Todo el camino caliente es determinista: nada de LLM ni red.
use std::collections::HashMap;
use std::fmt;

pub mod planner;
pub mod toon;
#[cfg(feature = "python")]
mod py;

pub type SessionId = u64;
pub type PrefixId = u64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Codec { None, Lz4, Zstd(i32) }

impl Codec {
    pub fn parse(s: &str) -> Option<Codec> {
        match s {
            "none" | "raw" => Some(Codec::None),
            "lz4" => Some(Codec::Lz4),
            "zstd" => Some(Codec::Zstd(1)),
            _ => s.strip_prefix("zstd").and_then(|l| l.parse::<i32>().ok()).filter(|l| (-7..=22).contains(l)).map(Codec::Zstd),
        }
    }
    pub fn name(&self) -> String {
        match self { Codec::None => "none".into(), Codec::Lz4 => "lz4".into(), Codec::Zstd(l) => format!("zstd{}", l) }
    }
}

/// Politica de almacenamiento (la elige el planificador fuera de linea, ver planner.rs)
#[derive(Clone, Debug, PartialEq)]
pub struct Policy { pub block_size: usize, pub cdc: bool, pub codec: Codec, pub dedup: bool, pub cache_bytes: usize }

impl Default for Policy {
    fn default() -> Self { Policy { block_size: 4096, cdc: true, codec: Codec::Zstd(1), dedup: true, cache_bytes: 0 } }
}
impl Policy {
    pub fn describe(&self) -> String {
        format!("{}:{}{}:dedup{}:cache{}", self.codec.name(), if self.cdc { "cdc" } else { "fixed" }, self.block_size, self.dedup as u8, self.cache_bytes)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Error { NoSession(SessionId), NoPrefix(PrefixId), OutOfRange { len: usize, off: usize, n: usize }, BadPolicy(String) }
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::NoSession(s) => write!(f, "no existe la sesion {}", s),
            Error::NoPrefix(p) => write!(f, "no existe el prefijo {}", p),
            Error::OutOfRange { len, off, n } => write!(f, "rango fuera del contexto: off {} + n {} > len {}", off, n, len),
            Error::BadPolicy(m) => write!(f, "politica invalida: {}", m),
        }
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub sessions: usize, pub prefixes: usize,
    /// bytes que ve el orquestador (suma de largos de contexto)
    pub logical_bytes: usize,
    /// estimacion de RAM propia: data + meta + colas + cache
    pub physical_bytes: usize,
    pub data_bytes: usize, pub meta_bytes: usize, pub tail_bytes: usize, pub cache_bytes: usize,
    pub unique_blocks: usize, pub logical_blocks: usize,
    pub cache_hits: u64, pub cache_misses: u64, pub dedup_hits: u64,
}
impl Stats {
    pub fn ratio(&self) -> f64 { if self.physical_bytes == 0 { 0.0 } else { self.logical_bytes as f64 / self.physical_bytes as f64 } }
}

struct Block { data: Box<[u8]>, raw: bool, refs: u32, len: u32, hash: [u8; 16] }

/// Cache CLOCK de bloques descomprimidos, por id fisico (un bloque compartido queda caliente una sola vez)
struct Cache { slots: Vec<(u32, Vec<u8>, bool)>, map: HashMap<u32, usize>, hand: usize, bytes: usize, budget: usize }
impl Cache {
    fn get(&mut self, id: u32) -> Option<&[u8]> {
        let &i = self.map.get(&id)?; self.slots[i].2 = true; Some(&self.slots[i].1)
    }
    fn remove(&mut self, id: u32) {
        if let Some(i) = self.map.remove(&id) {
            self.bytes -= self.slots[i].1.len(); self.slots.swap_remove(i);
            if i < self.slots.len() { let m = self.slots[i].0; self.map.insert(m, i); }
        }
    }
    fn insert(&mut self, id: u32, buf: Vec<u8>) {
        if buf.len() > self.budget || self.map.contains_key(&id) { return; }
        while self.bytes + buf.len() > self.budget && !self.slots.is_empty() {
            let n = self.slots.len(); let i = self.hand % n;
            if self.slots[i].2 { self.slots[i].2 = false; self.hand = (i + 1) % n; continue; }
            let v = self.slots[i].0; self.remove(v);
        }
        self.bytes += buf.len(); self.slots.push((id, buf, false)); self.map.insert(id, self.slots.len() - 1);
    }
}

struct Store {
    codec: Codec, dedup: bool,
    pool: Vec<Option<Block>>, free: Vec<u32>, index: HashMap<[u8; 16], u32>, cache: Cache,
    zc: Option<zstd::bulk::Compressor<'static>>, zd: Option<zstd::bulk::Decompressor<'static>>,
    hits: u64, misses: u64, dedup_hits: u64,
}

fn hash16(b: &[u8]) -> [u8; 16] { let h = blake3::hash(b); let mut o = [0u8; 16]; o.copy_from_slice(&h.as_bytes()[..16]); o }

impl Store {
    fn intern(&mut self, raw: &[u8]) -> u32 {
        let h = hash16(raw);
        if self.dedup {
            if let Some(&id) = self.index.get(&h) {
                let b = self.pool[id as usize].as_mut().unwrap();
                if b.len as usize == raw.len() { b.refs += 1; self.dedup_hits += 1; return id; }
            }
        }
        let c = match self.codec {
            Codec::None => None,
            Codec::Lz4 => Some(lz4_flex::block::compress(raw)),
            Codec::Zstd(_) => Some(self.zc.as_mut().unwrap().compress(raw).expect("zstd compress")),
        };
        let (data, rawf) = match c { Some(c) if c.len() < raw.len() => (c.into_boxed_slice(), false), _ => (raw.to_vec().into_boxed_slice(), true) };
        let b = Block { data, raw: rawf, refs: 1, len: raw.len() as u32, hash: h };
        let id = if let Some(id) = self.free.pop() { self.pool[id as usize] = Some(b); id } else { self.pool.push(Some(b)); (self.pool.len() - 1) as u32 };
        if self.dedup { self.index.insert(h, id); }
        id
    }
    fn incref(&mut self, id: u32) { self.pool[id as usize].as_mut().unwrap().refs += 1; }
    fn release(&mut self, id: u32) {
        let b = self.pool[id as usize].as_mut().unwrap(); b.refs -= 1;
        if b.refs == 0 {
            let h = b.hash; self.pool[id as usize] = None; self.free.push(id);
            if self.dedup && self.index.get(&h) == Some(&id) { self.index.remove(&h); }
            self.cache.remove(id);
        }
    }
    /// agrega el contenido del bloque al final de out
    fn load(&mut self, id: u32, out: &mut Vec<u8>) {
        if let Some(b) = self.cache.get(id) { out.extend_from_slice(b); self.hits += 1; return; }
        self.misses += 1;
        let b = self.pool[id as usize].as_ref().unwrap();
        let st = out.len(); let n = b.len as usize; out.resize(st + n, 0);
        if b.raw { out[st..].copy_from_slice(&b.data); } else {
            match self.codec {
                Codec::Lz4 => { lz4_flex::block::decompress_into(&b.data, &mut out[st..]).expect("lz4"); }
                Codec::Zstd(_) => { self.zd.as_mut().unwrap().decompress_to_buffer(&b.data[..], &mut out[st..]).expect("zstd"); }
                Codec::None => unreachable!(),
            }
        }
        if self.cache.budget >= n && n > 0 { let v = out[st..].to_vec(); self.cache.insert(id, v); }
    }
}

#[derive(Clone)]
struct Sess { ids: Vec<u32>, ends: Vec<u64>, tail: Vec<u8>, scan: usize, h: u64, touch: u64 }
impl Sess {
    fn new() -> Self { Sess { ids: Vec::new(), ends: Vec::new(), tail: Vec::new(), scan: 0, h: 0, touch: 0 } }
    fn body(&self) -> usize { *self.ends.last().unwrap_or(&0) as usize }
    fn len(&self) -> usize { self.body() + self.tail.len() }
}

fn emit(st: &mut Store, bs: usize, s: &mut Sess, n: usize) {
    let id = st.intern(&s.tail[..n]);
    s.tail.drain(..n);
    let prev = s.body() as u64;
    s.ids.push(id); s.ends.push(prev + n as u64);
    let l = s.tail.len(); if s.tail.capacity() > l + 2 * bs { s.tail.shrink_to(l + bs); }
}

fn feed(st: &mut Store, pol: &Policy, gear: &[u64; 256], s: &mut Sess) {
    let bs = pol.block_size;
    if !pol.cdc { while s.tail.len() >= bs { emit(st, bs, s, bs); } return; }
    let (mn, mx, mask) = (bs / 4, bs * 4, (bs as u64).next_power_of_two() - 1);
    loop {
        let (mut i, mut h) = (s.scan, s.h); let mut cut = None;
        while i < s.tail.len() {
            h = (h << 1).wrapping_add(gear[s.tail[i] as usize]); i += 1;
            if (i >= mn && (h & mask) == 0) || i >= mx { cut = Some(i); break; }
        }
        match cut { Some(c) => { s.scan = 0; s.h = 0; emit(st, bs, s, c); } None => { s.scan = i; s.h = h; return; } }
    }
}

pub struct Arena {
    pol: Policy, st: Store, sess: HashMap<SessionId, Sess>, pre: HashMap<PrefixId, Sess>,
    next: u64, clock: u64, gear: Box<[u64; 256]>,
}

macro_rules! sess_mut { ($self:ident, $id:expr) => { $self.sess.get_mut(&$id).ok_or(Error::NoSession($id))? } }

impl Arena {
    pub fn new(pol: Policy) -> Result<Arena> {
        if pol.block_size < 64 || pol.block_size > (1 << 20) { return Err(Error::BadPolicy(format!("block_size {} fuera de 64..=1MiB", pol.block_size))); }
        let mut gear = Box::new([0u64; 256]); let mut x: u64 = 42;
        for g in gear.iter_mut() { x ^= x << 13; x ^= x >> 7; x ^= x << 17; *g = x; }
        let (zc, zd) = match pol.codec {
            Codec::Zstd(l) => (Some(zstd::bulk::Compressor::new(l).map_err(|e| Error::BadPolicy(e.to_string()))?), Some(zstd::bulk::Decompressor::new().map_err(|e| Error::BadPolicy(e.to_string()))?)),
            _ => (None, None),
        };
        let st = Store { codec: pol.codec, dedup: pol.dedup, pool: Vec::new(), free: Vec::new(), index: HashMap::new(),
            cache: Cache { slots: Vec::new(), map: HashMap::new(), hand: 0, bytes: 0, budget: pol.cache_bytes }, zc, zd, hits: 0, misses: 0, dedup_hits: 0 };
        Ok(Arena { pol, st, sess: HashMap::new(), pre: HashMap::new(), next: 1, clock: 0, gear })
    }
    pub fn policy(&self) -> &Policy { &self.pol }
    fn tick(&mut self) -> u64 { self.clock += 1; self.clock }

    /// Registra un prefijo compartido (system prompt + tools). Se corta y comprime UNA vez; las sesiones lo referencian.
    pub fn register_prefix(&mut self, bytes: &[u8]) -> PrefixId {
        let mut s = Sess::new(); s.tail.extend_from_slice(bytes);
        feed(&mut self.st, &self.pol, &self.gear, &mut s);
        let n = s.tail.len(); if n > 0 { emit(&mut self.st, self.pol.block_size, &mut s, n); }
        s.tail = Vec::new(); s.scan = 0; s.h = 0;
        let id = self.next; self.next += 1; self.pre.insert(id, s); id
    }
    pub fn drop_prefix(&mut self, p: PrefixId) -> Result<()> {
        let s = self.pre.remove(&p).ok_or(Error::NoPrefix(p))?;
        for id in s.ids { self.st.release(id); } Ok(())
    }
    pub fn create_session(&mut self, prefix: Option<PrefixId>) -> Result<SessionId> {
        let mut s = match prefix { Some(p) => self.pre.get(&p).ok_or(Error::NoPrefix(p))?.clone(), None => Sess::new() };
        for &id in &s.ids { self.st.incref(id); }
        s.touch = self.tick();
        let id = self.next; self.next += 1; self.sess.insert(id, s); Ok(id)
    }
    pub fn append(&mut self, sid: SessionId, data: &[u8]) -> Result<usize> {
        let clk = self.tick(); let s = sess_mut!(self, sid); s.touch = clk;
        s.tail.extend_from_slice(data);
        feed(&mut self.st, &self.pol, &self.gear, s);
        Ok(s.len())
    }
    pub fn len(&self, sid: SessionId) -> Result<usize> { Ok(self.sess.get(&sid).ok_or(Error::NoSession(sid))?.len()) }
    pub fn read_context(&mut self, sid: SessionId) -> Result<Vec<u8>> { let mut v = Vec::new(); self.read_context_into(sid, &mut v)?; Ok(v) }
    pub fn read_context_into(&mut self, sid: SessionId, out: &mut Vec<u8>) -> Result<()> {
        let clk = self.tick(); let s = sess_mut!(self, sid); s.touch = clk;
        out.clear(); out.reserve(s.len());
        for &id in &s.ids { self.st.load(id, out); }
        out.extend_from_slice(&s.tail); Ok(())
    }
    /// Lee [off, off+n) descomprimiendo solo los bloques tocados
    pub fn read_range(&mut self, sid: SessionId, off: usize, n: usize) -> Result<Vec<u8>> {
        let clk = self.tick(); let s = sess_mut!(self, sid); s.touch = clk;
        let len = s.len(); if off.checked_add(n).map_or(true, |e| e > len) { return Err(Error::OutOfRange { len, off, n }); }
        let body = s.body(); let end = off + n; let mut out = Vec::with_capacity(n); let mut p = off; let mut tmp = Vec::new();
        while p < end && p < body {
            let k = s.ends.partition_point(|&e| (e as usize) <= p);
            let start = if k == 0 { 0 } else { s.ends[k - 1] as usize }; let bend = s.ends[k] as usize;
            tmp.clear(); self.st.load(s.ids[k], &mut tmp);
            let take = bend.min(end); out.extend_from_slice(&tmp[p - start..take - start]); p = take;
        }
        if p < end { out.extend_from_slice(&s.tail[p - body..end - body]); }
        Ok(out)
    }
    /// Sobrescribe bytes (mismo largo) en cualquier punto: copy-on-write por bloque, el resto queda compartido
    pub fn edit(&mut self, sid: SessionId, off: usize, data: &[u8]) -> Result<()> {
        let clk = self.tick(); let s = sess_mut!(self, sid); s.touch = clk;
        let len = s.len(); if off.checked_add(data.len()).map_or(true, |e| e > len) { return Err(Error::OutOfRange { len, off, n: data.len() }); }
        let body = s.body(); let mut done = 0; let mut blk = Vec::new();
        while done < data.len() {
            let p = off + done;
            if p >= body { let t = p - body; let n = data.len() - done; s.tail[t..t + n].copy_from_slice(&data[done..]); break; }
            let k = s.ends.partition_point(|&e| (e as usize) <= p);
            let start = if k == 0 { 0 } else { s.ends[k - 1] as usize }; let end = s.ends[k] as usize;
            let n = (end - p).min(data.len() - done);
            let old = s.ids[k];
            blk.clear(); self.st.load(old, &mut blk);
            blk[p - start..p - start + n].copy_from_slice(&data[done..done + n]);
            let new = self.st.intern(&blk);
            s.ids[k] = new; self.st.release(old);
            done += n;
        }
        Ok(())
    }
    /// Corta el contexto a new_len bytes (reintentar un turno, deshacer)
    pub fn truncate(&mut self, sid: SessionId, new_len: usize) -> Result<()> {
        let clk = self.tick(); let s = sess_mut!(self, sid); s.touch = clk;
        let len = s.len(); if new_len > len { return Err(Error::OutOfRange { len, off: new_len, n: 0 }); }
        let body = s.body();
        if new_len >= body { s.tail.truncate(new_len - body); }
        else {
            let k = s.ends.partition_point(|&e| (e as usize) <= new_len);
            let start = if k == 0 { 0 } else { s.ends[k - 1] as usize };
            let mut keep = Vec::new();
            if new_len > start { self.st.load(s.ids[k], &mut keep); keep.truncate(new_len - start); }
            for &id in &s.ids[k..] { self.st.release(id); }
            s.ids.truncate(k); s.ends.truncate(k); s.tail = keep;
        }
        s.scan = 0; s.h = 0;
        Ok(())
    }
    /// Rama barata: comparte todos los bloques (solo suma refcounts) y copia la cola
    pub fn fork(&mut self, sid: SessionId) -> Result<SessionId> {
        let clk = self.tick();
        let mut s = self.sess.get(&sid).ok_or(Error::NoSession(sid))?.clone();
        for &id in &s.ids { self.st.incref(id); }
        s.touch = clk; let id = self.next; self.next += 1; self.sess.insert(id, s); Ok(id)
    }
    pub fn drop_session(&mut self, sid: SessionId) -> Result<()> {
        let s = self.sess.remove(&sid).ok_or(Error::NoSession(sid))?;
        for id in s.ids { self.st.release(id); } Ok(())
    }
    /// Comprime tambien la cola de una sesion quieta. Devuelve los bytes congelados.
    pub fn freeze(&mut self, sid: SessionId) -> Result<usize> {
        let s = sess_mut!(self, sid);
        let n = s.tail.len(); if n > 0 { emit(&mut self.st, self.pol.block_size, s, n); }
        s.tail = Vec::new(); s.scan = 0; s.h = 0; Ok(n)
    }
    /// Congela las sesiones sin actividad en las ultimas idle_ops operaciones de la arena. Devuelve cuantas.
    pub fn freeze_idle(&mut self, idle_ops: u64) -> usize {
        let clk = self.clock;
        let ids: Vec<u64> = self.sess.iter().filter(|(_, s)| !s.tail.is_empty() && clk.saturating_sub(s.touch) >= idle_ops).map(|(&k, _)| k).collect();
        for &k in &ids { let _ = self.freeze(k); }
        ids.len()
    }
    /// Devuelve capacidad sobrante al allocator
    pub fn compact(&mut self) {
        for s in self.sess.values_mut() { s.ids.shrink_to_fit(); s.ends.shrink_to_fit(); s.tail.shrink_to_fit(); }
        while matches!(self.st.pool.last(), Some(None)) { self.st.pool.pop(); }
        let n = self.st.pool.len() as u32; self.st.free.retain(|&f| f < n);
        self.st.pool.shrink_to_fit(); self.st.free.shrink_to_fit(); self.st.index.shrink_to_fit(); self.sess.shrink_to_fit();
    }
    pub fn sessions(&self) -> Vec<SessionId> { let mut v: Vec<_> = self.sess.keys().cloned().collect(); v.sort(); v }
    pub fn stats(&self) -> Stats {
        let st = &self.st;
        let data: usize = st.pool.iter().flatten().map(|b| b.data.len() + 16).sum(); // +16: cabecera de malloc aprox
        let live = st.pool.iter().flatten().count();
        let sess_meta = |s: &Sess| s.ids.capacity() * 4 + s.ends.capacity() * 8 + std::mem::size_of::<Sess>() + 24;
        let meta = st.pool.capacity() * std::mem::size_of::<Option<Block>>() + st.free.capacity() * 4
            + if st.dedup { st.index.capacity() * 24 } else { 0 }
            + self.sess.values().map(sess_meta).sum::<usize>() + self.pre.values().map(sess_meta).sum::<usize>();
        let tails: usize = self.sess.values().map(|s| s.tail.capacity()).sum();
        let cache = st.cache.bytes + st.cache.slots.len() * 48;
        Stats { sessions: self.sess.len(), prefixes: self.pre.len(), logical_bytes: self.sess.values().map(|s| s.len()).sum(),
            physical_bytes: data + meta + tails + cache, data_bytes: data, meta_bytes: meta, tail_bytes: tails, cache_bytes: cache,
            unique_blocks: live, logical_blocks: self.sess.values().map(|s| s.ids.len()).sum(),
            cache_hits: st.hits, cache_misses: st.misses, dedup_hits: st.dedup_hits }
    }
    /// Invariantes: refcount == referencias reales (sesiones + prefijos), indice de dedup consistente, ends crecientes
    pub fn check(&self) -> std::result::Result<(), String> {
        let st = &self.st; let mut cnt = vec![0u32; st.pool.len()];
        for s in self.sess.values().chain(self.pre.values()) {
            if s.ids.len() != s.ends.len() { return Err("ids/ends desalineados".into()); }
            let mut prev = 0u64;
            for (k, &id) in s.ids.iter().enumerate() {
                let b = st.pool.get(id as usize).and_then(|b| b.as_ref()).ok_or(format!("bloque {} colgado", id))?;
                if s.ends[k] - prev != b.len as u64 { return Err(format!("largo de bloque {} inconsistente", id)); }
                prev = s.ends[k]; cnt[id as usize] += 1;
            }
        }
        for (i, b) in st.pool.iter().enumerate() {
            match b {
                Some(b) => { if b.refs != cnt[i] { return Err(format!("refcount bloque {}: {} vs {}", i, b.refs, cnt[i])); }
                    if st.dedup && st.index.get(&b.hash).is_none() { return Err(format!("bloque {} fuera del indice", i)); } }
                None => if cnt[i] != 0 { return Err(format!("bloque libre {} referenciado", i)); },
            }
        }
        for (_, &id) in &st.index { if st.pool.get(id as usize).map_or(true, |b| b.is_none()) { return Err("indice apunta a bloque libre".into()); } }
        Ok(())
    }
}
