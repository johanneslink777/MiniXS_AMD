//! Optional GPU markers for correlating hardware PSOs to MiniXS shaders.
//! Record only when the command list sets a different host pipeline.

use crate::host::HostList;
use crate::pipeline::host::HostPipeline;
use windows::core::Interface;

pub(crate) fn pipeline(list: &HostList, pipeline: &HostPipeline) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !crate::perf_flags::env_bool(&ON, "LARP_RGP_MARKERS", "RGP pipeline identity markers") {
        return;
    }
    let mut label = format!(
        "MiniXS PSO {:x} {}",
        pipeline.pso.as_raw() as usize,
        pipeline.name
    );
    if pipeline.stages.iter().any(|stage| stage.quad) || pipeline.quad_stage {
        label.push_str(" quad");
    }
    let (words, count) = marker(&label);
    // SAFETY: an open list; D3D12 copies count bytes from the aligned payload.
    unsafe { list.list.SetMarker(2, Some(words.as_ptr().cast()), count) };
}

/// Legacy PIX3BLOB (metadata 2), as documented by Microsoft's PixEvents.
/// SetMarker with no format arguments, color, and a padded ANSI string.
fn marker(label: &str) -> ([u64; 64], u32) {
    let mut words = [0; 64];
    words[0] = 8 << 10;
    words[1] = 0xff4c_b2dc;
    words[2] = (8 << 55) | (1 << 54);
    let len = label.len().min(60 * 8 - 1);
    for (i, &byte) in label.as_bytes()[..len].iter().enumerate() {
        words[3 + i / 8] |= u64::from(byte) << (8 * (i % 8));
    }
    (words, ((3 + (len + 1).div_ceil(8)) * 8) as u32)
}

#[cfg(test)]
mod tests {
    use super::marker;

    #[test]
    fn encodes_a_terminated_no_args_context_marker() {
        let (words, bytes) = marker("MiniXS PSO");
        assert_eq!(bytes, 40);
        assert_eq!(words[0], 0x2000);
        assert_eq!(words[3].to_le_bytes(), *b"MiniXS P");
        assert_eq!(words[4].to_le_bytes(), *b"SO\0\0\0\0\0\0");
        let (words, bytes) = marker(&"x".repeat(1024));
        assert_eq!(bytes, 504);
        assert_eq!(words[62].to_le_bytes()[7], 0);
    }
}
