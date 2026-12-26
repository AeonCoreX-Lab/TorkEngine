use tork_fracture::*;

fn unit() -> (Vec3, Vec3) {
    (Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 2.0, 2.0))
}

#[test]
fn voronoi_chunks_conserve_volume() {
    let (min, max) = unit();
    let seeds = random_seeds(min, max, 24, 7);
    let f = fracture_box(min, max, &seeds, 10.0);
    let total: f32 = f.chunks.iter().map(|c| c.volume).sum();
    assert!((total - 8.0).abs() < 0.05, "total {total}");
    assert!(f.chunks.len() >= 20);
}

#[test]
fn single_seed_is_whole_box() {
    let (min, max) = unit();
    let f = fracture_box(min, max, &[Vec3::new(1.0, 1.0, 1.0)], 10.0);
    assert_eq!(f.chunks.len(), 1);
    assert!((f.chunks[0].volume - 8.0).abs() < 1e-4);
}

#[test]
fn bonds_connect_into_one_component() {
    let (min, max) = unit();
    let seeds = random_seeds(min, max, 16, 3);
    let f = fracture_box(min, max, &seeds, 10.0);
    assert!(!f.bonds.is_empty());
    assert_eq!(f.components().len(), 1);
}

#[test]
fn heavy_damage_shatters() {
    let (min, max) = unit();
    let seeds = random_seeds(min, max, 16, 3);
    let mut f = fracture_box(min, max, &seeds, 1.0);
    let broken = f.apply_damage(Vec3::new(1.0, 1.0, 1.0), 10.0, 1e6);
    assert!(broken > 0);
    assert!(f.components().len() > 1);
}

#[test]
fn light_damage_breaks_nothing() {
    let (min, max) = unit();
    let seeds = random_seeds(min, max, 16, 3);
    let mut f = fracture_box(min, max, &seeds, 1000.0);
    assert_eq!(f.apply_damage(Vec3::new(1.0, 1.0, 1.0), 10.0, 0.001), 0);
    assert_eq!(f.components().len(), 1);
}

#[test]
fn deterministic_seeds() {
    let (min, max) = unit();
    let a = random_seeds(min, max, 8, 42);
    let b = random_seeds(min, max, 8, 42);
    assert_eq!(a, b);
}
