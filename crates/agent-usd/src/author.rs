//! Authoring joint keys into the layer that owns a clip, then saving it.
//!
//! Only `openusd` is used here: the edit target is pointed at the layer holding
//! the clip's spec, the whole joint array is re-authored at the requested time
//! with the edited joints replaced, and the layer is saved on request. A key at
//! a time that is not on the clip's existing grid simply becomes a new sample.
//!
//! What is written for the joints an edit does not name is what the scene
//! evaluates at that time — the spline through the imported samples. USD is
//! never asked what a time between two samples looks like: it is a file
//! format here, not an evaluator.

use std::collections::BTreeMap;

use openusd::gf;
use openusd::sdf::{self, Value as SdfValue, ValueTypeName};
use openusd::usd::{Attribute, EditTarget, Stage, TimeCode};

use crate::diagnostics::ImportError;
use crate::spline;
use crate::{CharacterScene, ClipDef, JointPose, LayerId};

/// Components of a joint-local transform, in the order a clip stores them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Component {
    Translations,
    Rotations,
    Scales,
}

impl Component {
    fn attribute(self) -> &'static str {
        match self {
            Self::Translations => "translations",
            Self::Rotations => "rotations",
            Self::Scales => "scales",
        }
    }
}

/// Everything authoring needs to know about one write.
struct Plan {
    poses: Vec<JointPose>,
    original: Vec<JointPose>,
}

/// Which components a write authors.
#[derive(Clone, Copy)]
enum Rule {
    /// Only the components an edited joint actually changes.
    Changed,
    /// Exactly the components named, whether or not the value moved.
    Named(crate::Components),
}

impl Rule {
    fn writes(self, component: Component, plan: &Plan, edits: &BTreeMap<usize, JointPose>) -> bool {
        match self {
            Self::Changed => component_changed(&plan.original, edits, component),
            Self::Named(components) => match component {
                Component::Translations => components.translation,
                Component::Rotations => components.rotation,
                Component::Scales => components.scale,
            },
        }
    }
}

/// Author the joints in `updates` at `time`, writing only the components an
/// edit actually changes.
pub(crate) fn set_key(
    scene: &mut CharacterScene,
    stage: &Stage,
    skeleton: usize,
    time: f64,
    updates: &BTreeMap<String, JointPose>,
) -> Result<LayerId, ImportError> {
    author(scene, stage, skeleton, time, updates, Rule::Changed)
}

/// Author the joints in `updates` at `time`, writing exactly the components
/// `components` names.
pub(crate) fn set_key_components(
    scene: &mut CharacterScene,
    stage: &Stage,
    skeleton: usize,
    time: f64,
    updates: &BTreeMap<String, JointPose>,
    components: crate::Components,
) -> Result<LayerId, ImportError> {
    author(scene, stage, skeleton, time, updates, Rule::Named(components))
}

fn author(
    scene: &mut CharacterScene,
    stage: &Stage,
    skeleton: usize,
    time: f64,
    updates: &BTreeMap<String, JointPose>,
    rule: Rule,
) -> Result<LayerId, ImportError> {
    if !time.is_finite() {
        return Err(ImportError::Time(time));
    }
    let map = scene
        .clip_maps
        .get(skeleton)
        .and_then(|map| map.as_ref())
        .ok_or(ImportError::SkeletonIndex(skeleton))?;
    let clip_index = map.clip;
    let clip_path = scene.clips[clip_index].path.clone();
    let joints = scene.clips[clip_index].joints.clone();

    let layer = select_clip_layer(stage, &clip_path)?;
    let plan = read_clip(&scene.clips[clip_index], time)?;

    // Which joints the edits actually touch, by clip index.
    let mut edits: BTreeMap<usize, JointPose> = BTreeMap::new();
    for (joint, pose) in updates {
        let Some(index) = joint_position(&joints, joint) else {
            return Err(ImportError::UnknownJoint(joint.clone()));
        };
        validate_pose(joint, pose)?;
        edits.insert(index, *pose);
    }
    if edits.is_empty() {
        return Ok(LayerId(layer));
    }

    let prim = stage
        .prim(sdf::path(&clip_path).map_err(|error| ImportError::Usd(error.to_string()))?)
        .map_err(|error| ImportError::Usd(error.to_string()))?;

    let mut poses = plan.poses.clone();
    for (index, pose) in &edits {
        poses[*index] = *pose;
    }

    // A component is authored only when the rule says so — for an edit, when
    // an edited joint actually changes it. A clip stores its three components
    // as three arrays with their own sample times, so a write to one leaves
    // the others — and their curves — alone.
    let mut authored = false;
    for component in [
        Component::Translations,
        Component::Rotations,
        Component::Scales,
    ] {
        if !rule.writes(component, &plan, &edits) {
            continue;
        }
        authored = true;
        let attribute = prim.attribute(component.attribute());
        match component {
            Component::Translations => write_vec3(
                attribute,
                time,
                &poses
                    .iter()
                    .map(|pose| pose.translation)
                    .collect::<Vec<_>>(),
            )?,
            Component::Scales => write_vec3(
                attribute,
                time,
                &poses.iter().map(|pose| pose.scale).collect::<Vec<_>>(),
            )?,
            Component::Rotations => write_quat(
                attribute,
                time,
                &poses.iter().map(|pose| pose.rotation).collect::<Vec<_>>(),
            )?,
        }
        // Keep the in-memory keys in step with what was just authored, so
        // evaluation reflects the edit without re-reading USD.
        key_component(&mut scene.clips[clip_index], component, time, &poses);
    }

    if !authored {
        return Ok(LayerId(layer));
    }
    scene.authored_layers.insert(layer.clone());
    Ok(LayerId(layer))
}

/// Author blend shape weights at `time`, in the layer that owns the
/// skeleton's clip, and keep the in-memory weights in step.
///
/// A weight is not a component of a joint: a clip stores every channel's
/// weight in one `blendShapeWeights` array, so a key at a time is that whole
/// array — the channels `updates` names at the values it gives, every other
/// channel as the clip already holds it at `time` (the channels nobody keys
/// keep the expression the asset's rest sample carries). A channel the clip
/// does not have is an error, not a silent zero.
pub(crate) fn set_channel_weights(
    scene: &mut CharacterScene,
    stage: &Stage,
    skeleton: usize,
    time: f64,
    updates: &BTreeMap<String, f32>,
) -> Result<LayerId, ImportError> {
    if !time.is_finite() {
        return Err(ImportError::Time(time));
    }
    let map = scene
        .clip_maps
        .get(skeleton)
        .and_then(|map| map.as_ref())
        .ok_or(ImportError::SkeletonIndex(skeleton))?;
    let clip_index = map.clip;
    let clip_path = scene.clips[clip_index].path.clone();
    let layer = select_clip_layer(stage, &clip_path)?;
    if scene.clips[clip_index].channels.is_empty() {
        return Err(ImportError::Clip {
            path: clip_path,
            reason: "it has no blend shape channels".to_owned(),
        });
    }

    let clip = &scene.clips[clip_index];
    let mut weights: Vec<f32> = (0..clip.channels.len())
        .map(|channel| {
            clip.channel_weights
                .get(channel)
                .and_then(|keys| spline::weight(keys, time))
                .unwrap_or(0.0)
        })
        .collect();
    for (name, weight) in updates {
        let Some(channel) = clip.channel_index(name) else {
            return Err(ImportError::UnknownChannel(name.clone()));
        };
        if !weight.is_finite() {
            return Err(ImportError::Weight(*weight));
        }
        weights[channel] = *weight;
    }
    if updates.is_empty() {
        return Ok(LayerId(layer));
    }

    let prim = stage
        .prim(sdf::path(&clip_path).map_err(|error| ImportError::Usd(error.to_string()))?)
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    prim.attribute("blendShapeWeights")
        .set_at(SdfValue::FloatVec(weights.clone()), Some(TimeCode::new(time)))
        .map_err(|error| ImportError::Usd(error.to_string()))?;

    // Keep the in-memory keys in step with what was just authored, so the
    // next read of the clip sees the key without re-reading USD.
    let clip = &mut scene.clips[clip_index];
    for (channel, weight) in weights.into_iter().enumerate() {
        if let Some(keys) = clip.channel_weights.get_mut(channel) {
            keys.insert(time, weight);
        }
    }
    scene.authored_layers.insert(layer.clone());
    Ok(LayerId(layer))
}

pub(crate) fn save(scene: &mut CharacterScene, stage: &Stage) -> Result<(), ImportError> {
    let layers = scene.authored_layers.iter().cloned().collect::<Vec<_>>();
    for identifier in layers {
        {
            let mut layer = stage.layer_mut(&identifier).ok_or_else(|| {
                ImportError::Usd(format!("animation layer {identifier} is not open"))
            })?;
            layer
                .save()
                .map_err(|error| ImportError::Usd(error.to_string()))?;
        }
        scene.authored_layers.remove(&identifier);
    }
    Ok(())
}

/// Point the stage's edit target at the layer that owns `clip`'s joint data.
fn select_clip_layer(stage: &Stage, clip: &str) -> Result<String, ImportError> {
    let path = sdf::path(clip).map_err(|error| ImportError::Usd(error.to_string()))?;
    let prim = stage
        .prim(path.clone())
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    if !prim.is_valid().unwrap_or(false) {
        return Err(ImportError::Usd(format!("{clip} does not exist")));
    }
    let session = stage
        .session_layer()
        .map(|layer| layer.identifier().to_owned());
    let mut selected: Option<String> = None;
    let mut anonymous: Option<String> = None;
    for site in prim
        .prim_stack()
        .map_err(|error| ImportError::Usd(error.to_string()))?
    {
        if session.as_deref() == Some(site.layer.as_str()) || site.path != path {
            continue;
        }
        let Some(layer) = stage.layer(&site.layer) else {
            continue;
        };
        let has_joint_data = ["joints", "translations", "rotations", "scales"]
            .iter()
            .any(|field| {
                site.path
                    .append_property(*field)
                    .ok()
                    .and_then(|property| layer.attribute(property).ok().flatten())
                    .is_some()
            });
        if !has_joint_data {
            continue;
        }
        if layer.is_anonymous() {
            anonymous = Some(site.layer.clone());
            continue;
        }
        selected = Some(site.layer.clone());
        break;
    }
    let layer = selected.or(anonymous).ok_or_else(|| {
        ImportError::Usd(format!(
            "{clip} has no directly editable joint-data layer; open its source layer"
        ))
    })?;
    stage
        .set_edit_target(EditTarget::for_layer(layer.clone()))
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    Ok(layer)
}

/// The clip's joint transforms at `time`, in the clip's own joint order: what
/// the scene evaluates there, on the same curve.
fn read_clip(clip: &ClipDef, time: f64) -> Result<Plan, ImportError> {
    let unusable = |reason: String| ImportError::Clip {
        path: clip.path.clone(),
        reason,
    };
    if clip.tracks.len() != clip.joints.len() {
        return Err(unusable(format!(
            "{} tracks for {} joints",
            clip.tracks.len(),
            clip.joints.len()
        )));
    }
    let poses = clip
        .joints
        .iter()
        .zip(&clip.tracks)
        .map(|(joint, track)| {
            spline::pose(track, time).ok_or_else(|| unusable(format!("joint {joint} has no keys")))
        })
        .collect::<Result<Vec<JointPose>, ImportError>>()?;
    Ok(Plan {
        original: poses.clone(),
        poses,
    })
}

fn joint_position(joints: &[String], joint: &str) -> Option<usize> {
    if let Some(index) = joints.iter().position(|name| name == joint) {
        return Some(index);
    }
    let short = joint.rsplit('/').next().unwrap_or(joint);
    joints
        .iter()
        .position(|name| name.rsplit('/').next() == Some(short))
}

fn validate_pose(joint: &str, pose: &JointPose) -> Result<(), ImportError> {
    let finite = pose
        .translation
        .iter()
        .chain(pose.rotation.iter())
        .chain(pose.scale.iter())
        .all(|value| value.is_finite());
    let norm = pose.rotation.iter().map(|value| value * value).sum::<f64>();
    if !finite || norm <= f64::EPSILON {
        return Err(ImportError::Influences(format!(
            "joint {joint} has a non-finite transform or a zero rotation"
        )));
    }
    Ok(())
}

fn component_changed(
    original: &[JointPose],
    edits: &BTreeMap<usize, JointPose>,
    component: Component,
) -> bool {
    edits.iter().any(|(index, pose)| {
        let Some(current) = original.get(*index) else {
            return true;
        };
        match component {
            Component::Translations => !close(&pose.translation, &current.translation),
            Component::Rotations => !close(&pose.rotation, &current.rotation),
            Component::Scales => !close(&pose.scale, &current.scale),
        }
    })
}

fn close<const N: usize>(left: &[f64; N], right: &[f64; N]) -> bool {
    left.iter()
        .zip(right)
        .all(|(left, right)| (left - right).abs() < 1.0e-9)
}

/// How a numeric array is stored in the layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Storage {
    F32,
    F64,
    F16,
}

fn storage_of(attribute: &Attribute, default: Storage) -> Storage {
    let Some(name) = attribute.type_name().ok().flatten() else {
        return default;
    };
    if name == ValueTypeName::HALF3_ARRAY || name == ValueTypeName::QUATH_ARRAY {
        Storage::F16
    } else if name == ValueTypeName::DOUBLE3_ARRAY || name == ValueTypeName::QUATD_ARRAY {
        Storage::F64
    } else if name == ValueTypeName::FLOAT3_ARRAY || name == ValueTypeName::QUATF_ARRAY {
        Storage::F32
    } else {
        default
    }
}

fn write_vec3(attribute: Attribute, time: f64, values: &[[f64; 3]]) -> Result<(), ImportError> {
    let value = match storage_of(&attribute, Storage::F32) {
        Storage::F32 => SdfValue::Vec3fVec(
            values
                .iter()
                .map(|value| gf::Vec3f {
                    x: value[0] as f32,
                    y: value[1] as f32,
                    z: value[2] as f32,
                })
                .collect(),
        ),
        Storage::F64 => SdfValue::Vec3dVec(
            values
                .iter()
                .map(|value| gf::Vec3d {
                    x: value[0],
                    y: value[1],
                    z: value[2],
                })
                .collect(),
        ),
        Storage::F16 => SdfValue::Vec3hVec(
            values
                .iter()
                .map(|value| gf::Vec3h {
                    x: gf::f16::from_f32(value[0] as f32),
                    y: gf::f16::from_f32(value[1] as f32),
                    z: gf::f16::from_f32(value[2] as f32),
                })
                .collect(),
        ),
    };
    attribute
        .set_at(value, Some(TimeCode::new(time)))
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    Ok(())
}

fn write_quat(attribute: Attribute, time: f64, values: &[[f64; 4]]) -> Result<(), ImportError> {
    let value = match storage_of(&attribute, Storage::F32) {
        Storage::F32 => SdfValue::QuatfVec(
            values
                .iter()
                .map(|value| gf::Quatf {
                    w: value[0] as f32,
                    x: value[1] as f32,
                    y: value[2] as f32,
                    z: value[3] as f32,
                })
                .collect(),
        ),
        Storage::F64 => SdfValue::QuatdVec(
            values
                .iter()
                .map(|value| gf::Quatd {
                    w: value[0],
                    x: value[1],
                    y: value[2],
                    z: value[3],
                })
                .collect(),
        ),
        Storage::F16 => SdfValue::QuathVec(
            values
                .iter()
                .map(|value| gf::Quath {
                    w: gf::f16::from_f32(value[0] as f32),
                    x: gf::f16::from_f32(value[1] as f32),
                    y: gf::f16::from_f32(value[2] as f32),
                    z: gf::f16::from_f32(value[3] as f32),
                })
                .collect(),
        ),
    };
    attribute
        .set_at(value, Some(TimeCode::new(time)))
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    Ok(())
}

/// Put a key at `time` into one component of every joint, replacing a key that
/// is already there.
fn key_component(clip: &mut ClipDef, component: Component, time: f64, poses: &[JointPose]) {
    for (track, pose) in clip.tracks.iter_mut().zip(poses) {
        match component {
            Component::Translations => track.translations.insert(time, pose.translation),
            Component::Rotations => track.rotations.insert(time, pose.rotation),
            Component::Scales => track.scales.insert(time, pose.scale),
        }
    }
}
