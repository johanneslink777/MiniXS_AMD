//! Select the reflection shader family and its position-pool ABI together.

use super::{File, ReplacementHash, SourceEntry, load_entry, read_embedded, reads_positions};
use std::collections::HashMap;
use std::sync::OnceLock;

type Files = HashMap<(ReplacementHash, &'static str), File>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Compatibility,
    Optimized,
    Performance,
}

impl Mode {
    fn prefix(self) -> Option<&'static str> {
        match self {
            Self::Compatibility => None,
            Self::Optimized => Some("rdna2-optimized/"),
            Self::Performance => Some("rdna2-performance/"),
        }
    }
}

static MODE: OnceLock<Mode> = OnceLock::new();

fn requested() -> Mode {
    static REQUESTED: OnceLock<Mode> = OnceLock::new();
    *REQUESTED.get_or_init(parse_mode)
}

fn parse_mode() -> Mode {
    let value = std::env::var("LARP_RDNA2_MODE");
    match value.as_deref().map(str::trim) {
        Ok("compatibility" | "") => Mode::Compatibility,
        Ok("optimized") => Mode::Optimized,
        Ok("performance") => Mode::Performance,
        Err(std::env::VarError::NotPresent) if option_env!("MINIXS_RDNA2_DEFAULT") == Some("1") => {
            Mode::Optimized
        }
        Err(std::env::VarError::NotPresent) => Mode::Compatibility,
        other => {
            tracing::warn!(?other, "LARP_RDNA2_MODE unknown; using Compatibility");
            Mode::Compatibility
        }
    }
}

pub(in crate::shader_replace) fn wants_embedded() -> bool {
    requested() != Mode::Compatibility
}

pub(in crate::shader_replace) fn embedded(
    entries: &[(&'static str, &'static [u8])],
) -> Result<(Files, &'static [u8]), String> {
    let mut files = read_embedded(entries)?;
    let mut mode = requested();
    if let Some(prefix) = mode.prefix() {
        match variants(entries, &files, prefix) {
            Ok(made) => {
                for (key, mut replacement) in made {
                    let original = files.get_mut(&key).expect("validated as present");
                    replacement.views = std::mem::take(&mut original.views);
                    replacement.interface = original.interface.take();
                    replacement.heap = original.heap;
                    *original = replacement;
                }
            }
            Err(why) => {
                tracing::warn!(%why, "RDNA2 reflection shader family unavailable; using Compatibility");
                mode = Mode::Compatibility;
            }
        }
    }
    let _ = MODE.set(mode);
    tracing::info!(?mode, "RDNA2 reflection shader mode");
    Ok((
        files,
        mode.prefix().map_or(b"embedded".as_slice(), str::as_bytes),
    ))
}

fn variants(
    entries: &[(&'static str, &'static [u8])],
    base: &Files,
    prefix: &str,
) -> Result<Files, String> {
    let mut variants = Files::new();
    for (name, bytes) in entries {
        let Some(name) = name.strip_prefix(prefix) else {
            continue;
        };
        let (key, variant) = load_entry(&SourceEntry::Embedded { name, bytes })?;
        let Some(original) = base
            .get(&key)
            .filter(|file| reads_positions(file) && file.views.iter().any(|view| view.positions))
        else {
            return Err(format!(
                "the original position-pool shader {name} has no usable interface"
            ));
        };
        if original.bindings.len() != variant.bindings.len()
            || !original
                .bindings
                .iter()
                .all(|binding| variant.bindings.contains(binding))
        {
            return Err(format!("the resource interface differs for {name}"));
        }
        if variants.insert(key, variant).is_some() {
            return Err(format!("duplicate reflection shader {name}"));
        }
    }
    let readers = base.values().filter(|file| reads_positions(file)).count();
    if readers != 6 || variants.len() != readers {
        return Err(format!(
            "loaded {} of six reflection shaders, {readers} original position readers",
            variants.len()
        ));
    }
    Ok(variants)
}

pub(in crate::shader_replace) fn indexed_positions() -> bool {
    MODE.get().is_some_and(|mode| *mode != Mode::Compatibility)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renderer_shader_families_match_the_original_binding_contract() {
        if std::env::var_os("LARP_TEST_EMBEDDED_VARIANTS").is_none() {
            return;
        }
        let directory =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/shader-replace");
        let mut entries = Vec::new();
        for prefix in ["", "rdna2-optimized/", "rdna2-performance/"] {
            for entry in std::fs::read_dir(directory.join(prefix)).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                if path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| matches!(ext, "dxil" | "views" | "interface"))
                {
                    let name = format!("{prefix}{}", entry.file_name().to_str().unwrap());
                    let bytes = std::fs::read(path).unwrap();
                    entries.push((
                        &*Box::leak(name.into_boxed_str()),
                        &*Box::leak(bytes.into_boxed_slice()),
                    ));
                }
            }
        }
        let base = read_embedded(&entries).unwrap();
        for mode in [Mode::Optimized, Mode::Performance] {
            let files = variants(&entries, &base, mode.prefix().unwrap())
                .expect("complete and compatible reflection family");
            assert_eq!(files.len(), 6);
        }
    }
}
