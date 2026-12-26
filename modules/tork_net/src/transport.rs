//! Transports: where encoded packets actually go.
//!
//! A [`Transport`] is one end of a packet pipe to a single peer. Two real
//! implementations ship here: an in-memory [`LoopbackTransport`] pair (for
//! tests, single-player, and local play) and a [`UdpTransport`] over a real
//! non-blocking UDP socket. Packet loss / duplication / reordering for tests
//! lives in [`crate::sim::LossyTransport`], which wraps any transport.

use crate::error::Result;
use std::collections::VecDeque;
use std::net::{SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};

pub trait Transport {
    /// Send one encoded packet to the peer. Best-effort: delivery, order
    /// and uniqueness are the connection layer's problem, not the pipe's.
    fn send(&mut self, packet: &[u8]) -> Result<()>;

    /// Take the next received packet, if any. Never blocks.
    fn recv(&mut self) -> Option<Vec<u8>>;
}

/// In-memory pipe end. `LoopbackTransport::pair()` creates two ends wired
/// to each other; what one sends, the other receives (instantly, losslessly,
/// in order — wrap in `LossyTransport` to break those guarantees).
pub struct LoopbackTransport {
    inbox: Arc<Mutex<VecDeque<Vec<u8>>>>,
    peer_inbox: Arc<Mutex<VecDeque<Vec<u8>>>>,
}

impl LoopbackTransport {
    pub fn pair() -> (LoopbackTransport, LoopbackTransport) {
        let a_inbox = Arc::new(Mutex::new(VecDeque::new()));
        let b_inbox = Arc::new(Mutex::new(VecDeque::new()));
        (
            LoopbackTransport {
                inbox: Arc::clone(&a_inbox),
                peer_inbox: Arc::clone(&b_inbox),
            },
            LoopbackTransport {
                inbox: b_inbox,
                peer_inbox: a_inbox,
            },
        )
    }

    /// Number of packets waiting in this end's inbox (test/diagnostic aid).
    pub fn pending(&self) -> usize {
        self.inbox.lock().unwrap().len()
    }
}

impl Transport for LoopbackTransport {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        self.peer_inbox
            .lock()
            .unwrap()
            .push_back(packet.to_vec());
        Ok(())
    }

    fn recv(&mut self) -> Option<Vec<u8>> {
        self.inbox.lock().unwrap().pop_front()
    }
}

/// Real UDP transport to one fixed peer. The socket is `connect()`ed, so
/// the OS filters out datagrams from other senders, and set non-blocking.
pub struct UdpTransport {
    socket: UdpSocket,
    buf: Vec<u8>,
}

impl UdpTransport {
    /// Bind `local` (use port 0 for an ephemeral port) and talk to `peer`.
    pub fn bind(local: SocketAddr, peer: SocketAddr) -> Result<UdpTransport> {
        let socket = UdpSocket::bind(local)?;
        socket.connect(peer)?;
        socket.set_nonblocking(true)?;
        Ok(UdpTransport {
            socket,
            buf: vec![0u8; 65536],
        })
    }

    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.socket.local_addr()?)
    }
}

impl Transport for UdpTransport {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        // A failed UDP send (e.g. transient buffer pressure) is treated like
        // packet loss: the reliability layer will retransmit. Report success
        // so one bad datagram never tears the connection down.
        let _ = self.socket.send(packet);
        Ok(())
    }

    fn recv(&mut self) -> Option<Vec<u8>> {
        match self.socket.recv(&mut self.buf) {
            Ok(n) => Some(self.buf[..n].to_vec()),
            Err(_) => None, // WouldBlock (nothing waiting) or transient error
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_pair_delivers_in_order() {
        let (mut a, mut b) = LoopbackTransport::pair();
        a.send(b"one").unwrap();
        a.send(b"two").unwrap();
        assert_eq!(b.pending(), 2);
        assert_eq!(b.recv().unwrap(), b"one");
        assert_eq!(b.recv().unwrap(), b"two");
        assert!(b.recv().is_none());
        assert!(a.recv().is_none());
    }
}
