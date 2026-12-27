//! Tactical-match scenario: a 128-tick server (tork_compnet) fed by
//! client inputs over a tork_net loopback channel. The client sends
//! unreliable per-tick inputs and one reliable shot command; the
//! server validates the shot with lag-compensation rewind, culls
//! hidden players (anti-wallhack), and returns the verdict reliably.
//! Deterministic: simulated clock, loopback transport, no wall time.

use tork_compnet::{
    cull_for_client, AccuracyModel, CullCandidate, Hitbox, LagComp, PvsGrid, Ray,
    RejectReason, Shape, ShotVerdict, SimTime, SprayPattern, StrafeState, TickClock,
    Vec3, Wall, WeaponState, TICK_RATE_HZ,
};
use tork_net::{Config, Connection, Event, LoopbackTransport};

pub struct Report {
    pub ticks: u64,
    pub inputs_received: usize,
    pub verdict_hit: bool,
    pub rewound_us: u64,
    pub stale_rejected: bool,
    pub visible_to_shooter: Vec<u64>,
    pub spray_deterministic: bool,
    pub counter_strafe_accurate: bool,
}

/// Target (player 2) strafes across x at z=10, 2 m/s.
fn target_x(tick: u64) -> f32 {
    -2.0 + tick as f32 / TICK_RATE_HZ as f32 * 2.0
}

pub fn run() -> Report {
    // --- Transport: client <-> server loopback. ---
    let (a, b) = LoopbackTransport::pair();
    let mut client = Connection::new(Box::new(a), Config::default()).unwrap();
    let mut server_conn = Connection::new(Box::new(b), Config::default()).unwrap();

    // --- Server state. ---
    let mut clock = TickClock::new();
    let mut lag = LagComp::default(); // 200 ms rewind cap
    // Wall between shooter and player 3 (hidden); player 2 in the open.
    let walls = vec![Wall::new(Vec3::new(4.0, 0.0, 4.0), Vec3::new(8.0, 3.0, 5.0))];
    let mut pvs = PvsGrid::new_all_visible(Vec3::new(-20.0, 0.0, -20.0), 5.0, 8, 8);
    pvs.compute_from_walls(&walls, 1.6);

    // Drive 5 simulated seconds in ~60 Hz frames; the tick clock must
    // produce exactly 128 ticks per second of simulated time.
    let mut inputs_received = 0usize;
    let mut shot_verdict: Option<ShotVerdict> = None;
    let shot_tick = 256u64; // t = 2.0 s; arrives 80 ms later
    let mut shot_sent = false;
    let mut verdict_received = false;
    let mut recorded_tick = 0u64;
    for frame in 0..=300u64 {
        let now_us = frame * 1_000_000 / 60;
        clock.advance(now_us);
        // Record hitbox snapshots for every tick that has elapsed.
        while recorded_tick <= clock.tick() {
            let head = Hitbox::new(
                0,
                Shape::Sphere {
                    center: Vec3::new(target_x(recorded_tick), 1.7, 10.0),
                    radius: 0.15,
                },
                4.0,
            );
            lag.record(2, SimTime::from_tick(recorded_tick), vec![head]);
            recorded_tick += 1;
        }
        // Client input for this frame (unreliable lane).
        client
            .send_unreliable(format!("input frame={frame}").as_bytes())
            .unwrap();
        if !shot_sent && now_us >= 2_080_000 {
            client.send_reliable(b"shot tick=256").unwrap();
            shot_sent = true;
        }
        for event in client.poll(now_us / 1000) {
            if let Event::Message { reliable: true, data } = event {
                if data == b"verdict" {
                    verdict_received = true;
                }
            }
        }
        for event in server_conn.poll(now_us / 1000) {
            if let Event::Message { reliable, data } = event {
                if reliable && data == b"shot tick=256" {
                    // Aim exactly at where the target's head was at the
                    // shot tick; by arrival it has strafed 16 cm away.
                    let head = Vec3::new(target_x(shot_tick), 1.7, 10.0);
                    let ray = Ray::new(Vec3::new(0.0, 1.7, 0.0), Vec3::new(head.x, 0.0, head.z));
                    shot_verdict = Some(lag.validate_shot(
                        1,
                        &ray,
                        SimTime::from_tick(shot_tick),
                        SimTime::from_micros(now_us),
                        100.0,
                    ));
                    server_conn.send_reliable(b"verdict").unwrap();
                } else if !reliable {
                    inputs_received += 1;
                }
            }
        }
    }
    // Drain the verdict back to the client.
    for ms in 5000..5100u64 {
        server_conn.poll(ms);
        for event in client.poll(ms) {
            if let Event::Message { reliable: true, data } = event {
                if data == b"verdict" {
                    verdict_received = true;
                }
            }
        }
    }
    assert!(verdict_received, "reliable verdict reached the client");

    let (verdict_hit, rewound_us) = match shot_verdict {
        Some(ShotVerdict::Hit { target: 2, rewound_us, .. }) => (true, rewound_us),
        other => panic!("expected rewound hit on player 2, got {other:?}"),
    };

    // A shot stamped 300 ms ago exceeds the 200 ms rewind cap.
    let stale = lag.validate_shot(
        1,
        &Ray::new(Vec3::new(0.0, 1.7, 0.0), Vec3::new(0.0, 0.0, 1.0)),
        SimTime::from_micros(4_700_000),
        SimTime::from_micros(5_000_000),
        100.0,
    );
    let stale_rejected = matches!(stale, ShotVerdict::Rejected(RejectReason::TooOld));

    // Anti-wallhack culling: player 3 behind the wall is never sent.
    let candidates = vec![
        CullCandidate { player: 2, position: Vec3::new(0.0, 1.6, 10.0) },
        CullCandidate { player: 3, position: Vec3::new(10.0, 1.6, 10.0) },
    ];
    let visible = cull_for_client(
        1,
        Vec3::new(0.0, 1.6, 0.0),
        &candidates,
        &pvs,
        &walls,
        100.0,
        &[],
    );

    // Deterministic spray + counter-strafe accuracy.
    let mut w1 = WeaponState::new(SprayPattern::generate(42, 30));
    let mut w2 = WeaponState::new(SprayPattern::generate(42, 30));
    let spray_deterministic = (0..30).all(|i| {
        let (a, b) = (w1.fire(i * 100_000), w2.fire(i * 100_000));
        a.pitch_deg.to_bits() == b.pitch_deg.to_bits()
            && a.yaw_deg.to_bits() == b.yaw_deg.to_bits()
    });
    let model = AccuracyModel::default();
    let mut strafe = StrafeState::default();
    for _ in 0..128 {
        strafe.update(1, 1.0 / 128.0); // full-speed strafe
    }
    let running_spread = model.spread_deg(strafe.speed(), false, false);
    while strafe.velocity > 0.0 {
        strafe.update(-1, 1.0 / 128.0); // counter-strafe to a stop
    }
    let stopped_spread = model.spread_deg(strafe.speed(), false, false);
    let counter_strafe_accurate =
        stopped_spread < running_spread && model.is_accurate(strafe.speed(), false);

    Report {
        ticks: clock.tick(),
        inputs_received,
        verdict_hit,
        rewound_us,
        stale_rejected,
        visible_to_shooter: visible,
        spray_deterministic,
        counter_strafe_accurate,
    }
}

