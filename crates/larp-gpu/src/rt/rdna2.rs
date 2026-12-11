//! Opt-in RDNA2 acceleration structure policies and release-build timing counters.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;

const ALLOW_UPDATE: u32 = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_UPDATE.0 as u32;
const PERFORM_UPDATE: u32 =
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PERFORM_UPDATE.0 as u32;
const MINIMIZE_MEMORY: u32 =
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_MINIMIZE_MEMORY.0 as u32;
const FAST_BUILD: u32 =
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_BUILD.0 as u32;
const FAST_TRACE: u32 =
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE.0 as u32;
const MAX_SCOPED_RESOURCES: usize = 8;

#[derive(Clone, Copy)]
pub(super) struct Options {
    pub(super) fast_trace: bool,
    pub(super) scoped_barriers: bool,
}

// First called after the host DXR device is ready.
pub(super) fn options() -> Options {
    static OPTIONS: OnceLock<Options> = OnceLock::new();
    *OPTIONS.get_or_init(|| {
        let asked = |key| crate::perf_flags::parse_opt_in_flag(std::env::var_os(key).as_deref());
        let fast_trace = asked("LARP_RDNA2_BLAS_FAST_TRACE");
        let scoped_barriers = asked("LARP_RDNA2_RT_SCOPED_BARRIERS");
        let supported = (fast_trace || scoped_barriers)
            && !crate::host::on_wine()
            && crate::host::host().is_some_and(crate::host::Host::is_amd_rdna2);
        let active = Options {
            fast_trace: fast_trace && supported,
            scoped_barriers: scoped_barriers && supported,
        };
        if fast_trace || scoped_barriers {
            tracing::info!(
                supported,
                fast_trace = active.fast_trace,
                scoped_barriers = active.scoped_barriers,
                "RDNA2 acceleration structure experiments"
            );
        }
        active
    })
}

/// Only used for rehydration, where the layer sizes and allocates both the result and scratch.
pub(super) fn rehydrate_flags(flags: u32, top: bool, geometries: usize, enabled: bool) -> u32 {
    if enabled
        && !top
        && geometries > 0
        && flags & (ALLOW_UPDATE | PERFORM_UPDATE | MINIMIZE_MEMORY) == 0
    {
        (flags & !FAST_BUILD) | FAST_TRACE
    } else {
        flags
    }
}

#[derive(Clone, Copy)]
pub(super) enum TracePolicy {
    Original,
    FastTrace,
    SizeRejected,
}

/// A later clone may use a title-owned allocation sized with the original flags.
pub(super) fn fits_original_result(original: u64, candidate: u64) -> bool {
    candidate != 0 && candidate <= original
}

/// Keep the scoped path bounded when a batch touches many resources. Duplicates are free.
pub(super) fn add_scoped_resource<T: Clone + Eq>(scope: &mut Option<Vec<T>>, resource: &T) {
    if let Some(resources) = scope {
        if resources.contains(resource) {
            return;
        }
        if resources.len() == MAX_SCOPED_RESOURCES {
            *scope = None;
        } else {
            resources.push(resource.clone());
        }
    }
}

#[derive(Default)]
pub(super) struct Work {
    pub(super) bottom: u64,
    pub(super) top: u64,
    pub(super) updated: u64,
    pub(super) rehydrated: u64,
    pub(super) changed_policy: u64,
    pub(super) size_rejected: u64,
    pub(super) scratch_barriers: u64,
    pub(super) scoped_batches: u64,
    pub(super) scope_fallbacks: u64,
    pub(super) result_bytes: u64,
    pub(super) scratch_bytes: u64,
}

static COUNTS: [AtomicU64; 11] = [const { AtomicU64::new(0) }; 11];

pub(super) fn record(work: Work) {
    let values = [
        work.bottom,
        work.top,
        work.updated,
        work.rehydrated,
        work.changed_policy,
        work.size_rejected,
        work.scratch_barriers,
        work.scoped_batches,
        work.scope_fallbacks,
        work.result_bytes,
        work.scratch_bytes,
    ];
    for (counter, value) in COUNTS.iter().zip(values) {
        if value != 0 {
            counter.fetch_add(value, Relaxed);
        }
    }
}

pub(crate) fn report(frames: f64) {
    let values = COUNTS.each_ref().map(|value| value.swap(0, Relaxed));
    let [
        bottom,
        top,
        updates,
        rehydrates,
        changed_policy,
        size_rejected,
        scratch_barriers,
        scoped_batches,
        scope_fallbacks,
        result_bytes,
        scratch_bytes,
    ] = values.map(|value| value as f64 / frames);
    if bottom + top == 0.0 {
        return;
    }
    let result_mib = result_bytes / 1048576.0;
    let scratch_mib = scratch_bytes / 1048576.0;
    tracing::info!(
        bottom,
        top,
        updates,
        rehydrates,
        changed_policy,
        size_rejected,
        scratch_barriers,
        scoped_batches,
        scope_fallbacks,
        result_mib,
        scratch_mib,
        "DXR build work per frame (LARP_CARD_TIMES)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_trace_is_limited_to_eligible_rehydrated_bottom_levels() {
        let compactable = super::super::ALLOW_COMPACTION;
        assert_eq!(
            rehydrate_flags(FAST_BUILD | compactable, false, 1, true),
            FAST_TRACE | compactable
        );
        assert_eq!(
            rehydrate_flags(compactable, false, 1, true),
            FAST_TRACE | compactable
        );
        assert_eq!(rehydrate_flags(FAST_TRACE, false, 1, true), FAST_TRACE);
        assert_eq!(rehydrate_flags(FAST_BUILD, false, 1, false), FAST_BUILD);
        assert_eq!(rehydrate_flags(FAST_BUILD, true, 1, true), FAST_BUILD);
        assert_eq!(rehydrate_flags(FAST_BUILD, false, 0, true), FAST_BUILD);
        for excluded in [ALLOW_UPDATE, PERFORM_UPDATE, MINIMIZE_MEMORY] {
            assert_eq!(
                rehydrate_flags(FAST_BUILD | excluded, false, 1, true),
                FAST_BUILD | excluded
            );
        }
    }

    #[test]
    fn scoped_resources_deduplicate_and_fall_back_when_full() {
        let mut scope = Some(Vec::new());
        for value in 0..MAX_SCOPED_RESOURCES {
            add_scoped_resource(&mut scope, &value);
            add_scoped_resource(&mut scope, &value);
        }
        assert_eq!(scope.as_ref().unwrap().len(), MAX_SCOPED_RESOURCES);
        add_scoped_resource(&mut scope, &MAX_SCOPED_RESOURCES);
        assert!(scope.is_none());
        add_scoped_resource(&mut scope, &0);
        assert!(scope.is_none());
    }

    #[test]
    fn fast_trace_result_needs_a_valid_size_within_original_allocation() {
        assert!(fits_original_result(4096, 4096));
        assert!(fits_original_result(4096, 2048));
        assert!(!fits_original_result(4096, 4352));
        assert!(!fits_original_result(4096, 0));
        assert!(!fits_original_result(0, 256));
    }
}
