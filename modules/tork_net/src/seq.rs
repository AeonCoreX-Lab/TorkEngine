//! Wrapping u32 sequence-number arithmetic (serial numbers, RFC 1982 style).
//!
//! Sequence numbers wrap after 2^32 packets, so plain `<` is wrong near the
//! wrap point. `seq_after(a, b)` is true when `a` is ahead of `b` within a
//! half-range window, which is unambiguous as long as fewer than 2^31
//! packets are ever in flight / remembered at once (our windows are far
//! smaller than that).

/// True if `a` is strictly after `b` in wrapping sequence space.
pub fn seq_after(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) > 0
}

/// True if `a` is strictly before `b` in wrapping sequence space.
pub fn seq_before(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) < 0
}

/// Signed distance from `b` to `a`: positive when `a` is after `b`.
pub fn seq_distance(a: u32, b: u32) -> i32 {
    a.wrapping_sub(b) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_ordering() {
        assert!(seq_after(5, 3));
        assert!(seq_before(3, 5));
        assert!(!seq_after(5, 5));
        assert_eq!(seq_distance(10, 4), 6);
        assert_eq!(seq_distance(4, 10), -6);
    }

    #[test]
    fn wrap_ordering() {
        // 2 is after u32::MAX-1 (distance 4 across the wrap).
        assert!(seq_after(2, u32::MAX - 1));
        assert!(seq_before(u32::MAX - 1, 2));
        assert_eq!(seq_distance(2, u32::MAX - 1), 4);
        assert_eq!(seq_distance(u32::MAX - 1, 2), -4);
    }
}
