use std::time::Instant;
use tork_deform::DeformField;

fn main() {
    let mut f = DeformField::new(1024, 1024, -250.0, -250.0, 500.0, 500.0);
    // 600 track stamps = 10 s of one vehicle at 60 Hz.
    let t = Instant::now();
    for i in 0..600 {
        let x = -100.0 + i as f32 * 0.3;
        f.stamp_track(x, 0.0, x + 0.3, 0.05, 0.35, 0.12, 0.4);
        f.stamp_track(x, 1.6, x + 0.3, 1.65, 0.35, 0.12, 0.4);
    }
    println!("1200 track stamps on 1024x1024 field: {:.2} ms total",
             t.elapsed().as_secs_f64() * 1000.0);
    let t = Instant::now();
    for i in 0..1000 {
        f.stamp_bullet((i % 100) as f32 - 50.0, (i / 100) as f32 - 5.0, 0.08);
    }
    println!("1000 bullet stamps: {:.2} ms total", t.elapsed().as_secs_f64() * 1000.0);
}
