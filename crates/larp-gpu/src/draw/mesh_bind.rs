//! Mesh pipelines reuse a copy plan for the translated user-data layout.
//! Root values are read on every dispatch, and resource preparation remains
//! the normal binding path.

use larp_shader::{RootType, emit::UserData};
use std::ops::Range;

pub(crate) enum Word {
    Constants {
        slot: u8,
        src: u32,
        dst: u32,
        len: u32,
    },
    Resolve(UserData),
}

pub(crate) fn plan(words: &[UserData]) -> Vec<Word> {
    let mut copies = Vec::new();
    for &word in words {
        if word.root == RootType::Constants {
            match copies.last_mut() {
                Some(Word::Constants {
                    slot,
                    src,
                    dst,
                    len,
                }) if *slot == word.slot
                    && src.checked_add(*len) == Some(word.dword)
                    && dst.checked_add(*len) == Some(word.index) =>
                {
                    *len += 1;
                }
                _ => copies.push(Word::Constants {
                    slot: word.slot,
                    src: word.dword,
                    dst: word.index,
                    len: 1,
                }),
            }
        } else {
            copies.push(Word::Resolve(word));
        }
    }
    copies
}

pub(super) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::perf_flags::env_bool(
        &ON,
        "LARP_MESH_BIND_FAST",
        "compiled mesh user-data bindings",
    )
}

/// Values the host needs updated for a root parameter. Unknown parameters,
/// including a newly set signature or an indirect write, are set in full.
pub(super) fn dirty(old: Option<&[u32]>, new: &[u32]) -> Range<usize> {
    let Some(old) = old.filter(|old| old.len() == new.len()) else {
        return 0..new.len();
    };
    let Some(first) = old.iter().zip(new).position(|(a, b)| a != b) else {
        return 0..0;
    };
    let unchanged_tail = old[first..]
        .iter()
        .zip(&new[first..])
        .rev()
        .take_while(|(a, b)| a == b)
        .count();
    first..new.len() - unchanged_tail
}

pub(super) fn copy_constants(target: &mut [u32], source: &[u32], first: usize) {
    let source = source.get(first..).unwrap_or_default();
    let valid = target.len().min(source.len());
    target[..valid].copy_from_slice(&source[..valid]);
    target[valid..].fill(0);
}

#[cfg(test)]
mod tests {
    use super::{Word, copy_constants, dirty, plan};
    use larp_shader::{RootType, emit::UserData};

    #[test]
    fn keeps_remaps_and_dynamic_words_in_original_order() {
        let c = |index, slot, dword| UserData {
            index,
            slot,
            dword,
            root: RootType::Constants,
        };
        let dynamic = UserData {
            index: 5,
            slot: 1,
            dword: 0,
            root: RootType::Table,
        };
        let plan = plan(&[c(2, 1, 4), c(3, 1, 5), c(4, 2, 6), dynamic, c(2, 1, 5)]);
        assert!(matches!(plan.as_slice(), [
            Word::Constants { slot: 1, src: 4, dst: 2, len: 2 },
            Word::Constants { slot: 2, src: 6, dst: 4, len: 1 },
            Word::Resolve(word),
            Word::Constants { slot: 1, src: 5, dst: 2, len: 1 },
        ] if *word == dynamic));
    }

    #[test]
    fn missing_words_clear_the_destination() {
        let mut words = [9; 4];
        copy_constants(&mut words, &[5, 6, 7], 1);
        assert_eq!(words, [6, 7, 0, 0]);
        copy_constants(&mut words, &[5, 6], 12);
        assert_eq!(words, [0; 4]);
    }

    #[test]
    fn writes_only_the_interval_needed_to_reconstruct_the_constants() {
        let old = [0, 1, 2, 3];
        for mask in 0..16 {
            let new = std::array::from_fn::<_, 4, _>(|i| old[i] ^ ((mask >> i) & 1));
            let range = dirty(Some(&old), &new);
            let mut result = old;
            result[range.clone()].copy_from_slice(&new[range]);
            assert_eq!(result, new);
        }
        assert_eq!(dirty(Some(&old), &[0, 4, 2, 3]), 1..2);
        assert_eq!(dirty(None, &old), 0..4);
        assert_eq!(dirty(Some(&[0]), &old), 0..4);
    }
}
