use tork_material::*;

fn weather_collection() -> ParameterCollection {
    let mut c = ParameterCollection::new("weather");
    c.define("rain_intensity", ParamValue::Float(0.0)).unwrap();
    c.define("wind_strength", ParamValue::Float(0.2)).unwrap();
    c.define("wind_direction", ParamValue::Vec2([1.0, 0.0])).unwrap();
    c.define("wetness", ParamValue::Float(0.0)).unwrap();
    c.define("puddle_amount", ParamValue::Float(0.0)).unwrap();
    c.define("fog_density", ParamValue::Float(0.001)).unwrap();
    c.define("fog_colour", ParamValue::Colour([0.5, 0.55, 0.6, 1.0])).unwrap();
    c.define("raining", ParamValue::Bool(false)).unwrap();
    c.define("quality", ParamValue::Int(2)).unwrap();
    c
}

#[test]
fn set_get_round_trip_all_types() {
    let mut c = weather_collection();
    c.set_float("rain_intensity", 0.7).unwrap();
    assert_eq!(c.get_float("rain_intensity").unwrap(), 0.7);
    c.set("wind_direction", ParamValue::Vec2([0.0, 1.0])).unwrap();
    assert_eq!(c.get_vec2("wind_direction").unwrap(), [0.0, 1.0]);
    c.set_colour("fog_colour", [0.1, 0.2, 0.3, 1.0]).unwrap();
    assert_eq!(c.get_colour("fog_colour").unwrap(), [0.1, 0.2, 0.3, 1.0]);
    c.set_bool("raining", true).unwrap();
    assert!(c.get_bool("raining").unwrap());
    c.set_int("quality", 3).unwrap();
    assert_eq!(c.get_int("quality").unwrap(), 3);
}

#[test]
fn type_safety_errors() {
    let mut c = weather_collection();
    // Wrong type on set.
    assert!(matches!(
        c.set("rain_intensity", ParamValue::Int(1)),
        Err(MaterialError::TypeMismatch { expected: "float", actual: "int", .. })
    ));
    // Colour is not vec4, in either direction.
    assert!(matches!(
        c.set("fog_colour", ParamValue::Vec4([0.0; 4])),
        Err(MaterialError::TypeMismatch { expected: "colour", actual: "vec4", .. })
    ));
    assert!(matches!(
        c.get_vec4("fog_colour"),
        Err(MaterialError::TypeMismatch { expected: "vec4", actual: "colour", .. })
    ));
    // Wrong typed getter.
    assert!(c.get_bool("rain_intensity").is_err());
    // Unknown parameter.
    assert!(matches!(
        c.get_float("snow"),
        Err(MaterialError::UnknownParameter { .. })
    ));
    assert!(c.set_float("snow", 1.0).is_err());
    // Duplicate definition.
    assert!(matches!(
        c.define("wetness", ParamValue::Float(0.0)),
        Err(MaterialError::DuplicateParameter { .. })
    ));
    // Non-finite values rejected, value unchanged.
    assert!(c.set_float("wetness", f32::NAN).is_err());
    assert!(c.set_float("wetness", f32::INFINITY).is_err());
    assert_eq!(c.get_float("wetness").unwrap(), 0.0);
}

#[test]
fn dirty_tracking_and_generations() {
    let mut c = weather_collection();
    assert_eq!(c.generation(), 0);
    assert!(!c.is_dirty());
    // No-op set: no generation bump, no dirty.
    assert!(!c.set_float("wetness", 0.0).unwrap());
    assert_eq!(c.generation(), 0);
    // Real changes.
    assert!(c.set_float("wetness", 0.5).unwrap());
    assert_eq!(c.generation(), 1);
    assert!(c.set_float("rain_intensity", 0.3).unwrap());
    assert_eq!(c.generation(), 2);
    // Changing the same parameter again coalesces its dirty event.
    assert!(c.set_float("wetness", 0.6).unwrap());
    assert_eq!(c.generation(), 3);
    let dirty = c.take_dirty();
    assert_eq!(dirty.len(), 2);
    let wet = dirty.iter().find(|e| e.parameter == "wetness").unwrap();
    assert_eq!(wet.generation, 3);
    assert_eq!(wet.collection, "weather");
    assert!(!c.is_dirty());
    assert!(c.take_dirty().is_empty());
    assert_eq!(c.generation(), 3, "draining dirty does not move generation");
}

#[test]
fn packing_layout_offsets_std140() {
    let mut c = ParameterCollection::new("test");
    c.define("a_float", ParamValue::Float(1.0)).unwrap(); // offset 0
    c.define("b_vec3", ParamValue::Vec3([2.0, 3.0, 4.0])).unwrap(); // align 16 -> 16
    c.define("c_float", ParamValue::Float(5.0)).unwrap(); // tail padding -> 28
    c.define("d_vec2", ParamValue::Vec2([6.0, 7.0])).unwrap(); // align 8 -> 32
    c.define("e_colour", ParamValue::Colour([0.1, 0.2, 0.3, 1.0])).unwrap(); // 48
    c.define("f_bool", ParamValue::Bool(true)).unwrap(); // 64
    c.define("g_int", ParamValue::Int(-7)).unwrap(); // 68
    let packed = c.pack();
    let offset = |n: &str| packed.field(n).unwrap().offset;
    assert_eq!(offset("a_float"), 0);
    assert_eq!(offset("b_vec3"), 16, "vec3 aligns to 16");
    assert_eq!(offset("c_float"), 28, "scalar packs into vec3 tail");
    assert_eq!(offset("d_vec2"), 32, "vec2 aligns to 8");
    assert_eq!(offset("e_colour"), 48);
    assert_eq!(offset("f_bool"), 64);
    assert_eq!(offset("g_int"), 68);
    assert_eq!(packed.bytes.len(), 80, "total rounded up to 16");
    // Values land where the layout says.
    assert_eq!(packed.read_f32("a_float"), Some(1.0));
    assert_eq!(packed.read_f32("b_vec3"), Some(2.0));
    assert_eq!(packed.read_f32("c_float"), Some(5.0));
    let bool_bytes: [u8; 4] = packed.bytes[64..68].try_into().unwrap();
    assert_eq!(u32::from_le_bytes(bool_bytes), 1);
    let int_bytes: [u8; 4] = packed.bytes[68..72].try_into().unwrap();
    assert_eq!(i32::from_le_bytes(int_bytes), -7);
    // Padding is zero.
    assert!(packed.bytes[4..16].iter().all(|&b| b == 0));
    assert!(packed.bytes[72..80].iter().all(|&b| b == 0));
    assert_eq!(packed.generation, c.generation());
}

#[test]
fn weather_preset_transition_midpoint_and_finish() {
    let mut c = weather_collection();
    let storm = weather_preset("storm").unwrap();
    c.start_transition(&storm, 10.0, Easing::Linear).unwrap();
    assert!(c.is_transitioning());
    // Halfway: linear midpoint between dry defaults and storm.
    assert!(!c.update(5.0), "not finished yet");
    assert!((c.get_float("rain_intensity").unwrap() - 0.5).abs() < 1e-6);
    assert!((c.get_float("wetness").unwrap() - 0.5).abs() < 1e-6);
    assert!((c.get_float("wind_strength").unwrap() - 0.6).abs() < 1e-6); // 0.2 -> 1.0
    assert_eq!(c.transition_progress(), Some(0.5));
    // Dirty events accumulated during the transition.
    assert!(c.dirty_parameters().contains(&"rain_intensity"));
    // Finish: exact target values, transition cleared.
    assert!(c.update(5.0));
    assert!(!c.is_transitioning());
    assert_eq!(c.get_float("rain_intensity").unwrap(), 1.0);
    assert_eq!(c.get_float("puddle_amount").unwrap(), 1.0);
    assert_eq!(c.get_vec2("wind_direction").unwrap(), [0.6, 0.6]);
}

#[test]
fn smoothstep_easing_and_retargeting() {
    let mut c = weather_collection();
    c.start_transition(&weather_preset("rain").unwrap(), 10.0, Easing::SmoothStep)
        .unwrap();
    c.update(2.5); // t=0.25, smoothstep=0.15625
    let rain = c.get_float("rain_intensity").unwrap();
    assert!((rain - 0.7 * 0.15625).abs() < 1e-5, "got {rain}");
    // Retarget to dry from current value: no snap.
    let before = rain;
    c.start_transition(&weather_preset("dry").unwrap(), 10.0, Easing::Linear)
        .unwrap();
    c.update(0.0);
    assert!((c.get_float("rain_intensity").unwrap() - before).abs() < 1e-6);
    assert!(c.update(10.0));
    assert_eq!(c.get_float("rain_intensity").unwrap(), 0.0);
}

#[test]
fn transition_validation_and_zero_duration() {
    let mut c = weather_collection();
    // Unknown parameter in preset: error, nothing changes.
    let bad = Preset::new("bad", vec![("snow_depth", ParamValue::Float(1.0))]);
    assert!(c.start_transition(&bad, 5.0, Easing::Linear).is_err());
    assert!(!c.is_transitioning());
    // Type mismatch in preset.
    let bad2 = Preset::new("bad2", vec![("wetness", ParamValue::Bool(true))]);
    assert!(c.start_transition(&bad2, 5.0, Easing::Linear).is_err());
    // Negative duration.
    assert!(c
        .start_transition(&weather_preset("rain").unwrap(), -1.0, Easing::Linear)
        .is_err());
    // Zero duration applies immediately.
    c.start_transition(&weather_preset("drizzle").unwrap(), 0.0, Easing::Linear)
        .unwrap();
    assert!(!c.is_transitioning());
    assert_eq!(c.get_float("rain_intensity").unwrap(), 0.25);
}

#[test]
fn manual_set_wins_over_transition() {
    let mut c = weather_collection();
    c.start_transition(&weather_preset("storm").unwrap(), 10.0, Easing::Linear)
        .unwrap();
    c.update(5.0);
    c.set_float("wetness", 0.1).unwrap();
    assert!(c.update(5.0));
    assert_eq!(c.get_float("wetness").unwrap(), 0.1, "manual value kept");
    assert_eq!(c.get_float("rain_intensity").unwrap(), 1.0, "others completed");
}

#[test]
fn bool_and_int_switch_at_midpoint() {
    let mut c = weather_collection();
    let preset = Preset::new(
        "p",
        vec![
            ("raining", ParamValue::Bool(true)),
            ("quality", ParamValue::Int(5)),
        ],
    );
    c.start_transition(&preset, 10.0, Easing::Linear).unwrap();
    c.update(4.0);
    assert!(!c.get_bool("raining").unwrap());
    assert_eq!(c.get_int("quality").unwrap(), 2);
    c.update(2.0); // t=0.6
    assert!(c.get_bool("raining").unwrap());
    assert_eq!(c.get_int("quality").unwrap(), 5);
}

#[test]
fn snapshot_is_frozen_and_packs() {
    let mut c = weather_collection();
    c.set_float("wetness", 0.4).unwrap();
    let snap = c.snapshot();
    c.set_float("wetness", 0.9).unwrap();
    assert_eq!(snap.get("wetness"), Some(ParamValue::Float(0.4)));
    assert!(snap.generation < c.generation());
    assert_eq!(snap.pack().generation, snap.generation);
}

#[test]
fn reset_restores_defaults() {
    let mut c = weather_collection();
    c.set_float("wetness", 0.9).unwrap();
    c.set_bool("raining", true).unwrap();
    assert!(c.reset("wetness").unwrap());
    assert_eq!(c.get_float("wetness").unwrap(), 0.0);
    let changed = c.reset_all();
    assert_eq!(changed, 1, "only raining was still off-default");
    assert!(!c.get_bool("raining").unwrap());
}

#[test]
fn system_registry_and_aggregated_dirty() {
    let mut system = MaterialSystem::new();
    {
        let weather = system.create_collection("weather").unwrap();
        weather.define("rain_intensity", ParamValue::Float(0.0)).unwrap();
        weather.define("wetness", ParamValue::Float(0.0)).unwrap();
    }
    {
        let tod = system.create_collection("time_of_day").unwrap();
        tod.define("sun_angle", ParamValue::Float(45.0)).unwrap();
    }
    assert!(matches!(
        system.create_collection("weather"),
        Err(MaterialError::DuplicateCollection(_))
    ));
    assert!(matches!(
        system.collection("nope"),
        Err(MaterialError::UnknownCollection(_))
    ));
    system
        .collection_mut("weather")
        .unwrap()
        .set_float("wetness", 0.5)
        .unwrap();
    system
        .collection_mut("time_of_day")
        .unwrap()
        .set_float("sun_angle", 30.0)
        .unwrap();
    let dirty = system.take_all_dirty();
    assert_eq!(dirty.len(), 2);
    assert!(dirty.iter().any(|e| e.collection == "weather"));
    assert!(dirty.iter().any(|e| e.collection == "time_of_day"));
    assert_eq!(system.total_generation(), 2);
    let packed = system.pack_collection("weather").unwrap();
    assert_eq!(packed.read_f32("wetness"), Some(0.5));
}
