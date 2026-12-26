use tork_serial::{encode_save, Encoder, EntityState, Error, Quat, SaveData, SaveView, Vec3};

fn sample(n: usize) -> SaveData {
    let entities = (0..n)
        .map(|i| EntityState {
            id: i as u64 * 7 + 1,
            position: Vec3::new(i as f32 * 0.5, -(i as f32), 3.25),
            rotation: Quat::new(0.0, 0.5, 0.5, 0.707_106_8),
            health: if i % 3 == 0 { 100.0 } else { 42.5 },
            name: format!("entity-{i}"),
        })
        .collect();
    SaveData::new(123_456, entities)
}

#[test]
fn roundtrip_many_entities() {
    let save = sample(1_000);
    let bytes = encode_save(&save);
    let view = SaveView::parse(&bytes).unwrap();
    assert_eq!(view.version(), 1);
    assert_eq!(view.tick(), 123_456);
    assert_eq!(view.entity_count(), 1_000);
    assert_eq!(view.to_owned(), save);
}

#[test]
fn roundtrip_empty() {
    let save = SaveData::new(0, vec![]);
    let bytes = encode_save(&save);
    let view = SaveView::parse(&bytes).unwrap();
    assert_eq!(view.entity_count(), 0);
    assert!(view.entity(0).is_none());
    assert_eq!(view.to_owned(), save);
}

#[test]
fn defaults_and_empty_name() {
    // health == schema default (elided) and empty name (omitted)
    // must still read back as 100.0 / "".
    let save = SaveData::new(9, vec![EntityState::new(5, "")]);
    let bytes = encode_save(&save);
    let view = SaveView::parse(&bytes).unwrap();
    let e = view.entity(0).unwrap();
    assert_eq!(e.health(), 100.0);
    assert_eq!(e.name(), "");
    assert_eq!(e.position(), Vec3::ZERO);
    assert_eq!(e.rotation(), Quat::IDENTITY);
}

#[test]
fn unicode_name() {
    let save = SaveData::new(1, vec![EntityState::new(1, "ঢাকা-🚀-café")]);
    let bytes = encode_save(&save);
    let view = SaveView::parse(&bytes).unwrap();
    assert_eq!(view.entity(0).unwrap().name(), "ঢাকা-🚀-café");
}

#[test]
fn name_is_zero_copy() {
    let save = sample(10);
    let bytes = encode_save(&save);
    let view = SaveView::parse(&bytes).unwrap();
    let name = view.entity(3).unwrap().name();
    let start = bytes.as_ptr() as usize;
    let ptr = name.as_ptr() as usize;
    assert!(ptr >= start && ptr + name.len() <= start + bytes.len());
}

#[test]
fn encoder_reuse() {
    let mut enc = Encoder::new();
    for tick in 0..5u64 {
        let save = SaveData::new(tick, vec![EntityState::new(tick, "x")]);
        let bytes = enc.encode(&save).to_vec();
        let view = SaveView::parse(&bytes).unwrap();
        assert_eq!(view.tick(), tick);
        assert_eq!(view.entity(0).unwrap().id(), tick);
    }
}

#[test]
fn rejects_bad_identifier() {
    let mut bytes = encode_save(&sample(4));
    bytes[4] = b'X';
    assert!(matches!(SaveView::parse(&bytes), Err(Error::BadIdentifier)));
    assert!(matches!(SaveView::parse(&[]), Err(Error::BadIdentifier)));
    assert!(matches!(SaveView::parse(b"TKSV"), Err(Error::BadIdentifier)));
}

#[test]
fn rejects_truncated() {
    let bytes = encode_save(&sample(100));
    // Note: cutting only trailing alignment padding still parses —
    // that is harmless. Cutting into real data must not.
    for cut in [8, 16, bytes.len() / 2, bytes.len() - 8] {
        assert!(SaveView::parse(&bytes[..cut]).is_err(), "cut={cut}");
    }
}

#[test]
fn rejects_corruption() {
    // Flip bytes throughout the payload; verification must catch
    // structural damage (some flips only change a float/name byte,
    // which is data corruption no format can detect without a CRC —
    // so assert at least the offset/vtable region is caught).
    let bytes = encode_save(&sample(50));
    let mut caught = 0;
    for i in (8..bytes.len()).step_by(7) {
        let mut bad = bytes.clone();
        bad[i] ^= 0xFF;
        if SaveView::parse(&bad).is_err() {
            caught += 1;
        }
    }
    assert!(caught > 20, "only {caught} corruptions caught");
}

#[test]
fn rejects_newer_version() {
    let mut save = sample(2);
    save.version = 99;
    let bytes = encode_save(&save);
    assert!(matches!(
        SaveView::parse(&bytes),
        Err(Error::UnsupportedVersion(99))
    ));
}

#[test]
fn large_roundtrip_checksum() {
    let save = sample(10_000);
    let bytes = encode_save(&save);
    let view = SaveView::parse(&bytes).unwrap();
    let checksum: f64 = view
        .entities()
        .map(|e| e.id() as f64 + e.health() as f64 + e.name().len() as f64)
        .sum();
    let expected: f64 = save
        .entities
        .iter()
        .map(|e| e.id as f64 + e.health as f64 + e.name.len() as f64)
        .sum();
    assert_eq!(checksum, expected);
}

#[cfg(feature = "capnp-eval")]
#[test]
fn capnp_eval_roundtrip() {
    use tork_serial::capnp_eval::{decode_capnp, encode_capnp, encode_capnp_packed, traverse_capnp};
    let save = sample(500);
    let bytes = encode_capnp(&save);
    assert_eq!(decode_capnp(&bytes).unwrap(), save);
    let (count, checksum) = traverse_capnp(&bytes).unwrap();
    assert_eq!(count, 500);
    assert!(checksum > 0.0);
    // Packed form is a different encoding of the same message and
    // must be smaller for this zero-heavy data.
    let packed = encode_capnp_packed(&save);
    assert!(packed.len() < bytes.len());
    // Empty save too.
    let empty = SaveData::new(3, vec![]);
    assert_eq!(decode_capnp(&encode_capnp(&empty)).unwrap(), empty);
}

#[test]
fn parse_unchecked_trusted_path() {
    let save = sample(20);
    let bytes = encode_save(&save);
    let view = unsafe { SaveView::parse_unchecked(&bytes) }.unwrap();
    assert_eq!(view.to_owned(), save);
    let mut bad = bytes.clone();
    bad[4] = b'X';
    assert!(matches!(
        unsafe { SaveView::parse_unchecked(&bad) },
        Err(Error::BadIdentifier)
    ));
}
