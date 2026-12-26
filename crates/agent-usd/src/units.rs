//! Unit conversion for USD character assets.
//!
//! The importer works in a stage's own units; two characters authored in
//! different units (metres vs centimetres) therefore differ by a factor of 100
//! in their stored coordinates, and a `merge` cannot make them agree. This
//! module rewrites a copy of an asset into a chosen unit: every length-valued
//! number is scaled consistently and the stage's `metersPerUnit` metadata is
//! set to the target, while the rig's topology, joint hierarchy, rest pose,
//! clip structure, skin bindings, blend shape channels and weights stay as
//! they were.
//!
//! What is a length in a character stage:
//!
//! - skeleton `bindTransforms` and `restTransforms` (translation part only);
//! - a `SkelAnimation`'s `translations` (default and every time sample);
//! - mesh `points`, `extent`, `primvars:skel:geomBindTransform` (or
//!   `skel:geomBindTransform`) translation, and blend shape target `offsets`;
//! - any Xformable's `xformOp:translate*` and `xformOp:transform` translation.
//!
//! Rotations, scales, normals, joint indices/weights and blend shape weights
//! are dimensionless and are left untouched. Scaling a transform's translation
//! while leaving its linear part alone is exact for a uniform change of units:
//! if both the child and parent spaces are multiplied by `s`, the local matrix
//! `p -> p * A + t` becomes `p' -> p' * A + s * t`.
//!
//! The output is written from a flattened copy of the source stage, so
//! references, sublayers and variants are resolved first and the converted
//! asset stands alone.

use std::path::Path;

use openusd::gf;
use openusd::sdf::{self, Value as SdfValue};

use crate::{ImportError, Stage};

/// The `metersPerUnit` USD assumes when a stage authors none.
pub const USD_DEFAULT_METERS_PER_UNIT: f64 = 0.01;

/// What a stage says about its units.
#[derive(Clone, Debug, PartialEq)]
pub struct Units {
    /// Metres per stage unit (`metersPerUnit`), or the USD default (0.01).
    pub meters_per_unit: f64,
    /// Whether the source layer authored `metersPerUnit` itself.
    pub authored: bool,
    /// The stage's `upAxis`, if it has one.
    pub up_axis: Option<String>,
}

/// One unit conversion, as performed by [`convert`].
#[derive(Clone, Debug)]
pub struct Conversion {
    /// The source stage's `metersPerUnit`.
    pub from_meters_per_unit: f64,
    /// The target stage's `metersPerUnit`.
    pub to_meters_per_unit: f64,
    /// The factor every length-valued number was multiplied by
    /// (`from / to`).
    pub scale: f64,
    /// How many length-valued attributes were rewritten.
    pub attributes_scaled: usize,
    /// How many attribute values (defaults plus time samples) were scaled.
    pub values_scaled: usize,
    /// The output stage's units, as read back.
    pub units: Units,
    /// Length-named attributes whose value type this converter does not know
    /// and left untouched.
    pub skipped: Vec<String>,
}

/// Read a stage's unit metadata.
pub fn read(stage: &Stage) -> Result<Units, ImportError> {
    let authored = layer_field(stage, "metersPerUnit")
        .and_then(|value| value.get::<f64>());
    let meters_per_unit = match authored {
        Some(value) => value,
        None => stage
            .inner()
            .stage_metadata("metersPerUnit")
            .map_err(usd)?
            .and_then(|value| value.get::<f64>())
            .unwrap_or(USD_DEFAULT_METERS_PER_UNIT),
    };
    let up_axis = layer_field(stage, "upAxis")
        .or_else(|| stage.inner().stage_metadata("upAxis").ok().flatten())
        .and_then(|value| value.as_str().map(str::to_owned));
    Ok(Units {
        meters_per_unit,
        authored: authored.is_some(),
        up_axis,
    })
}

/// A human name for a `metersPerUnit` value: `metres (m)`, `centimetres (cm)`,
/// and so on, or `0.05 m per unit` for anything else.
pub fn name(meters_per_unit: f64) -> String {
    for (value, name) in [
        (1.0, "metres (m)"),
        (0.01, "centimetres (cm)"),
        (0.001, "millimetres (mm)"),
        (0.0254, "inches (in)"),
        (0.3048, "feet (ft)"),
        (0.9144, "yards (yd)"),
        (1000.0, "kilometres (km)"),
    ] {
        if (meters_per_unit - value).abs() <= value.abs() * 1.0e-9 {
            return name.to_owned();
        }
    }
    format!("{meters_per_unit} m per unit")
}

/// Convert `source` into `output` at `target_meters_per_unit`.
///
/// `source` is never modified. `output` must be a different path; its parent
/// directory is created if needed. The conversion is a copy with values and
/// metadata rewritten — the returned [`Conversion`] records the factor and
/// what was touched.
pub fn convert(
    source: impl AsRef<Path>,
    output: impl AsRef<Path>,
    target_meters_per_unit: f64,
) -> Result<Conversion, ImportError> {
    let source = source.as_ref();
    let output = output.as_ref();
    if !(target_meters_per_unit.is_finite() && target_meters_per_unit > 0.0) {
        return Err(ImportError::Usd(format!(
            "target metersPerUnit must be a positive finite number, not {target_meters_per_unit}"
        )));
    }
    if same_path(source, output) {
        return Err(ImportError::Usd(format!(
            "the output {} must differ from the input {}; the source is never written",
            output.display(),
            source.display()
        )));
    }
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            ImportError::Usd(format!(
                "could not create {}: {error}",
                parent.display()
            ))
        })?;
    }

    let stage = Stage::open(source)?;
    let before = read(&stage)?;
    let scale = before.meters_per_unit / target_meters_per_unit;
    let same_extension = extension(source) == extension(output) && !extension(output).is_empty();
    let identity = (scale - 1.0).abs() <= 1.0e-12;
    let source_dir = source.parent().unwrap_or_else(|| Path::new("."));
    let output_dir = output.parent().unwrap_or_else(|| Path::new("."));
    let texture_prefix = source
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();

    if identity && same_extension {
        // Nothing changes length: keep the source's bytes and only make sure
        // the metadata names the target unit.
        std::fs::copy(source, output).map_err(|error| {
            ImportError::Usd(format!(
                "could not copy {} to {}: {error}",
                source.display(),
                output.display()
            ))
        })?;
        if !(before.authored && (before.meters_per_unit - target_meters_per_unit).abs() <= 1.0e-12) {
            write_meters_per_unit(output, target_meters_per_unit)?;
        }
        if output_dir != source_dir {
            let identifier = output.to_string_lossy().into_owned();
            let mut layer = sdf::Layer::open(&identifier).map_err(usd)?;
            let changed = crate::textures::relocate_textures(
                &mut layer,
                source_dir,
                output_dir,
                &texture_prefix,
            )?;
            if changed > 0 {
                layer.save().map_err(usd)?;
            }
        }
        let reopened = Stage::open(output)?;
        return Ok(Conversion {
            from_meters_per_unit: before.meters_per_unit,
            to_meters_per_unit: target_meters_per_unit,
            scale,
            attributes_scaled: 0,
            values_scaled: 0,
            units: read(&reopened)?,
            skipped: Vec::new(),
        });
    }

    // Flatten first: every composed opinion lands in one layer, so rewriting a
    // value cannot leave a weaker sample or a reference behind.
    let mut flattened = stage.inner().flatten().map_err(usd)?;

    let mut updates: Vec<(sdf::Path, Option<SdfValue>, Vec<(f64, SdfValue)>)> = Vec::new();
    let mut skipped = Vec::new();
    let mut attributes_scaled = 0usize;
    let mut values_scaled = 0usize;
    if !identity {
        let paths = flattened.data().spec_paths();
        for path in paths {
            if flattened.data().spec_type(&path) != Some(sdf::SpecType::Attribute) {
                continue;
            }
            let Some((_prim, property)) = path.split_property() else {
                continue;
            };
            let Some(kind) = length_kind(property) else {
                continue;
            };
            let spec = flattened
                .attribute(&path)
                .map_err(|error| ImportError::Usd(error.to_string()))?;
            let Some(spec) = spec else {
                continue;
            };
            let default = spec.default();
            let samples = spec.time_samples().unwrap_or_default();
            if default.is_none() && samples.is_empty() {
                continue;
            }
            let mut new_default = None;
            let mut new_samples = Vec::with_capacity(samples.len());
            let mut any = false;
            let mut unknown = false;
            if let Some(value) = default {
                match scale_value(value, kind, scale) {
                    Some(scaled) => {
                        new_default = Some(scaled);
                        any = true;
                        values_scaled += 1;
                    }
                    None => unknown = true,
                }
            }
            for (time, value) in samples {
                match scale_value(value, kind, scale) {
                    Some(scaled) => {
                        new_samples.push((time, scaled));
                        any = true;
                        values_scaled += 1;
                    }
                    None => unknown = true,
                }
            }
            if unknown {
                skipped.push(path.as_str().to_owned());
            }
            if any {
                attributes_scaled += 1;
                updates.push((path, new_default, new_samples));
            }
        }
    }

    flattened
        .edit(|edit| {
            for (path, default, samples) in &updates {
                let Some(mut spec) = edit
                    .attribute_mut(path.clone())
                    .ok()
                    .flatten()
                else {
                    continue;
                };
                if let Some(value) = default {
                    spec.set_default(value.clone())?;
                }
                for (time, value) in samples {
                    spec.set_time_sample(*time, value.clone())?;
                }
            }
            let mut root = edit.pseudo_root_mut()?;
            root.set("metersPerUnit", SdfValue::Double(target_meters_per_unit));
            Ok(())
        })
        .map_err(|error| ImportError::Usd(error.to_string()))?;

    crate::textures::relocate_textures(
        &mut flattened,
        source_dir,
        output_dir,
        &texture_prefix,
    )?;
    let destination = output.to_string_lossy().into_owned();
    flattened
        .export(&destination)
        .map_err(|error| ImportError::Usd(error.to_string()))?;

    let reopened = Stage::open(output)?;
    let after = read(&reopened)?;
    Ok(Conversion {
        from_meters_per_unit: before.meters_per_unit,
        to_meters_per_unit: target_meters_per_unit,
        scale,
        attributes_scaled,
        values_scaled,
        units: after,
        skipped,
    })
}

/// What kind of length a property name carries, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LengthKind {
    /// A 3-vector or array of 3-vectors, scaled component-wise.
    Vector,
    /// A 4×4 transform or array of them, only its translation scaled.
    Transform,
}

fn length_kind(name: &str) -> Option<LengthKind> {
    let name = name.rsplit('.').next().unwrap_or(name);
    if name == "xformOp:translate" || name.starts_with("xformOp:translate:") {
        return Some(LengthKind::Vector);
    }
    if name == "xformOp:transform" || name.starts_with("xformOp:transform:") {
        return Some(LengthKind::Transform);
    }
    let simple = name.rsplit(':').next().unwrap_or(name);
    match simple {
        "translations" | "points" | "offsets" | "extent" => Some(LengthKind::Vector),
        "bindTransforms" | "restTransforms" | "geomBindTransform" => Some(LengthKind::Transform),
        _ => None,
    }
}

/// Scale one length-valued attribute value. `None` means the value's type is
/// not one this converter scales.
fn scale_value(value: SdfValue, kind: LengthKind, factor: f64) -> Option<SdfValue> {
    let f32_factor = factor as f32;
    let scaled = |value: f64| value * factor;
    match (kind, value) {
        (LengthKind::Vector, SdfValue::Vec3f(v)) => Some(SdfValue::Vec3f(gf::Vec3f {
            x: v.x * f32_factor,
            y: v.y * f32_factor,
            z: v.z * f32_factor,
        })),
        (LengthKind::Vector, SdfValue::Vec3d(v)) => Some(SdfValue::Vec3d(gf::Vec3d {
            x: scaled(v.x),
            y: scaled(v.y),
            z: scaled(v.z),
        })),
        (LengthKind::Vector, SdfValue::Vec3h(v)) => Some(SdfValue::Vec3h(gf::Vec3h {
            x: gf::f16::from_f32(v.x.to_f32() * f32_factor),
            y: gf::f16::from_f32(v.y.to_f32() * f32_factor),
            z: gf::f16::from_f32(v.z.to_f32() * f32_factor),
        })),
        (LengthKind::Vector, SdfValue::Vec3fVec(values)) => Some(SdfValue::Vec3fVec(
            values
                .into_iter()
                .map(|v| gf::Vec3f {
                    x: v.x * f32_factor,
                    y: v.y * f32_factor,
                    z: v.z * f32_factor,
                })
                .collect(),
        )),
        (LengthKind::Vector, SdfValue::Vec3dVec(values)) => Some(SdfValue::Vec3dVec(
            values
                .into_iter()
                .map(|v| gf::Vec3d {
                    x: scaled(v.x),
                    y: scaled(v.y),
                    z: scaled(v.z),
                })
                .collect(),
        )),
        (LengthKind::Vector, SdfValue::Vec3hVec(values)) => Some(SdfValue::Vec3hVec(
            values
                .into_iter()
                .map(|v| gf::Vec3h {
                    x: gf::f16::from_f32(v.x.to_f32() * f32_factor),
                    y: gf::f16::from_f32(v.y.to_f32() * f32_factor),
                    z: gf::f16::from_f32(v.z.to_f32() * f32_factor),
                })
                .collect(),
        )),
        (LengthKind::Transform, SdfValue::Matrix4d(matrix)) => {
            Some(SdfValue::Matrix4d(scale_matrix(matrix, factor)))
        }
        (LengthKind::Transform, SdfValue::Matrix4dVec(matrices)) => {
            Some(SdfValue::Matrix4dVec(
                matrices
                    .into_iter()
                    .map(|matrix| scale_matrix(matrix, factor))
                    .collect(),
            ))
        }
        _ => None,
    }
}

/// A row-major USD transform's translation lives in the last row
/// (`m[12..=14]`); scaling both the child and parent space by `s` scales that
/// translation by `s` and leaves the linear part alone.
fn scale_matrix(mut matrix: gf::Matrix4d, factor: f64) -> gf::Matrix4d {
    matrix.0[12] *= factor;
    matrix.0[13] *= factor;
    matrix.0[14] *= factor;
    matrix
}

fn layer_field(stage: &Stage, key: &str) -> Option<SdfValue> {
    stage
        .inner()
        .root_layer()
        .pseudo_root()
        .and_then(|root| root.field(key).ok().flatten())
}

/// Author `metersPerUnit` into an existing single-layer stage in place.
fn write_meters_per_unit(path: &Path, target: f64) -> Result<(), ImportError> {
    let identifier = path.to_string_lossy().into_owned();
    let mut layer = sdf::Layer::open(&identifier).map_err(usd)?;
    layer
        .edit(|edit| {
            let mut root = edit.pseudo_root_mut()?;
            root.set("metersPerUnit", SdfValue::Double(target));
            Ok(())
        })
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    layer
        .save()
        .map_err(|error| ImportError::Usd(error.to_string()))
}

fn same_path(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

fn usd(error: impl std::fmt::Display) -> ImportError {
    ImportError::Usd(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::CharacterScene;

    fn fixture() -> (PathBuf, PathBuf) {
        let directory = std::env::temp_dir().join(format!(
            "agent-usd-units-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&directory).expect("temp directory");
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/skin_character.usda");
        (directory, source)
    }

    fn world_bone_z(stage: &Stage) -> f32 {
        let scene = CharacterScene::import(stage).expect("import");
        let pose = scene.evaluate(0, 0.0);
        pose.world[1].w_axis.z
    }

    /// Converting metres to centimetres scales every length in the skeleton,
    /// clip and mesh (by 100) and sets `metersPerUnit`; the rig's structure is
    /// untouched.
    #[test]
    fn metres_to_centimetres_scales_the_world_and_the_clip() {
        let (directory, source) = fixture();
        let output = directory.join("centimetres.usdc");
        let conversion = convert(&source, &output, 0.01).expect("convert");

        assert!((conversion.scale - 100.0).abs() < 1.0e-9, "{}", conversion.scale);
        assert!(conversion.attributes_scaled > 0);
        assert!(conversion.skipped.is_empty(), "{:?}", conversion.skipped);
        assert!((conversion.units.meters_per_unit - 0.01).abs() < 1.0e-12);
        assert!(conversion.units.authored);

        let stage = Stage::open(&output).expect("open");
        let scene = CharacterScene::import(&stage).expect("import");
        assert_eq!(scene.skeletons.len(), 1);
        assert_eq!(scene.skeletons[0].joints, vec!["Root", "Root/Bone"]);
        assert_eq!(scene.skeletons[0].parents, vec![-1, 0]);
        assert_eq!(scene.meshes.len(), 1);
        assert_eq!(scene.meshes[0].positions.len(), 8);
        assert_eq!(scene.meshes[0].indices.len(), 36);
        assert!((scene.meshes[0].positions[0][0] + 100.0).abs() < 1.0e-3);
        assert!((scene.skeletons[0].bind[1].w_axis.z - 100.0).abs() < 1.0e-4);
        assert!((scene.skeletons[0].rest_local[1].w_axis.z - 100.0).abs() < 1.0e-4);
        let clip = &scene.clips[0];
        let translation = clip.tracks[1].translations.values[0];
        assert!((translation[2] - 100.0).abs() < 1.0e-3, "{translation:?}");
        // Rotations are unchanged: the 90 degree part at t=10 stays.
        let rotation = clip.tracks[1].rotations.values[1];
        assert!((rotation[3].abs() - 0.70710678).abs() < 1.0e-5, "{rotation:?}");
        assert!((world_bone_z(&stage) - 100.0).abs() < 1.0e-3);

        // And back to metres: the world and every length return.
        let back = directory.join("metres.usdc");
        let reverse = convert(&output, &back, 1.0).expect("reverse");
        assert!((reverse.scale - 0.01).abs() < 1.0e-12);
        assert!((reverse.units.meters_per_unit - 1.0).abs() < 1.0e-12);
        let stage = Stage::open(&back).expect("open back");
        let scene = CharacterScene::import(&stage).expect("import back");
        assert!((scene.meshes[0].positions[0][0] + 1.0).abs() < 1.0e-4);
        assert!((scene.skeletons[0].bind[1].w_axis.z - 1.0).abs() < 1.0e-5);
        assert!((world_bone_z(&stage) - 1.0).abs() < 1.0e-4);

        std::fs::remove_dir_all(&directory).ok();
    }

    /// Converting to the unit an asset already uses changes nothing: the
    /// scene is identical and no value is rewritten.
    #[test]
    fn converting_to_the_same_unit_is_a_passthrough() {
        let (directory, source) = fixture();
        let output = directory.join("same.usda");
        let conversion = convert(&source, &output, 1.0).expect("convert");
        assert_eq!(conversion.attributes_scaled, 0);
        assert_eq!(conversion.values_scaled, 0);
        assert!((conversion.scale - 1.0).abs() < 1.0e-12);
        let original = CharacterScene::import(&Stage::open(&source).expect("open")).expect("import");
        let converted = CharacterScene::import(&Stage::open(&output).expect("open")).expect("import");
        assert_eq!(original.skeletons[0].bind, converted.skeletons[0].bind);
        assert_eq!(original.clips[0].tracks[0].translations.values, converted.clips[0].tracks[0].translations.values);
        assert_eq!(original.meshes[0].positions, converted.meshes[0].positions);
        std::fs::remove_dir_all(&directory).ok();
    }

    /// A blend shape target's offsets are lengths too, and its point indices
    /// and channel weights are not.
    #[test]
    fn blend_shape_offsets_scale_but_weights_do_not() {
        let directory = std::env::temp_dir().join(format!(
            "agent-usd-units-blendshape-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&directory).expect("temp directory");
        let source = directory.join("shape.usda");
        std::fs::write(
            &source,
            r#"#usda 1.0
(
    metersPerUnit = 1
    upAxis = "Z"
)
def SkelRoot "Character" (
    prepend apiSchemas = ["SkelBindingAPI"]
)
{
    rel skel:animationSource = </Character/Anim>
    def Skeleton "Rig"
    {
        uniform token[] joints = ["Root"]
        uniform matrix4d[] bindTransforms = [((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))]
        uniform matrix4d[] restTransforms = [((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))]
    }
    def SkelAnimation "Anim"
    {
        uniform token[] joints = ["Root"]
        float3[] translations = [(0, 0, 0)]
        quatf[] rotations = [(1, 0, 0, 0)]
        half3[] scales = [(1, 1, 1)]
        token[] blendShapes = ["smile"]
        float[] blendShapeWeights = [0.25]
    }
    def Mesh "Body" (
        prepend apiSchemas = ["SkelBindingAPI"]
    )
    {
        rel skel:skeleton = </Character/Rig>
        uniform token[] skel:blendShapes = ["smile"]
        rel skel:blendShapeTargets = [</Character/Body/Smile>]
        point3f[] points = [(1, 2, 3), (4, 5, 6), (7, 8, 9)]
        int[] faceVertexCounts = [3]
        int[] faceVertexIndices = [0, 1, 2]
        int[] primvars:skel:jointIndices = [0, 0, 0]
        float[] primvars:skel:jointWeights = [1, 1, 1]
        def BlendShape "Smile"
        {
            int[] pointIndices = [0]
            vector3f[] offsets = [(0.1, 0.2, 0.3)]
        }
    }
}
"#,
        )
        .expect("write fixture");
        let output = directory.join("shape-cm.usdc");
        let conversion = convert(&source, &output, 0.01).expect("convert");
        assert!(conversion.skipped.is_empty(), "{:?}", conversion.skipped);
        let scene = CharacterScene::import(&Stage::open(&output).expect("open")).expect("import");
        let mesh = &scene.meshes[0];
        assert_eq!(
            mesh.positions,
            vec![[100.0, 200.0, 300.0], [400.0, 500.0, 600.0], [700.0, 800.0, 900.0]]
        );
        assert_eq!(mesh.blend_shapes.len(), 1);
        assert_eq!(mesh.blend_shapes[0].point_indices, vec![0]);
        let offsets = mesh.blend_shapes[0].offsets[0];
        for (got, want) in offsets.into_iter().zip([10.0f32, 20.0, 30.0]) {
            assert!((got - want).abs() < 1.0e-4, "offset {offsets:?}");
        }
        let weights = scene.channel_weights(0, 0.0);
        assert_eq!(weights, vec![0.25], "weights are not lengths");
        std::fs::remove_dir_all(&directory).ok();
    }
}
