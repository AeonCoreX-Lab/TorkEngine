use tork_ragdoll::balance::{classify, recovery_strength};
use tork_ragdoll::{
    centre_of_mass, convex_hull, support_margin, BalanceState, BlendState, Joint,
    JointConfig, Ragdoll, RagdollConfig, Segment,
};

#[test]
fn pd_joint_converges_to_pose() {
    let mut joint = Joint::new(JointConfig::default());
    joint.target = [0.8, -0.4, 0.2];
    for _ in 0..240 {
        joint.integrate(1.0 / 120.0, 1.0, [0.0; 3]);
    }
    assert!(joint.pose_error() < 0.02, "error {}", joint.pose_error());
}

#[test]
fn pd_torque_is_clamped() {
    let mut joint = Joint::new(JointConfig::default());
    joint.target = [2.6, 1.2, 1.2];
    let torque = joint.compute_torque(1.0);
    for t in torque {
        assert!(t.abs() <= joint.cfg.max_torque_nm + 1e-6);
    }
    // Limp = no torque.
    assert_eq!(joint.compute_torque(0.0), [0.0; 3]);
}

#[test]
fn joint_limits_hold() {
    let mut joint = Joint::new(JointConfig::default());
    joint.apply_impulse([100.0, 0.0, 0.0]);
    for _ in 0..120 {
        joint.integrate(1.0 / 120.0, 0.0, [0.0; 3]);
    }
    assert!(joint.angle[0] <= joint.cfg.limit_max[0] + 1e-6);
}

#[test]
fn com_and_support_margin() {
    let segments = [
        Segment { mass_kg: 40.0, position: [0.0, 1.0, 0.0] },
        Segment { mass_kg: 40.0, position: [2.0, 1.0, 0.0] },
    ];
    let com = centre_of_mass(&segments);
    assert!((com[0] - 1.0).abs() < 1e-6 && (com[1] - 1.0).abs() < 1e-6);

    // Square support 1x1 centred at origin.
    let contacts = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]];
    let inside = support_margin([0.0, 1.0, 0.0], &contacts);
    assert!((inside - 0.5).abs() < 1e-5, "margin {inside}");
    let outside = support_margin([1.5, 1.0, 0.0], &contacts);
    assert!((outside + 1.0).abs() < 1e-5, "margin {outside}");
    assert_eq!(support_margin([0.0, 1.0, 0.0], &[]), f32::NEG_INFINITY);
    // Two feet = degenerate polygon, margin never positive.
    let two_feet = support_margin([0.0, 1.0, 0.0], &[[-0.2, 0.0], [0.2, 0.0]]);
    assert!(two_feet <= 0.0);
}

#[test]
fn hull_drops_interior_points() {
    let pts = [
        [0.0, 0.0],
        [2.0, 0.0],
        [2.0, 2.0],
        [0.0, 2.0],
        [1.0, 1.0], // interior
        [1.0, 0.0], // on edge
    ];
    assert_eq!(convex_hull(&pts).len(), 4);
}

#[test]
fn balance_classification_and_recovery() {
    assert_eq!(classify(0.2, 1.0, 0.5, 0.45, 0.55), BalanceState::Balanced);
    assert_eq!(classify(-0.2, 1.0, 0.5, 0.45, 0.55), BalanceState::Staggering);
    assert_eq!(classify(-1.0, 1.0, 0.5, 0.45, 0.55), BalanceState::Fallen);
    assert_eq!(classify(0.2, 0.3, 0.0, 0.45, 0.55), BalanceState::Fallen, "body too low");
    assert_eq!(classify(f32::NEG_INFINITY, 2.0, 3.0, 0.45, 0.55), BalanceState::Airborne);
    assert_eq!(recovery_strength(0.1, 0.45), 1.0);
    assert!(recovery_strength(-0.45, 0.45) < 0.1);
    let mid = recovery_strength(-0.225, 0.45);
    assert!(mid > 0.3 && mid < 0.8, "mid {mid}");
}

#[test]
fn blend_drops_on_hit_and_recovers() {
    let mut blend = BlendState::default();
    blend.on_hit(1.0); // tap
    assert!(blend.weight > 0.95, "tap barely disturbs: {}", blend.weight);
    blend.on_hit(20.0); // huge hit
    assert!(blend.weight < 0.1, "full ragdoll: {}", blend.weight);
    // Grace period: no instant recovery.
    blend.tick(0.1, 1.0);
    assert!(blend.weight < 0.1);
    for _ in 0..300 {
        blend.tick(1.0 / 60.0, 1.0);
    }
    assert!(blend.weight > 0.95, "recovered: {}", blend.weight);
    blend.go_limp();
    assert_eq!(blend.weight, 0.0);
}

#[test]
fn controller_hit_then_recovery_standalone() {
    let cfgs = vec![JointConfig::default(); 6];
    let mut ragdoll = Ragdoll::new(RagdollConfig::default(), &cfgs);
    ragdoll.set_pose(&[[0.3, 0.0, 0.0]; 6]);
    let contacts = [[-0.3, -0.2], [0.3, -0.2], [0.3, 0.2], [-0.3, 0.2]];
    // Settle into pose.
    for _ in 0..240 {
        ragdoll.step(1.0 / 120.0, [0.0, 1.0, 0.0], 0.0, &contacts, true);
    }
    let settled = ragdoll.mean_pose_error();
    assert!(settled < 0.05, "settled error {settled}");
    // Big hit on joint 0.
    ragdoll.apply_hit(0, [6.0, 0.0, 0.0]);
    let out = ragdoll.step(1.0 / 120.0, [0.0, 1.0, 0.0], 0.0, &contacts, true);
    assert!(out.blend_weight < 0.9, "blend dropped: {}", out.blend_weight);
    assert_eq!(out.balance, BalanceState::Balanced);
    // Recover over a few seconds.
    for _ in 0..600 {
        ragdoll.step(1.0 / 120.0, [0.0, 1.0, 0.0], 0.0, &contacts, true);
    }
    assert!(ragdoll.blend.weight > 0.9);
    assert!(ragdoll.mean_pose_error() < 0.08, "recovered error {}", ragdoll.mean_pose_error());
}

#[test]
fn controller_reports_fallen() {
    let cfgs = vec![JointConfig::default(); 3];
    let mut ragdoll = Ragdoll::new(RagdollConfig::default(), &cfgs);
    // COM far outside contacts and low: fallen, strength low.
    let out = ragdoll.step(1.0 / 60.0, [3.0, 0.3, 0.0], 0.0, &[[0.0, 0.0], [0.4, 0.0]], false);
    assert_eq!(out.balance, BalanceState::Fallen);
    assert!(out.strength < 0.5, "limp-ish: {}", out.strength);
    assert!(out.support_margin_m < -1.0);
}
