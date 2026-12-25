//! Arena de contextos de agentes: N sesiones, cada una = lista de bloques (ids fisicos) + cola caliente sin comprimir.
//! Pool fisico compartido, direccionado por contenido (dedup), inmutable (CoW). Cache caliente por id fisico:
//! un bloque compartido (system prompt) queda caliente UNA vez para todas las sesiones.
use std::collections::HashMap;
use crate::store::Codec;

struct PB { data: Box<[u8]>, raw: bool, refs: u32, len: u32, hash: [u8; 16] }
struct Slot { id: u32, buf: Vec<u8>, refbit: bool }
pub struct Sess { ids: Vec<u32>, ends: Vec<u64>, tail: Vec<u8>, scan: usize, h: u64 }

pub struct Arena {
    pub bs: usize, pub cdc: bool, pub codec: Codec, pub dedup: bool, pub cache_budget: usize,
    pool: Vec<Option<PB>>, free: Vec<u32>, index: HashMap<[u8; 16], u32>,
    pub sess: Vec<Sess>,
    slots: Vec<Slot>, cmap: HashMap<u32, usize>, hand: usize, cache_bytes: usize,
    gear: [u64; 256],
    pub hits: u64, pub misses: u64,
}

impl Arena {
    pub fn new(bs: usize, cdc: bool, codec: Codec, dedup: bool, cache_budget: usize) -> Self {
        let mut gear = [0u64; 256]; let mut x: u64 = 42;
        for g in gear.iter_mut() { x ^= x << 13; x ^= x >> 7; x ^= x << 17; *g = x; }
        Arena { bs, cdc, codec, dedup, cache_budget, pool: Vec::new(), free: Vec::new(), index: HashMap::new(), sess: Vec::new(),
            slots: Vec::new(), cmap: HashMap::new(), hand: 0, cache_bytes: 0, gear, hits: 0, misses: 0 }
    }
    pub fn new_session(&mut self) -> usize { self.sess.push(Sess { ids: Vec::new(), ends: Vec::new(), tail: Vec::new(), scan: 0, h: 0 }); self.sess.len() - 1 }

    fn hash(b: &[u8]) -> [u8; 16] { let h = blake3::hash(b); let mut o = [0u8; 16]; o.copy_from_slice(&h.as_bytes()[..16]); o }

    fn intern(&mut self, raw: &[u8]) -> u32 {
        let h = Self::hash(raw);
        if self.dedup { if let Some(&id) = self.index.get(&h) { self.pool[id as usize].as_mut().unwrap().refs += 1; return id; } }
        let c = self.codec.compress_pub(raw);
        let (data, rawf) = if c.len() >= raw.len() { (raw.to_vec().into_boxed_slice(), true) } else { (c.into_boxed_slice(), false) };
        let pb = PB { data, raw: rawf, refs: 1, len: raw.len() as u32, hash: h };
        let id = if let Some(id) = self.free.pop() { self.pool[id as usize] = Some(pb); id } else { self.pool.push(Some(pb)); (self.pool.len() - 1) as u32 };
        if self.dedup { self.index.insert(h, id); }
        id
    }
    fn release(&mut self, id: u32) {
        let pb = self.pool[id as usize].as_mut().unwrap(); pb.refs -= 1;
        if pb.refs == 0 {
            let h = pb.hash; self.pool[id as usize] = None; self.free.push(id);
            if self.dedup && self.index.get(&h) == Some(&id) { self.index.remove(&h); }
            if let Some(i) = self.cmap.remove(&id) { // sacar de la cache (el id se reusa)
                self.cache_bytes -= self.slots[i].buf.len(); self.slots[i].buf = Vec::new(); self.slots[i].id = u32::MAX; self.slots[i].refbit = false;
            }
        }
    }

    /// Devuelve el contenido de un bloque: de la cache caliente o descomprimiendo (y cacheando si hay presupuesto)
    fn with_block<F: FnMut(&[u8])>(&mut self, id: u32, mut f: F) {
        if let Some(&i) = self.cmap.get(&id) { self.slots[i].refbit = true; self.hits += 1; f(&self.slots[i].buf); return; }
        self.misses += 1;
        let pb = self.pool[id as usize].as_ref().unwrap();
        let mut buf = vec![0u8; pb.len as usize];
        if pb.raw { buf.copy_from_slice(&pb.data) } else { self.codec.decompress_pub(&pb.data, &mut buf) }
        f(&buf);
        if self.cache_budget >= buf.len() { self.cache_insert(id, buf); }
    }
    fn cache_insert(&mut self, id: u32, buf: Vec<u8>) {
        while self.cache_bytes + buf.len() > self.cache_budget && !self.slots.is_empty() {
            let n = self.slots.len(); let i = self.hand % n;
            if self.slots[i].refbit { self.slots[i].refbit = false; self.hand = (i + 1) % n; continue; }
            if self.slots[i].id != u32::MAX { self.cmap.remove(&self.slots[i].id); self.cache_bytes -= self.slots[i].buf.len(); }
            self.slots.swap_remove(i);
            if i < self.slots.len() { let moved = self.slots[i].id; if moved != u32::MAX { self.cmap.insert(moved, i); } }
        }
        self.cache_bytes += buf.len();
        self.slots.push(Slot { id, buf, refbit: false }); self.cmap.insert(id, self.slots.len() - 1);
    }

    fn emit(&mut self, s: usize, n: usize) {
        let chunk: Vec<u8> = self.sess[s].tail.drain(..n).collect();
        let id = self.intern(&chunk);
        let prev = *self.sess[s].ends.last().unwrap_or(&0);
        self.sess[s].ids.push(id); self.sess[s].ends.push(prev + n as u64);
        let l = self.sess[s].tail.len(); if self.sess[s].tail.capacity() > l + self.bs { self.sess[s].tail.shrink_to(l + self.bs / 2); }
    }

    pub fn append(&mut self, s: usize, data: &[u8]) {
        self.sess[s].tail.extend_from_slice(data);
        if !self.cdc { while self.sess[s].tail.len() >= self.bs { let b = self.bs; self.emit(s, b); } return; }
        let (mn, mx, mask) = (self.bs / 4, self.bs * 4, (self.bs as u64).next_power_of_two() - 1);
        loop {
            let (mut i, mut h) = (self.sess[s].scan, self.sess[s].h); let mut cut = None;
            let t = &self.sess[s].tail;
            while i < t.len() {
                h = (h << 1).wrapping_add(self.gear[t[i] as usize]); i += 1;
                if (i >= mn && (h & mask) == 0) || i >= mx { cut = Some(i); break; }
            }
            match cut { Some(c) => { self.sess[s].scan = 0; self.sess[s].h = 0; self.emit(s, c); }
                        None => { self.sess[s].scan = i; self.sess[s].h = h; return; } }
        }
    }

    pub fn len(&self, s: usize) -> usize { *self.sess[s].ends.last().unwrap_or(&0) as usize + self.sess[s].tail.len() }

    pub fn read_full(&mut self, s: usize, out: &mut Vec<u8>) {
        out.clear();
        for k in 0..self.sess[s].ids.len() { let id = self.sess[s].ids[k]; self.with_block(id, |b| out.extend_from_slice(b)); }
        out.extend_from_slice(&self.sess[s].tail);
    }

    /// Sobrescribe bytes (mismo largo) en cualquier punto del contexto: CoW por bloque
    pub fn edit(&mut self, s: usize, off: usize, data: &[u8]) {
        let body = *self.sess[s].ends.last().unwrap_or(&0) as usize;
        let mut done = 0;
        while done < data.len() {
            let p = off + done;
            if p >= body { let t = p - body; let n = data.len() - done; self.sess[s].tail[t..t + n].copy_from_slice(&data[done..]); break; }
            let k = self.sess[s].ends.partition_point(|&e| (e as usize) <= p);
            let start = if k == 0 { 0 } else { self.sess[s].ends[k - 1] as usize };
            let end = self.sess[s].ends[k] as usize;
            let n = (end - p).min(data.len() - done);
            let old = self.sess[s].ids[k];
            let mut blk = Vec::new(); self.with_block(old, |b| blk.extend_from_slice(b));
            blk[p - start..p - start + n].copy_from_slice(&data[done..done + n]);
            let new = self.intern(&blk);
            self.sess[s].ids[k] = new; self.release(old);
            done += n;
        }
    }

    pub fn acct(&self) -> (usize, usize, usize, usize) {
        let data: usize = self.pool.iter().flatten().map(|b| b.data.len()).sum();
        let live = self.pool.iter().flatten().count();
        let meta = self.pool.len() * std::mem::size_of::<Option<PB>>() + live * 16 + if self.dedup { self.index.capacity() * 28 } else { 0 }
            + self.sess.iter().map(|s| s.ids.capacity() * 4 + s.ends.capacity() * 8 + 80).sum::<usize>();
        let tails: usize = self.sess.iter().map(|s| s.tail.capacity()).sum();
        (data, meta, tails, self.cache_bytes + self.slots.len() * 40)
    }
    pub fn check_refcounts(&self) -> bool {
        let mut cnt = vec![0u32; self.pool.len()];
        for s in &self.sess { for &id in &s.ids { cnt[id as usize] += 1; } }
        self.pool.iter().enumerate().all(|(i, b)| match b { Some(b) => b.refs == cnt[i], None => cnt[i] == 0 })
    }
    pub fn unique_blocks(&self) -> usize { self.pool.iter().flatten().count() }
    pub fn logical_blocks(&self) -> usize { self.sess.iter().map(|s| s.ids.len()).sum() }
}
