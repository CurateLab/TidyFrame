//! Calibration: prints the culling measurements of every image below a folder as CSV.
//! `cargo run --release --example cull_probe -- <folder> [preview-dir]` (nothing is changed;
//! with a preview dir, a 640 px upright JPEG of every image is written there for viewing).
use tidyframe::{hashing, quality};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let root = std::path::PathBuf::from(&a[1]);
    let out = a.get(2).map(std::path::PathBuf::from);
    let files = tidyframe::scan::scan(&root);
    let s = quality::CullSettings::default();
    println!("file,sharp,sharp_all,edge,motion,dir,content,mean,std,p01,p99,black,clipped,colors,top,verdict,ms");
    use rayon::prelude::*;
    let rows: Vec<String> = files
        .par_iter()
        .map(|f| {
            let t = std::time::Instant::now();
            let Ok(img) = hashing::load(&f.path) else { return format!("{},,,,,,,,,,,,unreadable,", f.path.display()) };
            let q = quality::measure(&img);
            if let Some(o) = out.as_ref().filter(|o| !o.join(format!("{}.jpg", f.path.file_stem().unwrap().to_string_lossy())).exists()) {
                let up = hashing::upright(img.thumbnail(640, 640), hashing::orientation(&f.path));
                let _ = up.to_rgb8().save(o.join(format!("{}.jpg", f.path.file_stem().unwrap().to_string_lossy())));
            }
            let v = quality::verdict(&q, &s).map(|v| format!("{:?}", v.0)).unwrap_or_default();
            format!(
                "{},{:.2},{:.2},{:.3},{:.3},{},{:.3},{:.1},{:.1},{},{},{:.3},{:.3},{},{:.3},{},{}",
                f.path.strip_prefix(&root).unwrap_or(&f.path).display(),
                q.sharp, q.sharp_all, q.edge, q.motion, q.motion_dir, q.content, q.mean, q.std, q.p01, q.p99, q.black, q.clipped, q.colors, q.top_color, v,
                t.elapsed().as_millis()
            )
        })
        .collect();
    for r in rows {
        println!("{r}");
    }
}
