//! Bindings Python (PyO3). Compilar con: maturin build --release
use crate::{planner, toon, Arena, Codec, Error, Policy};
use pyo3::exceptions::{PyIndexError, PyKeyError, PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyByteArray, PyBytes, PyDict, PyList, PyString};

fn perr(e: Error) -> PyErr {
    match e { Error::OutOfRange { .. } => PyIndexError::new_err(e.to_string()), Error::BadPolicy(_) => PyValueError::new_err(e.to_string()), _ => PyKeyError::new_err(e.to_string()) }
}
fn bytes_of(o: &Bound<'_, PyAny>) -> PyResult<Vec<u8>> {
    if let Ok(b) = o.downcast::<PyBytes>() { return Ok(b.as_bytes().to_vec()); }
    if let Ok(s) = o.downcast::<PyString>() { let t: String = s.extract()?; return Ok(t.into_bytes()); }
    if let Ok(b) = o.downcast::<PyByteArray>() { return Ok(b.to_vec()); }
    Err(PyTypeError::new_err("se esperaba bytes, bytearray o str"))
}
fn dumps(py: Python<'_>, o: &Bound<'_, PyAny>) -> PyResult<String> {
    let json = PyModule::import(py, "json")?;
    let kw = PyDict::new(py); kw.set_item("ensure_ascii", false)?; kw.set_item("separators", (",", ":"))?;
    json.call_method("dumps", (o,), Some(&kw))?.extract()
}
fn pol_dict<'py>(py: Python<'py>, p: &Policy) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("block_size", p.block_size)?; d.set_item("cdc", p.cdc)?; d.set_item("codec", p.codec.name())?;
    d.set_item("dedup", p.dedup)?; d.set_item("cache_mb", p.cache_bytes as f64 / 1048576.0)?; Ok(d)
}

#[pyclass(name = "Arena", module = "ctxarena")]
pub struct PyArena { a: Arena }

#[pymethods]
impl PyArena {
    #[new]
    #[pyo3(signature = (block_size=4096, cdc=true, codec="zstd1", dedup=true, cache_mb=0.0))]
    fn new(block_size: usize, cdc: bool, codec: &str, dedup: bool, cache_mb: f64) -> PyResult<Self> {
        let c = Codec::parse(codec).ok_or_else(|| PyValueError::new_err(format!("codec desconocido: {}", codec)))?;
        Ok(PyArena { a: Arena::new(Policy { block_size, cdc, codec: c, dedup, cache_bytes: (cache_mb * 1048576.0) as usize }).map_err(perr)? })
    }
    fn policy<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> { pol_dict(py, self.a.policy()) }
    fn register_prefix(&mut self, data: &Bound<'_, PyAny>) -> PyResult<u64> { Ok(self.a.register_prefix(&bytes_of(data)?)) }
    fn drop_prefix(&mut self, prefix: u64) -> PyResult<()> { self.a.drop_prefix(prefix).map_err(perr) }
    #[pyo3(signature = (prefix=None))]
    fn create_session(&mut self, prefix: Option<u64>) -> PyResult<u64> { self.a.create_session(prefix).map_err(perr) }
    /// agrega bytes/str crudos; devuelve el largo nuevo del contexto
    fn append(&mut self, sid: u64, data: &Bound<'_, PyAny>) -> PyResult<usize> { self.a.append(sid, &bytes_of(data)?).map_err(perr) }
    /// agrega "\n<role>\n" + contenido. str/bytes van tal cual; dict/list van como JSON compacto o, con toon=True, como TOON
    #[pyo3(signature = (sid, role, content, toon=false))]
    fn append_message(&mut self, py: Python<'_>, sid: u64, role: &str, content: &Bound<'_, PyAny>, toon: bool) -> PyResult<usize> {
        let body: Vec<u8> = if content.is_instance_of::<PyString>() || content.is_instance_of::<PyBytes>() || content.is_instance_of::<PyByteArray>() { bytes_of(content)? }
            else { let j = dumps(py, content)?; if toon { toon::from_json_str(&j).map_err(PyValueError::new_err)?.into_bytes() } else { j.into_bytes() } };
        let mut m = Vec::with_capacity(body.len() + role.len() + 4);
        m.extend_from_slice(b"\n<"); m.extend_from_slice(role.as_bytes()); m.extend_from_slice(b">\n"); m.extend_from_slice(&body);
        self.a.append(sid, &m).map_err(perr)
    }
    fn read_context<'py>(&mut self, py: Python<'py>, sid: u64) -> PyResult<Bound<'py, PyBytes>> { let v = self.a.read_context(sid).map_err(perr)?; Ok(PyBytes::new(py, &v)) }
    fn read_text(&mut self, sid: u64) -> PyResult<String> {
        String::from_utf8(self.a.read_context(sid).map_err(perr)?).map_err(|e| PyValueError::new_err(e.to_string()))
    }
    fn read_range<'py>(&mut self, py: Python<'py>, sid: u64, off: usize, n: usize) -> PyResult<Bound<'py, PyBytes>> { let v = self.a.read_range(sid, off, n).map_err(perr)?; Ok(PyBytes::new(py, &v)) }
    fn length(&self, sid: u64) -> PyResult<usize> { self.a.len(sid).map_err(perr) }
    fn edit(&mut self, sid: u64, off: usize, data: &Bound<'_, PyAny>) -> PyResult<()> { self.a.edit(sid, off, &bytes_of(data)?).map_err(perr) }
    fn truncate(&mut self, sid: u64, new_len: usize) -> PyResult<()> { self.a.truncate(sid, new_len).map_err(perr) }
    fn fork(&mut self, sid: u64) -> PyResult<u64> { self.a.fork(sid).map_err(perr) }
    fn drop_session(&mut self, sid: u64) -> PyResult<()> { self.a.drop_session(sid).map_err(perr) }
    fn freeze(&mut self, sid: u64) -> PyResult<usize> { self.a.freeze(sid).map_err(perr) }
    fn freeze_idle(&mut self, idle_ops: u64) -> usize { self.a.freeze_idle(idle_ops) }
    fn compact(&mut self) { self.a.compact() }
    fn sessions(&self) -> Vec<u64> { self.a.sessions() }
    fn check(&self) -> PyResult<()> { self.a.check().map_err(PyRuntimeError::new_err) }
    fn stats<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let s = self.a.stats(); let d = PyDict::new(py);
        d.set_item("sessions", s.sessions)?; d.set_item("prefixes", s.prefixes)?;
        d.set_item("logical_bytes", s.logical_bytes)?; d.set_item("physical_bytes", s.physical_bytes)?; d.set_item("ratio", s.ratio())?;
        d.set_item("data_bytes", s.data_bytes)?; d.set_item("meta_bytes", s.meta_bytes)?; d.set_item("tail_bytes", s.tail_bytes)?; d.set_item("cache_bytes", s.cache_bytes)?;
        d.set_item("unique_blocks", s.unique_blocks)?; d.set_item("logical_blocks", s.logical_blocks)?;
        d.set_item("cache_hits", s.cache_hits)?; d.set_item("cache_misses", s.cache_misses)?; d.set_item("dedup_hits", s.dedup_hits)?;
        Ok(d)
    }
}

/// dict/list -> texto TOON
#[pyfunction]
fn to_toon(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<String> { toon::from_json_str(&dumps(py, obj)?).map_err(PyValueError::new_err) }

/// Planificador fuera de linea: samples = [[mensaje_bytes, ...] por sesion]; devuelve {"best": kwargs de Arena, "candidates": [...]}
#[pyfunction]
#[pyo3(signature = (samples, prefix=None, slo_p99_us=1000.0))]
fn plan<'py>(py: Python<'py>, samples: Vec<Vec<Vec<u8>>>, prefix: Option<Vec<u8>>, slo_p99_us: f64) -> PyResult<Bound<'py, PyDict>> {
    let (best, rows) = py.allow_threads(|| planner::plan(prefix.as_deref(), &samples, slo_p99_us));
    let d = PyDict::new(py); d.set_item("best", pol_dict(py, &best)?)?;
    let l = PyList::empty(py);
    for r in rows {
        let x = pol_dict(py, &r.policy)?; x.set_item("logical", r.logical)?; x.set_item("physical", r.physical)?; x.set_item("ratio", r.ratio)?;
        x.set_item("append_mean_us", r.append_mean_us)?; x.set_item("read_mean_us", r.read_mean_us)?; x.set_item("read_p99_us", r.read_p99_us)?; x.set_item("ok", r.ok)?;
        l.append(x)?;
    }
    d.set_item("candidates", l)?; Ok(d)
}

#[pymodule]
fn ctxarena(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyArena>()?; m.add_function(wrap_pyfunction!(to_toon, m)?)?; m.add_function(wrap_pyfunction!(plan, m)?)?; Ok(())
}
