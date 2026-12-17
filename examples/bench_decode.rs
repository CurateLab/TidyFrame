//! Timing of the decode steps for one image: `cargo run --release --example bench_decode -- <file>`.
use std::time::Instant;
use tidyframe::{hashing, quality};

fn main() {
    let p = std::path::PathBuf::from(std::env::args().nth(1).expect("file"));
    for _ in 0..2 {
        let t = Instant::now();
        let img = hashing::load(&p).unwrap();
        let t_load = t.elapsed();
        let t = Instant::now();
        let (d0, f0, q0) = (hashing::dhash(&img), hashing::fine_hash(&img), quality::measure(&img));
        let t_old = t.elapsed();
        let t = Instant::now();
        let small = hashing::shrink(img.clone());
        let (d, f, q) = (hashing::dhash(&small), hashing::fine_hash(&small), quality::measure(&small));
        let t_new = t.elapsed();
        println!(
            "{}x{} load {:?} | full image: hashes+measure {:?} | shared reduction: {:?} | dhash Δ{} fine Δ{} sharp {:.1}/{:.1}",
            img.width(), img.height(), t_load, t_old, t_new,
            hashing::hamming(d0, d), hashing::hamming_fine(&f0, &f), q0.sharp, q.sharp
        );
    }
}
