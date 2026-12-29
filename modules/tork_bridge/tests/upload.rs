//! Dirty-range upload contract tests (tork_bridge::upload).

use tork_bridge::plan_upload;

#[test]
fn empty_and_degenerate_plans() {
    assert!(plan_upload(&[], 64, 100, 4, 0.5).is_empty());
    assert!(plan_upload(&[1, 2], 0, 100, 4, 0.5).is_empty());
    assert!(plan_upload(&[1, 2], 64, 0, 4, 0.5).is_empty());
    // All indices out of range: no upload, no panic.
    assert!(plan_upload(&[100, 999], 64, 100, 4, 0.5).is_empty());
}

#[test]
fn coalesces_sorted_deduped_ranges() {
    let plan = plan_upload(&[10, 3, 4, 3, 5, 999], 64, 100, 0, 0.9);
    assert_eq!(plan.ranges, vec![(3 * 64, 3 * 64), (10 * 64, 64)]);
    assert_eq!(plan.bytes, 4 * 64);
    assert!(!plan.full);
}

#[test]
fn gap_merging() {
    // 4 unchanged records between 0 and 5 merge at gap 4.
    assert_eq!(
        plan_upload(&[0, 5], 64, 100, 4, 0.9).ranges,
        vec![(0, 6 * 64)]
    );
    assert_eq!(
        plan_upload(&[0, 6], 64, 100, 4, 0.9).ranges,
        vec![(0, 64), (6 * 64, 64)]
    );
}

#[test]
fn full_upload_threshold() {
    let changed: Vec<u32> = (0..60).collect();
    let plan = plan_upload(&changed, 64, 100, 4, 0.5);
    assert!(plan.full);
    assert_eq!(plan.ranges, vec![(0, 100 * 64)]);
    assert_eq!(plan.bytes, 100 * 64);
    // Below threshold stays partial; threshold 0 disables collapse.
    let changed: Vec<u32> = (0..40).collect();
    assert!(!plan_upload(&changed, 64, 100, 4, 0.5).full);
    let changed: Vec<u32> = (0..100).collect();
    let plan = plan_upload(&changed, 64, 100, 4, 0.0);
    assert!(!plan.full);
    assert_eq!(plan.ranges, vec![(0, 100 * 64)]);
}
