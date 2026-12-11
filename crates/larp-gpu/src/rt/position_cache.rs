//! Compact float32 position storage for immutable DXR bottom levels.
//!
//! The tagged header contains 2 dwords per geometry (triangle start and count).
//! Each geometry may keep its expanded triangles or store positions once and
//! record three backward byte distances per triangle. Relative distances survive
//! moving or cloning a pool allocation. Each position and record is dword aligned,
//! leaving bit zero of a triangle offset free to identify its representation.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub(super) struct Geometry {
    pub(super) triangles: u32,
    pub(super) vertices: u32,
    pub(super) indexed: bool,
}

pub(super) struct Payload {
    pub(super) triangle_start: u32,
    /// A zero start denotes expanded storage. The header occupies the first dwords.
    pub(super) position_start: u32,
}

pub(super) struct Layout {
    pub(super) bytes: u64,
    pub(super) payloads: Vec<Payload>,
    work: [u64; 4],
}

/// Geometry order and primitive numbers match the original build inputs.
pub(super) fn layout(geometries: impl ExactSizeIterator<Item = Geometry>) -> Option<Layout> {
    let geometries_count = u64::try_from(geometries.len()).ok()?;
    if geometries_count == 0 || geometries_count >= 0x8000_0000 {
        return None;
    }
    let mut at = 4 + 8 * geometries_count;
    let mut original = 4 * (geometries_count + 2);
    let mut indexed_geometries = 0;
    let mut indexed_triangles = 0;
    let mut stored_vertices = 0;
    let mut payloads = Vec::with_capacity(geometries_count as usize);
    for geometry in geometries {
        let triangles = u64::from(geometry.triangles);
        let vertices = u64::from(geometry.vertices);
        original += 36 * triangles;
        let mut position_start = 0;
        let bytes = if geometry.indexed && triangles >= 16 && vertices > 0 && vertices <= triangles
        {
            position_start = u32::try_from(at).ok()?;
            at += 12 * vertices;
            indexed_geometries += 1;
            indexed_triangles += triangles;
            stored_vertices += vertices;
            12 * triangles
        } else {
            36 * triangles
        };
        payloads.push(Payload {
            triangle_start: u32::try_from(at).ok()?,
            position_start,
        });
        at += bytes;
    }
    if indexed_geometries == 0
        || at > u64::from(u32::MAX)
        || at.next_multiple_of(16) >= original.next_multiple_of(16)
    {
        return None;
    }
    Some(Layout {
        bytes: at,
        payloads,
        work: [
            indexed_geometries,
            indexed_triangles,
            stored_vertices,
            original - at,
        ],
    })
}

static COUNTERS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

impl Layout {
    pub(super) fn record(&self) {
        if crate::gpu_profile::enabled() {
            for (counter, value) in COUNTERS.iter().zip(self.work) {
                counter.fetch_add(value, Relaxed);
            }
        }
    }
}

/// Counts of the payloads actually recorded. The last field is the difference
/// in payload bytes against expanded storage, before range or sparse rounding.
pub(crate) fn report() -> [u64; 4] {
    COUNTERS.each_ref().map(|value| value.swap(0, Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_geometry_keeps_order_and_shrinks_storage() {
        let layout = layout(
            [
                Geometry {
                    triangles: 128,
                    vertices: 64,
                    indexed: true,
                },
                Geometry {
                    triangles: 1,
                    vertices: 3,
                    indexed: false,
                },
                Geometry {
                    triangles: 8,
                    vertices: 9,
                    indexed: true,
                },
                Geometry {
                    triangles: 0,
                    vertices: 0,
                    indexed: false,
                },
            ]
            .into_iter(),
        )
        .unwrap();
        let [first, second, tiny, empty] = &layout.payloads[..] else {
            panic!("mixed geometry length")
        };
        assert_eq!(first.position_start, 36);
        assert_eq!(first.triangle_start, first.position_start + 64 * 12);
        assert_eq!(second.position_start, 0);
        assert_eq!(second.triangle_start, first.triangle_start + 128 * 12);
        assert_eq!(tiny.position_start, 0);
        assert_eq!(tiny.triangle_start, second.triangle_start + 36);
        assert_eq!(u64::from(empty.triangle_start), layout.bytes);
        assert_eq!(layout.work, [1, 128, 64, 2292]);
    }

    #[test]
    fn legacy_representation_is_kept_for_unshared_or_large_inputs() {
        for geometry in [
            Geometry {
                triangles: 128,
                vertices: 384,
                indexed: false,
            },
            Geometry {
                triangles: 128,
                vertices: 129,
                indexed: true,
            },
            Geometry {
                triangles: 128,
                vertices: 0,
                indexed: true,
            },
            Geometry {
                triangles: 8,
                vertices: 8,
                indexed: true,
            },
            Geometry {
                triangles: u32::MAX / 3,
                vertices: 16,
                indexed: true,
            },
        ] {
            assert!(layout([geometry].into_iter()).is_none());
        }
    }

    #[test]
    fn relative_offsets_reconstruct_exact_corners_after_copy_relocation() {
        let layout = layout(
            [Geometry {
                triangles: 24,
                vertices: 5,
                indexed: true,
            }]
            .into_iter(),
        )
        .unwrap();
        let payload = &layout.payloads[0];
        let vertex = [0x80000000u32, 0x7f7fffff, 0x1];
        let mut words = vec![0u32; layout.bytes as usize / 4];
        let position = (payload.position_start / 4) as usize;
        words[position..position + 3].copy_from_slice(&vertex);
        let triangle = payload.triangle_start + 23 * 12;
        let clamped = [0u32, 2, 99].map(|i| i.min(4));
        for (corner, index) in clamped.into_iter().enumerate() {
            words[(triangle / 4) as usize + corner] =
                triangle - (payload.position_start + index * 12);
        }
        let base = 4096u32;
        let encoded_triangle = base + (triangle | 1);
        let untagged = encoded_triangle & !1;
        let positions =
            [0, 1, 2].map(|corner| untagged - words[((untagged - base) / 4) as usize + corner]);
        assert_eq!(
            positions,
            [
                base + payload.position_start,
                base + payload.position_start + 24,
                base + payload.position_start + 48
            ]
        );
        let corner = ((positions[0] - base) / 4) as usize;
        assert_eq!(words[corner..corner + 3], vertex);
    }
}
