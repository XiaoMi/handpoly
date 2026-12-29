use std::time::{Duration, Instant};

use super::manager::THROUGHPUT_WINDOW;

const BUCKET_WIDTH: Duration = Duration::from_millis(100);
const BUCKET_COUNT: usize =
    THROUGHPUT_WINDOW.as_millis() as usize / BUCKET_WIDTH.as_millis() as usize;

#[derive(Debug, Clone, Copy, Default)]
struct Bucket {
    start: Option<Instant>,
    bytes: u64,
}

#[derive(Debug)]
pub(crate) struct ThroughputWindow {
    anchor: Option<Instant>,
    buckets: [Bucket; BUCKET_COUNT],
}

impl ThroughputWindow {
    pub(crate) fn new() -> Self {
        Self {
            anchor: None,
            buckets: [Bucket::default(); BUCKET_COUNT],
        }
    }

    pub(crate) fn record(&mut self, at: Instant, bytes: u64) {
        let anchor = *self.anchor.get_or_insert(at);
        let width = BUCKET_WIDTH.as_nanos() as i128;
        let offset = if at >= anchor {
            (at - anchor).as_nanos() as i128
        } else {
            -((anchor - at).as_nanos() as i128)
        };
        let index = offset.div_euclid(width);
        let into_bucket = Duration::from_nanos(offset.rem_euclid(width) as u64);
        let start = at.checked_sub(into_bucket).unwrap_or(anchor);
        let slot = index.rem_euclid(BUCKET_COUNT as i128) as usize;
        let bucket = &mut self.buckets[slot];
        match bucket.start {
            Some(existing) if existing > start => {}
            Some(existing) if existing == start => {
                bucket.bytes = bucket.bytes.saturating_add(bytes);
            }
            _ => {
                bucket.start = Some(start);
                bucket.bytes = bytes;
            }
        }
    }

    pub(crate) fn bytes(&self, now: Instant) -> u64 {
        let Some(earliest) = now.checked_sub(THROUGHPUT_WINDOW) else {
            return 0;
        };
        self.buckets
            .iter()
            .filter(|bucket| bucket.start.is_some_and(|start| start >= earliest))
            .map(|bucket| bucket.bytes)
            .sum()
    }

    pub(crate) fn clear(&mut self) {
        self.anchor = None;
        self.buckets = [Bucket::default(); BUCKET_COUNT];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_in_window_follow_the_trailing_edge_rule() {
        let t0 = Instant::now();
        let mut window = ThroughputWindow::new();
        window.record(t0, 120);
        window.record(t0 + Duration::from_millis(150), 80);
        assert_eq!(window.bytes(t0 + Duration::from_millis(200)), 200);
        assert_eq!(window.bytes(t0 + Duration::from_secs(3)), 200);
        assert_eq!(window.bytes(t0 + Duration::from_secs(4)), 0);

        let mut window = ThroughputWindow::new();
        window.record(t0, 100);
        window.record(t0 - Duration::from_millis(50), 10);
        window.record(t0 + Duration::from_millis(100), 50);
        let at_edge = t0 + THROUGHPUT_WINDOW;
        assert_eq!(
            window.bytes(at_edge),
            150,
            "the bucket starting exactly at now - THROUGHPUT_WINDOW counts, the earlier one does not"
        );
        assert_eq!(window.bytes(at_edge + Duration::from_millis(100)), 50);
    }

    #[test]
    fn thirty_buckets_sum_and_older_ones_are_evicted() {
        let t0 = Instant::now();
        let mut window = ThroughputWindow::new();
        for index in 0..30_u64 {
            window.record(t0 + Duration::from_millis(index * 100 + 10), 3);
        }
        assert_eq!(window.bytes(t0 + Duration::from_millis(2950)), 90);

        let mut window = ThroughputWindow::new();
        for index in 0..35_u64 {
            window.record(t0 + Duration::from_millis(index * 100 + 10), index + 1);
        }
        let expected: u64 = (5..35).map(|index| index + 1).sum();
        assert_ne!(expected, (0..35).map(|index| index + 1).sum::<u64>());
        assert_eq!(window.bytes(t0 + Duration::from_millis(3500)), expected);
    }

    #[test]
    fn clear_and_stale_records_keep_only_current_session_buckets() {
        let t0 = Instant::now();
        let mut window = ThroughputWindow::new();
        window.record(t0, 100);
        window.clear();
        assert_eq!(window.bytes(t0), 0);
        let t1 = t0 + Duration::from_millis(45);
        window.record(t1, 60);
        assert_eq!(window.bytes(t1), 60);
        assert_eq!(window.bytes(t1 + Duration::from_millis(3100)), 0);

        let mut window = ThroughputWindow::new();
        window.record(t0, 100);
        window.record(t0 - Duration::from_millis(10), 500);
        assert_eq!(window.bytes(t0 + Duration::from_secs(3)), 100);

        let mut window = ThroughputWindow::new();
        window.record(t0 + Duration::from_millis(2900), 50);
        for index in 1..=100 {
            window.record(t0 - Duration::from_millis(index * 100), 500);
        }
        assert_eq!(window.bytes(t0 + Duration::from_secs(3)), 50);

        window.record(t0 + Duration::from_secs(10), 20);
        window.record(t0, 500);
        assert_eq!(window.bytes(t0 + Duration::from_secs(10)), 20);
    }
}
