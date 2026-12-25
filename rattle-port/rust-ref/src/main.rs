//! Prueba de correctitud y benchmark del almacen verificado (mismo programa que bench/src/main.rs de Rattle).
//! Uso: bench N K OPS   (N logicos, K valores distintos, OPS operaciones al azar)

mod store;
use store::Store;
use std::time::Instant;

struct Rng {
    state: u64,
}

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }
}

fn arg(index: usize, default: usize) -> usize {
    match std::env::args().nth(index) {
        Some(text) => match text.parse::<usize>() {
            Ok(value) => value,
            Err(_) => default,
        },
        None => default,
    }
}

fn hwm_kib() -> u64 {
    let text = match std::fs::read_to_string("/proc/self/status") {
        Ok(text) => text,
        Err(_) => return 0,
    };
    for line in text.lines() {
        if line.starts_with("VmHWM:") {
            let digits: String = line.chars().filter(|c| c.is_ascii_digit()).collect();
            return digits.parse::<u64>().unwrap_or(0);
        }
    }
    0
}

fn distinct_nonzero(values: &Vec<u64>) -> usize {
    let mut sorted: Vec<u64> = Vec::new();
    for v in values.iter() {
        if *v != 0 {
            sorted.push(*v);
        }
    }
    sorted.sort();
    let mut count = 0;
    let mut i = 0;
    while i < sorted.len() {
        if i == 0 || sorted[i] != sorted[i - 1] {
            count += 1;
        }
        i += 1;
    }
    count
}

fn main() {
    let n = arg(1, 4096);
    let k = arg(2, 256) as u64;
    let ops = arg(3, 1000000);
    let hwm_start = hwm_kib();

    // 1. Correctitud: operaciones al azar contra una referencia simple (un Vec de valores).
    let mut store = Store::new(n);
    let mut reference: Vec<u64> = vec![0; n];
    let mut rng = Rng { state: 0x9E3779B97F4A7C15 };
    let (mut writes, mut frees, mut reads, mut checksum) = (0u64, 0u64, 0u64, 0u64);
    let mut max_physical = 0;
    for _ in 0..ops {
        let x = rng.next();
        let i = (x % (n as u64)) as usize;
        let op = (x >> 32) % 10;
        if op < 6 {
            let v = 1 + rng.next() % k;
            store.write(i, v);
            reference[i] = v;
            writes += 1;
        } else if op < 7 {
            store.free(i);
            reference[i] = 0;
            frees += 1;
        } else {
            let got = store.read(i);
            if got != reference[i] {
                println!("MISMATCH op read i={} got={} want={}", i, got, reference[i]);
                return;
            }
            checksum = checksum.wrapping_mul(31).wrapping_add(got);
            reads += 1;
        }
        if store.physical() > max_physical {
            max_physical = store.physical();
        }
    }
    let mut full = 0;
    for i in 0..n {
        if store.read(i) != reference[i] {
            println!("MISMATCH final i={}", i);
            return;
        }
        full += 1;
    }
    let live = store.live();
    let distinct = distinct_nonzero(&reference);
    let physical = store.physical();
    store.free_all();
    let live_after = store.live();
    println!("correct ops={} writes={} frees={} reads={} final_reads={} checksum={} live={} distinct={} physical={} max_physical={} live_after_free_all={}",
        ops, writes, frees, reads, full, checksum, live, distinct, physical, max_physical, live_after);

    // 2. Benchmark: OPS escrituras al azar y OPS lecturas al azar, sobre un almacen nuevo.
    let mut store = Store::new(n);
    let mut rng = Rng { state: 12345 };
    let started = Instant::now();
    for _ in 0..ops {
        let x = rng.next();
        store.write((x % (n as u64)) as usize, 1 + (x >> 32) % k);
    }
    let write_ns = started.elapsed().as_nanos();
    let started = Instant::now();
    let mut sum = 0u64;
    for _ in 0..ops {
        let x = rng.next();
        sum = sum.wrapping_add(store.read((x % (n as u64)) as usize));
    }
    let read_ns = started.elapsed().as_nanos();
    println!("bench n={} k={} ops={} write_ns_per_op={} read_ns_per_op={} sum={} physical={} live={} hwm_start_kib={} hwm_end_kib={}",
        n, k, ops, write_ns / (ops as u128), read_ns / (ops as u128), sum, store.physical(), store.live(), hwm_start, hwm_kib());
}
