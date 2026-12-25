//! Planificador fuera de linea: reproduce una muestra con cada politica candidata, mide RAM y latencia
//! y elige la de menor RAM que cumpla el SLO de lectura p99. Heuristico y determinista, sin LLM.
use crate::{Arena, Codec, Policy};
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct PlanRow { pub policy: Policy, pub logical: usize, pub physical: usize, pub ratio: f64, pub append_mean_us: f64, pub read_mean_us: f64, pub read_p99_us: f64, pub ok: bool }

pub fn candidates() -> Vec<Policy> {
    let mut v = Vec::new();
    for &bs in &[2048usize, 4096, 8192] { for &cdc in &[true, false] { for c in [Codec::Lz4, Codec::Zstd(1), Codec::Zstd(3)] {
        v.push(Policy { block_size: bs, cdc, codec: c, dedup: true, cache_bytes: 0 });
    } } }
    v
}

fn p99(v: &mut Vec<f64>) -> (f64, f64) {
    if v.is_empty() { return (0.0, 0.0); }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (v.iter().sum::<f64>() / v.len() as f64, v[(v.len() * 99 / 100).min(v.len() - 1)])
}

/// samples: una lista de mensajes por sesion. Se intercalan por turno, como en un orquestador.
pub fn evaluate(pol: &Policy, prefix: Option<&[u8]>, samples: &[Vec<Vec<u8>>]) -> PlanRow {
    let mut a = Arena::new(pol.clone()).expect("politica");
    let p = prefix.map(|x| a.register_prefix(x));
    let ids: Vec<_> = samples.iter().map(|_| a.create_session(p).unwrap()).collect();
    let maxt = samples.iter().map(|s| s.len()).max().unwrap_or(0);
    let (mut al, mut rl, mut out) = (Vec::new(), Vec::new(), Vec::new());
    for t in 0..maxt { for (i, s) in samples.iter().enumerate() { if t < s.len() {
        let t0 = Instant::now(); a.append(ids[i], &s[t]).unwrap(); al.push(t0.elapsed().as_nanos() as f64 / 1000.0);
        let t0 = Instant::now(); a.read_context_into(ids[i], &mut out).unwrap(); rl.push(t0.elapsed().as_nanos() as f64 / 1000.0);
    } } }
    let mut ok = a.check().is_ok();
    for (i, s) in samples.iter().enumerate() {
        a.read_context_into(ids[i], &mut out).unwrap();
        let mut exp = prefix.map(|x| x.to_vec()).unwrap_or_default(); for m in s { exp.extend_from_slice(m); }
        if out != exp { ok = false; }
    }
    let st = a.stats(); let (am, _) = p99(&mut al); let (rm, r99) = p99(&mut rl);
    PlanRow { policy: pol.clone(), logical: st.logical_bytes, physical: st.physical_bytes, ratio: st.ratio(), append_mean_us: am, read_mean_us: rm, read_p99_us: r99, ok }
}

/// Devuelve (mejor politica, tabla). Si ninguna cumple el SLO, la de menor p99.
pub fn plan(prefix: Option<&[u8]>, samples: &[Vec<Vec<u8>>], slo_p99_us: f64) -> (Policy, Vec<PlanRow>) {
    let rows: Vec<PlanRow> = candidates().iter().map(|p| evaluate(p, prefix, samples)).collect();
    let best = rows.iter().filter(|r| r.ok && r.read_p99_us <= slo_p99_us).min_by_key(|r| r.physical)
        .or_else(|| rows.iter().filter(|r| r.ok).min_by(|a, b| a.read_p99_us.partial_cmp(&b.read_p99_us).unwrap()))
        .map(|r| r.policy.clone()).unwrap_or_default();
    (best, rows)
}
