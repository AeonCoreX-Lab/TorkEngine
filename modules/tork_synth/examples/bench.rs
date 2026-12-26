use std::time::Instant;
use tork_synth::*;
fn main() {
    let mut s = Synth::new(48_000.0);
    s.set_filter(4_000.0, 0.707);
    s.set_delay(0.3, 0.4, 0.3);
    for n in 0..32u8 {
        s.note_on(Waveform::Saw, midi_to_hz(45 + n), 0.2, Adsr::default());
    }
    let mut buf = vec![0.0f32; 512];
    let t = Instant::now();
    let blocks = 9_375; // 100 seconds of audio
    for _ in 0..blocks { s.render(&mut buf); }
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    println!("32 voices + filter + delay: 100s audio in {ms:.1} ms ({:.4} ms/block)", ms / blocks as f64);
}
