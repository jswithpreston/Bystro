// Bystro Range Segment Allocator
// Slices total file byte length into N contiguous ranges for concurrent TCP workers.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegmentRange {
    pub id: usize,
    pub start_byte: u64,
    pub end_byte: u64,
}

/// Hard upper bound on parallel connections per download.
pub const MAX_CONNECTIONS: usize = 32;
/// Files are never split into segments smaller than this (except the remainder).
pub const MIN_SEGMENT_SIZE: u64 = 1024 * 1024;

pub struct SegmentAllocator;

impl SegmentAllocator {
    /// Split `[0, total_size)` into contiguous, non-overlapping inclusive byte ranges.
    ///
    /// The requested `count` is clamped to `1..=MAX_CONNECTIONS` and further reduced so
    /// that every segment is at least `MIN_SEGMENT_SIZE` bytes. A `total_size` of 0
    /// yields a single placeholder segment.
    pub fn divide_range(total_size: u64, count: usize) -> Vec<SegmentRange> {
        if total_size == 0 {
            return vec![SegmentRange {
                id: 0,
                start_byte: 0,
                end_byte: 0,
            }];
        }

        let by_size = (total_size / MIN_SEGMENT_SIZE).max(1);
        let count = (count.clamp(1, MAX_CONNECTIONS) as u64).min(by_size);

        let base = total_size / count;
        let rem = total_size % count;
        let mut segments = Vec::with_capacity(count as usize);
        let mut start = 0u64;
        for i in 0..count {
            let len = base + u64::from(i < rem);
            segments.push(SegmentRange {
                id: i as usize,
                start_byte: start,
                end_byte: start + len - 1,
            });
            start += len;
        }
        segments
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_covers(total: u64, segs: &[SegmentRange]) {
        assert!(!segs.is_empty());
        assert_eq!(segs[0].start_byte, 0);
        assert_eq!(segs.last().unwrap().end_byte, total - 1);
        for (i, s) in segs.iter().enumerate() {
            assert_eq!(s.id, i);
            assert!(s.start_byte <= s.end_byte, "invalid range {s:?}");
            if i > 0 {
                assert_eq!(s.start_byte, segs[i - 1].end_byte + 1, "gap/overlap at {i}");
            }
        }
    }

    #[test]
    fn small_file_many_connections_has_no_invalid_ranges() {
        let segs = SegmentAllocator::divide_range(100, 16);
        assert_covers(100, &segs);
    }

    #[test]
    fn tiny_sizes() {
        for total in [1u64, 2, 3, 15, 16, 17] {
            assert_covers(total, &SegmentAllocator::divide_range(total, 16));
        }
    }

    #[test]
    fn zero_size_is_single_segment() {
        assert_eq!(SegmentAllocator::divide_range(0, 8).len(), 1);
    }

    #[test]
    fn zero_count_is_treated_as_one() {
        let segs = SegmentAllocator::divide_range(5_000_000, 0);
        assert_eq!(segs.len(), 1);
        assert_covers(5_000_000, &segs);
    }

    #[test]
    fn count_is_capped_at_max() {
        let segs = SegmentAllocator::divide_range(10 * 1024 * 1024 * 1024, 10_000);
        assert_eq!(segs.len(), MAX_CONNECTIONS);
        assert_covers(10 * 1024 * 1024 * 1024, &segs);
    }

    #[test]
    fn respects_min_segment_size() {
        let total = 3 * MIN_SEGMENT_SIZE + 10;
        let segs = SegmentAllocator::divide_range(total, 16);
        assert_eq!(segs.len(), 3);
        assert_covers(total, &segs);
    }

    #[test]
    fn exact_multiples_and_huge_sizes() {
        assert_covers(
            32 * MIN_SEGMENT_SIZE,
            &SegmentAllocator::divide_range(32 * MIN_SEGMENT_SIZE, 8),
        );
        assert_covers(u64::MAX, &SegmentAllocator::divide_range(u64::MAX, 32));
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Ranges are contiguous, non-overlapping and cover exactly [0, size).
        #[test]
        fn ranges_tile_the_file_exactly(size in 1u64..(1u64 << 42), count in 0usize..200) {
            let segs = SegmentAllocator::divide_range(size, count);
            prop_assert!(segs.len() <= MAX_CONNECTIONS);
            prop_assert!(segs.len() <= count.max(1));
            prop_assert_eq!(segs[0].start_byte, 0);
            prop_assert_eq!(segs.last().unwrap().end_byte, size - 1);
            let mut covered = 0u64;
            for (i, s) in segs.iter().enumerate() {
                prop_assert_eq!(s.id, i);
                prop_assert!(s.start_byte <= s.end_byte);
                if i > 0 {
                    prop_assert_eq!(s.start_byte, segs[i - 1].end_byte + 1);
                }
                covered += s.end_byte - s.start_byte + 1;
            }
            prop_assert_eq!(covered, size);
            // no segment is smaller than the minimum unless the whole file is
            if segs.len() > 1 {
                for s in &segs {
                    prop_assert!(s.end_byte - s.start_byte + 1 >= MIN_SEGMENT_SIZE);
                }
            }
        }
    }
}
