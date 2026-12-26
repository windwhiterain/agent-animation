//! Combining assets into one stage.
//!
//! A baked output with more than one character is built from the first
//! character's asset by copying each further asset's prims into the same root
//! layer under a new top-level prim named after its `import` node. The source
//! is flattened first, so references and sublayers travel with it, and every
//! embedded namespace path is re-rooted through the new prefix: a skeleton's
//! `skel:animationSource`, a mesh's `skel:skeleton`, blend-shape targets and
//! the rest stay pointing at the copied prims.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use openusd::sdf::{self, CopyChildren, CopyValue, SpecType, Specifier};
use openusd::usd::PrimPredicate;

use crate::{ImportError, Stage};

/// Write a copy of `asset` at `output`, in the format `output`'s extension
/// names. A copy that keeps the extension is a plain file copy (the root layer
/// stays exactly as shipped); changing `.usda`/`.usdc`/`.usd` flattens the
/// composed asset and exports the root layer in the target format.
pub fn copy_asset(
    asset: impl AsRef<Path>,
    output: impl AsRef<Path>,
) -> Result<(), ImportError> {
    let asset = asset.as_ref();
    let output = output.as_ref();
    let extension = |path: &Path| {
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default()
    };
    let source_dir = asset.parent().unwrap_or_else(|| Path::new("."));
    let output_dir = output.parent().unwrap_or_else(|| Path::new("."));
    let prefix = asset
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    if extension(asset) == extension(output) && !extension(output).is_empty() {
        std::fs::copy(asset, output).map_err(|error| {
            ImportError::Usd(format!(
                "could not copy {} to {}: {error}",
                asset.display(),
                output.display()
            ))
        })?;
        let identifier = output.to_string_lossy().into_owned();
        let mut layer = sdf::Layer::open(&identifier)
            .map_err(|error| ImportError::Usd(error.to_string()))?;
        let changed = crate::textures::relocate_textures(&mut layer, source_dir, output_dir, &prefix)?;
        if changed > 0 {
            layer
                .save()
                .map_err(|error| ImportError::Usd(error.to_string()))?;
        }
        return Ok(());
    }
    let stage = Stage::open(asset)?;
    let mut flattened = stage
        .inner()
        .flatten()
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    crate::textures::relocate_textures(&mut flattened, source_dir, output_dir, &prefix)?;
    let destination = output.to_string_lossy().into_owned();
    flattened
        .export(&destination)
        .map_err(|error| ImportError::Usd(error.to_string()))
}

/// Copy every prim of `asset` into the root layer of `target`, under a new
/// top-level `Xform` prim named after `name` (sanitized to a USD identifier and
/// suffixed when that name is already taken). Returns the prefix prim path, for
/// example `/b`; a copied prim `/Z_UP/Armature` then sits at
/// `/b/Z_UP/Armature`.
///
/// The source is composed and flattened before the copy, so the result stands
/// alone. Internal relationship targets, attribute connections, inherits and
/// internal references among the copied top-level prims are re-rooted under
/// the prefix; external arcs are left as they were.
pub fn append_asset(
    target: impl AsRef<Path>,
    asset: impl AsRef<Path>,
    name: &str,
) -> Result<String, ImportError> {
    let target = target.as_ref();
    let asset = asset.as_ref();

    let existing = root_prim_names(target)?;
    let base = sanitize_identifier(name);
    let mut candidate = base.clone();
    let mut suffix = 2usize;
    while existing.contains(&candidate) {
        candidate = format!("{base}_{suffix}");
        suffix += 1;
    }
    let prefix_text = format!("/{candidate}");
    let prefix = sdf::path(&prefix_text).map_err(|error| ImportError::Usd(error.to_string()))?;

    // Compose and flatten the source so references and sublayers come along.
    let source = Stage::open(asset)?;
    let flattened = source
        .inner()
        .flatten()
        .map_err(|error| ImportError::Usd(error.to_string()))?;

    let paths = flattened.data().spec_paths();
    let tops = paths
        .into_iter()
        .filter(|path| {
            path.prim_element_count() == 1
                && flattened.data().spec_type(path) == Some(SpecType::Prim)
        })
        .collect::<Vec<sdf::Path>>();
    if tops.is_empty() {
        return Err(ImportError::Usd(format!(
            "{} has no prims to copy",
            asset.display()
        )));
    }
    let mapping = tops
        .iter()
        .filter_map(|top| {
            let name = top.name()?;
            let destination = sdf::path(format!("{prefix_text}/{name}")).ok()?;
            Some((top.clone(), destination))
        })
        .collect::<Vec<(sdf::Path, sdf::Path)>>();

    let identifier = target.to_string_lossy().into_owned();
    let mut layer = sdf::Layer::open(&identifier)
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    let source_dir = asset.parent().unwrap_or_else(|| Path::new("."));
    let output_dir = target.parent().unwrap_or_else(|| Path::new("."));
    let mut texture_cache: HashMap<std::path::PathBuf, String> = HashMap::new();
    let edit = layer.edit(|edit| {
        sdf::PrimSpec::new(edit.data_mut(), &prefix, Specifier::Def, "Xform")?;
        for (source_root, destination_root) in &mapping {
            let roots = &mapping;
            sdf::copy_spec_with(
                flattened.data(),
                source_root,
                edit.data_mut(),
                destination_root,
                |args| {
                    if let Some(replaced) = crate::textures::relocate_value(
                        args.value,
                        source_dir,
                        output_dir,
                        &candidate,
                        &mut texture_cache,
                    ) {
                        return CopyValue::Replace(replaced);
                    }
                    if args.value.has_embedded_paths() {
                        let remapped = args.value.remap_paths(|path| {
                            for (source_root, destination_root) in roots {
                                if let Some(mapped) =
                                    path.replace_prefix(source_root, destination_root)
                                {
                                    return mapped;
                                }
                            }
                            path.clone()
                        });
                        CopyValue::Replace(remapped)
                    } else {
                        CopyValue::Copy
                    }
                },
                |_| CopyChildren::All,
            )?;
        }
        Ok(())
    });
    edit.map_err(|error| ImportError::Usd(error.to_string()))?;
    layer
        .save()
        .map_err(|error| ImportError::Usd(error.to_string()))?;

    Ok(prefix_text)
}

/// The top-level prim names the stage at `target` currently has, composed.
fn root_prim_names(target: &Path) -> Result<BTreeSet<String>, ImportError> {
    let stage = Stage::open(target)?;
    let mut names = BTreeSet::new();
    stage
        .inner()
        .traverse(PrimPredicate::ALL, |path| {
            if path.prim_element_count() == 1
                && let Some(name) = path.name()
            {
                names.insert(name.to_owned());
            }
        })
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    Ok(names)
}

/// A filename or node id as a USD prim identifier: ASCII letters, digits and
/// underscores, not starting with a digit, non-empty.
fn sanitize_identifier(name: &str) -> String {
    let mut text = String::new();
    for character in name.chars() {
        if character.is_ascii_alphanumeric() || character == '_' {
            text.push(character);
        } else {
            text.push('_');
        }
    }
    if text.is_empty() {
        text.push_str("Character");
    }
    if text
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_digit())
    {
        text.insert(0, '_');
    }
    if !sdf::Path::is_valid_identifier(&text) {
        // Defensive: characters outside ASCII can survive the loop above only
        // if the identifier rules reject them.
        let cleaned = text
            .chars()
            .filter(|character| character.is_ascii_alphanumeric() || *character == '_')
            .collect::<String>();
        return if cleaned.is_empty() {
            "Character".to_owned()
        } else {
            cleaned
        };
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CharacterScene;

    fn copy_fixture() -> (std::path::PathBuf, std::path::PathBuf) {
        let directory = std::env::temp_dir().join(format!(
            "agent-usd-assemble-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&directory).expect("temp directory");
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/skin_character.usda");
        let target = directory.join("base.usda");
        std::fs::copy(&source, &target).expect("copy the fixture");
        (directory, target)
    }

    /// A second copy of the asset stands beside the first as its own skeleton,
    /// clip and mesh, with every binding re-rooted under the prefix.
    #[test]
    fn appending_an_asset_adds_its_rig_clip_and_meshes_under_a_prefix() {
        let (directory, target) = copy_fixture();
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/skin_character.usda");
        let prefix = append_asset(&target, &source, "b").expect("append");
        assert_eq!(prefix, "/b");

        let stage = Stage::open(&target).expect("open the combined stage");
        let scene = CharacterScene::import(&stage).expect("import the combined stage");
        assert_eq!(scene.skeletons.len(), 2);
        assert_eq!(scene.clips.len(), 2);
        assert_eq!(scene.meshes.len(), 2);
        assert_eq!(scene.skeletons[0].path, "/Character/Rig");
        assert_eq!(scene.skeletons[1].path, "/b/Character/Rig");
        assert_eq!(scene.clips[0].path, "/Character/Anim");
        assert_eq!(scene.clips[1].path, "/b/Character/Anim");
        assert_eq!(scene.meshes[0].path, "/Character/Body");
        assert_eq!(scene.meshes[1].path, "/b/Character/Body");
        assert_eq!(scene.meshes[0].skin.skeleton, 0);
        assert_eq!(scene.meshes[1].skin.skeleton, 1);
        assert!(scene.clip_maps[0].is_some());
        assert!(scene.clip_maps[1].is_some());

        // Both skeletons evaluate, and each reads its own clip.
        for skeleton in 0..2 {
            let pose = scene.evaluate(skeleton, 10.0);
            assert_eq!(pose.world.len(), 2);
            assert!(pose.world[1].w_axis.truncate().is_finite());
        }

        // A taken name is suffixed rather than overwriting the first copy.
        let second = append_asset(&target, &source, "b").expect("append again");
        assert_eq!(second, "/b_2");
        let stage = Stage::open(&target).expect("reopen");
        let scene = CharacterScene::import(&stage).expect("re-import");
        assert_eq!(scene.skeletons.len(), 3);
        assert_eq!(scene.meshes.len(), 3);

        std::fs::remove_dir_all(&directory).ok();
    }

    /// Flattening a textured asset into another extension copies its image
    /// maps beside the output and rewrites the material's asset paths.
    #[test]
    fn copying_a_textured_asset_across_extensions_relocates_its_textures() {
        let directory = std::env::temp_dir().join(format!(
            "agent-usd-assemble-textures-{}",
            std::process::id()
        ));
        std::fs::remove_dir_all(&directory).ok();
        std::fs::create_dir_all(&directory).expect("temp directory");
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/khronos/Fox/Fox.walk.usdc");
        let target = directory.join("Fox.walk.usda");
        copy_asset(&source, &target).expect("flattened copy");
        let stage = Stage::open(&target).expect("open the flattened stage");
        let scene = CharacterScene::import(&stage).expect("import the flattened stage");
        let texture = scene.meshes[0]
            .material
            .as_ref()
            .and_then(|material| material.base_color_texture.as_ref())
            .expect("the flattened stage keeps its material texture");
        let path = std::path::Path::new(&texture.path);
        assert!(path.is_file(), "texture {} was not copied", path.display());
        let canonical_path = path.canonicalize().expect("texture canonicalises");
        let canonical_directory = directory.canonicalize().expect("directory canonicalises");
        assert!(
            canonical_path.starts_with(&canonical_directory),
            "texture {} should live beside the output",
            path.display()
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    /// A copy into a different extension flattens and re-encodes the asset, so
    /// a `.usda` fixture can be the base of a `.usdc` output.
    #[test]
    fn copying_an_asset_across_extensions_keeps_its_scene() {
        let (directory, _) = copy_fixture();
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/skin_character.usda");
        let target = directory.join("converted.usdc");
        copy_asset(&source, &target).expect("converted copy");
        assert!(
            std::fs::metadata(&target).expect("the copy exists").len() > 0,
            "the converted copy is empty"
        );
        let stage = Stage::open(&target).expect("open the converted stage");
        let scene = CharacterScene::import(&stage).expect("import the converted stage");
        assert_eq!(scene.skeletons.len(), 1);
        assert_eq!(scene.clips.len(), 1);
        assert_eq!(scene.meshes.len(), 1);
        assert_eq!(scene.skeletons[0].path, "/Character/Rig");
        assert_eq!(scene.evaluate(0, 10.0).world.len(), 2);

        std::fs::remove_dir_all(&directory).ok();
    }
}
