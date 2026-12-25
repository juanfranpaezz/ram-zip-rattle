//! Puerto linea a linea del almacen de Rattle (rattle-port/store/src/lib.rt), sin pruebas.
pub struct Store {
    slots: Vec<usize>,
    phys: Vec<u64>,
    refs: Vec<usize>,
}

fn find(phys: &Vec<u64>, refs: &Vec<usize>, v: u64) -> usize {
    let mut p = 0;
    while p < phys.len() {
        if refs[p] != 0 && phys[p] == v {
            return p;
        }
        p += 1;
    }
    p
}

fn find_free(refs: &Vec<usize>) -> usize {
    let mut p = 0;
    while p < refs.len() {
        if refs[p] == 0 {
            return p;
        }
        p += 1;
    }
    p
}

fn take_ref(refs: &mut Vec<usize>, m: usize) {
    if m != 0 {
        refs[m - 1] += 1;
    }
}

fn drop_ref(refs: &mut Vec<usize>, o: usize) {
    if o != 0 {
        refs[o - 1] -= 1;
    }
}

impl Store {
    pub fn new(n: usize) -> Store {
        Store { slots: vec![0; n], phys: Vec::new(), refs: Vec::new() }
    }
    pub fn len(&self) -> usize {
        self.slots.len()
    }
    pub fn physical(&self) -> usize {
        self.phys.len()
    }
    pub fn read(&self, i: usize) -> u64 {
        let m = self.slots[i];
        if m == 0 { 0 } else { self.phys[m - 1] }
    }
    fn alloc(&mut self, v: u64) -> usize {
        let p = find(&self.phys, &self.refs, v);
        if p < self.phys.len() {
            return p;
        }
        let q = find_free(&self.refs);
        if q < self.refs.len() {
            self.phys[q] = v;
            return q;
        }
        self.phys.push(v);
        self.refs.push(0);
        self.phys.len() - 1
    }
    fn relink(&mut self, i: usize, m: usize) {
        let old = self.slots[i];
        take_ref(&mut self.refs, m);
        self.slots[i] = m;
        drop_ref(&mut self.refs, old);
    }
    pub fn write(&mut self, i: usize, v: u64) {
        let p = self.alloc(v);
        self.relink(i, p + 1);
    }
    pub fn free(&mut self, i: usize) {
        self.relink(i, 0);
    }
    pub fn free_all(&mut self) {
        let mut i = 0;
        while i < self.slots.len() {
            self.relink(i, 0);
            i += 1;
        }
    }
    pub fn live(&self) -> usize {
        let mut n = 0;
        let mut p = 0;
        while p < self.refs.len() {
            if self.refs[p] != 0 {
                n += 1;
            }
            p += 1;
        }
        n
    }
}
