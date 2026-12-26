//! Keeping base-colour texture references valid when a stage is copied,
//! flattened, converted or merged into another directory.
//!
//! USD stores a texture file as an asset path relative to the layer that
//! authored it. A `run --out` copy or a `units` conversion writes the stage
//! somewhere else, so the relative path would point at nothing. These helpers
//! resolve each existing image asset against the source stage's directory,
//! copy it beside the output (under `textures/`, prefixed when stages are
//! merged), and rewrite the output's asset path to be relative to the output
//! directory — which keeps working from any current working directory.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use openusd::sdf::{self, Value as SdfValue};

use crate::ImportError;

fn image_extension(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("png" | "jpg" | "jpeg")
    )
}

fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
}

fn asset_string(value: &SdfValue) -> Option<&str> {
    match value {
        SdfValue::AssetPath(asset) => Some(asset.asset_path()),
        _ => None,
    }
}

fn relative_string(from: &Path, to: &Path) -> Option<String> {
    let from = normalize(from);
    let to = normalize(to);
    let from_components = from.components().collect::<Vec<_>>();
    let to_components = to.components().collect::<Vec<_>>();
    if from_components.first() != to_components.first() {
        return None;
    }
    let mut common = 0;
    while common < from_components.len()
        && common < to_components.len()
        && from_components[common] == to_components[common]
    {
        common += 1;
    }
    let mut parts: Vec<String> = (common..from_components.len())
        .map(|_| "..".to_owned())
        .collect();
    for component in &to_components[common..] {
        parts.push(component.as_os_str().to_string_lossy().into_owned());
    }
    Some(parts.join("/"))
}

/// Resolve one authored asset path and, when it is an existing image, make a
/// copy reachable from `output_dir` and return the new relative asset path.
pub(crate) fn relocate_asset(
    authored: &str,
    source_dir: &Path,
    output_dir: &Path,
    prefix: &str,
    cache: &mut HashMap<PathBuf, String>,
) -> Option<String> {
    if authored.is_empty() {
        return None;
    }
    let source = if Path::new(authored).is_absolute() {
        normalize(Path::new(authored))
    } else {
        normalize(&source_dir.join(authored))
    };
    if !source.is_file() || !image_extension(&source) {
        return None;
    }
    let canonical_source = source.canonicalize().unwrap_or_else(|_| source.clone());
    if let Some(existing) = cache.get(&canonical_source) {
        return Some(existing.clone());
    }
    let output = normalize(output_dir);
    let output_absolute = if output.is_absolute() {
        output.clone()
    } else {
        std::env::current_dir()
            .map(|directory| normalize(&directory.join(&output)))
            .unwrap_or(output.clone())
    };
    if let Ok(relative) = canonical_source.strip_prefix(&output_absolute)
        && let Some(relative) = relative_string(Path::new("."), relative)
    {
        cache.insert(canonical_source, relative.clone());
        return Some(relative);
    }

    let textures = output_dir.join("textures");
    if std::fs::create_dir_all(&textures).is_err() {
        return None;
    }
    let file_name = source
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "texture.png".to_owned());
    let stem = Path::new(&file_name)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "texture".to_owned());
    let extension = Path::new(&file_name)
        .extension()
        .map(|extension| extension.to_string_lossy().into_owned())
        .unwrap_or_else(|| "png".to_owned());
    let base = if prefix.is_empty() {
        stem.clone()
    } else {
        format!("{prefix}_{stem}")
    };
    let mut name = format!("{base}.{extension}");
    let mut attempt = 2usize;
    while textures.join(&name).exists() {
        let existing = textures.join(&name);
        let same = std::fs::metadata(&existing)
            .map(|meta| meta.len() == std::fs::metadata(&source).map(|m| m.len()).unwrap_or(u64::MAX))
            .unwrap_or(false)
            && std::fs::read(&existing).ok() == std::fs::read(&source).ok();
        if same {
            break;
        }
        name = format!("{base}_{attempt}.{extension}");
        attempt += 1;
        if attempt > 1000 {
            return None;
        }
    }
    let destination = textures.join(&name);
    if !destination.exists() {
        std::fs::copy(&source, &destination).ok()?;
    }
    let relative = format!("textures/{name}");
    cache.insert(canonical_source, relative.clone());
    Some(relative)
}

/// Rewrite every image asset path in `layer` so it resolves from
/// `output_dir`, copying files that live elsewhere.
pub(crate) fn relocate_textures(
    layer: &mut sdf::Layer,
    source_dir: &Path,
    output_dir: &Path,
    prefix: &str,
) -> Result<usize, ImportError> {
    let paths = layer.data().spec_paths();
    let mut cache = HashMap::new();
    let mut updates = Vec::new();
    for path in paths {
        if layer.data().spec_type(&path) != Some(sdf::SpecType::Attribute) {
            continue;
        }
        let spec = layer
            .attribute(&path)
            .map_err(|error| ImportError::Usd(error.to_string()))?;
        let Some(spec) = spec else {
            continue;
        };
        let Some(value) = spec.default() else {
            continue;
        };
        let Some(authored) = asset_string(&value) else {
            continue;
        };
        if let Some(relative) = relocate_asset(authored, source_dir, output_dir, prefix, &mut cache)
        {
            updates.push((path, SdfValue::AssetPath(sdf::AssetPath::new(relative))));
        }
    }
    let count = updates.len();
    if updates.is_empty() {
        return Ok(0);
    }
    layer
        .edit(|edit| {
            for (path, value) in updates {
                if let Some(mut spec) = edit.attribute_mut(path).ok().flatten() {
                    spec.set_default(value)?;
                }
            }
            Ok(())
        })
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    Ok(count)
}

/// The asset-path rewrite for one copied value (used for `append_asset`).
pub(crate) fn relocate_value(
    value: &SdfValue,
    source_dir: &Path,
    output_dir: &Path,
    prefix: &str,
    cache: &mut HashMap<PathBuf, String>,
) -> Option<SdfValue> {
    let authored = asset_string(value)?;
    relocate_asset(authored, source_dir, output_dir, prefix, cache)
        .map(|relative| SdfValue::AssetPath(sdf::AssetPath::new(relative)))
}
