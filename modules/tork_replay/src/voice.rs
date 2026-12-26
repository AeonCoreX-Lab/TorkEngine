//! Voice packet framing at Opus frame sizes — packetizer abstraction,
//! no codec.
//!
//! Opus (RFC 6716) encodes audio in frames of 2.5, 5, 10, 20, 40 or
//! 60 ms, with 20 ms the usual choice for real-time voice, and
//! packets may combine frames up to 120 ms (RFC 6716 §2.1.4; RTP
//! payload format in RFC 7587). This module implements the framing
//! layer around such a codec:
//!
//! - [`VoicePacketizer`] accumulates PCM samples and emits one
//!   packet per frame duration, stamped with a wrapping sequence
//!   number and a sample-count timestamp (RTP-style fields, own wire
//!   format — this is not RTP and does not claim to be).
//! - Silence detection flags frames below an RMS threshold so the
//!   sender can apply DTX (discontinuous transmission: send nothing,
//!   or a tiny comfort-noise update, during silence).
//! - [`JitterBuffer`] reorders arriving packets by sequence number
//!   and reports gaps, so playback is smooth despite UDP reordering.
//!
//! Honest limit: **there is no Opus codec here.** The payload is
//! opaque bytes; in this crate the packetizer fills it with raw
//! little-endian PCM so the framing is testable end-to-end. A real
//! deployment plugs an actual Opus encoder/decoder into the payload
//! slot (the frame sizes and timestamps already match what Opus
//! expects) — no codec code is copied or reimplemented here.

use std::collections::BTreeMap;

/// Opus frame durations (RFC 6716 §2.1.4). 20 ms is the standard
/// real-time voice choice: smaller frames cut latency but raise
/// packet overhead; larger frames do the opposite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameDuration {
    Ms2_5,
    Ms5,
    Ms10,
    Ms20,
    Ms40,
    Ms60,
}

impl FrameDuration {
    pub fn micros(&self) -> u64 {
        match self {
            FrameDuration::Ms2_5 => 2_500,
            FrameDuration::Ms5 => 5_000,
            FrameDuration::Ms10 => 10_000,
            FrameDuration::Ms20 => 20_000,
            FrameDuration::Ms40 => 40_000,
            FrameDuration::Ms60 => 60_000,
        }
    }

    /// Samples per frame at `sample_rate` Hz (mono). At 48 kHz a
    /// 20 ms frame is 960 samples.
    pub fn samples(&self, sample_rate: u32) -> usize {
        (sample_rate as u64 * self.micros() / 1_000_000) as usize
    }

    fn code(&self) -> u8 {
        match self {
            FrameDuration::Ms2_5 => 0,
            FrameDuration::Ms5 => 1,
            FrameDuration::Ms10 => 2,
            FrameDuration::Ms20 => 3,
            FrameDuration::Ms40 => 4,
            FrameDuration::Ms60 => 5,
        }
    }

    fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => FrameDuration::Ms2_5,
            1 => FrameDuration::Ms5,
            2 => FrameDuration::Ms10,
            3 => FrameDuration::Ms20,
            4 => FrameDuration::Ms40,
            5 => FrameDuration::Ms60,
            _ => return None,
        })
    }
}

/// One framed voice packet.
#[derive(Clone, Debug, PartialEq)]
pub struct VoicePacket {
    /// Wrapping sequence number, +1 per packet.
    pub seq: u16,
    /// Sample-count timestamp of the first sample in this frame
    /// (wrapping, RTP-style: advances by frame size each packet).
    pub timestamp: u32,
    /// Stream identifier (speaker), chosen by the caller.
    pub ssrc: u32,
    pub frame_duration: FrameDuration,
    /// True if the frame is below the silence threshold (DTX
    /// candidate: sender may drop it and let the receiver generate
    /// comfort noise).
    pub is_silence: bool,
    /// Opaque codec payload. Here: raw little-endian i16 PCM.
    pub payload: Vec<u8>,
}

impl VoicePacket {
    /// Wire format (own design, 12-byte header):
    /// `seq u16 LE | timestamp u32 LE | ssrc u32 LE | frame_code u8 |
    /// flags u8 (bit0 = silence) | payload…`
    pub fn encode_wire(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + self.payload.len());
        out.extend_from_slice(&self.seq.to_le_bytes());
        out.extend_from_slice(&self.timestamp.to_le_bytes());
        out.extend_from_slice(&self.ssrc.to_le_bytes());
        out.push(self.frame_duration.code());
        out.push(if self.is_silence { 1 } else { 0 });
        out.extend_from_slice(&self.payload);
        out
    }

    pub fn decode_wire(bytes: &[u8]) -> Option<VoicePacket> {
        if bytes.len() < 12 {
            return None;
        }
        let seq = u16::from_le_bytes([bytes[0], bytes[1]]);
        let timestamp = u32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]);
        let ssrc = u32::from_le_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]);
        let frame_duration = FrameDuration::from_code(bytes[10])?;
        let is_silence = bytes[11] & 1 != 0;
        Some(VoicePacket {
            seq,
            timestamp,
            ssrc,
            frame_duration,
            is_silence,
            payload: bytes[12..].to_vec(),
        })
    }
}

/// Accumulates PCM and emits framed packets.
#[derive(Clone, Debug)]
pub struct VoicePacketizer {
    sample_rate: u32,
    frame: FrameDuration,
    ssrc: u32,
    seq: u16,
    timestamp: u32,
    /// RMS below this (in i16 amplitude units) counts as silence.
    silence_rms_threshold: f32,
    buffer: Vec<i16>,
}

impl VoicePacketizer {
    pub fn new(sample_rate: u32, frame: FrameDuration, ssrc: u32) -> Self {
        VoicePacketizer {
            sample_rate,
            frame,
            ssrc,
            seq: 0,
            timestamp: 0,
            silence_rms_threshold: 200.0,
            buffer: Vec::new(),
        }
    }

    pub fn frame_samples(&self) -> usize {
        self.frame.samples(self.sample_rate)
    }

    /// Samples buffered towards the next frame.
    pub fn buffered_samples(&self) -> usize {
        self.buffer.len()
    }

    /// Feed PCM samples; returns every complete frame packet.
    /// Partial frames stay buffered for the next call.
    pub fn push_pcm(&mut self, samples: &[i16]) -> Vec<VoicePacket> {
        self.buffer.extend_from_slice(samples);
        let frame_len = self.frame_samples();
        let mut packets = Vec::new();
        while self.buffer.len() >= frame_len && frame_len > 0 {
            let frame: Vec<i16> = self.buffer.drain(..frame_len).collect();
            packets.push(self.make_packet(&frame));
        }
        packets
    }

    /// Emit any buffered partial frame, zero-padded to full size
    /// (end of a talk spurt). `None` if nothing is buffered.
    pub fn flush(&mut self) -> Option<VoicePacket> {
        if self.buffer.is_empty() {
            return None;
        }
        let frame_len = self.frame_samples();
        let mut frame = std::mem::take(&mut self.buffer);
        frame.resize(frame_len, 0);
        Some(self.make_packet(&frame))
    }

    fn make_packet(&mut self, frame: &[i16]) -> VoicePacket {
        let rms = if frame.is_empty() {
            0.0
        } else {
            let sum_sq: f64 = frame.iter().map(|&s| (s as f64) * (s as f64)).sum();
            (sum_sq / frame.len() as f64).sqrt() as f32
        };
        let mut payload = Vec::with_capacity(frame.len() * 2);
        for &sample in frame {
            payload.extend_from_slice(&sample.to_le_bytes());
        }
        let packet = VoicePacket {
            seq: self.seq,
            timestamp: self.timestamp,
            ssrc: self.ssrc,
            frame_duration: self.frame,
            is_silence: rms < self.silence_rms_threshold,
            payload,
        };
        self.seq = self.seq.wrapping_add(1);
        self.timestamp = self.timestamp.wrapping_add(frame.len() as u32);
        packet
    }
}

/// Reorder buffer for arriving voice packets.
///
/// Playback pulls packets in sequence order via [`JitterBuffer::pop_next`];
/// out-of-order arrivals wait here. If the expected packet never
/// arrives, the caller decides when to skip it (packet-loss
/// concealment is the codec's job) — [`JitterBuffer::skip_missing`]
/// advances past the gap and counts it.
#[derive(Clone, Debug)]
pub struct JitterBuffer {
    capacity: usize,
    next_seq: Option<u16>,
    packets: BTreeMap<u16, VoicePacket>,
    lost: u64,
    late_or_duplicate: u64,
}

impl JitterBuffer {
    pub fn new(capacity: usize) -> Self {
        JitterBuffer {
            capacity: capacity.max(1),
            next_seq: None,
            packets: BTreeMap::new(),
            lost: 0,
            late_or_duplicate: 0,
        }
    }

    pub fn buffered(&self) -> usize {
        self.packets.len()
    }

    pub fn lost_packets(&self) -> u64 {
        self.lost
    }

    pub fn late_or_duplicate_packets(&self) -> u64 {
        self.late_or_duplicate
    }

    /// Insert an arriving packet. The first packet sets the expected
    /// sequence. Packets older than expected (already played or
    /// skipped) and duplicates are dropped and counted. When full,
    /// the oldest buffered packet is dropped to make room.
    pub fn push(&mut self, packet: VoicePacket) {
        let next = *self.next_seq.get_or_insert(packet.seq);
        // Serial-number comparison (wrapping u16): packet is "before"
        // next if the signed difference is negative.
        let diff = packet.seq.wrapping_sub(next) as i16;
        if diff < 0 || self.packets.contains_key(&packet.seq) {
            self.late_or_duplicate += 1;
            return;
        }
        if self.packets.len() >= self.capacity {
            if let Some((&oldest, _)) = self.packets.iter().next() {
                self.packets.remove(&oldest);
                self.lost += 1;
            }
        }
        self.packets.insert(packet.seq, packet);
    }

    /// Next packet in sequence order, if it has arrived.
    pub fn pop_next(&mut self) -> Option<VoicePacket> {
        let next = self.next_seq?;
        let packet = self.packets.remove(&next)?;
        self.next_seq = Some(next.wrapping_add(1));
        Some(packet)
    }

    /// Give up on the expected packet (declare it lost) and advance.
    /// Returns how many sequence numbers were skipped to reach the
    /// oldest buffered packet (0 if the expected packet is present
    /// or the buffer is empty).
    pub fn skip_missing(&mut self) -> u64 {
        let (Some(next), Some((&oldest, _))) =
            (self.next_seq, self.packets.iter().next())
        else {
            return 0;
        };
        let gap = oldest.wrapping_sub(next) as i16;
        if gap <= 0 {
            return 0;
        }
        self.lost += gap as u64;
        self.next_seq = Some(oldest);
        gap as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_sizes_match_opus_durations() {
        // 48 kHz: 20 ms = 960 samples (RFC 6716 frame sizes).
        assert_eq!(FrameDuration::Ms20.samples(48_000), 960);
        assert_eq!(FrameDuration::Ms2_5.samples(48_000), 120);
        assert_eq!(FrameDuration::Ms60.samples(48_000), 2_880);
        assert_eq!(FrameDuration::Ms20.samples(16_000), 320);
        assert_eq!(FrameDuration::Ms10.micros(), 10_000);
    }

    #[test]
    fn packetizer_frames_seq_timestamp_and_silence() {
        let mut p = VoicePacketizer::new(48_000, FrameDuration::Ms20, 0xABCD);
        // 1.5 frames of loud audio, then the rest.
        let loud = vec![10_000i16; 960 + 480];
        let packets = p.push_pcm(&loud);
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].seq, 0);
        assert_eq!(packets[0].timestamp, 0);
        assert_eq!(packets[0].ssrc, 0xABCD);
        assert!(!packets[0].is_silence);
        assert_eq!(packets[0].payload.len(), 960 * 2);
        assert_eq!(p.buffered_samples(), 480);

        let packets = p.push_pcm(&vec![0i16; 480]);
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].seq, 1);
        assert_eq!(packets[0].timestamp, 960);
        // Half loud / half silent is still above the RMS threshold.
        assert!(!packets[0].is_silence);

        // A full silent frame is flagged for DTX.
        let packets = p.push_pcm(&vec![0i16; 960]);
        assert!(packets[0].is_silence);
        assert_eq!(packets[0].timestamp, 1920);
    }

    #[test]
    fn flush_pads_partial_frame() {
        let mut p = VoicePacketizer::new(16_000, FrameDuration::Ms10, 1);
        assert!(p.flush().is_none());
        p.push_pcm(&[5_000; 40]); // frame is 160 samples
        let packet = p.flush().unwrap();
        assert_eq!(packet.payload.len(), 160 * 2);
        assert_eq!(p.buffered_samples(), 0);
        assert!(p.flush().is_none());
    }

    #[test]
    fn wire_round_trip_and_rejects_garbage() {
        let mut p = VoicePacketizer::new(48_000, FrameDuration::Ms20, 42);
        let packet = p.push_pcm(&vec![1234i16; 960]).pop().unwrap();
        let wire = packet.encode_wire();
        assert_eq!(VoicePacket::decode_wire(&wire), Some(packet));
        assert_eq!(VoicePacket::decode_wire(&wire[..8]), None);
        let mut bad = wire.clone();
        bad[10] = 99; // unknown frame code
        assert_eq!(VoicePacket::decode_wire(&bad), None);
    }

    fn packet(seq: u16) -> VoicePacket {
        VoicePacket {
            seq,
            timestamp: seq as u32 * 960,
            ssrc: 1,
            frame_duration: FrameDuration::Ms20,
            is_silence: false,
            payload: vec![0; 4],
        }
    }

    #[test]
    fn jitter_buffer_reorders_and_counts_loss() {
        let mut jb = JitterBuffer::new(8);
        jb.push(packet(10));
        jb.push(packet(12)); // 11 delayed
        jb.push(packet(13));
        assert_eq!(jb.pop_next().unwrap().seq, 10);
        assert!(jb.pop_next().is_none()); // waiting on 11
        jb.push(packet(11)); // arrives late but in time
        assert_eq!(jb.pop_next().unwrap().seq, 11);
        assert_eq!(jb.pop_next().unwrap().seq, 12);
        // Duplicate / already-played packet dropped.
        jb.push(packet(12));
        assert_eq!(jb.late_or_duplicate_packets(), 1);
        assert_eq!(jb.pop_next().unwrap().seq, 13);

        // Packet 14 never arrives; skip declares it lost.
        jb.push(packet(15));
        assert!(jb.pop_next().is_none());
        assert_eq!(jb.skip_missing(), 1);
        assert_eq!(jb.lost_packets(), 1);
        assert_eq!(jb.pop_next().unwrap().seq, 15);
    }

    #[test]
    fn jitter_buffer_sequence_wraps() {
        let mut jb = JitterBuffer::new(8);
        jb.push(packet(65_535));
        jb.push(packet(0));
        jb.push(packet(1));
        assert_eq!(jb.pop_next().unwrap().seq, 65_535);
        assert_eq!(jb.pop_next().unwrap().seq, 0);
        assert_eq!(jb.pop_next().unwrap().seq, 1);
    }
}
