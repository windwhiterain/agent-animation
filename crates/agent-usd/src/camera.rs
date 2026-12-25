//! Authoring a *camera bone*: a one-joint skeleton whose world transform is a
//! camera, animated by the same clip machinery as every other bone.
//!
//! This module is only the USD side — it lays down a `SkelRoot` holding a
//! single-joint `Skeleton` and a `SkelAnimation`, so the importer, the
//! evaluator, the key authoring and the animation graph all treat the camera
//! exactly as they treat a character's rig. Nothing here knows what a camera
//! *means*: turning the bone's world transform into a view matrix lives above
//! this crate (see `agent-animation`'s `camera` module), the way the rest of
//! the rendering does.
//!
//! A camera bone is recognised by convention: a skeleton with a single joint
//! whose last path component is [`CAMERA_JOINT`]. The rig this module authors
//! also carries a `agent:camera` marker on the skeleton for other tools to
//! read, but detection does not depend on it — the convention is enough, and
//! it survives a re-import without any new field on [`SkeletonDef`].

use openusd::gf;
use openusd::sdf::{self, Value as SdfValue, Variability};
use openusd::usd::TimeCode;

use crate::diagnostics::ImportError;
use crate::{CharacterScene, JointPose, SkeletonDef, Stage};

/// The joint name a camera bone carries. A skeleton with exactly this one
/// joint is a camera bone.
pub const CAMERA_JOINT: &str = "Camera";

/// The marker attribute authored on a camera skeleton, for tools that read the
/// stage directly. Detection uses the joint-name convention, not this.
pub const CAMERA_MARKER: &str = "agent:camera";

/// The prim paths of a camera bone's rig.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraRig {
    /// The `SkelRoot` that scopes the rig.
    pub root: String,
    /// The single-joint `Skeleton`.
    pub skeleton: String,
    /// The `SkelAnimation` that keys the camera bone.
    pub clip: String,
    /// The joint's name within the skeleton (`Camera`).
    pub joint: String,
}

/// Whether a skeleton is a camera bone: one joint, named [`CAMERA_JOINT`].
pub fn is_camera(definition: &SkeletonDef) -> bool {
    definition.joints.len() == 1
        && definition.joints[0].rsplit('/').next() == Some(CAMERA_JOINT)
}

/// The index of the scene's camera skeleton, if it has one.
pub fn find(scene: &CharacterScene) -> Option<usize> {
    scene.skeletons.iter().position(is_camera)
}

/// Author a camera bone under `parent` (a top-level path such as
/// `/CameraRig`), keyed at `times` with `pose`, and re-import `scene` so the
/// new rig is in memory. The root layer is marked authored so a following
/// [`CharacterScene::save`] writes the new prims.
///
/// `pose` is the camera bone's joint-local transform — its world transform,
/// since the skeleton sits at the identity. The bone's local frame is the
/// camera's own: `+X` right, `+Y` up, `-Z` the direction it looks. An empty
/// `times` authors one un-timed value, a camera that holds still for the whole
/// clip; two or more key it across the stretch they name.
///
/// The source asset is never written to by this function alone: it authors
/// into the open stage, and only a `save` persists it. Callers that must keep
/// the original intact copy the asset first, the way `run --out` does.
pub fn create(
    stage: &Stage,
    scene: &mut CharacterScene,
    parent: &str,
    pose: JointPose,
    times: &[f64],
) -> Result<CameraRig, ImportError> {
    if times.iter().any(|time| !time.is_finite()) {
        return Err(ImportError::Time(
            times.iter().copied().find(|t| !t.is_finite()).unwrap_or(0.0),
        ));
    }
    let usd = stage.inner();
    // New prims belong in the file, not the session layer: author at the root.
    usd.set_edit_target(usd.edit_target_root())
        .map_err(|error| ImportError::Usd(error.to_string()))?;

    let root = parent.trim_end_matches('/').to_owned();
    let skeleton = format!("{root}/{CAMERA_JOINT}");
    let clip = format!("{root}/{CAMERA_JOINT}Anim");
    let joint = CAMERA_JOINT.to_owned();


    // The SkelRoot scopes the rig and binds its animation; the binding API is
    // what makes it a UsdSkel root in a viewer.
    let root_prim = usd
        .define_typed_prim(sdf::path(&root).map_err(usd_err)?, "SkelRoot")
        .map_err(usd_err)?;
    root_prim
        .add_applied_schema("SkelBindingAPI")
        .map_err(usd_err)?;

    // The single-joint skeleton, at the identity: the bone's clip keys are its
    // world transform.
    let skeleton_prim = usd
        .define_typed_prim(sdf::path(&skeleton).map_err(usd_err)?, "Skeleton")
        .map_err(usd_err)?;
    uniform(&skeleton_prim, "joints", "token[]", SdfValue::token_vec([joint.clone()]))?;
    let identity = SdfValue::Matrix4dVec(vec![gf::Matrix4d::IDENTITY]);
    uniform(&skeleton_prim, "bindTransforms", "matrix4d[]", identity.clone())?;
    uniform(&skeleton_prim, "restTransforms", "matrix4d[]", identity)?;
    uniform(&skeleton_prim, CAMERA_MARKER, "bool", SdfValue::Bool(true))?;

    // The clip: one joint, translation and rotation keyed at `times`, scale a
    // constant identity.
    let clip_prim = usd
        .define_typed_prim(sdf::path(&clip).map_err(usd_err)?, "SkelAnimation")
        .map_err(usd_err)?;
    uniform(&clip_prim, "joints", "token[]", SdfValue::token_vec([joint.clone()]))?;
    let translation = SdfValue::Vec3fVec(vec![gf::Vec3f {
        x: pose.translation[0] as f32,
        y: pose.translation[1] as f32,
        z: pose.translation[2] as f32,
    }]);
    let rotation = SdfValue::QuatfVec(vec![gf::Quatf {
        w: pose.rotation[0] as f32,
        x: pose.rotation[1] as f32,
        y: pose.rotation[2] as f32,
        z: pose.rotation[3] as f32,
    }]);
    // UsdSkel declares `scales` as half3[]; the schema's type wins over the
    // one asked for, so the value must be halves.
    let scale = SdfValue::Vec3hVec(vec![gf::Vec3h {
        x: gf::f16::from_f32(1.0),
        y: gf::f16::from_f32(1.0),
        z: gf::f16::from_f32(1.0),
    }]);
    keyed(&clip_prim, "translations", "float3[]", &translation, times)?;
    keyed(&clip_prim, "rotations", "quatf[]", &rotation, times)?;
    uniform(&clip_prim, "scales", "half3[]", scale)?;

    // Bind the clip to the rig: `skel:animationSource` on the root inherits to
    // the skeleton, which is how the importer binds it.
    let relationship = usd
        .create_relationship(
            sdf::path(&root)
                .map_err(usd_err)?
                .append_property("skel:animationSource")
                .map_err(usd_err)?,
        )
        .map_err(usd_err)?;
    relationship
        .set_targets([sdf::path(&clip).map_err(usd_err)?])
        .map_err(usd_err)?;

    // Re-import so the new skeleton and clip are in memory, and mark the root
    // layer authored so a save writes the prims this just laid down.
    *scene = CharacterScene::import(stage)?;
    let identifier = usd.root_layer().identifier().to_owned();
    scene.authored_layers.insert(identifier);

    Ok(CameraRig { root, skeleton, clip, joint })
}

/// Author a uniform, non-custom attribute with a default value.
fn uniform(
    prim: &openusd::usd::Prim,
    name: &str,
    type_name: &str,
    value: SdfValue,
) -> Result<(), ImportError> {
    let path = prim
        .path()
        .append_property(name)
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    prim.stage()
        .attribute_builder(path, type_name)
        .custom(false)
        .variability(Variability::Uniform)
        .set(value)
        .build()
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    Ok(())
}

/// Author a varying array attribute, time-sampled at `times` with `value` at
/// each — or one un-timed value when `times` is empty.
fn keyed(
    prim: &openusd::usd::Prim,
    name: &str,
    type_name: &str,
    value: &SdfValue,
    times: &[f64],
) -> Result<(), ImportError> {
    let path = prim
        .path()
        .append_property(name)
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    let mut attribute = prim
        .stage()
        .attribute_builder(path, type_name)
        .custom(false)
        .variability(Variability::Varying)
        .build()
        .map_err(usd_err)?;
    if times.is_empty() {
        attribute.set(value.clone()).map_err(usd_err)?;
        return Ok(());
    }
    for time in times {
        attribute = attribute
            .set_at(value.clone(), Some(TimeCode::new(*time)))
            .map_err(usd_err)?;
    }
    Ok(())
}

/// Any authoring error, as the importer's one error type.
fn usd_err(error: impl std::fmt::Display) -> ImportError {
    ImportError::Usd(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Stage;

    fn copy_asset() -> (std::path::PathBuf, Stage) {
        let directory = std::env::temp_dir().join(format!(
            "agent-usd-camera-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&directory).expect("temp directory");
        let target = directory.join("skin_character.usda");
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/skin_character.usda");
        std::fs::copy(&source, &target).expect("copy the asset");
        let stage = Stage::open(&target).expect("open the copy");
        (directory, stage)
    }

    /// A camera bone imports as a one-joint skeleton bound to its own clip,
    /// beside the character's rig, and evaluates to the pose it was keyed at.
    #[test]
    fn a_camera_bone_imports_and_evaluates_beside_the_character() {
        let (directory, stage) = copy_asset();
        let mut scene = CharacterScene::import(&stage).expect("import");
        assert_eq!(find(&scene), None);
        let character_skeletons = scene.skeletons.len();

        let pose = JointPose {
            translation: [3.0, 4.0, 5.0],
            rotation: [1.0, 0.0, 0.0, 0.0],
            scale: [1.0; 3],
        };
        let rig = create(&stage, &mut scene, "/CameraRig", pose, &[0.0, 10.0]).expect("create");
        assert_eq!(rig.skeleton, "/CameraRig/Camera");
        assert_eq!(rig.clip, "/CameraRig/CameraAnim");

        // The character's rig is untouched; the camera is one more skeleton.
        assert_eq!(scene.skeletons.len(), character_skeletons + 1);
        let camera = find(&scene).expect("the camera bone is found");
        assert!(is_camera(&scene.skeletons[camera]));
        assert_eq!(scene.skeletons[camera].joints, vec!["Camera"]);
        assert_eq!(scene.skeletons[camera].parents, vec![-1]);

        // It evaluates to the keyed world transform at either end.
        for time in [0.0, 5.0, 10.0] {
            let pose = scene.evaluate(camera, time);
            let world = pose.world[0];
            let translation = world.w_axis.truncate();
            assert!(
                (translation - glam::Vec3::new(3.0, 4.0, 5.0)).length() < 1.0e-5,
                "at {time}: {translation:?}"
            );
        }

        // Saving and reopening keeps the camera bone.
        scene.save(&stage).expect("save");
        let reopened = Stage::open(stage.source()).expect("reopen");
        let scene = CharacterScene::import(&reopened).expect("re-import");
        let camera = find(&scene).expect("the camera bone survives a save");
        let world = scene.evaluate(camera, 5.0).world[0];
        assert!(
            (world.w_axis.truncate() - glam::Vec3::new(3.0, 4.0, 5.0)).length() < 1.0e-4
        );

        std::fs::remove_dir_all(&directory).ok();
    }

    /// A camera bone can be keyed through the ordinary authoring path, the way
    /// a character's joint is, and the edit reaches the file.
    #[test]
    fn a_camera_bone_is_keyed_like_any_other_bone() {
        let (directory, stage) = copy_asset();
        let mut scene = CharacterScene::import(&stage).expect("import");
        create(&stage, &mut scene, "/CameraRig", JointPose::IDENTITY, &[0.0, 10.0])
            .expect("create");
        let camera = find(&scene).expect("camera");

        let moved = JointPose {
            translation: [1.0, 2.0, 3.0],
            rotation: [0.5f64.sqrt(), 0.0, 0.0, 0.5f64.sqrt()],
            scale: [1.0; 3],
        };
        let mut updates = std::collections::BTreeMap::new();
        updates.insert("Camera".to_owned(), moved);
        scene
            .set_key(&stage, camera, 5.0, &updates)
            .expect("key the camera");
        scene.save(&stage).expect("save");

        let reopened = Stage::open(stage.source()).expect("reopen");
        let scene = CharacterScene::import(&reopened).expect("re-import");
        let camera = find(&scene).expect("camera");
        let pose = scene.evaluate(camera, 5.0);
        let translation = pose.world[0].w_axis.truncate();
        assert!(
            (translation - glam::Vec3::new(1.0, 2.0, 3.0)).length() < 1.0e-4,
            "{translation:?}"
        );

        std::fs::remove_dir_all(&directory).ok();
    }
}
