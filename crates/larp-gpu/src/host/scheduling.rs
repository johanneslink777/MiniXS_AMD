use super::*;

/// A synthetic replay list has no draws, dispatches, transitions or
/// memory writes. At a native Execute tail its full barrier has no
/// consumer within that Execute. Completion makes the writes coherent
/// and the next Execute on the same queue starts after it. Queue waits,
/// per-group signals and the title's bottom-of-pipe values still apply.
#[derive(Default)]
pub(super) struct ReplayGroups {
    // (Native-list slot before folded uploads, title run index).
    slots: Vec<(usize, usize)>,
    optimize: bool,
}

impl ReplayGroups {
    pub(super) fn new(late: bool, own: bool) -> Self {
        static OPTIMIZE: OnceLock<bool> = OnceLock::new();
        let optimize = late
            && !own
            && !crate::pix::capturing()
            && crate::perf_flags::env_bool(
                &OPTIMIZE,
                "LARP_FOLD_REPLAY_SYNCS",
                "fold replay-only sync tails",
            );
        Self {
            slots: Vec::new(),
            optimize,
        }
    }

    pub(super) fn add(
        &mut self,
        host: &Host,
        lists: &mut Vec<Option<ID3D12CommandList>>,
        number: u64,
        run: usize,
        late: bool,
    ) {
        if late && (self.optimize || crate::gpu_profile::enabled()) {
            self.slots.push((lists.len(), run));
            lists.push(None);
        } else if let Some(sync) = host.sync_list(number, None) {
            lists.push(Some(sync));
        }
    }

    pub(super) fn finish(
        self,
        host: &Host,
        number: u64,
        queue: usize,
        lists: &mut Vec<Option<ID3D12CommandList>>,
        ends: &mut [usize],
        prefix: usize,
    ) {
        if self.slots.is_empty() {
            return;
        }
        let mut removed = Vec::new();
        let mut eligible = 0;
        let mut empty = 0;
        let mut keep = 0;
        let mut start = 0;
        for end in ends.iter().copied().chain([lists.len()]) {
            let from = keep;
            while keep < self.slots.len() && self.slots[keep].0 + prefix < end {
                keep += 1;
            }
            let tail = &self.slots[from..keep];
            let fold = trailing_replays(end, prefix, tail);
            eligible += fold;
            empty += usize::from(fold != 0 && fold == end - start);
            for (i, &(slot, run)) in tail.iter().enumerate() {
                let slot = slot + prefix;
                if self.optimize && i >= tail.len() - fold {
                    removed.push(slot);
                } else {
                    lists[slot] = host.sync_list(number, Some((run, queue)));
                    if lists[slot].is_none() {
                        removed.push(slot);
                    }
                }
            }
            start = end;
        }
        crate::gpu_profile::replay_scheduling(
            queue,
            self.slots.len(),
            eligible,
            empty,
            self.optimize,
        );
        compact_groups(lists, ends, &removed);
    }
}

fn trailing_replays(end: usize, prefix: usize, candidates: &[(usize, usize)]) -> usize {
    let mut tail = end;
    for &(slot, _) in candidates.iter().rev() {
        if slot + prefix + 1 != tail {
            break;
        }
        tail -= 1;
    }
    end - tail
}

fn compact_groups<T>(lists: &mut Vec<T>, ends: &mut [usize], removed: &[usize]) {
    if removed.is_empty() {
        return;
    }
    let mut slot = 0;
    let mut skip = removed.iter().copied().peekable();
    lists.retain(|_| {
        let drop = skip.next_if_eq(&slot).is_some();
        slot += 1;
        !drop
    });
    for end in ends {
        *end -= removed.partition_point(|&slot| slot < *end);
    }
}

impl Host {
    /// Cross-queue analysis is unnecessary in a forced single direct
    /// queue. All title commands, including the late fills and card reads,
    /// keep their native ordering. Declared writes still go to the relay.
    pub(super) fn cross_queue_touch(
        &self,
        runs: &[&HostList],
        card: Option<&CardPlan>,
        noted: &PreludeNotes,
        from: u64,
        queue: usize,
    ) -> Option<Box<Touch>> {
        let single = crate::queues::fast_single_queue();
        debug_assert!(!single || queue == crate::queues::GRAPHICS);
        let started = crate::gpu_profile::enabled().then(std::time::Instant::now);
        let touch = (!single).then(|| Box::new(Touch::of(runs, card, noted, from)));
        if let Some(started) = started {
            crate::gpu_profile::submission_footprint(touch.is_some(), runs.len(), started.elapsed());
        }
        touch
    }


    /// Re-records the title wait from an already released list on a fresh
    /// small list, whose allocator remains checked out through the fence.
    pub(super) fn sync_list(
        &self,
        number: u64,
        before: Option<(usize, usize)>,
    ) -> Option<ID3D12CommandList> {
        let (lease, list) = self.small_list()?;
        crate::cardzones::layer(
            &list,
            false,
            "layer: title's waits for earlier work, recorded again",
        );
        if let Some((run, queue)) = before {
            crate::cardzones::replay_before(&list, run, queue);
        }
        let recorded = crate::barriers::sync_on(&list).is_ok();
        if recorded {
            crate::cardzones::layer_close(&list);
        }
        // SAFETY: this is our open list, including if recording failed.
        let closed = unsafe { list.Close() }.is_ok();
        let out = if recorded && closed {
            list.cast().ok()
        } else {
            None
        };
        keep_small(number, (lease, list), Vec::new());
        out
    }
}

/// Wait for enough lists to land to reopen the bounded descriptor and
/// upload working set. Report it separately from other relay settles.
pub(super) fn wait_for_queue_capacity() {
    let start = crate::gpu_profile::enabled().then(std::time::Instant::now);
    relay_wait(WHY_MOST, |line| line.lists < LATE_MOST);
    if let Some(start) = start {
        crate::gpu_profile::queue_capacity(start.elapsed());
    }
}

#[cfg(test)]
mod tests {
    use super::{compact_groups, trailing_replays};

    #[test]
    fn only_removes_a_replay_when_no_work_follows_in_the_native_execute() {
        assert_eq!(trailing_replays(7, 0, &[(2, 0), (5, 1), (6, 2)]), 2);
        assert_eq!(trailing_replays(8, 0, &[(2, 0), (5, 1), (6, 2)]), 0);
        assert_eq!(trailing_replays(4, 3, &[(0, 0)]), 1);
        assert_eq!(trailing_replays(5, 3, &[(0, 0)]), 0);
        assert_eq!(trailing_replays(1, 0, &[(0, 0)]), 1);
    }

    #[test]
    fn keeps_signal_positions_when_entire_native_groups_disappear() {
        let mut lists = vec!['a', 's', 's', 's', 'b', 's', 'c'];
        let mut fences = [2, 3, 4, 6];
        compact_groups(&mut lists, &mut fences, &[1, 2, 3, 5]);
        assert_eq!(lists, ['a', 'b', 'c']);
        assert_eq!(fences, [1, 1, 1, 2]);
    }
}
