mod store;
mod arena;
mod records;
use store::{Codec, Store};
use std::time::Instant;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 { let mut x = self.0; x ^= x << 13; x ^= x >> 7; x ^= x << 17; self.0 = x; x }
    fn below(&mut self, n: usize) -> usize { (self.next() % n as u64) as usize }
}

fn rss() -> usize {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap();
    s.split_whitespace().nth(1).unwrap().parse::<usize>().unwrap() * 4096
}

fn corpus() -> Vec<u8> { std::fs::read(std::env::var("CORPUS").unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/corpus.txt").into())).unwrap() }

fn gen(name: &str, size: usize) -> Vec<u8> {
    let mut r = Rng(0x9E3779B97F4A7C15);
    let mut v = Vec::with_capacity(size + 65536);
    match name {
        "logs" => {
            let lv = ["INFO", "INFO", "INFO", "WARN", "DEBUG", "ERROR"];
            let paths = ["/api/v1/users", "/api/v1/orders", "/health", "/api/v1/login", "/static/app.js"];
            let mut t: u64 = 0;
            while v.len() < size {
                t += r.below(50) as u64;
                let s = format!("2026-12-24T{:02}:{:02}:{:02}.{:03}Z web-{:02} nginx[{}]: {} req_id={:016x} method=GET path={}/{} status={} latency_ms={} ua=\"Mozilla/5.0 (X11; Linux x86_64)\"\n",
                    (t / 3600000) % 24, (t / 60000) % 60, (t / 1000) % 60, t % 1000, r.below(8), 1000 + r.below(4),
                    lv[r.below(lv.len())], r.next(), paths[r.below(paths.len())], r.below(100000),
                    [200, 200, 200, 404, 500][r.below(5)], r.below(900));
                v.extend_from_slice(s.as_bytes());
            }
        }
        "json" => {
            let plans = ["free", "pro", "team"]; let mut id = 0u64;
            while v.len() < size {
                id += 1;
                let s = format!("{{\"id\":{},\"user\":{{\"name\":\"user_{}\",\"email\":\"user_{}@example.com\",\"plan\":\"{}\"}},\"created_at\":\"2026-{:02}-{:02}T{:02}:{:02}:00Z\",\"tags\":[\"t{}\",\"t{}\"],\"score\":{}.{:03},\"active\":{},\"meta\":{{\"source\":\"api\",\"version\":3}}}}\n",
                    id, r.below(50000), r.below(50000), plans[r.below(3)], 1 + r.below(12), 1 + r.below(28), r.below(24), r.below(60),
                    r.below(20), r.below(20), r.below(100), r.below(1000), r.below(2) == 0);
                v.extend_from_slice(s.as_bytes());
            }
        }
        "text" => { let c = corpus(); while v.len() < size { let n = (size - v.len()).min(c.len()); v.extend_from_slice(&c[..n]); if n == c.len() { break; } } }
        "random" => { while v.len() < size { v.extend_from_slice(&r.next().to_le_bytes()); } }
        "agents_packed" | "agents_aligned" => {
            // N contextos de agente: mismo system prompt + mismas tools + conversacion propia
            let c = corpus();
            let prompt = &c[..48 * 1024]; let tools = &c[200_000..216 * 1024];
            let aligned = name == "agents_aligned";
            while v.len() < size {
                v.extend_from_slice(prompt); v.extend_from_slice(tools);
                let convlen = 8192 + r.below(16384); let st = r.below(c.len() - convlen);
                v.extend_from_slice(&c[st..st + convlen]);
                if aligned { while v.len() % 4096 != 0 { v.push(0); } }
            }
        }
        f if f.starts_with("file:") => { let d = std::fs::read(&f[5..]).unwrap(); return d; }
        _ => panic!("dataset?"),
    }
    v.truncate(size); v
}

fn codec(s: &str) -> Codec {
    match s { "none" => Codec::None, "lz4" => Codec::Lz4, "zstd1" => Codec::Zstd(1), "zstd3" => Codec::Zstd(3), "zlib6" => Codec::Zlib(6), "zlib1" => Codec::Zlib(1), _ => panic!("codec?") }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mode = a[1].as_str(); let ds = a[2].as_str();
    let size: usize = std::env::var("MB").map(|m| m.parse::<usize>().unwrap()).unwrap_or(256) << 20;
    match mode {
        "rss" => {
            let c = a[3].as_str(); let bs: usize = a[4].parse().unwrap(); let dd = a[5] == "1";
            let r0 = rss();
            let raw = gen(ds, size);
            let r1 = rss();
            if c == "raw" { println!("{{\"mode\":\"rss\",\"ds\":\"{}\",\"codec\":\"raw\",\"rss_delta\":{}}}", ds, r1 - r0); return; }
            let mut st = Store::new(bs, codec(c), dd, 64);
            for ch in raw.chunks(1 << 20) { st.append(ch); }
            drop(raw);
            let r2 = rss();
            let (d, m, ca) = st.phys_bytes();
            println!("{{\"mode\":\"rss\",\"ds\":\"{}\",\"codec\":\"{}\",\"bs\":{},\"dedup\":{},\"logical\":{},\"rss_raw_delta\":{},\"rss_store_delta\":{},\"acct_data\":{},\"acct_meta\":{},\"acct_cache\":{}}}",
                ds, c, bs, dd, st.len, r1 - r0, r2 as i64 - r0 as i64, d, m, ca);
        }
        "bench" => {
            let c = a[3].as_str(); let bs: usize = a[4].parse().unwrap(); let dd = a[5] == "1"; let cache: usize = a[6].parse().unwrap();
            let nedits: usize = a.get(7).map(|x| x.parse().unwrap()).unwrap_or(20000);
            let mut shadow = gen(ds, size);
            let t = Instant::now();
            let mut st = Store::new(bs, codec(c), dd, cache);
            for ch in shadow.chunks(1 << 20) { st.append(ch); }
            let ingest = t.elapsed().as_secs_f64();
            let (d0, m0, _) = st.phys_bytes(); let u0 = st.unique_blocks(); let hits0 = st.stats_dedup_hits;
            // lectura secuencial completa
            let mut buf = vec![0u8; 1 << 20]; let t = Instant::now(); let mut x = 0u64;
            let mut off = 0; while off < st.len { let n = (st.len - off).min(buf.len()); st.read(off, &mut buf[..n]); x ^= buf[n / 2] as u64; off += n; }
            let seq = t.elapsed().as_secs_f64();
            // lecturas aleatorias de 64 B
            let mut r = Rng(12345); let nr = 100_000; let mut b64 = [0u8; 64]; let t = Instant::now();
            for _ in 0..nr { let o = r.below(st.len - 64); st.read(o, &mut b64); x ^= b64[0] as u64; }
            let rr = t.elapsed().as_secs_f64() / nr as f64 * 1e9;
            // baseline Vec crudo, mismas lecturas
            let mut r = Rng(12345); let t = Instant::now();
            for _ in 0..nr { let o = r.below(shadow.len() - 64); b64.copy_from_slice(&shadow[o..o + 64]); x ^= b64[0] as u64; }
            let rr_base = t.elapsed().as_secs_f64() / nr as f64 * 1e9;
            // ediciones aleatorias: 1..256 B copiados de otra parte del dataset
            let mut r = Rng(777); let t = Instant::now(); let mut tmp = vec![0u8; 256];
            for _ in 0..nedits {
                let n = 1 + r.below(256); let dst = r.below(st.len - n); let src = r.below(st.len - n);
                tmp[..n].copy_from_slice(&shadow[src..src + n]);
                st.write(dst, &tmp[..n]);
                shadow[dst..dst + n].copy_from_slice(&tmp[..n]);
            }
            st.flush();
            let ed = t.elapsed().as_secs_f64() / nedits as f64 * 1e9;
            // verificacion byte a byte
            let t = Instant::now(); let mut ok = true; let mut off = 0;
            while off < st.len { let n = (st.len - off).min(buf.len()); st.read(off, &mut buf[..n]); if buf[..n] != shadow[off..off + n] { ok = false; break; } off += n; }
            let ver = t.elapsed().as_secs_f64();
            let refs_ok = st.check_refcounts();
            let (d1, m1, ca) = st.phys_bytes();
            println!("{{\"mode\":\"bench\",\"ds\":\"{}\",\"codec\":\"{}\",\"bs\":{},\"dedup\":{},\"cache_blocks\":{},\"logical\":{},\"unique_blocks\":{},\"logical_blocks\":{},\"dedup_hits\":{},\"phys_data\":{},\"phys_meta\":{},\"ratio\":{:.3},\"ingest_MBps\":{:.1},\"seq_read_MBps\":{:.1},\"rand_read64_ns\":{:.0},\"rand_read64_ns_rawvec\":{:.0},\"edits\":{},\"edit_ns\":{:.0},\"phys_data_after_edits\":{},\"phys_meta_after\":{},\"cache_bytes\":{},\"verify_bytes_equal\":{},\"refcounts_ok\":{},\"verify_s\":{:.2},\"x\":{}}}",
                ds, c, bs, dd, cache, st.len, u0, st.logical_blocks(), hits0, d0, m0, st.len as f64 / (d0 + m0) as f64,
                st.len as f64 / 1048576.0 / ingest, st.len as f64 / 1048576.0 / seq, rr, rr_base, nedits, ed, d1, m1, ca, ok, refs_ok, ver, x & 1);
        }
        "whole" => {
            // compresion del buffer entero como un ZIP (sin acceso aleatorio): techo de ratio
            let raw = gen(ds, size);
            let t = Instant::now(); let z = zstd::bulk::compress(&raw, 3).unwrap(); let tz = t.elapsed().as_secs_f64();
            let t = Instant::now();
            let zl = { use std::io::Write; let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6)); e.write_all(&raw).unwrap(); e.finish().unwrap() };
            let tl = t.elapsed().as_secs_f64();
            println!("{{\"mode\":\"whole\",\"ds\":\"{}\",\"logical\":{},\"zstd3_bytes\":{},\"zstd3_ratio\":{:.3},\"zstd3_MBps\":{:.1},\"zlib6_bytes\":{},\"zlib6_ratio\":{:.3},\"zlib6_MBps\":{:.1}}}",
                ds, raw.len(), z.len(), raw.len() as f64 / z.len() as f64, raw.len() as f64 / 1048576.0 / tz, zl.len(), raw.len() as f64 / zl.len() as f64, raw.len() as f64 / 1048576.0 / tl);
        }
        "cdc" => {
            // dedup con content-defined chunking (gear hash, ~4 KiB promedio) vs bloques fijos de 4 KiB
            let raw = gen(ds, size);
            let mut gear = [0u64; 256]; let mut r = Rng(42); for g in gear.iter_mut() { *g = r.next(); }
            let mask: u64 = (1 << 12) - 1; let (mn, mx) = (1024usize, 16384usize);
            let mut seen = std::collections::HashSet::new(); let mut uniq = 0usize; let mut chunks = 0usize;
            let mut start = 0; let mut h: u64 = 0;
            for i in 0..raw.len() {
                h = (h << 1).wrapping_add(gear[raw[i] as usize]);
                let l = i + 1 - start;
                if (l >= mn && (h & mask) == 0) || l >= mx || i + 1 == raw.len() {
                    chunks += 1; if seen.insert(*blake3::hash(&raw[start..=i]).as_bytes()) { uniq += i + 1 - start; }
                    start = i + 1; h = 0;
                }
            }
            let mut seen2 = std::collections::HashSet::new(); let mut uniq2 = 0usize;
            for ch in raw.chunks(4096) { if seen2.insert(*blake3::hash(ch).as_bytes()) { uniq2 += ch.len(); } }
            println!("{{\"mode\":\"cdc\",\"ds\":\"{}\",\"logical\":{},\"cdc_chunks\":{},\"cdc_unique_bytes\":{},\"cdc_dedup_ratio\":{:.3},\"fixed4k_unique_bytes\":{},\"fixed4k_dedup_ratio\":{:.3}}}",
                ds, raw.len(), chunks, uniq, raw.len() as f64 / uniq as f64, uniq2, raw.len() as f64 / uniq2 as f64);
        }
        "zipf" => run_zipf(&a, size),
        "records" => run_records(&a, size),
        "arena" => run_arena(&a),
        _ => panic!("mode?"),
    }
}

fn pct(v: &mut Vec<u64>) -> (f64, u64, u64) {
    if v.is_empty() { return (0.0, 0, 0); }
    v.sort_unstable(); let m = v.iter().sum::<u64>() as f64 / v.len() as f64;
    (m, v[v.len() / 2], v[((v.len() as f64) * 0.99) as usize - 0])
}
fn zipf_cdf(n: usize, s: f64) -> Vec<f64> {
    let mut c = Vec::with_capacity(n); let mut acc = 0.0;
    for i in 1..=n { acc += 1.0 / (i as f64).powf(s); c.push(acc); }
    for x in c.iter_mut() { *x /= acc; } c
}
fn zipf_pick(cdf: &[f64], r: &mut Rng) -> usize { let u = (r.next() >> 11) as f64 / (1u64 << 53) as f64; cdf.partition_point(|&x| x < u).min(cdf.len() - 1) }

fn rec_json(r: &mut Rng, k: usize, toon: bool, id0: u64) -> String {
    let plans = ["free", "pro", "team"];
    let mut out = String::new();
    if toon { out.push_str(&format!("items[{}]{{id,user_name,user_email,plan,created_at,score,active,source,version}}:\n", k)); }
    else { out.push_str("{\"items\":["); }
    for j in 0..k {
        let u = r.below(50000); let pl = plans[r.below(3)];
        let dt = format!("2026-{:02}-{:02}T{:02}:{:02}:00Z", 1 + r.below(12), 1 + r.below(28), r.below(24), r.below(60));
        let sc = format!("{}.{:03}", r.below(100), r.below(1000)); let ac = r.below(2) == 0; let id = id0 + j as u64;
        if toon { out.push_str(&format!("  {},user_{},user_{}@example.com,{},\"{}\",{},{},api,3\n", id, u, u, pl, dt, sc, ac)); }
        else { if j > 0 { out.push(','); } out.push_str(&format!("{{\"id\":{},\"user_name\":\"user_{}\",\"user_email\":\"user_{}@example.com\",\"plan\":\"{}\",\"created_at\":\"{}\",\"score\":{},\"active\":{},\"source\":\"api\",\"version\":3}}", id, u, u, pl, dt, sc, ac)); }
    }
    if !toon { out.push_str("]}"); }
    out
}

fn run_zipf(a: &[String], size: usize) {
    let ds = a[2].as_str(); let c = a[3].as_str(); let bs: usize = a[4].parse().unwrap(); let dd = a[5] == "1";
    let cache: usize = a[6].parse().unwrap(); let pat = a[7].as_str(); let nops: usize = a[8].parse().unwrap();
    let mut shadow = gen(ds, size);
    let mut st = Store::new(bs, codec(c), dd, cache);
    for ch in shadow.chunks(1 << 20) { st.append(ch); }
    let nb = st.logical_blocks();
    let mut r = Rng(99); let mut perm: Vec<usize> = (0..nb).collect();
    for i in (1..nb).rev() { let j = r.below(i + 1); perm.swap(i, j); }
    let cdf = zipf_cdf(nb, 0.99);
    // genera la secuencia de operaciones una vez (misma para store y baseline)
    let mut ops: Vec<(bool, usize, usize, usize)> = Vec::with_capacity(nops);
    for _ in 0..nops {
        let b = if pat == "zipf" { perm[zipf_pick(&cdf, &mut r)] } else { r.below(nb) };
        let is_edit = r.below(100) < 5; let n = if is_edit { 1 + r.below(256) } else { 64 };
        let off = (b * bs + r.below(bs)).min(st.len - n); let src = r.below(st.len - n);
        ops.push((is_edit, off, n, src));
    }
    let mut buf = [0u8; 256]; let (mut rl, mut el) = (Vec::new(), Vec::new()); let mut x = 0u64;
    // warm-up: primer 10% sin medir
    let warm = nops / 10;
    for (k, &(e, off, n, src)) in ops.iter().enumerate() {
        let t = Instant::now();
        if e { buf[..n].copy_from_slice(&shadow[src..src + n]); st.write(off, &buf[..n]); shadow[off..off + n].copy_from_slice(&buf[..n]); }
        else { st.read(off, &mut buf[..n]); x ^= buf[0] as u64; }
        let d = t.elapsed().as_nanos() as u64;
        if k >= warm { if e { el.push(d) } else { rl.push(d) } }
    }
    let (rm, r50, r99) = pct(&mut rl); let (em, _e50, e99) = pct(&mut el);
    // baseline: Vec crudo, mismas operaciones
    let mut base = shadow.clone(); let mut bl = Vec::new();
    for (k, &(e, off, n, src)) in ops.iter().enumerate() {
        let t = Instant::now();
        if e { let tmp: [u8; 256] = { let mut t2 = [0u8; 256]; t2[..n].copy_from_slice(&base[src..src + n]); t2 }; base[off..off + n].copy_from_slice(&tmp[..n]); } else { buf[..n].copy_from_slice(&base[off..off + n]); x ^= buf[0] as u64; }
        let d = t.elapsed().as_nanos() as u64; if k >= warm && !e { bl.push(d); }
    }
    let (bm, _b50, b99) = pct(&mut bl);
    st.flush();
    let mut ok = true; let mut big = vec![0u8; 1 << 20]; let mut off = 0;
    while off < st.len { let n = (st.len - off).min(big.len()); st.read(off, &mut big[..n]); if big[..n] != shadow[off..off + n] { ok = false; break; } off += n; }
    let (d, m, ca) = st.phys_bytes();
    println!("{{\"mode\":\"zipf\",\"ds\":\"{}\",\"codec\":\"{}\",\"bs\":{},\"dedup\":{},\"cache_blocks\":{},\"pattern\":\"{}\",\"ops\":{},\"logical\":{},\"ram_data\":{},\"ram_meta\":{},\"ram_cache\":{},\"ram_total\":{},\"ram_ratio\":{:.3},\"read_mean_ns\":{:.0},\"read_p50_ns\":{},\"read_p99_ns\":{},\"edit_mean_ns\":{:.0},\"edit_p99_ns\":{},\"raw_read_mean_ns\":{:.0},\"raw_read_p99_ns\":{},\"verify_bytes_equal\":{},\"refcounts_ok\":{},\"x\":{}}}",
        ds, c, bs, dd, cache, pat, nops, st.len, d, m, ca, d + m + ca, st.len as f64 / (d + m + ca) as f64, rm, r50, r99, em, e99, bm, b99, ok, st.check_refcounts(), x & 1);
}

fn run_records(a: &[String], size: usize) {
    let pat = a[3].as_str();
    let raw = gen(a[2].as_str(), size);
    let recs: Vec<&[u8]> = raw.split(|&b| b == b'\n').filter(|r| !r.is_empty()).collect();
    let n = recs.len(); let mut offs = Vec::with_capacity(n); let mut o = 0usize;
    for r in &recs { offs.push((o, r.len())); o += r.len() + 1; }
    let mut r = Rng(5); let cdf = zipf_cdf(n, 0.99); let mut perm: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() { let j = r.below(i + 1); perm.swap(i, j); }
    let q: Vec<usize> = (0..100_000).map(|_| if pat == "zipf" { perm[zipf_pick(&cdf, &mut r)] } else { r.below(n) }).collect();
    let mut out = Vec::new(); let mut lines = Vec::new();
    // raw
    let mut l = Vec::new(); for &i in &q { let t = Instant::now(); out.clear(); out.extend_from_slice(&raw[offs[i].0..offs[i].0 + offs[i].1]); l.push(t.elapsed().as_nanos() as u64); }
    let (m, _, p99) = pct(&mut l);
    lines.push(format!("{{\"mode\":\"records\",\"pattern\":\"{}\",\"variant\":\"raw\",\"records\":{},\"logical\":{},\"ram\":{},\"get_mean_ns\":{:.0},\"get_p99_ns\":{},\"ok\":true}}", pat, n, raw.len(), raw.len() + n * 16, m, p99));
    // bloques zstd1 4K con distintas caches
    for &(cname, bs, cache) in &[("zstd1", 4096usize, 0usize), ("zstd1", 4096, 1024), ("lz4", 4096, 0), ("lz4", 4096, 1024)] {
        let mut st = Store::new(bs, codec(cname), false, cache); for ch in raw.chunks(1 << 20) { st.append(ch); }
        let mut l = Vec::new(); let mut ok = true;
        for &i in &q { let t = Instant::now(); out.resize(offs[i].1, 0); st.read(offs[i].0, &mut out[..]); l.push(t.elapsed().as_nanos() as u64); if out[..] != *recs[i] { ok = false; } }
        let (m, _, p99) = pct(&mut l); let (d, me, ca) = st.phys_bytes();
        lines.push(format!("{{\"mode\":\"records\",\"pattern\":\"{}\",\"variant\":\"block_{}_{}_cache{}\",\"records\":{},\"logical\":{},\"ram\":{},\"get_mean_ns\":{:.0},\"get_p99_ns\":{},\"ok\":{}}}", pat, cname, bs, cache, n, raw.len(), d + me + ca + n * 16, m, p99, ok));
    }
    for (name, kind) in [("zstd_dict_per_record", records::Kind::ZstdDict), ("fsst_per_record", records::Kind::Fsst)] {
        let t0 = Instant::now(); let mut rs = records::Recs::build(kind, &recs); let build = t0.elapsed().as_secs_f64();
        let mut l = Vec::new(); let mut ok = true;
        for &i in &q { let t = Instant::now(); rs.get(i, &mut out); l.push(t.elapsed().as_nanos() as u64); if out[..] != *recs[i] { ok = false; } }
        let (m, _, p99) = pct(&mut l);
        // ediciones: reemplazar 10k registros por otros (comprimiendo solo ese registro)
        let mut el = Vec::new(); let mut truth: Vec<usize> = (0..n).collect();
        for k in 0..10_000 { let i = q[k]; let j = r.below(n); let t = Instant::now(); rs.set(i, recs[j]); el.push(t.elapsed().as_nanos() as u64); truth[i] = j; }
        for i in 0..n { rs.get(i, &mut out); if out[..] != *recs[truth[i]] { ok = false; break; } }
        let (em, _, ep99) = pct(&mut el);
        lines.push(format!("{{\"mode\":\"records\",\"pattern\":\"{}\",\"variant\":\"{}\",\"records\":{},\"logical\":{},\"ram\":{},\"get_mean_ns\":{:.0},\"get_p99_ns\":{},\"set_mean_ns\":{:.0},\"set_p99_ns\":{},\"build_s\":{:.2},\"ok\":{}}}", pat, name, n, raw.len(), rs.bytes() - rs.garbage + 0, m, p99, em, ep99, build, ok));
    }
    for l in lines { println!("{}", l); }
}

fn run_arena(a: &[String]) {
    // arena bs cdc codec dedup cacheMB layout tool sessions turns shadow  (codec=raw -> baseline Vec)
    let bs: usize = a[2].parse().unwrap(); let cdc = a[3] == "1"; let cname = a[4].as_str(); let dd = a[5] == "1";
    let cache_mb: f64 = a[6].parse().unwrap(); let layout = a[7].as_str(); let toon = a[8] == "toon";
    let ns: usize = a[9].parse().unwrap(); let nt: usize = a[10].parse().unwrap(); let shadow_on = a[11] == "1";
    let seed: u64 = a.get(12).map(|x| x.parse().unwrap()).unwrap_or(2026);
    let rz = std::env::var("RATTLE_TREE").unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/../rattle").into());
    let corp = corpus();
    let prompts: Vec<Vec<u8>> = ["rattle/skills/antt/SKILL.md", "rattle/skills/rattle/SKILL.md", "rattle/rattle/docs/GUIDE.md"].iter()
        .map(|f| { let mut v = std::fs::read(format!("{}/{}", rz, f)).unwrap(); v.truncate(16384); v }).collect();
    let mut r = Rng(seed);
    let tools: Vec<Vec<u8>> = (0..3).map(|t| { let mut s = String::from("\n<tools>\n["); for k in 0..15 { let o = r.below(corp.len() - 300);
        let desc: String = String::from_utf8_lossy(&corp[o..o + 200]).replace('"', "'").replace('\n', " ").replace('\\', "/");
        s.push_str(&format!("{}{{\"name\":\"tool_{}_{}\",\"description\":\"{}\",\"parameters\":{{\"type\":\"object\",\"properties\":{{\"query\":{{\"type\":\"string\"}},\"limit\":{{\"type\":\"integer\",\"default\":20}},\"path\":{{\"type\":\"string\"}}}},\"required\":[\"query\"]}}}}", if k > 0 { "," } else { "" }, t, k, desc)); }
        s.push_str("]\n</tools>\n"); s.into_bytes() }).collect();
    let r0 = rss();
    let raw_mode = cname == "raw";
    let mut ar = arena::Arena::new(bs, cdc, if raw_mode { Codec::None } else { codec(cname) }, dd, (cache_mb * 1048576.0) as usize);
    let mut shadow: Vec<Vec<u8>> = Vec::new();
    let names = ["juan", "maria", "ana_paula", "franco", "lucia", "sebastian_r", "o"];
    let mut prefix_len = vec![0usize; ns];
    for s in 0..ns {
        let ty = s % 3; let nm = names[r.below(names.len())];
        let header = format!("# Session {}\nUser: {}\nDate: 2026-12-{:02} {:02}:{:02} ART\nWorkspace: /home/{}/projects/p{}\n", s, nm, 1 + r.below(24), r.below(24), r.below(60), nm, r.below(1000));
        let mut pre = Vec::new();
        if layout == "hf" { pre.extend_from_slice(header.as_bytes()); pre.extend_from_slice(&prompts[ty]); pre.extend_from_slice(&tools[ty]); }
        else { pre.extend_from_slice(&prompts[ty]); pre.extend_from_slice(&tools[ty]); pre.extend_from_slice(header.as_bytes()); }
        prefix_len[s] = pre.len();
        if raw_mode { shadow.push(pre); } else { let id = ar.new_session(); ar.append(id, &pre); if shadow_on { shadow.push(pre); } }
    }
    let cdf = zipf_cdf(ns, 0.9); let mut turns = vec![0usize; ns];
    let (mut al, mut rl, mut el) = (Vec::new(), Vec::new(), Vec::new());
    let mut out = Vec::new(); let mut ok = true; let mut checks = 0usize; let mut idc = 1u64; let mut read_bytes = 0usize;
    for t in 0..nt {
        let mut s = zipf_pick(&cdf, &mut r); while turns[s] >= 60 { s = (s + 1) % ns; } turns[s] += 1;
        let o1 = r.below(corp.len() - 900); let l1 = 100 + r.below(700);
        let k = 5 + r.below(36);
        let o2 = r.below(corp.len() - 2100); let l2 = 200 + r.below(1800);
        let mut msg = Vec::new();
        msg.extend_from_slice(b"\n<user>\n"); msg.extend_from_slice(&corp[o1..o1 + l1]);
        msg.extend_from_slice(b"\n<tool_result>\n"); msg.extend_from_slice(rec_json(&mut r, k, toon, idc).as_bytes()); idc += k as u64;
        msg.extend_from_slice(b"\n<assistant>\n"); msg.extend_from_slice(&corp[o2..o2 + l2]);
        let edit = r.below(100) < 5; let (eo, en) = (r.next() as usize, 64 + r.below(449));
        // append
        let t0 = Instant::now();
        if raw_mode { shadow[s].extend_from_slice(&msg); } else { ar.append(s, &msg); }
        al.push(t0.elapsed().as_nanos() as u64);
        if !raw_mode && shadow_on { shadow[s].extend_from_slice(&msg); }
        // edicion (redactar un tramo del historial, mismo largo)
        if edit {
            let len = if raw_mode { shadow[s].len() } else { ar.len(s) };
            if len > prefix_len[s] + en { let off = prefix_len[s] + eo % (len - prefix_len[s] - en); let red: Vec<u8> = b"[redactado]".iter().cycle().take(en).cloned().collect();
                let t0 = Instant::now();
                if raw_mode { shadow[s][off..off + en].copy_from_slice(&red); } else { ar.edit(s, off, &red); }
                el.push(t0.elapsed().as_nanos() as u64);
                if !raw_mode && shadow_on { shadow[s][off..off + en].copy_from_slice(&red); } }
        }
        // leer el contexto completo (armar el prompt del turno)
        let t0 = Instant::now();
        if raw_mode { out.clear(); out.extend_from_slice(&shadow[s]); } else { ar.read_full(s, &mut out); }
        rl.push(t0.elapsed().as_nanos() as u64); read_bytes += out.len();
        if !raw_mode && shadow_on && t % 50 == 0 { checks += 1; if out != shadow[s] { ok = false; } }
    }
    let r1 = rss();
    if !raw_mode && shadow_on { for s in 0..ns { ar.read_full(s, &mut out); if out != shadow[s] { ok = false; } } }
    let logical: usize = if raw_mode { shadow.iter().map(|v| v.len()).sum() } else { (0..ns).map(|s| ar.len(s)).sum() };
    let (d, m, tl, ca) = if raw_mode { (logical, ns * 24, 0, 0) } else { ar.acct() };
    let (am, _, a99) = pct(&mut al); let (rm, _, r99) = pct(&mut rl); let (em, _, e99) = pct(&mut el);
    println!("{{\"mode\":\"arena\",\"codec\":\"{}\",\"bs\":{},\"cdc\":{},\"dedup\":{},\"cache_mb\":{},\"layout\":\"{}\",\"tool\":\"{}\",\"sessions\":{},\"turns\":{},\"shadow\":{},\"logical\":{},\"acct_data\":{},\"acct_meta\":{},\"acct_tails\":{},\"acct_cache\":{},\"acct_total\":{},\"ratio\":{:.3},\"rss_delta\":{},\"append_mean_ns\":{:.0},\"append_p99_ns\":{},\"read_full_mean_us\":{:.1},\"read_full_p99_us\":{:.1},\"read_GBps\":{:.2},\"edit_mean_ns\":{:.0},\"edit_p99_ns\":{},\"edits\":{},\"cache_hits\":{},\"cache_misses\":{},\"unique_blocks\":{},\"logical_blocks\":{},\"sample_checks\":{},\"verify_bytes_equal\":{},\"refcounts_ok\":{}}}",
        cname, bs, cdc, dd, cache_mb, layout, if toon { "toon" } else { "json" }, ns, nt, shadow_on, logical, d, m, tl, ca, d + m + tl + ca, logical as f64 / (d + m + tl + ca) as f64,
        r1 as i64 - r0 as i64, am, a99, rm / 1000.0, r99 as f64 / 1000.0, read_bytes as f64 / (rl.iter().sum::<u64>() as f64), em, e99, el.len(), ar.hits, ar.misses, ar.unique_blocks(), ar.logical_blocks(), checks,
        if shadow_on || raw_mode { ok.to_string() } else { "\"n/a\"".to_string() }, ar.check_refcounts());
}
