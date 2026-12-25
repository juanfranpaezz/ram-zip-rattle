//! Codificador TOON minimo (subconjunto comun del spec: objetos, primitivos, arrays primitivos,
//! arrays tabulares de objetos uniformes y listas). Se valida contra el decoder de referencia
//! (@toon-format/toon) en tests/toon_roundtrip.mjs.
use serde_json::{Map, Value};

pub fn from_json_str(s: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(s).map_err(|e| e.to_string())?; Ok(encode(&v))
}
pub fn encode(v: &Value) -> String {
    let mut out = Vec::new();
    match v { Value::Object(m) => enc_object(m, 0, &mut out), Value::Array(a) => enc_array(None, a, 0, &mut out), p => out.push(prim(p)) }
    out.join("\n")
}
fn ind(d: usize) -> String { "  ".repeat(d) }
fn is_prim(v: &Value) -> bool { !matches!(v, Value::Object(_) | Value::Array(_)) }
fn enc_object(m: &Map<String, Value>, d: usize, out: &mut Vec<String>) { for (k, v) in m { enc_field(k, v, d, out); } }
fn enc_field(k: &str, v: &Value, d: usize, out: &mut Vec<String>) {
    let key = fmt_key(k);
    match v {
        Value::Object(o) => { out.push(format!("{}{}:", ind(d), key)); enc_object(o, d + 1, out); }
        Value::Array(a) => enc_array(Some(&key), a, d, out),
        p => out.push(format!("{}{}: {}", ind(d), key, prim(p))),
    }
}
fn header(key: Option<&str>, n: usize, fields: Option<&[String]>) -> String {
    format!("{}[{}]{}:", key.unwrap_or(""), n, fields.map(|f| format!("{{{}}}", f.join(","))).unwrap_or_default())
}
fn tabular(a: &[Value]) -> Option<Vec<String>> {
    let first = a.first()?.as_object()?; if first.is_empty() { return None; }
    let keys: Vec<String> = first.keys().cloned().collect();
    for v in a { let o = v.as_object()?; if o.len() != keys.len() { return None; }
        for k in &keys { if !is_prim(o.get(k)?) { return None; } } }
    Some(keys)
}
fn enc_array(key: Option<&str>, a: &[Value], d: usize, out: &mut Vec<String>) {
    let n = a.len();
    if n == 0 { match key { Some(k) => out.push(format!("{}{}: []", ind(d), k)), None => out.push(format!("{}[]", ind(d))) } return; }
    if a.iter().all(is_prim) { out.push(format!("{}{} {}", ind(d), header(key, n, None), a.iter().map(prim).collect::<Vec<_>>().join(","))); return; }
    if let Some(keys) = tabular(a) {
        let fk: Vec<String> = keys.iter().map(|k| fmt_key(k)).collect();
        out.push(format!("{}{}", ind(d), header(key, n, Some(&fk))));
        for v in a { let o = v.as_object().unwrap(); out.push(format!("{}{}", ind(d + 1), keys.iter().map(|k| prim(&o[k])).collect::<Vec<_>>().join(","))); }
        return;
    }
    out.push(format!("{}{}", ind(d), header(key, n, None)));
    for v in a { enc_item(v, d + 1, out); }
}
fn enc_item(v: &Value, d: usize, out: &mut Vec<String>) {
    match v {
        Value::Array(inner) => {
            if inner.iter().all(is_prim) && !inner.is_empty() { out.push(format!("{}- {} {}", ind(d), header(None, inner.len(), None), inner.iter().map(prim).collect::<Vec<_>>().join(","))); }
            else if inner.is_empty() { out.push(format!("{}- [0]:", ind(d))); }
            else { out.push(format!("{}- {}", ind(d), header(None, inner.len(), None))); for x in inner { enc_item(x, d + 1, out); } }
        }
        Value::Object(o) => {
            if o.is_empty() { out.push(format!("{}-", ind(d))); return; }
            let mut it = o.iter(); let (k0, v0) = it.next().unwrap();
            let mut tmp = Vec::new(); enc_field(k0, v0, d + 1, &mut tmp);
            let pre = ind(d + 1);
            tmp[0] = format!("{}- {}", ind(d), &tmp[0][pre.len()..]);
            out.extend(tmp);
            for (k, v) in it { enc_field(k, v, d + 1, out); }
        }
        p => out.push(format!("{}- {}", ind(d), prim(p))),
    }
}
fn prim(v: &Value) -> String {
    match v {
        Value::Null => "null".into(), Value::Bool(b) => b.to_string(),
        Value::Number(n) => { let s = if n.is_f64() { n.as_f64().unwrap().to_string() } else { n.to_string() }; if s == "-0" { "0".into() } else { s } }
        Value::String(s) => if needs_quote(s) { quote(s) } else { s.clone() },
        _ => unreachable!(),
    }
}
fn needs_quote(s: &str) -> bool {
    s.is_empty() || s != s.trim() || s == "true" || s == "false" || s == "null" || s.starts_with('-') || s.parse::<f64>().is_ok()
        || (s.len() > 1 && s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()))
        || s.chars().any(|c| matches!(c, ':' | '"' | '\\' | '[' | ']' | '{' | '}' | ',' | '\n' | '\r' | '\t') || c.is_control())
}
fn quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2); o.push('"');
    for c in s.chars() { match c { '\\' => o.push_str("\\\\"), '"' => o.push_str("\\\""), '\n' => o.push_str("\\n"), '\r' => o.push_str("\\r"), '\t' => o.push_str("\\t"), c => o.push(c) } }
    o.push('"'); o
}
fn fmt_key(k: &str) -> String {
    let mut ch = k.chars();
    let ok = match ch.next() { Some(c) if c.is_ascii_alphabetic() || c == '_' => ch.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.'), _ => false };
    if ok { k.to_string() } else { quote(k) }
}
