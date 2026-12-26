use std::time::Instant;
use tork_fracture::*;
fn main() {
    let (min, max) = (Vec3::new(0.0,0.0,0.0), Vec3::new(4.0,4.0,4.0));
    for n in [32usize, 128, 512] {
        let seeds = random_seeds(min, max, n, 9);
        let t = Instant::now();
        let f = fracture_box(min, max, &seeds, 10.0);
        println!("{n} seeds -> {} chunks, {} bonds in {:.2} ms", f.chunks.len(), f.bonds.len(), t.elapsed().as_secs_f64()*1000.0);
    }
}
