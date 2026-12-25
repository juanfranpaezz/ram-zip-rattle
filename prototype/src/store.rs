//! RamZip: almacen en memoria por bloques fijos con dedup por hash (blake3)
//! + compresion por bloque + copy-on-write a nivel bloque + cache caliente.
use std::collections::HashMap;
use std::cell::RefCell;
thread_local! {
    // contextos zstd reutilizados (crear uno por llamada cuesta caro); ZSTD_REUSE=0 vuelve al modo viejo para medir
    static ZD: RefCell<zstd::bulk::Decompressor<'static>> = RefCell::new(zstd::bulk::Decompressor::new().unwrap());
    static ZC: RefCell<Option<(i32, zstd::bulk::Compressor<'static>)>> = RefCell::new(None);
    static REUSE: bool = std::env::var("ZSTD_REUSE").map(|v| v != "0").unwrap_or(true);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Codec { None, Lz4, Zstd(i32), Zlib(u32) }

impl Codec {
    pub fn name(&self) -> String {
        match self { Codec::None => "none".into(), Codec::Lz4 => "lz4".into(),
            Codec::Zstd(l) => format!("zstd{}", l), Codec::Zlib(l) => format!("zlib{}", l) }
    }
    pub fn compress_pub(&self, raw: &[u8]) -> Vec<u8> { self.compress(raw) }
    pub fn decompress_pub(&self, c: &[u8], out: &mut [u8]) { self.decompress(c, out) }
    fn compress(&self, raw: &[u8]) -> Vec<u8> {
        match *self {
            Codec::None => raw.to_vec(),
            Codec::Lz4 => lz4_flex::block::compress(raw),
            Codec::Zstd(l) => if REUSE.with(|r| *r) { ZC.with(|c| { let mut c = c.borrow_mut();
                if c.as_ref().map(|x| x.0) != Some(l) { *c = Some((l, zstd::bulk::Compressor::new(l).unwrap())); }
                c.as_mut().unwrap().1.compress(raw).unwrap() }) } else { zstd::bulk::compress(raw, l).unwrap() },
            Codec::Zlib(l) => {
                use std::io::Write;
                let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(l));
                e.write_all(raw).unwrap(); e.finish().unwrap()
            }
        }
    }
    fn decompress(&self, c: &[u8], out: &mut [u8]) {
        match *self {
            Codec::None => out.copy_from_slice(c),
            Codec::Lz4 => { let n = lz4_flex::block::decompress_into(c, out).unwrap(); assert_eq!(n, out.len()); }
            Codec::Zstd(_) => { let n = if REUSE.with(|r| *r) { ZD.with(|d| d.borrow_mut().decompress_to_buffer(c, out).unwrap()) } else { zstd::bulk::decompress_to_buffer(c, out).unwrap() }; assert_eq!(n, out.len()); }
            Codec::Zlib(_) => {
                use std::io::Read;
                let mut d = flate2::read::ZlibDecoder::new(c);
                d.read_exact(out).unwrap();
            }
        }
    }
}

struct PBlock { data: Box<[u8]>, raw: bool, refs: u32, hash: [u8; 16] }

struct CacheEnt { lblock: usize, buf: Vec<u8>, dirty: bool, refbit: bool }

pub struct Store {
    pub bs: usize,
    pub len: usize,
    pub codec: Codec,
    pub dedup: bool,
    table: Vec<u32>,              // bloque logico -> id fisico
    blocks: Vec<Option<PBlock>>,  // bloques fisicos
    free: Vec<u32>,
    index: HashMap<[u8; 16], u32>,
    cache: Vec<CacheEnt>,
    cache_cap: usize,
    cmap: HashMap<usize, usize>,
    hand: usize,
    pub stats_dedup_hits: u64,
}

impl Store {
    pub fn new(bs: usize, codec: Codec, dedup: bool, cache_cap: usize) -> Self {
        Store { bs, len: 0, codec, dedup, table: Vec::new(), blocks: Vec::new(), free: Vec::new(),
            index: HashMap::new(), cache: Vec::new(), cache_cap, cmap: HashMap::new(), hand: 0, stats_dedup_hits: 0 }
    }

    fn hash(b: &[u8]) -> [u8; 16] { let h = blake3::hash(b); let mut o = [0u8; 16]; o.copy_from_slice(&h.as_bytes()[..16]); o }

    /// Guarda un bloque crudo y devuelve su id fisico (dedup si esta activo).
    fn intern(&mut self, raw: &[u8]) -> u32 {
        let h = Self::hash(raw);
        if self.dedup {
            if let Some(&id) = self.index.get(&h) {
                self.blocks[id as usize].as_mut().unwrap().refs += 1;
                self.stats_dedup_hits += 1;
                return id;
            }
        }
        let c = self.codec.compress(raw);
        let (data, rawf) = if c.len() >= raw.len() { (raw.to_vec().into_boxed_slice(), true) } else { (c.into_boxed_slice(), false) };
        let pb = PBlock { data, raw: rawf, refs: 1, hash: h };
        let id = if let Some(id) = self.free.pop() { self.blocks[id as usize] = Some(pb); id }
                 else { self.blocks.push(Some(pb)); (self.blocks.len() - 1) as u32 };
        if self.dedup { self.index.insert(h, id); }
        id
    }

    fn release(&mut self, id: u32) {
        let pb = self.blocks[id as usize].as_mut().unwrap();
        pb.refs -= 1;
        if pb.refs == 0 {
            let h = pb.hash;
            self.blocks[id as usize] = None;
            if self.dedup && self.index.get(&h) == Some(&id) { self.index.remove(&h); }
            self.free.push(id);
        }
    }

    fn load(&self, id: u32, out: &mut [u8]) {
        let pb = self.blocks[id as usize].as_ref().unwrap();
        if pb.raw { out.copy_from_slice(&pb.data) } else { self.codec.decompress(&pb.data, out) }
    }

    /// Agrega datos al final (len multiplo de bs salvo el ultimo bloque, que se rellena con ceros)
    pub fn append(&mut self, data: &[u8]) {
        assert!(self.len % self.bs == 0);
        for ch in data.chunks(self.bs) {
            let id = if ch.len() == self.bs { self.intern(ch) } else {
                let mut b = vec![0u8; self.bs]; b[..ch.len()].copy_from_slice(ch); self.intern(&b) };
            self.table.push(id);
        }
        self.len += data.len();
    }

    fn cache_slot(&mut self, lb: usize) -> usize {
        if let Some(&i) = self.cmap.get(&lb) { self.cache[i].refbit = true; return i; }
        let mut buf = vec![0u8; self.bs];
        self.load(self.table[lb], &mut buf);
        if self.cache.len() < self.cache_cap.max(1) {
            self.cache.push(CacheEnt { lblock: lb, buf, dirty: false, refbit: true });
            let i = self.cache.len() - 1; self.cmap.insert(lb, i); return i;
        }
        // CLOCK (aproxima LRU en O(1) amortizado)
        let n = self.cache.len();
        loop { if self.cache[self.hand].refbit { self.cache[self.hand].refbit = false; self.hand = (self.hand + 1) % n; } else { break; } }
        let v = self.hand; self.hand = (self.hand + 1) % n;
        self.writeback(v);
        let old = self.cache[v].lblock; self.cmap.remove(&old);
        self.cache[v] = CacheEnt { lblock: lb, buf, dirty: false, refbit: true };
        self.cmap.insert(lb, v);
        v
    }

    fn writeback(&mut self, i: usize) {
        if !self.cache[i].dirty { return; }
        let lb = self.cache[i].lblock;
        let buf = std::mem::take(&mut self.cache[i].buf);
        let old = self.table[lb];
        let new = self.intern(&buf);       // copy-on-write: bloque nuevo, el viejo se libera si nadie lo usa
        self.table[lb] = new;
        self.release(old);
        self.cache[i].buf = buf;
        self.cache[i].dirty = false;
    }

    pub fn flush(&mut self) { for i in 0..self.cache.len() { self.writeback(i); } }

    pub fn read(&mut self, off: usize, out: &mut [u8]) {
        assert!(off + out.len() <= self.len);
        let mut done = 0;
        while done < out.len() {
            let p = off + done; let lb = p / self.bs; let o = p % self.bs;
            let n = (self.bs - o).min(out.len() - done);
            let s = self.cache_slot(lb);
            out[done..done + n].copy_from_slice(&self.cache[s].buf[o..o + n]);
            done += n;
        }
    }

    pub fn write(&mut self, off: usize, data: &[u8]) {
        assert!(off + data.len() <= self.len);
        let mut done = 0;
        while done < data.len() {
            let p = off + done; let lb = p / self.bs; let o = p % self.bs;
            let n = (self.bs - o).min(data.len() - done);
            let s = self.cache_slot(lb);
            self.cache[s].buf[o..o + n].copy_from_slice(&data[done..done + n]);
            self.cache[s].dirty = true;
            if self.cache_cap == 0 { self.writeback(s); }
            done += n;
        }
    }

    /// Bytes fisicos estimados: datos comprimidos + metadatos + cache
    pub fn phys_bytes(&self) -> (usize, usize, usize) {
        let data: usize = self.blocks.iter().flatten().map(|b| b.data.len()).sum();
        let live = self.blocks.iter().flatten().count();
        let meta = self.table.len() * 4 + self.blocks.len() * std::mem::size_of::<Option<PBlock>>()
            + live * 16 /*cabecera malloc aprox*/ + if self.dedup { self.index.capacity() * (16 + 4 + 8) } else { 0 };
        let cache = self.cache.len() * (self.bs + 48);
        (data, meta, cache)
    }
    pub fn unique_blocks(&self) -> usize { self.blocks.iter().flatten().count() }
    pub fn logical_blocks(&self) -> usize { self.table.len() }

    /// Verifica invariantes: refcounts == referencias reales de la tabla
    pub fn check_refcounts(&self) -> bool {
        let mut cnt = vec![0u32; self.blocks.len()];
        for &id in &self.table { cnt[id as usize] += 1; }
        self.blocks.iter().enumerate().all(|(i, b)| match b { Some(b) => b.refs == cnt[i], None => cnt[i] == 0 })
    }
}
