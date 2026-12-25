//! Benchmark reproducible: misma carga que la arena del prototipo (sesiones con system prompt + tools,
//! turnos Zipf, 5% de ediciones, lectura del contexto entero en cada turno). Un modo por proceso para medir RSS limpio.
//! uso: bench <raw|arena|prefix|prefix_freeze> <sesiones> <turnos> <json|toon> <verify 0|1> [seed]
use ctxarena::*;
use std::time::Instant;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 { let mut x = self.0; x ^= x << 13; x ^= x >> 7; x ^= x << 17; self.0 = x; x }
    fn below(&mut self, n: usize) -> usize { (self.next() % n as u64) as usize }
}
fn rss() -> usize { let s = std::fs::read_to_string("/proc/self/statm").unwrap(); s.split_whitespace().nth(1).unwrap().parse::<usize>().unwrap() * 4096 }
fn pct(v: &mut Vec<u64>) -> (f64, u64) { if v.is_empty() { return (0.0, 0); } v.sort_unstable(); (v.iter().sum::<u64>() as f64 / v.len() as f64, v[(v.len() * 99 / 100).min(v.len() - 1)]) }
fn zipf_cdf(n: usize, s: f64) -> Vec<f64> { let w: Vec<f64> = (1..=n).map(|k| 1.0 / (k as f64).powf(s)).collect(); let t: f64 = w.iter().sum(); let mut a = 0.0; w.iter().map(|x| { a += x / t; a }).collect() }
fn zipf_pick(cdf: &[f64], r: &mut Rng) -> usize { let u = (r.next() >> 11) as f64 / (1u64 << 53) as f64; cdf.partition_point(|&x| x < u).min(cdf.len() - 1) }
fn rec(r: &mut Rng, k: usize, toon: bool, id0: u64) -> String {
    let plans = ["free", "pro", "team"]; let mut out = String::new();
    if toon { out.push_str(&format!("items[{}]{{id,user_name,user_email,plan,created_at,score,active,source,version}}:\n", k)); } else { out.push_str("{\"items\":["); }
    for j in 0..k {
        let u = r.below(50000); let pl = plans[r.below(3)];
        let dt = format!("2026-{:02}-{:02}T{:02}:{:02}:00Z", 1 + r.below(12), 1 + r.below(28), r.below(24), r.below(60));
        let sc = format!("{}.{:03}", r.below(100), r.below(1000)); let ac = r.below(2) == 0; let id = id0 + j as u64;
        if toon { out.push_str(&format!("  {},user_{},user_{}@example.com,{},\"{}\",{},{},api,3\n", id, u, u, pl, dt, sc, ac)); }
        else { if j > 0 { out.push(','); } out.push_str(&format!("{{\"id\":{},\"user_name\":\"user_{}\",\"user_email\":\"user_{}@example.com\",\"plan\":\"{}\",\"created_at\":\"{}\",\"score\":{},\"active\":{},\"source\":\"api\",\"version\":3}}", id, u, u, pl, dt, sc, ac)); }
    }
    if !toon { out.push_str("]}"); } out
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mode = a[1].as_str(); let ns: usize = a[2].parse().unwrap(); let nt: usize = a[3].parse().unwrap();
    let toon = a[4] == "toon"; let verify = a[5] == "1"; let seed: u64 = a.get(6).map(|x| x.parse().unwrap()).unwrap_or(2026);
    let corp = std::fs::read(std::env::var("CORPUS").unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/corpus.txt").into())).unwrap();
    let prompts: Vec<Vec<u8>> = (0..3).map(|k| { let o = corp.len() / 7 * (k + 1); corp[o..o + 16384].to_vec() }).collect();
    let mut r = Rng(seed);
    let tools: Vec<Vec<u8>> = (0..3).map(|t| { let mut s = String::from("\n<tools>\n["); for k in 0..15 { let o = r.below(corp.len() - 300);
        let desc: String = String::from_utf8_lossy(&corp[o..o + 200]).replace('"', "'").replace('\n', " ").replace('\\', "/");
        s.push_str(&format!("{}{{\"name\":\"tool_{}_{}\",\"description\":\"{}\",\"parameters\":{{\"type\":\"object\",\"properties\":{{\"query\":{{\"type\":\"string\"}},\"limit\":{{\"type\":\"integer\",\"default\":20}},\"path\":{{\"type\":\"string\"}}}},\"required\":[\"query\"]}}}}", if k > 0 { "," } else { "" }, t, k, desc)); }
        s.push_str("]\n</tools>\n"); s.into_bytes() }).collect();
    let raw = mode == "raw";
    let r0 = rss();
    let mut pol = Policy::default(); if let Ok(c) = std::env::var("CTX_CODEC") { pol.codec = Codec::parse(&c).unwrap(); } if let Ok(m) = std::env::var("CTX_CACHE_MB") { pol.cache_bytes = (m.parse::<f64>().unwrap() * 1048576.0) as usize; }
    let mut ar = Arena::new(pol).unwrap();
    let pfx: Vec<PrefixId> = if mode.starts_with("prefix") { (0..3).map(|k| { let mut p = prompts[k].clone(); p.extend_from_slice(&tools[k]); ar.register_prefix(&p) }).collect() } else { vec![] };
    let mut shadow: Vec<Vec<u8>> = Vec::new(); let mut sid: Vec<SessionId> = Vec::new(); let mut plen = vec![0usize; ns];
    let names = ["juan", "maria", "ana_paula", "franco", "lucia", "sebastian_r", "o"];
    for s in 0..ns {
        let ty = s % 3; let nm = names[r.below(names.len())];
        let header = format!("# Session {}\nUser: {}\nDate: 2026-12-{:02} {:02}:{:02} ART\nWorkspace: /home/{}/projects/p{}\n", s, nm, 1 + r.below(24), r.below(24), r.below(60), nm, r.below(1000));
        let mut pre = prompts[ty].clone(); pre.extend_from_slice(&tools[ty]); pre.extend_from_slice(header.as_bytes()); plen[s] = pre.len();
        if raw { shadow.push(pre); continue; }
        let id = if pfx.is_empty() { let id = ar.create_session(None).unwrap(); ar.append(id, &pre).unwrap(); id }
                 else { let id = ar.create_session(Some(pfx[ty])).unwrap(); ar.append(id, header.as_bytes()).unwrap(); id };
        sid.push(id); if verify { shadow.push(pre); }
    }
    let cdf = zipf_cdf(ns, 0.9); let mut turns = vec![0usize; ns];
    let (mut al, mut rl, mut el) = (Vec::new(), Vec::new(), Vec::new());
    let mut out = Vec::new(); let mut ok = true; let mut checks = 0usize; let mut idc = 1u64; let mut frozen = 0usize;
    for t in 0..nt {
        let mut s = zipf_pick(&cdf, &mut r); while turns[s] >= 60 { s = (s + 1) % ns; } turns[s] += 1;
        let o1 = r.below(corp.len() - 900); let l1 = 100 + r.below(700); let k = 5 + r.below(36);
        let o2 = r.below(corp.len() - 2100); let l2 = 200 + r.below(1800);
        let mut msg = Vec::new();
        msg.extend_from_slice(b"\n<user>\n"); msg.extend_from_slice(&corp[o1..o1 + l1]);
        msg.extend_from_slice(b"\n<tool_result>\n"); msg.extend_from_slice(rec(&mut r, k, toon, idc).as_bytes()); idc += k as u64;
        msg.extend_from_slice(b"\n<assistant>\n"); msg.extend_from_slice(&corp[o2..o2 + l2]);
        let edit = r.below(100) < 5; let (eo, en) = (r.next() as usize, 64 + r.below(449));
        let t0 = Instant::now();
        if raw { shadow[s].extend_from_slice(&msg); } else { ar.append(sid[s], &msg).unwrap(); }
        al.push(t0.elapsed().as_nanos() as u64);
        if !raw && verify { shadow[s].extend_from_slice(&msg); }
        if edit {
            let len = if raw { shadow[s].len() } else { ar.len(sid[s]).unwrap() };
            if len > plen[s] + en { let off = plen[s] + eo % (len - plen[s] - en); let red: Vec<u8> = b"[redactado]".iter().cycle().take(en).cloned().collect();
                let t0 = Instant::now();
                if raw { shadow[s][off..off + en].copy_from_slice(&red); } else { ar.edit(sid[s], off, &red).unwrap(); }
                el.push(t0.elapsed().as_nanos() as u64);
                if !raw && verify { shadow[s][off..off + en].copy_from_slice(&red); } }
        }
        let t0 = Instant::now();
        if raw { out.clear(); out.extend_from_slice(&shadow[s]); } else { ar.read_context_into(sid[s], &mut out).unwrap(); }
        rl.push(t0.elapsed().as_nanos() as u64);
        if !raw && verify && t % 50 == 0 { checks += 1; if out != shadow[s] { ok = false; } }
        if mode == "prefix_freeze" && t % 500 == 499 { frozen += ar.freeze_idle(1500); }
    }
    if mode == "prefix_freeze" { ar.compact(); }
    let r1 = rss();
    if !raw && verify { for s in 0..ns { ar.read_context_into(sid[s], &mut out).unwrap(); if out != shadow[s] { ok = false; } checks += 1; } }
    let st = ar.stats();
    let logical: usize = if raw { shadow.iter().map(|v| v.len()).sum() } else { st.logical_bytes };
    let phys = if raw { shadow.iter().map(|v| v.capacity()).sum::<usize>() + ns * 24 } else { st.physical_bytes };
    let (am, a99) = pct(&mut al); let (rm, r99) = pct(&mut rl); let (em, e99) = pct(&mut el);
    println!("{{\"mode\":\"{}\",\"tool\":\"{}\",\"sessions\":{},\"turns\":{},\"policy\":\"{}\",\"logical\":{},\"physical\":{},\"ratio\":{:.3},\"rss_delta\":{},\"append_mean_us\":{:.2},\"append_p99_us\":{:.2},\"read_mean_us\":{:.1},\"read_p99_us\":{:.1},\"edit_mean_us\":{:.2},\"edit_p99_us\":{:.2},\"edits\":{},\"frozen\":{},\"tail_bytes\":{},\"unique_blocks\":{},\"logical_blocks\":{},\"verify\":{},\"checks\":{},\"bytes_equal\":{},\"invariants_ok\":{}}}",
        mode, if toon { "toon" } else { "json" }, ns, nt, if raw { "raw".into() } else { ar.policy().describe() }, logical, phys, logical as f64 / phys as f64, r1 as i64 - r0 as i64,
        am / 1000.0, a99 as f64 / 1000.0, rm / 1000.0, r99 as f64 / 1000.0, em / 1000.0, e99 as f64 / 1000.0, el.len(), frozen, st.tail_bytes, st.unique_blocks, st.logical_blocks,
        verify, checks, if verify || raw { ok.to_string() } else { "\"n/a\"".into() }, ar.check().is_ok());
}
