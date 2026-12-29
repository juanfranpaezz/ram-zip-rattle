//! Fuzz/property test: miles de operaciones aleatorias contra un modelo sin comprimir (HashMap<id, Vec<u8>>),
//! con chequeo de invariantes (refcounts, indice) y de fugas (al final el pool queda vacio).
use ctxarena::*;
use std::collections::HashMap;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 { let mut x = self.0; x ^= x << 13; x ^= x >> 7; x ^= x << 17; self.0 = x; x }
    fn below(&mut self, n: usize) -> usize { (self.next() % n.max(1) as u64) as usize }
}
const VOCAB: &[&str] = &["<user>\n", "<assistant>\n", "<tool_result>\n", "{\"id\":", ",\"plan\":\"pro\"", "lorem ipsum dolor sit amet ", "fn main() { println!(\"hola\"); }\n", "SELECT * FROM t WHERE x = 1;\n", "the quick brown fox ", "\n\n", "ok", "error: not found\n"];
fn payload(r: &mut Rng) -> Vec<u8> {
    let n = r.below(40); let mut v = Vec::new();
    for _ in 0..n { if r.below(10) == 0 { for _ in 0..r.below(200) { v.push(r.next() as u8); } } else { v.extend_from_slice(VOCAB[r.below(VOCAB.len())].as_bytes()); } }
    if r.below(30) == 0 { v.extend(std::iter::repeat(b'x').take(r.below(20000))); }
    v
}

fn run(pol: Policy, seed: u64, ops: usize) -> (usize, usize) {
    let mut r = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
    let mut a = Arena::new(pol.clone()).unwrap();
    let mut m: HashMap<u64, Vec<u8>> = HashMap::new();
    let mut pre: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut dead: Vec<u64> = Vec::new();
    let (mut reads, mut checks) = (0usize, 0usize);
    for op in 0..ops {
        let ids: Vec<u64> = { let mut v: Vec<u64> = m.keys().cloned().collect(); v.sort(); v };
        let pick = |r: &mut Rng| ids[r.below(ids.len())];
        let k = r.below(100);
        if ids.is_empty() || k < 8 {
            if !pre.is_empty() && r.below(2) == 0 { let (p, b) = pre[r.below(pre.len())].clone(); let s = a.create_session(Some(p)).unwrap(); m.insert(s, b); }
            else { let s = a.create_session(None).unwrap(); m.insert(s, Vec::new()); }
        } else if k < 40 { let s = pick(&mut r); let p = payload(&mut r); a.append(s, &p).unwrap(); m.get_mut(&s).unwrap().extend_from_slice(&p);
            assert_eq!(a.len(s).unwrap(), m[&s].len());
        } else if k < 50 { let s = pick(&mut r); let len = m[&s].len(); if len > 0 {
            let off = r.below(len); let n = 1 + r.below((len - off).min(9000)); let d: Vec<u8> = (0..n).map(|_| r.next() as u8).collect();
            a.edit(s, off, &d).unwrap(); m.get_mut(&s).unwrap()[off..off + n].copy_from_slice(&d);
            assert!(a.edit(s, len, b"z").is_err()); }
        } else if k < 55 { let s = pick(&mut r); let nl = r.below(m[&s].len() + 1); a.truncate(s, nl).unwrap(); m.get_mut(&s).unwrap().truncate(nl);
        } else if k < 63 { let s = pick(&mut r); let f = a.fork(s).unwrap(); let c = m[&s].clone(); m.insert(f, c);
        } else if k < 70 { let s = pick(&mut r); a.drop_session(s).unwrap(); m.remove(&s); dead.push(s);
        } else if k < 75 { let s = pick(&mut r); a.freeze(s).unwrap();
        } else if k < 77 { a.freeze_idle(r.below(50) as u64);
        } else if k < 87 { let s = pick(&mut r); assert_eq!(a.read_context(s).unwrap(), m[&s], "read_context seed {} op {}", seed, op); reads += 1;
        } else if k < 95 { let s = pick(&mut r); let len = m[&s].len(); let off = r.below(len + 1); let n = r.below(len - off + 1);
            assert_eq!(a.read_range(s, off, n).unwrap(), &m[&s][off..off + n], "read_range"); reads += 1;
            assert!(a.read_range(s, off, len - off + 1).is_err());
        } else if k < 96 { a.compact();
        } else if k < 98 { let b = payload(&mut r); let p = a.register_prefix(&b); pre.push((p, b));
        } else if !pre.is_empty() { let i = r.below(pre.len()); let (p, _) = pre.remove(i); a.drop_prefix(p).unwrap(); assert!(a.drop_prefix(p).is_err()); }
        if op % 97 == 0 {
            a.check().unwrap_or_else(|e| panic!("invariante seed {} op {}: {}", seed, op, e)); checks += 1;
            assert_eq!(a.stats().logical_bytes, m.values().map(|v| v.len()).sum::<usize>());
            if let Some(&d) = dead.last() { assert_eq!(a.read_context(d), Err(Error::NoSession(d))); }
        }
    }
    for (s, v) in &m { assert_eq!(&a.read_context(*s).unwrap(), v); }
    a.check().unwrap();
    for s in m.keys() { a.drop_session(*s).unwrap(); }
    for (p, _) in &pre { a.drop_prefix(*p).unwrap(); }
    a.check().unwrap();
    assert_eq!(a.stats().unique_blocks, 0, "fuga de bloques con {:?}", pol);
    (reads, checks)
}

#[test]
fn fuzz_against_model() {
    let pols = vec![
        Policy::default(),
        Policy { block_size: 4096, cdc: false, codec: Codec::Lz4, dedup: true, cache_bytes: 0 },
        Policy { block_size: 1024, cdc: true, codec: Codec::None, dedup: false, cache_bytes: 0 },
        Policy { block_size: 256, cdc: true, codec: Codec::Zstd(3), dedup: true, cache_bytes: 8192 },
        Policy { block_size: 64, cdc: true, codec: Codec::Lz4, dedup: true, cache_bytes: 1 << 20 },
        Policy { block_size: 2048, cdc: false, codec: Codec::Zstd(1), dedup: false, cache_bytes: 1 << 16 },
    ];
    let seeds: u64 = std::env::var("FUZZ_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(25);
    let ops: usize = std::env::var("FUZZ_OPS").ok().and_then(|s| s.parse().ok()).unwrap_or(3000);
    let (mut tot, mut rd, mut ck) = (0usize, 0usize, 0usize);
    for p in &pols { for seed in 1..=seeds { let (r, c) = run(p.clone(), seed, ops); tot += ops; rd += r; ck += c; } }
    println!("FUZZ_OK politicas={} semillas={} ops_totales={} lecturas_comparadas={} chequeos_invariantes={}", pols.len(), seeds, tot, rd, ck);
}

#[test]
fn shared_prefix_is_stored_once() {
    let mut a = Arena::new(Policy::default()).unwrap();
    let sp: Vec<u8> = (0..60000u32).map(|i| b"system prompt con herramientas "[(i % 31) as usize]).collect();
    let p = a.register_prefix(&sp); let before = a.stats().unique_blocks;
    let ss: Vec<_> = (0..500).map(|_| a.create_session(Some(p)).unwrap()).collect();
    assert_eq!(a.stats().unique_blocks, before);
    for &s in &ss { a.append(s, b"\n<user>\nhola").unwrap(); }
    let f = a.fork(ss[0]).unwrap(); a.append(f, b" rama").unwrap();
    let mut exp = sp.clone(); exp.extend_from_slice(b"\n<user>\nhola"); assert_eq!(a.read_context(ss[0]).unwrap(), exp);
    exp.extend_from_slice(b" rama"); assert_eq!(a.read_context(f).unwrap(), exp);
    a.check().unwrap();
}

#[test]
fn toon_basic() {
    let j = r#"{"items":[{"id":1,"name":"a b","ok":true},{"id":2,"name":"x:y","ok":false}],"tags":["a","b"],"meta":{"n":2}}"#;
    let t = toon::from_json_str(j).unwrap();
    assert_eq!(t, "items[2]{id,name,ok}:\n  1,a b,true\n  2,\"x:y\",false\ntags[2]: a,b\nmeta:\n  n: 2");
}
