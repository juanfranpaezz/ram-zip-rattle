//! Replay de trayectorias reales (eventos JSONL de real/build_events.py) contra ctxarena o Vec<u8> sin comprimir.
//! uso: replay <events.jsonl> <raw|arena>   env: CTX_CODEC=zstd1|lz4|none CTX_DEDUP=1|0 NO_PREFIX=1 NO_FORK=1 FREEZE=1
use ctxarena::*;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::time::Instant;

fn rss() -> usize { let s = std::fs::read_to_string("/proc/self/statm").unwrap(); s.split_whitespace().nth(1).unwrap().parse::<usize>().unwrap() * 4096 }
fn load() -> String { std::fs::read_to_string("/proc/loadavg").unwrap().split_whitespace().take(3).collect::<Vec<_>>().join(" ") }
fn pct(v: &mut Vec<u64>) -> (f64, u64) { if v.is_empty() { return (0.0, 0); } v.sort_unstable(); (v.iter().sum::<u64>() as f64 / v.len() as f64, v[(v.len() * 99 / 100).min(v.len() - 1)]) }
fn envb(k: &str) -> bool { std::env::var(k).map(|v| v == "1").unwrap_or(false) }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let path = &a[1]; let raw = a[2] == "raw";
    let mut pol = Policy::default();
    if let Ok(c) = std::env::var("CTX_CODEC") { pol.codec = Codec::parse(&c).expect("codec"); }
    if let Ok(d) = std::env::var("CTX_DEDUP") { pol.dedup = d == "1"; }
    let (no_prefix, no_fork, freeze) = (envb("NO_PREFIX"), envb("NO_FORK"), envb("FREEZE"));
    let load0 = load(); let t_start = Instant::now();
    let r0 = rss();
    let mut ar = Arena::new(pol).unwrap();
    let mut rawm: HashMap<u64, Vec<u8>> = HashMap::new();
    let mut pre_raw: HashMap<u64, Vec<u8>> = HashMap::new(); let mut pre_id: HashMap<u64, PrefixId> = HashMap::new();
    let mut map: HashMap<u64, SessionId> = HashMap::new();
    let (mut rl, mut al) = (Vec::new(), Vec::new());
    let mut h = blake3::Hasher::new(); let mut out = Vec::new(); let mut reads_bytes = 0usize;
    let f = BufReader::with_capacity(1 << 20, std::fs::File::open(path).unwrap());
    for line in f.lines() {
        let line = line.unwrap(); let e: serde_json::Value = serde_json::from_str(&line).unwrap();
        let op = e["op"].as_str().unwrap(); let s = e["s"].as_u64().unwrap_or(0);
        match op {
            "prefix" => { let p = e["p"].as_u64().unwrap(); let d = e["data"].as_str().unwrap().as_bytes().to_vec();
                if !raw && !no_prefix { pre_id.insert(p, ar.register_prefix(&d)); } pre_raw.insert(p, d); }
            "new" => { let p = e["p"].as_u64().unwrap();
                if raw { rawm.insert(s, pre_raw[&p].clone()); }
                else if no_prefix { let id = ar.create_session(None).unwrap(); ar.append(id, &pre_raw[&p]).unwrap(); map.insert(s, id); }
                else { map.insert(s, ar.create_session(Some(pre_id[&p])).unwrap()); } }
            "fork" => { let src = e["src"].as_u64().unwrap();
                if raw { let c = rawm[&src].clone(); rawm.insert(s, c); }
                else if no_fork { let c = ar.read_context(map[&src]).unwrap(); let id = ar.create_session(None).unwrap(); ar.append(id, &c).unwrap(); map.insert(s, id); }
                else { map.insert(s, ar.fork(map[&src]).unwrap()); } }
            "append" => { let d = e["data"].as_str().unwrap().as_bytes();
                let t0 = Instant::now();
                if raw { rawm.get_mut(&s).unwrap().extend_from_slice(d); } else { ar.append(map[&s], d).unwrap(); }
                al.push(t0.elapsed().as_nanos() as u64); }
            "read" => { let t0 = Instant::now();
                if raw { out.clear(); out.extend_from_slice(&rawm[&s]); } else { ar.read_context_into(map[&s], &mut out).unwrap(); }
                rl.push(t0.elapsed().as_nanos() as u64); h.update(&out); reads_bytes += out.len(); }
            "drop" => { if raw { rawm.remove(&s); } else { ar.drop_session(map.remove(&s).unwrap()).unwrap(); } }
            "done" => { if !raw && freeze { ar.freeze(map[&s]).unwrap(); } }
            _ => {}
        }
    }
    if !raw && freeze { ar.compact(); }
    let r1 = rss(); let load1 = load();
    // digest final: todos los contextos vivos en orden de id externo
    let mut keys: Vec<u64> = if raw { rawm.keys().cloned().collect() } else { map.keys().cloned().collect() }; keys.sort();
    let mut hf = blake3::Hasher::new(); let mut logical = 0usize;
    for k in &keys { if raw { hf.update(&rawm[k]); logical += rawm[k].len(); } else { ar.read_context_into(map[k], &mut out).unwrap(); hf.update(&out); logical += out.len(); } }
    let st = ar.stats();
    let phys = if raw { rawm.values().map(|v| v.capacity()).sum::<usize>() } else { st.physical_bytes };
    let (rm, r99) = pct(&mut rl); let (am, a99) = pct(&mut al);
    println!("{{\"impl\":\"rust\",\"mode\":\"{}\",\"policy\":\"{}\",\"no_prefix\":{},\"no_fork\":{},\"freeze\":{},\"sessions\":{},\"logical\":{},\"physical\":{},\"rss_delta\":{},\"read_mean_us\":{:.1},\"read_p99_us\":{:.1},\"append_mean_us\":{:.2},\"append_p99_us\":{:.2},\"reads\":{},\"read_bytes\":{},\"dedup_hits\":{},\"unique_blocks\":{},\"logical_blocks\":{},\"tail_bytes\":{},\"reads_digest\":\"{}\",\"final_digest\":\"{}\",\"invariants_ok\":{},\"load_start\":\"{}\",\"load_end\":\"{}\",\"elapsed_s\":{:.1}}}",
        if raw { "raw" } else { "arena" }, if raw { "raw".into() } else { ar.policy().describe() }, no_prefix, no_fork, freeze, keys.len(), logical, phys, r1 as i64 - r0 as i64,
        rm / 1000.0, r99 as f64 / 1000.0, am / 1000.0, a99 as f64 / 1000.0, rl.len(), reads_bytes, st.dedup_hits, st.unique_blocks, st.logical_blocks, st.tail_bytes,
        &h.finalize().to_hex()[..16], &hf.finalize().to_hex()[..16], ar.check().is_ok(), load0, load1, t_start.elapsed().as_secs_f64());
}
