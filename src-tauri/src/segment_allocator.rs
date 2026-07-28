// Bystro Range Segment Allocator
// Slices total file byte length into N contiguous ranges for concurrent TCP workers.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegmentRange {
    pub id: usize,
    pub start_byte: u64,
    pub end_byte: u64,
}

pub struct SegmentAllocator;

impl SegmentAllocator {
    pub fn divide_range(total_size: u64, count: usize) -> Vec<SegmentRange> {
        if count == 0 || total_size == 0 {
            return vec![SegmentRange {
                id: 0,
                start_byte: 0,
                end_byte: total_size.saturating_sub(1),
            }];
        }

        let chunk_size = total_size.div_ceil(count as u64);
        let mut segments = Vec::with_capacity(count);

        for i in 0..count {
            let start_byte = (i as u64) * chunk_size;
            let end_byte = if i == count - 1 {
                total_size.saturating_sub(1)
            } else {
                ((i as u64) + 1) * chunk_size - 1
            };

            // Ensure we don't exceed total_size
            let end_byte = end_byte.min(total_size.saturating_sub(1));

            segments.push(SegmentRange {
                id: i,
                start_byte,
                end_byte,
            });
        }

        segments
    }
}
