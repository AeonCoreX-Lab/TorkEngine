use tork_deform::{DeformField, PageCache, Request, Stamp, StampMode, TileId};

fn field() -> DeformField {
    DeformField::new(256, 256, -50.0, -50.0, 100.0, 100.0)
}

#[test]
fn track_depresses_and_darkens() {
    let mut f = field();
    f.stamp_track(-10.0, 0.0, 10.0, 0.0, 0.4, 0.15, 0.5);
    assert!(f.sample_height(0.0, 0.0) < -0.05, "{}", f.sample_height(0.0, 0.0));
    assert!(f.sample_darkening(0.0, 0.0) > 0.2);
    // Away from the track: untouched.
    assert_eq!(f.sample_height(0.0, 20.0), 0.0);
    assert!(f.take_dirty().is_some());
    assert!(f.take_dirty().is_none());
}

#[test]
fn bullet_hole_dent_and_dark() {
    let mut f = field();
    f.stamp_bullet(5.0, 5.0, 0.3);
    assert!(f.sample_height(5.0, 5.0) < 0.0);
    assert!(f.sample_darkening(5.0, 5.0) > 0.15);
}

#[test]
fn depth_clamped_and_recovers() {
    let mut f = field();
    for _ in 0..50 {
        f.stamp(Stamp { x: 0.0, z: 0.0, radius: 1.0, depth: 0.2, darken: 0.5 },
                StampMode::Depress);
    }
    assert!(f.sample_height(0.0, 0.0) >= -0.5);
    let before = f.sample_height(0.0, 0.0);
    f.recover(1.0, 0.5);
    assert!(f.sample_height(0.0, 0.0) > before);
    f.reset();
    assert_eq!(f.sample_height(0.0, 0.0), 0.0);
}

#[test]
fn out_of_bounds_stamp_is_safe() {
    let mut f = field();
    f.stamp_bullet(10_000.0, 10_000.0, 0.1);
    f.stamp_track(-10_000.0, 0.0, -9_999.0, 0.0, 0.4, 0.1, 0.5);
    assert_eq!(f.sample_height(0.0, 0.0), 0.0);
}

#[test]
fn page_cache_lru_eviction() {
    let mut c = PageCache::new(3);
    let t = |x: i32| TileId { x, z: 0, level: 0 };
    assert!(matches!(c.request(t(0)), Request::Miss(_)));
    assert!(matches!(c.request(t(1)), Request::Miss(_)));
    assert!(matches!(c.request(t(2)), Request::Miss(_)));
    // Touch t(0) so t(1) becomes least recently used.
    assert!(matches!(c.request(t(0)), Request::Hit(_)));
    assert!(matches!(c.request(t(3)), Request::Miss(_)));
    assert!(c.is_resident(t(0)));
    assert!(!c.is_resident(t(1)), "LRU tile should be evicted");
    assert_eq!(c.resident_count(), 3);
    assert_eq!(c.evictions, 1);
}

#[test]
fn tiles_for_rect_nearest_first() {
    let tiles = PageCache::tiles_for_rect(0.0, 0.0, 40.0, 32.0, 0);
    assert!(!tiles.is_empty());
    // First tile contains/neighbours the centre.
    assert!(tiles[0].x.abs() <= 1 && tiles[0].z.abs() <= 1);
}
