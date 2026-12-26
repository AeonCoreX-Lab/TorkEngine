//! The connection: one peer, two channels.
//!
//! - **Reliable channel**: messages are fragmented, sequenced, selectively
//!   acked and retransmitted until acked, and delivered **exactly once, in
//!   send order**. In-flight packets are bounded by a congestion window.
//! - **Unreliable channel**: messages are fragmented and sent once. Complete
//!   messages are delivered as they arrive (possibly out of order, possibly
//!   never); duplicates are suppressed. No acks, no retransmission.
//!
//! Time is caller-driven: [`Connection::poll`] takes a monotonic
//! millisecond clock. That keeps the engine in control of scheduling (poll
//! once per frame) and makes loss/latency tests fully deterministic.
//! Sending only queues; `poll` does all actual I/O, retransmission and
//! delivery, and returns the events that happened.

use crate::congestion::{CongestionWindow, RttEstimator};
use crate::error::{NetError, Result};
use crate::packet::{ack_covers, Packet, DATA_HEADER_LEN};
use crate::reassembly::{Outcome, Reassembler};
use crate::seq::{seq_after, seq_before, seq_distance};
use crate::transport::Transport;
use std::collections::{BTreeMap, HashSet, VecDeque};

#[derive(Debug, Clone)]
pub struct Config {
    /// Maximum encoded packet size. 1200 is a safe UDP payload size that
    /// avoids IP fragmentation on essentially all paths.
    pub mtu: usize,
    /// Largest single message (either channel). Bigger messages are an
    /// error on send and rejected on receive.
    pub max_message_bytes: usize,
    pub initial_cwnd: f64,
    pub max_cwnd: f64,
    pub initial_rto_ms: u64,
    pub min_rto_ms: u64,
    pub max_rto_ms: u64,
    /// Give up on a reliable message after this many retransmissions of one
    /// of its packets (`None` = retry forever). Giving up breaks the
    /// peer's ordered stream, so the default is to never give up.
    pub max_retries: Option<u32>,
    /// Incomplete unreliable messages are forgotten after this long.
    pub reassembly_timeout_ms: u64,
    /// Maximum incomplete messages tracked at once (both channels).
    pub max_partials: usize,
    /// Reliable messages further than this ahead of the next expected one
    /// are not acked (receiver-side backpressure bound).
    pub recv_window_messages: u32,
    /// First reliable sequence number. Randomising this per connection is
    /// good hygiene on real networks; tests set it near the wrap point.
    pub initial_seq: u32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mtu: 1200,
            max_message_bytes: 1024 * 1024,
            initial_cwnd: 4.0,
            max_cwnd: 1024.0,
            initial_rto_ms: 200,
            min_rto_ms: 50,
            max_rto_ms: 2000,
            max_retries: None,
            reassembly_timeout_ms: 5000,
            max_partials: 256,
            recv_window_messages: 1024,
            initial_seq: 0,
        }
    }
}

impl Config {
    fn validate(&self) -> Result<()> {
        if self.mtu <= DATA_HEADER_LEN + 64 {
            return Err(NetError::InvalidConfig("mtu too small"));
        }
        if self.max_message_bytes == 0 {
            return Err(NetError::InvalidConfig("max_message_bytes is zero"));
        }
        if self.min_rto_ms == 0 || self.max_rto_ms < self.min_rto_ms {
            return Err(NetError::InvalidConfig("bad rto bounds"));
        }
        if self.max_message_bytes / self.payload_capacity() > u16::MAX as usize {
            return Err(NetError::InvalidConfig(
                "max_message_bytes needs more than u16::MAX fragments",
            ));
        }
        if self.max_partials == 0 || self.recv_window_messages == 0 {
            return Err(NetError::InvalidConfig("receive windows must be > 0"));
        }
        Ok(())
    }

    fn payload_capacity(&self) -> usize {
        self.mtu - DATA_HEADER_LEN
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A complete message from the peer. Reliable messages arrive exactly
    /// once and in send order; unreliable ones at most once, any order.
    Message { reliable: bool, data: Vec<u8> },
    /// A reliable message exhausted `Config::max_retries`. Only possible
    /// when that option is set.
    SendFailed { msg_id: u32 },
    /// Reply to `send_ping`, with the measured round-trip time.
    Pong { nonce: u32, rtt_ms: u64 },
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Stats {
    pub packets_sent: u64,
    pub packets_received: u64,
    pub bytes_sent: u64,
    pub bytes_received: u64,
    pub retransmissions: u64,
    pub fast_retransmissions: u64,
    pub acks_sent: u64,
    pub acks_received: u64,
    pub duplicate_packets: u64,
    pub malformed_packets: u64,
    pub messages_delivered: u64,
}

struct SentPacket {
    encoded: Vec<u8>,
    msg_id: u32,
    first_sent_ms: u64,
    last_sent_ms: u64,
    retries: u32,
    last_fast_retransmit_ms: Option<u64>,
}

struct QueuedPacket {
    seq: u32,
    msg_id: u32,
    encoded: Vec<u8>,
}

pub struct Connection {
    transport: Box<dyn Transport>,
    cfg: Config,
    // Sender state
    next_reliable_seq: u32,
    next_unreliable_seq: u32,
    next_reliable_msg: u32,
    next_unreliable_msg: u32,
    send_queue: VecDeque<QueuedPacket>,
    unacked: BTreeMap<u32, SentPacket>,
    congestion: CongestionWindow,
    rtt: RttEstimator,
    last_ack_seq: Option<u32>,
    dup_ack_count: u32,
    fast_retransmit_for: Option<u32>,
    last_congestion_response_ms: Option<u64>,
    recv_since_ack: usize,
    pending_unreliable: Vec<Vec<u8>>,
    /// (nonce, sent_at) — sent_at is None until the ping is transmitted.
    pending_pings: Vec<(u32, Option<u64>)>,
    next_ping_nonce: u32,
    // Receiver state
    seen_reliable: HashSet<u32>,
    highest_reliable_seq: Option<u32>,
    /// Ack bases to send at end of poll; None = ack at highest seq seen.
    ack_bases_pending: Vec<Option<u32>>,
    reassembler: Reassembler,
    next_deliver_msg: u32,
    completed_reliable: BTreeMap<u32, Vec<u8>>,
    delivered_unreliable: HashSet<u32>,
    delivered_unreliable_order: VecDeque<u32>,
    stats: Stats,
}

impl Connection {
    pub fn new(transport: Box<dyn Transport>, cfg: Config) -> Result<Connection> {
        cfg.validate()?;
        let congestion = CongestionWindow::new(cfg.initial_cwnd, cfg.max_cwnd);
        let rtt = RttEstimator::new(cfg.initial_rto_ms, cfg.min_rto_ms, cfg.max_rto_ms);
        let reassembler = Reassembler::new(
            cfg.max_partials,
            cfg.max_message_bytes,
            cfg.reassembly_timeout_ms,
        );
        Ok(Connection {
            transport,
            next_reliable_seq: cfg.initial_seq,
            next_unreliable_seq: 0,
            next_reliable_msg: 0,
            next_unreliable_msg: 0,
            send_queue: VecDeque::new(),
            unacked: BTreeMap::new(),
            congestion,
            rtt,
            last_ack_seq: None,
            dup_ack_count: 0,
            fast_retransmit_for: None,
            last_congestion_response_ms: None,
            recv_since_ack: 0,
            pending_unreliable: Vec::new(),
            pending_pings: Vec::new(),
            next_ping_nonce: 1,
            seen_reliable: HashSet::new(),
            highest_reliable_seq: None,
            ack_bases_pending: Vec::new(),
            reassembler,
            next_deliver_msg: 0,
            completed_reliable: BTreeMap::new(),
            delivered_unreliable: HashSet::new(),
            delivered_unreliable_order: VecDeque::new(),
            stats: Stats::default(),
            cfg,
        })
    }

    /// Queue a reliable message. Returns its message id. Actual
    /// transmission happens in `poll`, bounded by the congestion window.
    pub fn send_reliable(&mut self, data: &[u8]) -> Result<u32> {
        self.check_size(data)?;
        let msg_id = self.next_reliable_msg;
        self.next_reliable_msg = self.next_reliable_msg.wrapping_add(1);
        for (i, chunk) in self.fragments(data).into_iter().enumerate() {
            let seq = self.next_reliable_seq;
            self.next_reliable_seq = self.next_reliable_seq.wrapping_add(1);
            let encoded = Packet::Data {
                reliable: true,
                seq,
                msg_id,
                frag_index: i as u16,
                frag_count: chunk.1,
                payload: chunk.0,
            }
            .encode();
            self.send_queue.push_back(QueuedPacket {
                seq,
                msg_id,
                encoded,
            });
        }
        Ok(msg_id)
    }

    /// Queue an unreliable message. Sent once at the next `poll`; may be
    /// lost, duplicated-suppressed, or delivered out of order.
    pub fn send_unreliable(&mut self, data: &[u8]) -> Result<u32> {
        self.check_size(data)?;
        let msg_id = self.next_unreliable_msg;
        self.next_unreliable_msg = self.next_unreliable_msg.wrapping_add(1);
        for (i, chunk) in self.fragments(data).into_iter().enumerate() {
            let seq = self.next_unreliable_seq;
            self.next_unreliable_seq = self.next_unreliable_seq.wrapping_add(1);
            let encoded = Packet::Data {
                reliable: false,
                seq,
                msg_id,
                frag_index: i as u16,
                frag_count: chunk.1,
                payload: chunk.0,
            }
            .encode();
            self.pending_unreliable.push(encoded);
        }
        Ok(msg_id)
    }

    /// Queue a ping; it is transmitted at the next poll and the reply
    /// arrives as `Event::Pong` with the round-trip time from transmission.
    pub fn send_ping(&mut self) -> u32 {
        let nonce = self.next_ping_nonce;
        self.next_ping_nonce = self.next_ping_nonce.wrapping_add(1);
        self.pending_pings.push((nonce, None));
        nonce
    }

    /// Drive the connection: receive, ack, retransmit what timed out, send
    /// what the window allows. Call regularly (e.g. every frame) with a
    /// monotonic millisecond clock.
    pub fn poll(&mut self, now_ms: u64) -> Vec<Event> {
        let mut events = Vec::new();
        self.receive_all(now_ms, &mut events);
        self.retransmit_timed_out(now_ms, &mut events);
        self.flush_sends(now_ms);
        self.send_pending_acks();
        self.reassembler.expire(now_ms);
        self.prune_seen();
        events
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Reliable packets sent but not yet acked.
    pub fn in_flight(&self) -> usize {
        self.unacked.len()
    }

    /// Reliable packets queued behind the congestion window.
    pub fn queued(&self) -> usize {
        self.send_queue.len()
    }

    pub fn congestion_window(&self) -> usize {
        self.congestion.window()
    }

    pub fn srtt_ms(&self) -> Option<f64> {
        self.rtt.srtt_ms()
    }

    pub fn rto_ms(&self) -> u64 {
        self.rtt.rto_ms()
    }

    // ---- internals ----

    fn check_size(&self, data: &[u8]) -> Result<()> {
        if data.len() > self.cfg.max_message_bytes {
            return Err(NetError::MessageTooLarge {
                len: data.len(),
                max: self.cfg.max_message_bytes,
            });
        }
        Ok(())
    }

    /// Split into (payload, frag_count) chunks of at most payload capacity.
    fn fragments(&self, data: &[u8]) -> Vec<(Vec<u8>, u16)> {
        let cap = self.cfg.payload_capacity();
        if data.is_empty() {
            return vec![(Vec::new(), 1)];
        }
        let count = data.len().div_ceil(cap);
        debug_assert!(count <= u16::MAX as usize);
        data.chunks(cap)
            .map(|c| (c.to_vec(), count as u16))
            .collect()
    }

    fn transmit(&mut self, encoded: &[u8]) {
        if self.transport.send(encoded).is_ok() {
            self.stats.packets_sent += 1;
            self.stats.bytes_sent += encoded.len() as u64;
        }
    }

    fn flush_sends(&mut self, now_ms: u64) {
        // Unreliable first: it is latency-sensitive and not window-bound.
        let unreliable = std::mem::take(&mut self.pending_unreliable);
        for encoded in &unreliable {
            self.transmit(encoded);
        }
        self.flush_pings(now_ms);
        // Reliable, up to the congestion window.
        while self.unacked.len() < self.congestion.window() {
            let Some(q) = self.send_queue.pop_front() else {
                break;
            };
            self.transmit(&q.encoded);
            self.unacked.insert(
                q.seq,
                SentPacket {
                    encoded: q.encoded,
                    msg_id: q.msg_id,
                    first_sent_ms: now_ms,
                    last_sent_ms: now_ms,
                    retries: 0,
                    last_fast_retransmit_ms: None,
                },
            );
        }
    }

    fn flush_pings(&mut self, now_ms: u64) {
        let mut to_send = Vec::new();
        for entry in self.pending_pings.iter_mut() {
            if entry.1.is_none() {
                entry.1 = Some(now_ms);
                to_send.push(entry.0);
            }
        }
        for nonce in to_send {
            let encoded = Packet::Ping { nonce }.encode();
            self.transmit(&encoded);
        }
        // Drop pings nobody answered within 10 s so the list stays bounded.
        self.pending_pings.retain(|(_, sent_at)| match sent_at {
            None => true,
            Some(t) => now_ms.saturating_sub(*t) < 10_000,
        });
    }

    fn receive_all(&mut self, now_ms: u64, events: &mut Vec<Event>) {
        while let Some(bytes) = self.transport.recv() {
            self.stats.packets_received += 1;
            self.stats.bytes_received += bytes.len() as u64;
            match Packet::decode(&bytes) {
                Ok(Packet::Data {
                    reliable,
                    seq,
                    msg_id,
                    frag_index,
                    frag_count,
                    payload,
                }) => self.on_data(
                    reliable, seq, msg_id, frag_index, frag_count, payload, now_ms, events,
                ),
                Ok(Packet::Ack { ack_seq, bitfield }) => {
                    self.stats.acks_received += 1;
                    self.on_ack(ack_seq, bitfield, now_ms);
                }
                Ok(Packet::Ping { nonce }) => {
                    let encoded = Packet::Pong { nonce }.encode();
                    self.transmit(&encoded);
                }
                Ok(Packet::Pong { nonce }) => {
                    if let Some(pos) = self.pending_pings.iter().position(|(n, _)| *n == nonce) {
                        let (_, sent_at) = self.pending_pings.remove(pos);
                        if let Some(sent_at) = sent_at {
                            events.push(Event::Pong {
                                nonce,
                                rtt_ms: now_ms.saturating_sub(sent_at),
                            });
                        }
                    }
                }
                Err(_) => {
                    // Garbage on the wire is counted and dropped, never fatal.
                    self.stats.malformed_packets += 1;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn on_data(
        &mut self,
        reliable: bool,
        seq: u32,
        msg_id: u32,
        frag_index: u16,
        frag_count: u16,
        payload: Vec<u8>,
        now_ms: u64,
        events: &mut Vec<Event>,
    ) {
        if !reliable {
            if self.delivered_unreliable.contains(&msg_id) {
                self.stats.duplicate_packets += 1;
                return;
            }
            match self
                .reassembler
                .add(false, msg_id, frag_index, frag_count, payload, now_ms)
            {
                Outcome::Complete(data) => {
                    self.remember_delivered_unreliable(msg_id);
                    self.stats.messages_delivered += 1;
                    events.push(Event::Message {
                        reliable: false,
                        data,
                    });
                }
                Outcome::Duplicate => self.stats.duplicate_packets += 1,
                Outcome::Stored | Outcome::Rejected => {}
            }
            return;
        }

        // Reliable channel.
        if self.seen_reliable.contains(&seq) {
            // Already have it; re-ack immediately (the previous ack was
            // probably lost, and the sender may be waiting on it).
            self.stats.duplicate_packets += 1;
            self.queue_ack_for(seq);
            self.send_pending_acks();
            return;
        }
        // A gap (packets before this one are missing) is exactly the signal
        // the sender's fast retransmit needs: ack immediately rather than
        // at the end of the poll. Otherwise ack at least every 16 packets
        // so the 32-bit ack window never slides past unacked data.
        let gap = match self.highest_reliable_seq {
            Some(h) => seq_after(seq, h.wrapping_add(1)),
            None => false,
        };
        if seq_before(msg_id, self.next_deliver_msg) {
            // Message already delivered; ack so the sender stops retrying.
            self.stats.duplicate_packets += 1;
            self.mark_seen(seq);
            self.queue_ack_for(seq);
            return;
        }
        if seq_distance(msg_id, self.next_deliver_msg) >= self.cfg.recv_window_messages as i32 {
            // Too far ahead of the ordered stream: withhold the ack so the
            // sender's window/retransmission provides backpressure.
            return;
        }
        match self
            .reassembler
            .add(true, msg_id, frag_index, frag_count, payload, now_ms)
        {
            Outcome::Complete(data) => {
                self.mark_seen(seq);
                self.queue_ack_for(seq);
                self.completed_reliable.insert(msg_id, data);
                self.deliver_ordered(events);
            }
            Outcome::Stored | Outcome::Duplicate => {
                self.mark_seen(seq);
                self.queue_ack_for(seq);
            }
            Outcome::Rejected => {
                // Not acked on purpose: sender retransmits when we have room.
            }
        }
        self.recv_since_ack += 1;
        if gap || self.recv_since_ack >= 16 {
            self.recv_since_ack = 0;
            self.send_pending_acks();
        }
    }

    fn deliver_ordered(&mut self, events: &mut Vec<Event>) {
        while let Some(data) = self.completed_reliable.remove(&self.next_deliver_msg) {
            self.next_deliver_msg = self.next_deliver_msg.wrapping_add(1);
            self.stats.messages_delivered += 1;
            events.push(Event::Message {
                reliable: true,
                data,
            });
        }
    }

    fn remember_delivered_unreliable(&mut self, msg_id: u32) {
        self.delivered_unreliable.insert(msg_id);
        self.delivered_unreliable_order.push_back(msg_id);
        while self.delivered_unreliable_order.len() > 1024 {
            if let Some(old) = self.delivered_unreliable_order.pop_front() {
                self.delivered_unreliable.remove(&old);
            }
        }
    }

    fn mark_seen(&mut self, seq: u32) {
        self.seen_reliable.insert(seq);
        match self.highest_reliable_seq {
            Some(h) if !seq_after(seq, h) => {}
            _ => self.highest_reliable_seq = Some(seq),
        }
    }

    fn queue_ack_for(&mut self, seq: u32) {
        // Normal case: one ack based at the highest seq covers everything
        // in its 32-bit window. A seq older than that window needs its own
        // ack base, or its retransmissions would never be confirmed.
        if let Some(highest) = self.highest_reliable_seq {
            if seq_distance(highest, seq) > 32 {
                if !self.ack_bases_pending.contains(&Some(seq)) {
                    self.ack_bases_pending.push(Some(seq));
                }
                return;
            }
        }
        if !self.ack_bases_pending.contains(&None) {
            self.ack_bases_pending.push(None);
        }
    }

    fn send_pending_acks(&mut self) {
        if self.ack_bases_pending.is_empty() {
            return;
        }
        let bases = std::mem::take(&mut self.ack_bases_pending);
        for base in bases {
            let ack_seq = match base {
                Some(seq) => seq,
                None => match self.highest_reliable_seq {
                    Some(h) => h,
                    None => continue,
                },
            };
            let mut bitfield = 0u32;
            for i in 0..32u32 {
                let seq = ack_seq.wrapping_sub(1 + i);
                if self.seen_reliable.contains(&seq) {
                    bitfield |= 1 << i;
                }
            }
            let encoded = Packet::Ack { ack_seq, bitfield }.encode();
            self.transmit(&encoded);
            self.stats.acks_sent += 1;
        }
    }

    fn on_ack(&mut self, ack_seq: u32, bitfield: u32, now_ms: u64) {
        // Only 33 sequence numbers can be covered by one ack; check those
        // directly instead of scanning every unacked packet.
        let mut newly_acked: Vec<u32> = Vec::new();
        for behind in 0..=32u32 {
            let seq = ack_seq.wrapping_sub(behind);
            if ack_covers(ack_seq, bitfield, seq) && self.unacked.contains_key(&seq) {
                newly_acked.push(seq);
            }
        }
        if newly_acked.is_empty() {
            // Duplicate ack: three in a row for the same ack_seq with data
            // still outstanding below it means a packet was almost surely
            // lost — retransmit it now instead of waiting for the RTO.
            if self.last_ack_seq == Some(ack_seq) {
                self.dup_ack_count += 1;
                if self.dup_ack_count >= 3 && self.fast_retransmit_for != Some(ack_seq) {
                    self.fast_retransmit_for = Some(ack_seq);
                    self.dup_ack_count = 0;
                    self.fast_retransmit(ack_seq, now_ms);
                }
            } else {
                self.last_ack_seq = Some(ack_seq);
                self.dup_ack_count = 0;
            }
            return;
        }
        self.last_ack_seq = Some(ack_seq);
        self.dup_ack_count = 0;

        // RTT sample from the newest acked packet that was never
        // retransmitted (Karn's algorithm).
        let mut sample: Option<u64> = None;
        for seq in &newly_acked {
            if let Some(sent) = self.unacked.get(seq) {
                if sent.retries == 0 {
                    sample = Some(now_ms.saturating_sub(sent.first_sent_ms));
                }
            }
        }
        if let Some(rtt) = sample {
            self.rtt.sample(rtt as f64);
        }
        for seq in &newly_acked {
            self.unacked.remove(seq);
        }
        self.congestion.on_ack(newly_acked.len());
        self.rtt.on_progress();
        self.retransmit_holes(ack_seq, now_ms);
    }

    /// Selective-ack loss inference: if the peer has received at least
    /// three packets sent after a still-unacked packet, that packet was
    /// almost surely lost — retransmit it now instead of waiting for the
    /// RTO. Each packet is fast-retransmitted at most once per RTO.
    fn retransmit_holes(&mut self, ack_seq: u32, now_ms: u64) {
        let rto = self.rtt.rto_ms();
        // Search the plausible hole range behind ack_seq (oldest first);
        // anything older is left to the retransmission timer.
        for behind in (4..=64u32).rev() {
            let seq = ack_seq.wrapping_sub(behind);
            if let Some(sent) = self.unacked.get(&seq) {
                let eligible = match sent.last_fast_retransmit_ms {
                    None => true,
                    Some(last) => now_ms.saturating_sub(last) >= rto,
                };
                if eligible {
                    self.fast_retransmit_seq(seq, now_ms);
                    return;
                }
            }
        }
    }

    /// Apply a congestion response at most once per RTO interval: many
    /// packets lost from one window are one congestion event, not many.
    fn congestion_response(&mut self, now_ms: u64, timeout: bool) {
        let due = match self.last_congestion_response_ms {
            None => true,
            Some(last) => now_ms.saturating_sub(last) >= self.rtt.rto_ms(),
        };
        if due {
            self.last_congestion_response_ms = Some(now_ms);
            if timeout {
                self.congestion.on_timeout();
            } else {
                self.congestion_response(now_ms, false);
            }
        }
    }

    fn fast_retransmit(&mut self, ack_seq: u32, now_ms: u64) {
        // Earliest unacked seq below ack_seq that this ack does not cover.
        let candidate = self
            .unacked
            .keys()
            .copied()
            .filter(|&seq| seq_before(seq, ack_seq))
            .min_by_key(|&seq| seq_distance(seq, ack_seq));
        if let Some(seq) = candidate {
            self.fast_retransmit_seq(seq, now_ms);
        }
    }

    fn fast_retransmit_seq(&mut self, seq: u32, now_ms: u64) {
        {
            let encoded = match self.unacked.get_mut(&seq) {
                Some(sent) => {
                    sent.last_sent_ms = now_ms;
                    sent.retries += 1;
                    sent.last_fast_retransmit_ms = Some(now_ms);
                    sent.encoded.clone()
                }
                None => return,
            };
            {
                self.transmit(&encoded);
                self.stats.retransmissions += 1;
                self.stats.fast_retransmissions += 1;
                self.congestion_response(now_ms, false);
            }
        }
    }

    fn retransmit_timed_out(&mut self, now_ms: u64, events: &mut Vec<Event>) {
        let rto = self.rtt.rto_ms();
        let timed_out: Vec<u32> = self
            .unacked
            .iter()
            .filter(|(_, s)| now_ms.saturating_sub(s.last_sent_ms) >= rto)
            .map(|(&seq, _)| seq)
            .collect();
        if timed_out.is_empty() {
            return;
        }
        // One congestion response per timeout batch, not per packet.
        self.congestion_response(now_ms, true);
        self.rtt.on_timeout();
        for seq in timed_out {
            let Some(sent) = self.unacked.get_mut(&seq) else {
                continue;
            };
            if let Some(max) = self.cfg.max_retries {
                if sent.retries >= max {
                    let msg_id = sent.msg_id;
                    self.unacked.remove(&seq);
                    // Drop the rest of that message too: it can never be
                    // delivered whole, and the peer's stream is broken
                    // either way (documented cost of setting max_retries).
                    self.unacked.retain(|_, s| s.msg_id != msg_id);
                    self.send_queue.retain(|q| q.msg_id != msg_id);
                    events.push(Event::SendFailed { msg_id });
                    continue;
                }
            }
            let encoded = sent.encoded.clone();
            sent.last_sent_ms = now_ms;
            sent.retries += 1;
            self.transmit(&encoded);
            self.stats.retransmissions += 1;
        }
    }

    fn prune_seen(&mut self) {
        if self.seen_reliable.len() <= 8192 {
            return;
        }
        if let Some(highest) = self.highest_reliable_seq {
            self.seen_reliable
                .retain(|&seq| seq_distance(highest, seq) <= 4096);
        }
    }
}
