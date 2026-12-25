//! "Estado intermedio": registros comprimidos de a uno (acceso aleatorio a un registro sin descomprimir un bloque).
//! Variantes: zstd por registro con diccionario entrenado, y FSST (tabla estatica de simbolos).
pub enum Kind { ZstdDict, Fsst }

pub struct Recs { pub kind: Kind, pub data: Vec<u8>, pub offs: Vec<(u32, u32)>, pub dict: Vec<u8>, pub raw_lens: Vec<u32>,
    zc: Option<zstd::bulk::Compressor<'static>>, zd: Option<zstd::bulk::Decompressor<'static>>, fc: Option<fsst::Compressor>, pub garbage: usize }

impl Recs {
    pub fn build(kind: Kind, recs: &[&[u8]]) -> Self {
        let sample: Vec<&[u8]> = recs.iter().step_by((recs.len() / 20000).max(1)).cloned().collect();
        let mut r = Recs { kind, data: Vec::new(), offs: Vec::new(), dict: Vec::new(), raw_lens: Vec::new(), zc: None, zd: None, fc: None, garbage: 0 };
        match r.kind {
            Kind::ZstdDict => {
                let d = zstd::dict::from_samples(&sample, 64 * 1024).unwrap();
                r.zc = Some(zstd::bulk::Compressor::with_dictionary(3, &d).unwrap());
                r.zd = Some(zstd::bulk::Decompressor::with_dictionary(&d).unwrap());
                r.dict = d;
            }
            Kind::Fsst => { let v: Vec<&[u8]> = sample.clone(); r.fc = Some(fsst::Compressor::train(&v)); r.dict = vec![0u8; 256 * 9]; }
        }
        for x in recs { r.push(x); }
        r
    }
    fn enc(&mut self, x: &[u8]) -> Vec<u8> {
        match self.kind { Kind::ZstdDict => self.zc.as_mut().unwrap().compress(x).unwrap(), Kind::Fsst => self.fc.as_ref().unwrap().compress(x) }
    }
    pub fn push(&mut self, x: &[u8]) {
        let c = self.enc(x); self.offs.push((self.data.len() as u32, c.len() as u32)); self.data.extend_from_slice(&c); self.raw_lens.push(x.len() as u32);
    }
    pub fn get(&mut self, i: usize, out: &mut Vec<u8>) {
        let (o, l) = self.offs[i]; let c = &self.data[o as usize..(o + l) as usize];
        match self.kind {
            Kind::ZstdDict => { out.resize(self.raw_lens[i] as usize, 0); let n = self.zd.as_mut().unwrap().decompress_to_buffer(c, &mut out[..]).unwrap(); out.truncate(n); }
            Kind::Fsst => { *out = self.fc.as_ref().unwrap().decompressor().decompress(c); }
        }
    }
    /// Reemplazar un registro: se comprime solo ese registro y se agrega al final (log-structured); el viejo queda como basura
    pub fn set(&mut self, i: usize, x: &[u8]) {
        let c = self.enc(x); self.garbage += self.offs[i].1 as usize;
        self.offs[i] = (self.data.len() as u32, c.len() as u32); self.data.extend_from_slice(&c); self.raw_lens[i] = x.len() as u32;
    }
    pub fn bytes(&self) -> usize { self.data.len() + self.offs.len() * 12 + self.dict.len() }
}
