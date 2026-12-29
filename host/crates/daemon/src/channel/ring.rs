//! The bounded capture ring of one channel.
//!
//! A ring stores the newest bytes a channel captured, up to its configured
//! capacity, and drops the oldest bytes when full. Bytes are kept in 64 KiB
//! chunks, so an idle channel allocates nothing, a small channel allocates one
//! short chunk, and a full ring allocates at most its capacity plus the unused
//! room of one chunk.
//!
//! Retained bytes carry absolute positions: [`Ring::start`] is the position of
//! the oldest retained byte and [`Ring::end`] the position after the newest one.
//! A position therefore stays meaningful while the ring wraps, which lets a
//! reader select a tail or follow a cursor without renumbering anything.
//!
//! Reads take `&self`: they copy out of the retained bytes and never consume
//! them, so repeated reads of the same tail return the same bytes. Bytes are
//! always returned in capture order.

use std::collections::VecDeque;

use hand_contracts::ChannelTail;

/// The documented chunk size: 64 KiB.
pub const CHUNK_SIZE: usize = 64 * 1024;

/// One channel's retained capture history.
///
/// # Examples
///
/// ```
/// use hand_contracts::ChannelTail;
/// use hand_daemon::Ring;
///
/// let mut ring = Ring::new(4);
/// ring.push(b"abcdef");
/// assert_eq!(ring.tail(ChannelTail::All), b"cdef");
/// assert_eq!(ring.start(), 2);
/// assert_eq!(ring.end(), 6);
/// ```
#[derive(Debug)]
pub struct Ring {
    capacity: usize,
    chunk_size: usize,
    chunks: VecDeque<Vec<u8>>,
    start: u64,
    end: u64,
}

impl Ring {
    /// A ring that retains at most `capacity` bytes; zero retains nothing.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            chunk_size: capacity.min(CHUNK_SIZE),
            chunks: VecDeque::new(),
            start: 0,
            end: 0,
        }
    }

    /// The configured retention limit in bytes.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// The largest chunk this ring allocates: the capacity when it is below
    /// 64 KiB, [`CHUNK_SIZE`] otherwise, and zero for a zero-capacity ring.
    #[must_use]
    pub fn chunk_size(&self) -> usize {
        self.chunk_size
    }

    /// The absolute position of the oldest retained byte.
    #[must_use]
    pub fn start(&self) -> u64 {
        self.start
    }

    /// The absolute position just after the newest captured byte.
    #[must_use]
    pub fn end(&self) -> u64 {
        self.end
    }

    /// The number of retained bytes, never more than [`Ring::capacity`].
    #[must_use]
    pub fn len(&self) -> usize {
        let retained = self.end - self.start;
        usize::try_from(retained).expect("retained bytes fit in usize")
    }

    /// Whether no byte is retained.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }

    /// How many chunks are allocated; an idle ring has none.
    #[must_use]
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Append received bytes, dropping the oldest bytes beyond the capacity.
    ///
    /// Bytes that cannot survive the append are skipped before they are copied,
    /// so a large read into a small ring never allocates the read itself.
    pub fn push(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let length = u64::try_from(bytes.len()).expect("a byte slice fits in u64");
        let end_after = self.end + length;
        if self.capacity == 0 {
            self.start = end_after;
            self.end = end_after;
            return;
        }
        // Everything before `keep_from` is older than the retained window.
        let keep_from = end_after
            .saturating_sub(self.capacity as u64)
            .max(self.start);
        // Only bytes the ring already retained can be dropped; the rest of the
        // eviction falls inside the incoming slice and is skipped before copying.
        let drop = usize::try_from(keep_from.min(self.end) - self.start)
            .expect("retained bytes fit in usize");
        self.drop_front(drop);
        let skip = usize::try_from(keep_from.saturating_sub(self.end))
            .expect("skipped bytes fit in usize");
        for piece in bytes[skip..].chunks(self.chunk_size) {
            self.append_piece(piece);
        }
        self.start = keep_from;
        self.end = end_after;
        debug_assert_eq!(
            self.len(),
            self.chunks.iter().map(Vec::len).sum::<usize>(),
            "positions and retained chunks must agree"
        );
    }

    /// Change the retention limit, dropping the oldest bytes first.
    ///
    /// Absolute positions keep their meaning: dropping bytes advances
    /// [`Ring::start`] and leaves [`Ring::end`] unchanged, so a cursor taken
    /// before the resize still refers to the same bytes. Growing the limit
    /// retains the current history and only affects later appends.
    pub fn resize(&mut self, capacity: usize) {
        let retained = self.len();
        if retained > capacity {
            self.drop_front(retained - capacity);
            self.start = self.end - capacity as u64;
        }
        self.capacity = capacity;
        self.chunk_size = capacity.min(CHUNK_SIZE);
    }

    /// The retained bytes in the absolute range `from..to`.
    ///
    /// The range is clamped to retained history, so a stale cursor yields the
    /// bytes that survive and an oversized or reversed range yields fewer bytes
    /// or none; it is never an error.
    #[must_use]
    pub fn bytes(&self, from: u64, to: u64) -> Vec<u8> {
        let from = from.clamp(self.start, self.end);
        let to = to.clamp(from, self.end);
        let mut remaining = usize::try_from(to - from).expect("retained bytes fit in usize");
        let mut skip = usize::try_from(from - self.start).expect("retained bytes fit in usize");
        let mut out = Vec::with_capacity(remaining);
        for chunk in &self.chunks {
            if remaining == 0 {
                break;
            }
            if skip >= chunk.len() {
                skip -= chunk.len();
                continue;
            }
            let begin = skip;
            skip = 0;
            let take = (chunk.len() - begin).min(remaining);
            out.extend_from_slice(&chunk[begin..begin + take]);
            remaining -= take;
        }
        debug_assert_eq!(remaining, 0, "retained chunks cover the clamped range");
        out
    }

    /// The selected tail, clamped to retained history.
    ///
    /// [`ChannelTail::All`] returns everything retained and [`ChannelTail::Bytes`]
    /// at most that many newest bytes, so an oversized tail is not an error.
    #[must_use]
    pub fn tail(&self, tail: ChannelTail) -> Vec<u8> {
        match tail {
            ChannelTail::All => self.bytes(self.start, self.end),
            ChannelTail::Bytes(count) => {
                let from = self.end - count.min(self.end - self.start);
                self.bytes(from, self.end)
            }
        }
    }

    /// Drop `amount` retained bytes from the oldest end.
    fn drop_front(&mut self, mut amount: usize) {
        while amount > 0 {
            let Some(front) = self.chunks.front_mut() else {
                break;
            };
            if amount >= front.len() {
                amount -= front.len();
                self.chunks.pop_front();
            } else {
                front.drain(..amount);
                amount = 0;
            }
        }
        debug_assert_eq!(amount, 0, "the retained chunks cover the dropped range");
    }

    /// Append one piece of at most one chunk, reusing spare room in the last one.
    fn append_piece(&mut self, piece: &[u8]) {
        let mut rest = piece;
        while !rest.is_empty() {
            let room = self
                .chunks
                .back()
                .map_or(0, |last| self.chunk_size - last.len());
            if room == 0 {
                let take = rest.len().min(self.chunk_size);
                let mut chunk = Vec::with_capacity(self.chunk_size);
                chunk.extend_from_slice(&rest[..take]);
                self.chunks.push_back(chunk);
                rest = &rest[take..];
            } else {
                let take = rest.len().min(room);
                if let Some(last) = self.chunks.back_mut() {
                    last.extend_from_slice(&rest[..take]);
                }
                rest = &rest[take..];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use hand_contracts::ChannelTail;

    use super::{Ring, CHUNK_SIZE};
    use crate::test_support::case;

    fn bytes(from: u8, to: u8) -> Vec<u8> {
        (from..to).collect()
    }

    /// An empty ring and a ring held exactly at its capacity: nothing retained
    /// yet, nothing allocatable yet, then every byte and its absolute range.
    #[test]
    fn ring_starts_empty_and_holds_exactly_its_capacity() {
        case("a fresh ring", || {
            let ring = Ring::new(4 * 1024 * 1024);
            assert_eq!(ring.capacity(), 4 * 1024 * 1024);
            assert_eq!(ring.chunk_size(), CHUNK_SIZE);
            assert_eq!(ring.chunk_count(), 0);
            assert_eq!((ring.start(), ring.end()), (0, 0));
            assert_eq!(ring.len(), 0);
            assert!(ring.is_empty());
            assert_eq!(ring.tail(ChannelTail::All), Vec::<u8>::new());
            assert_eq!(ring.tail(ChannelTail::Bytes(0)), Vec::<u8>::new());
            assert_eq!(ring.tail(ChannelTail::Bytes(4096)), Vec::<u8>::new());
            assert_eq!(ring.bytes(0, 0), Vec::<u8>::new());
            assert_eq!(ring.bytes(0, 4096), Vec::<u8>::new());
        });

        case("exactly at capacity", || {
            let mut ring = Ring::new(10);
            assert_eq!(
                ring.chunk_size(),
                10,
                "capacity below one chunk bounds the chunk"
            );
            ring.push(&bytes(0, 10));
            assert_eq!(ring.len(), 10);
            assert_eq!((ring.start(), ring.end()), (0, 10));
            assert_eq!(ring.chunk_count(), 1);
            assert_eq!(ring.tail(ChannelTail::All), bytes(0, 10));
            assert_eq!(ring.tail(ChannelTail::Bytes(10)), bytes(0, 10));

            ring.push(&[10]);
            assert_eq!(ring.len(), 10, "the ring stays at capacity");
            assert_eq!((ring.start(), ring.end()), (1, 11));
            assert_eq!(ring.tail(ChannelTail::All), bytes(1, 11));
            assert_eq!(ring.bytes(0, 11), bytes(1, 11), "reads clamp to history");
        });
    }

    /// Wrapping drops the oldest bytes one at a time, and every tail form is a
    /// plain selection over the retained history whose positions stay absolute.
    #[test]
    fn ring_wraps_in_capture_order_and_clamps_tail_forms() {
        case("wrapping one byte at a time", || {
            let mut ring = Ring::new(8);
            ring.push(b"abcd");
            ring.push(b"efgh");
            assert_eq!((ring.start(), ring.end()), (0, 8));
            assert_eq!(ring.tail(ChannelTail::All), b"abcdefgh");

            ring.push(b"ij");
            assert_eq!((ring.start(), ring.end()), (2, 10));
            assert_eq!(ring.len(), 8);
            assert_eq!(ring.chunk_count(), 1);
            assert_eq!(ring.tail(ChannelTail::All), b"cdefghij");
            assert_eq!(ring.tail(ChannelTail::Bytes(4)), b"ghij");
            assert_eq!(ring.bytes(2, 6), b"cdef");
            assert_eq!(ring.bytes(0, 20), b"cdefghij");
            assert_eq!(ring.bytes(20, 0), Vec::<u8>::new());
        });

        case("every tail form clamps", || {
            let mut ring = Ring::new(8);
            ring.push(b"abcdefghij");
            assert_eq!(ring.tail(ChannelTail::Bytes(0)), Vec::<u8>::new());
            assert_eq!(ring.tail(ChannelTail::Bytes(1)), b"j");
            assert_eq!(ring.tail(ChannelTail::Bytes(4)), b"ghij");
            assert_eq!(ring.tail(ChannelTail::Bytes(8)), b"cdefghij");
            assert_eq!(ring.tail(ChannelTail::Bytes(9)), b"cdefghij");
            assert_eq!(
                ring.tail(ChannelTail::Bytes(u64::MAX)),
                b"cdefghij",
                "an oversized tail is not an error"
            );
            assert_eq!(ring.tail(ChannelTail::All), b"cdefghij");
        });

        case("an oversized push keeps its newest bytes", || {
            let mut ring = Ring::new(8);
            ring.push(b"abcdefghijkl");
            assert_eq!((ring.start(), ring.end()), (4, 12));
            assert_eq!(ring.len(), 8);
            assert_eq!(ring.tail(ChannelTail::All), b"efghijkl");
            assert_eq!(ring.chunk_count(), 1);
        });

        case("positions are absolute across wraps", || {
            let mut ring = Ring::new(4);
            ring.push(b"abc");
            assert_eq!((ring.start(), ring.end()), (0, 3));
            ring.push(b"def");
            assert_eq!((ring.start(), ring.end()), (2, 6));
            assert_eq!(ring.bytes(2, 6), b"cdef");
            assert_eq!(ring.bytes(3, 5), b"de");
            ring.push(&[0_u8; 20]);
            assert_eq!((ring.start(), ring.end()), (22, 26));
            assert_eq!(ring.tail(ChannelTail::All), vec![0_u8; 4]);
        });
    }

    /// Chunk boundaries are internal, and both the retained bytes and the chunk
    /// allocations stay bounded for tiny, zero and sustained capacities.
    #[test]
    fn ring_spans_chunks_and_bounds_its_memory() {
        case("capture order across chunk boundaries", || {
            let mut ring = Ring::new(2 * CHUNK_SIZE);
            let first = vec![b'a'; 100 * 1024];
            let second = vec![b'b'; 60 * 1024];
            ring.push(&first);
            ring.push(&second);

            let mut expected = vec![b'a'; 100 * 1024 - 32 * 1024];
            expected.extend_from_slice(&second);
            assert_eq!(ring.len(), 2 * CHUNK_SIZE);
            assert_eq!((ring.start(), ring.end()), (32 * 1024, 160 * 1024));
            assert_eq!(ring.tail(ChannelTail::All), expected);
            assert_eq!(
                ring.tail(ChannelTail::Bytes(70 * 1024)),
                expected[expected.len() - 70 * 1024..]
            );
            assert_eq!(
                ring.chunk_count(),
                3,
                "a partially consumed chunk plus one full and one partial chunk"
            );
        });

        case("sustained writes stay bounded", || {
            let capacity = 4 * 1024 * 1024;
            let mut ring = Ring::new(capacity);
            let burst = vec![0x5a; 100 * 1024 + 3];
            for _ in 0..100 {
                ring.push(&burst);
                assert!(ring.len() <= capacity);
            }
            assert_eq!(ring.len(), capacity);
            let chunks = ring.chunk_count();
            let chunk_size = ring.chunk_size();
            assert!(chunks * chunk_size <= capacity + chunk_size);
            assert!(
                chunks <= capacity / chunk_size + 1,
                "{chunks} chunks for {capacity} bytes"
            );
            assert_eq!(ring.bytes(ring.start(), ring.end()).len(), ring.len());
            assert_eq!(ring.tail(ChannelTail::All).len(), capacity);
        });

        case("tiny and zero capacities", || {
            let mut tiny = Ring::new(100);
            assert_eq!(tiny.chunk_size(), 100);
            for _ in 0..10 {
                tiny.push(&vec![7; 1000]);
            }
            assert_eq!(tiny.len(), 100);
            assert_eq!(tiny.chunk_count(), 1);
            assert_eq!(tiny.bytes(tiny.start(), tiny.end()).len(), 100);

            let mut none = Ring::new(0);
            none.push(b"abcdef");
            assert_eq!(none.len(), 0);
            assert_eq!((none.start(), none.end()), (6, 6));
            assert_eq!(none.chunk_count(), 0);
            assert_eq!(none.tail(ChannelTail::All), Vec::<u8>::new());
        });
    }

    /// Repeated reads are non-destructive and positions do not move.
    #[test]
    fn ring_reads_are_non_destructive() {
        let mut ring = Ring::new(16);
        ring.push(b"boot");
        let first = ring.tail(ChannelTail::All);
        let positions = (ring.start(), ring.end());
        assert_eq!(ring.tail(ChannelTail::All), first);
        assert_eq!((ring.start(), ring.end()), positions);
        ring.push(b" done");
        assert_eq!(ring.tail(ChannelTail::All), b"boot done");
        assert_eq!(ring.bytes(0, 4), b"boot", "earlier bytes stay reachable");
    }

    /// Resizing keeps absolute positions and the exact newest bytes, whether the
    /// new capacity trims part of a chunk or drops everything.
    #[test]
    fn ring_resize_keeps_positions_and_newest_bytes() {
        case("shrink and grow keep history", || {
            let mut ring = Ring::new(10);
            ring.push(&bytes(0, 8));
            ring.resize(5);
            assert_eq!(ring.capacity(), 5);
            assert_eq!((ring.start(), ring.end()), (3, 8));
            assert_eq!(ring.tail(ChannelTail::All), bytes(3, 8));

            ring.push(&bytes(8, 12));
            assert_eq!((ring.start(), ring.end()), (7, 12));
            assert_eq!(ring.tail(ChannelTail::All), bytes(7, 12));

            ring.resize(20);
            assert_eq!(ring.capacity(), 20);
            assert_eq!((ring.start(), ring.end()), (7, 12), "growth keeps history");
            ring.push(&bytes(12, 40));
            assert_eq!(ring.tail(ChannelTail::All), bytes(20, 40));
        });

        case("shrinking trims part of a chunk", || {
            let mut ring = Ring::new(1024);
            ring.push(&bytes(0, 100));
            ring.resize(30);
            assert_eq!((ring.start(), ring.end()), (70, 100));
            assert_eq!(ring.tail(ChannelTail::All), bytes(70, 100));
            assert_eq!(ring.chunk_count(), 1);
        });

        case("shrinking to zero", || {
            let mut ring = Ring::new(64);
            ring.push(&bytes(0, 10));
            ring.resize(0);
            assert_eq!((ring.start(), ring.end()), (10, 10));
            assert!(ring.is_empty());
            assert_eq!(ring.chunk_count(), 0);
            ring.push(&bytes(10, 12));
            assert_eq!((ring.start(), ring.end()), (12, 12));
            assert_eq!(ring.tail(ChannelTail::All), Vec::<u8>::new());
        });
    }
}
