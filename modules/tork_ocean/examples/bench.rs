use std::time::Instant;
use tork_ocean::Ocean;
fn main() {
    for size in [64usize, 128, 256] {
        let ocean = Ocean::new(size, 200.0, 15.0, 1);
        let start = Instant::now();
        let mut checksum = 0.0f32;
        for i in 0..60 {
            checksum += ocean.evaluate(i as f32 / 60.0).heights[0];
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / 60.0;
        println!("BENCH ocean_{size}x{size} per_frame_ms={ms:.3} checksum={checksum:.4}");
    }
    println!("BENCH_OK");
}
