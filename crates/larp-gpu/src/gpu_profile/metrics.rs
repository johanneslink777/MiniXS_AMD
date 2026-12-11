//! Arithmetic shared by the GPU profile report and its tests.

/// Maps a queue's timestamp to nanoseconds relative to a common QPC anchor.
#[derive(Clone, Copy)]
pub(crate) struct Calibration {
    pub(crate) gpu_tick: u64,
    pub(crate) qpc_tick: u64,
    pub(crate) gpu_hz: u64,
    pub(crate) qpc_hz: u64,
}

impl Calibration {
    fn relative_ns(self, tick: u64, anchor: u64) -> i128 {
        let seconds = |value: i128, hz: u64| value * 1_000_000_000 / i128::from(hz);
        seconds(i128::from(self.qpc_tick) - i128::from(anchor), self.qpc_hz)
            + seconds(i128::from(tick) - i128::from(self.gpu_tick), self.gpu_hz)
    }
}

pub(crate) fn coverage(
    ranges: &[(u64, u64)],
    clock: Calibration,
    anchor: u64,
) -> Vec<(i128, i128)> {
    let mut sorted: Vec<_> = ranges
        .iter()
        .filter(|(start, end)| start < end && *start != 0)
        .map(|&(start, end)| {
            (
                clock.relative_ns(start, anchor),
                clock.relative_ns(end, anchor),
            )
        })
        .collect();
    sorted.sort_unstable();
    let mut merged: Vec<(i128, i128)> = Vec::new();
    for (start, end) in sorted {
        match merged.last_mut() {
            Some(interval) if start <= interval.1 => interval.1 = interval.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
}

/// Each input is sorted and disjoint. Duration of the intersection, in nanoseconds.
pub(crate) fn overlap(mut graphics: &[(i128, i128)], mut compute: &[(i128, i128)]) -> i128 {
    let mut ns = 0;
    while let (Some(&(a, b)), Some(&(c, d))) = (graphics.first(), compute.first()) {
        ns += (b.min(d) - a.max(c)).max(0);
        if b <= d {
            graphics = &graphics[1..];
        } else {
            compute = &compute[1..];
        }
    }
    ns
}

/// Present intervals in microseconds. The nearest-rank percentiles leave out the missing first interval.
pub(crate) fn pacing(intervals: &mut [u32]) -> Option<(f64, f64, f64, f64)> {
    if intervals.is_empty() {
        return None;
    }
    intervals.sort_unstable();
    let count = intervals.len();
    let percentile = |p: usize| f64::from(intervals[(count * p).div_ceil(100) - 1]) / 1000.0;
    let mean =
        intervals.iter().map(|&us| u64::from(us)).sum::<u64>() as f64 / count as f64 / 1000.0;
    Some((mean, percentile(50), percentile(95), percentile(99)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_merges_duplicate_intervals_and_aligns_different_clocks() {
        let qpc_hz = 1_000;
        let graphics = Calibration {
            gpu_tick: 10,
            qpc_tick: 100,
            gpu_hz: 1_000,
            qpc_hz,
        };
        let compute = Calibration {
            gpu_tick: 100,
            qpc_tick: 105,
            gpu_hz: 2_000,
            qpc_hz,
        };
        let left = coverage(
            &[(15, 20), (10, 17), (25, 30), (0, 3), (33, 32)],
            graphics,
            100,
        );
        let right = coverage(&[(96, 116), (122, 128)], compute, 100);
        assert_eq!(left, [(0, 10_000_000), (15_000_000, 20_000_000)]);
        assert_eq!(right, [(3_000_000, 13_000_000), (16_000_000, 19_000_000)]);
        assert_eq!(overlap(&left, &right), 10_000_000);
        assert_eq!(overlap(&left, &[]), 0);
    }

    #[test]
    fn pacing_uses_sorted_nearest_rank_and_accepts_empty_window() {
        assert_eq!(pacing(&mut []), None);
        let mut us = [31_000, 20_000, 18_000, 31_000];
        assert_eq!(pacing(&mut us), Some((25.0, 20.0, 31.0, 31.0)));
    }
}
