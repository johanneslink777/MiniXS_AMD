//! Plans the final byte image of one drained write batch. Consumers are
//! ordered after the batch as a whole; no copy is removed across drains.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Fragment {
    pub(super) index: usize,
    pub(super) at: u64,
    pub(super) len: u64,
}

/// Returns disjoint last-writer fragments, in original source order.
/// Falls back to the original batch if splitting would increase the number
/// of copies or if no bytes would be removed.
pub(super) fn last_writers(
    count: usize,
    span: impl Fn(usize) -> (u64, u64),
) -> Option<(Vec<Fragment>, u64)> {
    let mut covered = BTreeMap::<u64, u64>::new();
    let mut fragments = Vec::with_capacity(count);
    let mut removed = 0;
    for index in (0..count).rev() {
        let (at, len) = span(index);
        let end = at.checked_add(len)?;
        let first = covered
            .range(..=at)
            .next_back()
            .filter(|&(_, &hi)| hi >= at)
            .map_or(at, |(&lo, _)| lo);
        let mut cursor = at;
        let mut merged_end = end;
        let mut kept = 0;
        // Already ordered by destination. Emit holes from this older copy
        // and merge the new coverage to keep the interval map disjoint.
        let overlaps = covered.range(first..=end);
        for (&lo, &hi) in overlaps {
            if cursor < lo {
                let bytes = lo - cursor;
                fragments.push(Fragment {
                    index,
                    at: cursor,
                    len: bytes,
                });
                kept += bytes;
            }
            cursor = cursor.max(hi);
            merged_end = merged_end.max(hi);
        }
        if cursor < end {
            fragments.push(Fragment {
                index,
                at: cursor,
                len: end - cursor,
            });
            kept += end - cursor;
        }
        removed += len - kept;
        // Rechecking the range after removal avoids a per-write allocation.
        while let Some((&lo, _)) = covered.range(first..=end).next() {
            covered.remove(&lo);
        }
        covered.insert(first, merged_end);
    }
    if removed == 0 || fragments.len() > count {
        return None;
    }
    fragments.reverse();
    Some((fragments, removed))
}

#[cfg(test)]
mod tests {
    use super::{Fragment, last_writers};

    #[test]
    fn keeps_only_the_final_writer_and_both_sides_of_a_hole() {
        let spans = [(100, 30), (100, 30), (110, 10), (200, 4)];
        let (plan, removed) = last_writers(spans.len(), |i| spans[i]).unwrap();
        assert_eq!(removed, 40);
        assert!(plan.contains(&Fragment {
            index: 1,
            at: 100,
            len: 10
        }));
        assert!(plan.contains(&Fragment {
            index: 1,
            at: 120,
            len: 10
        }));
        assert!(plan.contains(&Fragment {
            index: 2,
            at: 110,
            len: 10
        }));
        assert!(plan.contains(&Fragment {
            index: 3,
            at: 200,
            len: 4
        }));
    }

    #[test]
    fn uses_original_order_when_splitting_would_add_commands() {
        let spans = [(0, 100), (40, 20)];
        assert!(last_writers(spans.len(), |i| spans[i]).is_none());
        assert!(last_writers(1, |_| (u64::MAX - 1, 4)).is_none());
    }

    #[test]
    fn matches_fifo_byte_image_for_overlapping_write_batches() {
        let mut state = 0xfb69_5d37_u32;
        let mut random = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state >> 16
        };
        let mut shortened = 0;
        for _ in 0..4000 {
            let count = (random() % 64 + 1) as usize;
            let spans: Vec<_> = (0..count)
                .map(|_| (u64::from(random() % 64), u64::from(random() % 33 + 1)))
                .collect();
            let mut reference = [None; 96];
            for (index, &(at, len)) in spans.iter().enumerate() {
                for byte in at..at + len {
                    reference[byte as usize] = Some((index, byte - at));
                }
            }
            if let Some((plan, removed)) = last_writers(count, |i| spans[i]) {
                let mut actual = [None; 96];
                for f in &plan {
                    let (source, len) = spans[f.index];
                    assert!(source <= f.at && f.at + f.len <= source + len);
                    for byte in f.at..f.at + f.len {
                        assert_eq!(
                            actual[byte as usize].replace((f.index, byte - source)),
                            None
                        );
                    }
                }
                assert_eq!(actual, reference);
                assert_eq!(
                    plan.iter().map(|f| f.len).sum::<u64>() + removed,
                    spans.iter().map(|s| s.1).sum()
                );
                assert!(plan.len() <= count);
                shortened += 1;
            }
        }
        assert!(shortened > 1000);
    }
}
