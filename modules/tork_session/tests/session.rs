//! Integration tests: save/load, delta replication, interest
//! filtering, rollback ring, and the Session driver end to end.

use tork_session::{
    apply_delta, decode_delta, decode_save, encode_delta, encode_save, interest_delta,
    state_checksum, take_delta, DirtyFlags, EntityState, InterestFilter, InterestSet,
    ReplicationError, RingError, Role, SaveError, Session, SnapshotRing,
};

fn world() -> Session {
    let mut server = Session::new(Role::Server, 16);
    server
        .state
        .upsert(EntityState::new(1, [0.0, 0.0, 0.0]));
    let mut far = EntityState::new(2, [500.0, 0.0, 0.0]);
    far.health = 55.0;
    far.custom = vec![9, 8, 7];
    server.state.upsert(far);
    server.state.set_global("quest", vec![1, 2, 3]);
    server
}

#[test]
fn save_round_trip_preserves_state() {
    let mut server = world();
    server.advance_tick();
    let bytes = server.save_bytes();
    let loaded = decode_save(&bytes).expect("decode");
    assert_eq!(loaded.tick, 1);
    assert_eq!(loaded.entities.len(), 2);
    assert_eq!(loaded.get(2).unwrap().health, 55.0);
    assert_eq!(loaded.get(2).unwrap().custom, vec![9, 8, 7]);
    assert_eq!(loaded.globals.get("quest"), Some(&vec![1, 2, 3]));
    assert!(!loaded.is_dirty(), "loaded state starts clean");
}

#[test]
fn save_rejects_corruption_and_truncation() {
    let server = world();
    let mut bytes = server.save_bytes();
    bytes[20] ^= 0xFF;
    assert!(matches!(
        decode_save(&bytes),
        Err(SaveError::CrcMismatch { .. })
    ));
    let truncated = &server.save_bytes()[..10];
    assert!(decode_save(truncated).is_err());
    assert!(decode_save(b"").is_err());
}

#[test]
fn save_rejects_bad_magic_and_version() {
    // Forge files with a valid CRC so magic/version checks are
    // what actually fire.
    let mut bad_magic = b"NOTTORK!".to_vec();
    bad_magic.extend_from_slice(&[0u8; 16]);
    let crc = tork_session::crc::crc32(&bad_magic);
    bad_magic.extend_from_slice(&crc.to_le_bytes());
    assert_eq!(decode_save(&bad_magic), Err(SaveError::BadMagic));

    let mut future = world().save_bytes();
    future[8] = 99; // version low byte
    let body_len = future.len() - 4;
    let crc = tork_session::crc::crc32(&future[..body_len]);
    future[body_len..].copy_from_slice(&crc.to_le_bytes());
    assert_eq!(
        decode_save(&future),
        Err(SaveError::UnsupportedVersion(99))
    );
}

#[test]
fn dirty_flags_track_mutations_and_removals() {
    let mut server = world();
    server.state.clear_dirty();
    assert!(!server.state.is_dirty());
    assert!(server.state.mutate(1, DirtyFlags::POSITION, |e| {
        e.position[0] += 1.0;
    }));
    assert!(server
        .state
        .dirty_flags(1)
        .contains(DirtyFlags::POSITION));
    assert!(!server.state.mutate(999, DirtyFlags::ALL, |_| {}));
    assert!(server.state.remove(2));
    assert_eq!(server.state.removed_ids().collect::<Vec<_>>(), vec![2]);
    // Re-adding cancels the tombstone.
    server.state.upsert(EntityState::new(2, [1.0, 0.0, 0.0]));
    assert_eq!(server.state.removed_ids().count(), 0);
}

#[test]
fn delta_replication_syncs_client() {
    let mut server = world();
    let mut client = Session::new(Role::Client, 16);
    client
        .apply_remote(&server.full_snapshot_bytes())
        .expect("full snapshot");
    assert_eq!(client.state.entities.len(), 2);

    server.advance_tick();
    server.state.mutate(1, DirtyFlags::POSITION, |e| {
        e.position = [3.0, 0.0, 0.0];
    });
    server.state.remove(2);
    let delta = server.take_delta_bytes();
    client.apply_remote(&delta).expect("delta");
    assert_eq!(client.state.tick, server.state.tick);
    assert_eq!(client.state.get(1).unwrap().position, [3.0, 0.0, 0.0]);
    assert!(client.state.get(2).is_none());
    assert!(!server.state.is_dirty(), "take_delta clears dirty");
}

#[test]
fn stale_base_delta_is_refused() {
    let mut server = world();
    server.advance_tick();
    let _ = server.take_delta_bytes(); // base advances to tick 1
    server.advance_tick();
    server.state.mutate(1, DirtyFlags::HEALTH, |e| e.health = 10.0);
    let delta = server.take_delta_bytes(); // built on tick 1

    let mut client = Session::new(Role::Client, 16); // still tick 0
    assert_eq!(
        client.apply_remote(&delta),
        Err(ReplicationError::StaleBase {
            expected: 0,
            got: 1
        })
    );
    // Full snapshot resyncs from any tick.
    client
        .apply_remote(&server.full_snapshot_bytes())
        .expect("resync");
    assert_eq!(client.state.get(1).unwrap().health, 10.0);
}

#[test]
fn delta_codec_round_trip_and_corruption() {
    let mut server = world();
    let delta = take_delta(&mut server.state, 0);
    let bytes = encode_delta(&delta);
    assert_eq!(decode_delta(&bytes).expect("decode"), delta);
    let mut corrupt = bytes.clone();
    corrupt[16] ^= 0x01;
    assert!(matches!(
        decode_delta(&corrupt),
        Err(ReplicationError::Corrupt(SaveError::CrcMismatch { .. }))
    ));
    // A save file is not a delta.
    assert_eq!(
        decode_delta(&encode_save(&server.state)),
        Err(ReplicationError::BadMagic)
    );
}

#[test]
fn interest_filter_radius() {
    let server = world();
    let filter = InterestFilter::new([0.0, 0.0, 0.0], 100.0);
    assert!(filter.contains([50.0, 0.0, 0.0]));
    assert!(!filter.contains([500.0, 0.0, 0.0]));
    assert_eq!(
        filter.visible_ids(&server.state).into_iter().collect::<Vec<_>>(),
        vec![1]
    );
}

#[test]
fn interest_set_hysteresis_and_exits() {
    let mut server = world();
    let mut interest = InterestSet::new(100.0, 150.0);
    let change = interest.update(&server.state, [0.0, 0.0, 0.0]);
    assert_eq!(change.entered, vec![1]);
    assert!(change.exited.is_empty());

    // Entity 1 drifts to 120: outside enter radius, inside exit
    // radius — stays visible, no flicker.
    server.state.mutate(1, DirtyFlags::POSITION, |e| {
        e.position = [120.0, 0.0, 0.0];
    });
    let change = interest.update(&server.state, [0.0, 0.0, 0.0]);
    assert!(change.entered.is_empty() && change.exited.is_empty());
    assert!(interest.is_visible(1));

    // Past the exit radius it leaves; deletion also exits.
    server.state.mutate(1, DirtyFlags::POSITION, |e| {
        e.position = [200.0, 0.0, 0.0];
    });
    let change = interest.update(&server.state, [0.0, 0.0, 0.0]);
    assert_eq!(change.exited, vec![1]);
}

#[test]
fn interest_delta_sends_entered_and_removes_exited() {
    let mut server = world();
    let mut client = Session::new(Role::Client, 16);
    let mut interest = InterestSet::new(100.0, 150.0);

    server.advance_tick();
    let bytes = server.delta_bytes_for(&mut interest, [0.0, 0.0, 0.0]);
    // Client starts at tick 0, delta base is tick 0: applies.
    client.apply_remote(&bytes).expect("interest delta");
    assert!(client.state.get(1).is_some(), "near entity replicated");
    assert!(client.state.get(2).is_none(), "far entity filtered out");
    server.end_tick_replication();

    // Entity 1 leaves interest: client gets a removal.
    server.advance_tick();
    server.state.mutate(1, DirtyFlags::POSITION, |e| {
        e.position = [900.0, 0.0, 0.0];
    });
    let bytes = server.delta_bytes_for(&mut interest, [0.0, 0.0, 0.0]);
    client.apply_remote(&bytes).expect("exit delta");
    assert!(client.state.get(1).is_none());
}

#[test]
fn interest_delta_raw_api() {
    let server = world();
    let mut interest = InterestSet::new(100.0, 100.0);
    let delta = interest_delta(&server.state, &mut interest, [0.0, 0.0, 0.0], 0);
    assert_eq!(delta.changed.len(), 1);
    assert_eq!(delta.changed[0].id, 1);
    let mut client_state = tork_session::SessionState::new();
    apply_delta(&mut client_state, &delta).expect("apply");
    assert_eq!(client_state.entities.len(), 1);
}

#[test]
fn rollback_ring_record_restore_evict() {
    let mut server = world();
    server.record_snapshot(); // tick 0
    for _ in 0..3 {
        server.advance_tick();
    }
    assert_eq!(server.ring.newest_tick(), Some(3));
    let restored = server.ring.restore(0).expect("restore tick 0");
    assert_eq!(restored.tick, 0);
    assert_eq!(restored.entities.len(), 2);

    let mut ring = SnapshotRing::new(2);
    let mut state = tork_session::SessionState::new();
    for tick in 0..4 {
        state.tick = tick;
        ring.record(&state);
    }
    assert_eq!(ring.len(), 2);
    assert_eq!(
        ring.restore(0),
        Err(RingError::Evicted {
            tick: 0,
            oldest: 2
        })
    );
    assert_eq!(ring.restore(99), Err(RingError::Missing { tick: 99 }));
    ring.prune_before(3);
    assert_eq!(ring.oldest_tick(), Some(3));
}

#[test]
fn rollback_rerecord_overwrites_and_checksum_matches() {
    let mut server = world();
    let first = server.record_snapshot();
    assert_eq!(first, state_checksum(&server.state));
    server.state.mutate(1, DirtyFlags::HEALTH, |e| e.health = 1.0);
    let second = server.record_snapshot(); // same tick, corrected
    assert_ne!(first, second);
    assert_eq!(server.ring.len(), 1);
    assert_eq!(server.ring.checksum(0), Some(second));
    assert_eq!(
        server.ring.restore(0).unwrap().get(1).unwrap().health,
        1.0
    );
}

#[test]
fn session_rollback_to_returns_resim_request() {
    let mut server = world();
    server.record_snapshot();
    server.advance_tick();
    server.state.mutate(1, DirtyFlags::POSITION, |e| {
        e.position = [9.0, 0.0, 0.0];
    });
    server.advance_tick();
    let request = server.rollback_to(0).expect("rollback");
    assert_eq!(request.from_tick, 0);
    assert_eq!(request.to_tick, 2);
    assert_eq!(request.frames(), 2);
    assert_eq!(server.state.tick, 0);
    assert_eq!(server.state.get(1).unwrap().position, [0.0, 0.0, 0.0]);
}

#[test]
fn session_load_resets_ring_and_state() {
    let mut server = world();
    server.advance_tick();
    let bytes = server.save_bytes();
    server.advance_tick();
    server.state.remove(1);
    server.load_bytes(&bytes).expect("load");
    assert_eq!(server.state.tick, 1);
    assert!(server.state.get(1).is_some());
    assert_eq!(server.ring.len(), 1, "ring reset to loaded tick");
    assert_eq!(server.ring.newest_tick(), Some(1));
    assert!(server.load_bytes(b"garbage").is_err());
}

#[test]
fn transport_trait_wiring() {
    // The adapter shape a game writes over tork_net::Connection.
    #[derive(Default)]
    struct Loopback {
        reliable: Vec<Vec<u8>>,
        unreliable: Vec<Vec<u8>>,
    }
    impl tork_session::Transport for Loopback {
        type Error = std::convert::Infallible;
        fn send_reliable(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
            self.reliable.push(bytes.to_vec());
            Ok(())
        }
        fn send_unreliable(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
            self.unreliable.push(bytes.to_vec());
            Ok(())
        }
    }

    let mut server = world();
    let mut client = Session::new(Role::Client, 16);
    let mut wire = Loopback::default();
    tork_session::Transport::send_reliable(&mut wire, &server.full_snapshot_bytes())
        .unwrap();
    client.apply_remote(&wire.reliable[0]).expect("join snapshot");

    server.advance_tick();
    server.state.mutate(1, DirtyFlags::VELOCITY, |e| {
        e.velocity = [1.0, 0.0, 0.0];
    });
    tork_session::Transport::send_unreliable(&mut wire, &server.take_delta_bytes())
        .unwrap();
    client.apply_remote(&wire.unreliable[0]).expect("tick delta");
    assert_eq!(client.state.get(1).unwrap().velocity, [1.0, 0.0, 0.0]);
}
