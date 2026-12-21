//! One pass over a stage, into plain data. Nothing here runs per frame.

use glam::Mat4;
use openusd::gf;
use openusd::sdf::{self, Value as SdfValue};
use openusd::usd::{Attribute, Prim, PrimPredicate, Stage, TimeCode};
use openusd_schemas::geom::XformCache;
use openusd_schemas::skel::{Animation, SkelAnimQuery, Skeleton, SkeletonSchema};

use crate::diagnostics::{Diagnostic, ImportError};
use crate::math;
use crate::weights::reduce_influences;
use crate::{
    CharacterScene, ClipDef, ClipJointMap, Interpolation, JointTrack, Keys, MAX_INFLUENCES,
    MAX_JOINTS, MaterialHint, MeshDef, SkeletonDef, SkinDef, SkinningMethod,
};

pub(crate) fn import(stage: &Stage) -> Result<CharacterScene, ImportError> {
    let paths = collect_paths(stage)?;
    let mut diagnostics = Vec::new();
    let skeletons = import_skeletons(stage, &paths, &mut diagnostics)?;
    let clips = import_clips(stage, &paths, &mut diagnostics)?;
    let clip_maps = bind_clips(&skeletons, &clips, &mut diagnostics);
    let meshes = import_meshes(stage, &paths, &skeletons, &mut diagnostics)?;
    Ok(CharacterScene {
        skeletons,
        clips,
        meshes,
        diagnostics,
        clip_maps,
        authored_layers: Default::default(),
    })
}

fn collect_paths(stage: &Stage) -> Result<Vec<sdf::Path>, ImportError> {
    let mut paths = Vec::new();
    stage.traverse(PrimPredicate::ALL, |path| paths.push(path.clone()))?;
    Ok(paths)
}

// --- skeletons -------------------------------------------------------------

fn import_skeletons(
    stage: &Stage,
    paths: &[sdf::Path],
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Vec<SkeletonDef>, ImportError> {
    let mut xforms = XformCache::new(Option::<TimeCode>::None);
    let mut skeletons = Vec::new();
    for path in paths {
        let Some(skeleton) = Skeleton::get(stage, path.clone())? else {
            continue;
        };
        let path_text = path.as_str().to_owned();
        let joints = skeleton.joint_paths()?;
        if joints.is_empty() {
            diagnostics.push(Diagnostic::SkeletonSkipped {
                path: path_text,
                reason: "it has no joints".into(),
            });
            continue;
        }
        let parents = skeleton
            .joint_parent_indices()?
            .into_iter()
            .map(|parent| parent.map(|index| index as i32).unwrap_or(-1))
            .collect::<Vec<i32>>();
        if parents.len() != joints.len() {
            diagnostics.push(Diagnostic::SkeletonSkipped {
                path: path_text,
                reason: format!(
                    "{} joints but {} parent indices",
                    joints.len(),
                    parents.len()
                ),
            });
            continue;
        }
        let count = joints.len();
        let bind = skeleton
            .bind_transforms()?
            .unwrap_or_default()
            .iter()
            .map(|matrix| math::from_gf(*matrix))
            .collect::<Vec<Mat4>>();
        let rest = skeleton
            .rest_transforms()?
            .unwrap_or_default()
            .iter()
            .map(|matrix| math::from_gf(*matrix))
            .collect::<Vec<Mat4>>();
        let (bind, rest_local) = match (bind.len() == count, rest.len() == count) {
            (true, true) => (bind, rest),
            (true, false) => {
                diagnostics.push(Diagnostic::SkeletonRepaired {
                    path: path_text.clone(),
                    reason: format!(
                        "{count} joints but {} rest transforms; derived from bindTransforms",
                        rest.len()
                    ),
                });
                let rest_local = derive_rest_local(&bind, &parents);
                (bind, rest_local)
            }
            (false, true) => {
                diagnostics.push(Diagnostic::SkeletonRepaired {
                    path: path_text.clone(),
                    reason: format!(
                        "{count} joints but {} bind transforms; derived from restTransforms",
                        bind.len()
                    ),
                });
                let bind = math::compose_chain(&rest, &parents);
                (bind, rest)
            }
            (false, false) => {
                diagnostics.push(Diagnostic::SkeletonSkipped {
                    path: path_text.clone(),
                    reason: format!(
                        "{count} joints but {} bind and {} rest transforms",
                        bind.len(),
                        rest.len()
                    ),
                });
                continue;
            }
        };
        let to_world = stage
            .prim(path.clone())
            .ok()
            .and_then(|prim| xforms.local_to_world_transform(&prim).ok())
            .map(math::from_gf)
            .unwrap_or(Mat4::IDENTITY);
        skeletons.push(SkeletonDef {
            path: path_text,
            joints,
            parents,
            bind,
            rest_local,
            to_world,
            clip: inherited_target(stage, path, "skel:animationSource"),
        });
    }
    Ok(skeletons)
}

// --- clips -----------------------------------------------------------------

fn import_clips(
    stage: &Stage,
    paths: &[sdf::Path],
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Vec<ClipDef>, ImportError> {
    // What the file says its animation plays, when it says it at all.
    let stage_range = stage
        .has_authored_time_code_range()
        .then(|| (stage.start_time_code(), stage.end_time_code()));
    let mut clips = Vec::new();
    for path in paths {
        let Some(animation) = Animation::get(stage, path.clone())? else {
            continue;
        };
        let Some(query) = SkelAnimQuery::new(animation)? else {
            continue;
        };
        let joints = query.joint_order().to_vec();
        let clip = path.as_str();
        let [translations, rotations, scales] = query.joint_transform_attributes();
        // Each array is read at the times it authored itself: the three
        // components of a clip have their own time samples, and asking USD for
        // a time an array has no sample of would interpolate it.
        let translations = read_vec3(
            &translations,
            joints.len(),
            [0.0; 3],
            clip,
            "translations",
            diagnostics,
        )?;
        let rotations = read_quat(
            &rotations,
            joints.len(),
            [1.0, 0.0, 0.0, 0.0],
            clip,
            "rotations",
            diagnostics,
        )?;
        let scales = read_vec3(&scales, joints.len(), [1.0; 3], clip, "scales", diagnostics)?;
        let tracks = (0..joints.len())
            .map(|joint| JointTrack {
                translations: translations[joint].clone(),
                rotations: rotations[joint].clone(),
                scales: scales[joint].clone(),
            })
            .collect();
        clips.push(ClipDef {
            path: clip.to_owned(),
            joints,
            tracks,
            stage_range,
        });
    }
    Ok(clips)
}

/// One of a clip's joint-transform arrays, read at the times the array itself
/// authored: one `Keys` per joint.
///
/// An array that is not time-sampled is one value for the whole clip, and an
/// array that does not have one entry per joint falls back to USD's identity
/// for the component (and is reported). Neither reaches for a time the array
/// has no sample of, so nothing here is interpolated.
fn read_component<A, T: Clone>(
    attribute: &Attribute,
    joints: usize,
    default: T,
    clip: &str,
    component: &'static str,
    diagnostics: &mut Vec<Diagnostic>,
    convert: impl Fn(A) -> T,
) -> Result<Vec<Keys<T>>, ImportError>
where
    Vec<A>: sdf::FromValueCast,
{
    let times = attribute
        .time_sample_times()
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    let sample_times = if times.is_empty() {
        vec![None]
    } else {
        times.iter().copied().map(Some).collect()
    };
    let mut per_joint: Vec<Vec<T>> = vec![Vec::new(); joints];
    let mut reported = false;
    for time in sample_times {
        let array = attribute
            .get_at::<SdfValue>(time.map(TimeCode::new))
            .map_err(|error| ImportError::Usd(error.to_string()))?
            .and_then(|value| value.cast::<Vec<A>>().ok());
        let array = match array {
            Some(array) if array.len() == joints => array.into_iter().map(&convert).collect(),
            Some(array) => {
                if !reported {
                    diagnostics.push(Diagnostic::ClipComponentLength {
                        path: clip.to_owned(),
                        component,
                        authored: array.len(),
                        joints,
                    });
                    reported = true;
                }
                vec![default.clone(); joints]
            }
            None => vec![default.clone(); joints],
        };
        for (joint, value) in array.into_iter().enumerate() {
            per_joint[joint].push(value);
        }
    }
    Ok(per_joint
        .into_iter()
        .map(|values| Keys {
            times: times.clone(),
            values,
        })
        .collect())
}

fn read_vec3(
    attribute: &Attribute,
    joints: usize,
    default: [f64; 3],
    clip: &str,
    component: &'static str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Vec<Keys<[f64; 3]>>, ImportError> {
    read_component(
        attribute,
        joints,
        default,
        clip,
        component,
        diagnostics,
        |value: gf::Vec3f| [value.x as f64, value.y as f64, value.z as f64],
    )
}

fn read_quat(
    attribute: &Attribute,
    joints: usize,
    default: [f64; 4],
    clip: &str,
    component: &'static str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Vec<Keys<[f64; 4]>>, ImportError> {
    read_component(
        attribute,
        joints,
        default,
        clip,
        component,
        diagnostics,
        |value: gf::Quatf| {
            [
                value.w as f64,
                value.x as f64,
                value.y as f64,
                value.z as f64,
            ]
        },
    )
}

fn bind_clips(
    skeletons: &[SkeletonDef],
    clips: &[ClipDef],
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Option<ClipJointMap>> {
    skeletons
        .iter()
        .map(|skeleton| {
            let bound = skeleton
                .clip
                .as_deref()
                .and_then(|path| clips.iter().position(|clip| clip.path == path))
                .or_else(|| if clips.len() == 1 { Some(0) } else { None });
            let Some(clip) = bound else {
                diagnostics.push(Diagnostic::SkeletonWithoutClip {
                    path: skeleton.path.clone(),
                });
                return None;
            };
            let joints = skeleton
                .joints
                .iter()
                .map(|joint| clips[clip].joints.iter().position(|name| name == joint))
                .collect();
            Some(ClipJointMap { clip, joints })
        })
        .collect()
}

// --- meshes ----------------------------------------------------------------

fn import_meshes(
    stage: &Stage,
    paths: &[sdf::Path],
    skeletons: &[SkeletonDef],
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Vec<MeshDef>, ImportError> {
    let mut meshes = Vec::new();
    for path in paths {
        let Ok(prim) = stage.prim(path.clone()) else {
            continue;
        };
        let Some(points) = value(&prim, "points").and_then(|value| points_of(&value)) else {
            continue;
        };
        let path_text = path.as_str().to_owned();
        if points.is_empty() {
            diagnostics.push(Diagnostic::MeshSkipped {
                path: path_text,
                reason: "its points array is empty".into(),
            });
            continue;
        }
        if value(&prim, "primvars:skel:jointIndices").is_none() {
            diagnostics.push(Diagnostic::MeshNotSkinned { path: path_text });
            continue;
        }
        let Some(mesh) = import_mesh(stage, path, path_text, prim, points, skeletons, diagnostics)
        else {
            continue;
        };
        meshes.push(mesh);
    }
    Ok(meshes)
}

fn import_mesh(
    stage: &Stage,
    path: &sdf::Path,
    path_text: String,
    prim: Prim,
    positions: Vec<[f32; 3]>,
    skeletons: &[SkeletonDef],
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<MeshDef> {
    let skip = |diagnostics: &mut Vec<Diagnostic>, reason: String| {
        diagnostics.push(Diagnostic::MeshSkipped {
            path: path_text.clone(),
            reason,
        });
        None
    };

    let counts = value(&prim, "faceVertexCounts")
        .and_then(|value| ints(&value))
        .unwrap_or_default();
    let face_indices = value(&prim, "faceVertexIndices")
        .and_then(|value| ints(&value))
        .unwrap_or_default();
    let indices = triangulate(&counts, &face_indices);
    if indices.is_empty() {
        return skip(diagnostics, "it has no triangles".into());
    }

    let normals = match value(&prim, "normals").and_then(|value| points_of(&value)) {
        Some(normals) if normals.len() == positions.len() => normals,
        _ => {
            diagnostics.push(Diagnostic::NormalsComputed {
                path: path_text.clone(),
            });
            compute_normals(&positions, &indices)
        }
    };

    // Joint influences.
    let raw_indices = value(&prim, "primvars:skel:jointIndices")
        .and_then(|value| ints(&value))
        .unwrap_or_default();
    let raw_weights = value(&prim, "primvars:skel:jointWeights")
        .and_then(|value| floats(&value))
        .unwrap_or_default();
    let indices_attribute = prim.attribute("primvars:skel:jointIndices");
    let element_size = indices_attribute
        .get_metadata::<i32>("elementSize")
        .ok()
        .flatten()
        .filter(|size| *size > 0);
    let interpolation = match indices_attribute
        .get_metadata::<openusd::tf::Token>("interpolation")
        .ok()
        .flatten()
        .map(|token| token.as_str().to_owned())
        .as_deref()
    {
        Some("constant") => Interpolation::Constant,
        _ => Interpolation::Vertex,
    };
    let influences = element_size.map(|size| size as usize).unwrap_or_else(|| {
        if raw_indices.len() % positions.len() == 0 {
            raw_indices.len() / positions.len()
        } else {
            1
        }
    });
    let rows = match interpolation {
        Interpolation::Constant => 1,
        Interpolation::Vertex => positions.len(),
    };
    if influences == 0
        || raw_indices.len() != rows * influences
        || raw_weights.len() != raw_indices.len()
    {
        return skip(
            diagnostics,
            format!(
                "its influence arrays are {} indices / {} weights against {} rows of {}",
                raw_indices.len(),
                raw_weights.len(),
                rows,
                influences
            ),
        );
    }

    // Which skeleton.
    let bound = inherited_target(stage, path, "skel:skeleton").and_then(|target| {
        skeletons
            .iter()
            .position(|skeleton| skeleton.path == target)
    });
    let skeleton_index = match bound {
        Some(index) => index,
        None => {
            if skeletons.len() == 1 {
                diagnostics.push(Diagnostic::SkeletonInferred {
                    mesh: path_text.clone(),
                    skeleton: skeletons[0].path.clone(),
                });
                0
            } else {
                return skip(diagnostics, "it binds no skeleton".into());
            }
        }
    };
    let skeleton = &skeletons[skeleton_index];

    // `skel:joints` may subset or reorder the skeleton's joints.
    let subset = value(&prim, "skel:joints")
        .and_then(|value| match value {
            SdfValue::TokenVec(tokens) => Some(
                tokens
                    .iter()
                    .map(|token| token.as_str().to_owned())
                    .collect::<Vec<String>>(),
            ),
            _ => None,
        })
        .unwrap_or_default();
    let remap = if subset.is_empty() {
        None
    } else {
        match subset_remap(&subset, skeleton) {
            Ok(map) => {
                diagnostics.push(Diagnostic::JointSubsetRemapped {
                    mesh: path_text.clone(),
                    subset: subset.len(),
                });
                Some(map)
            }
            Err(joint) => {
                diagnostics.push(Diagnostic::JointSubsetUnknown {
                    mesh: path_text.clone(),
                    joint,
                });
                return None;
            }
        }
    };

    // Both spellings of geomBindTransform; the primvar is the correct one.
    let geom_bind = value(&prim, "primvars:skel:geomBindTransform")
        .and_then(|value| matrix_of(&value))
        .or_else(|| value(&prim, "skel:geomBindTransform").and_then(|value| matrix_of(&value)))
        .unwrap_or_else(|| {
            diagnostics.push(Diagnostic::GeomBindMissing {
                path: path_text.clone(),
            });
            Mat4::IDENTITY
        });

    let method = value(&prim, "primvars:skel:skinningMethod")
        .or_else(|| value(&prim, "skinningMethod"))
        .and_then(|value| match value {
            SdfValue::Token(token) => Some(token.as_str().to_owned()),
            _ => None,
        })
        .map(|token| {
            if token == "dualQuaternion" {
                SkinningMethod::DualQuaternion
            } else {
                SkinningMethod::ClassicLinear
            }
        })
        .unwrap_or(SkinningMethod::ClassicLinear);
    if method == SkinningMethod::DualQuaternion {
        diagnostics.push(Diagnostic::SkinningMethodUnsupported {
            path: path_text.clone(),
            method: "dualQuaternion".into(),
        });
        return None;
    }

    // Keep every influence the vertex format allows; drop only beyond that.
    let limit = MAX_INFLUENCES.min(u8::try_from(influences).unwrap_or(MAX_INFLUENCES));
    let mut joint_indices = Vec::with_capacity(rows * limit as usize);
    let mut joint_weights = Vec::with_capacity(rows * limit as usize);
    let mut truncated = None;
    for row in 0..rows {
        let start = row * influences;
        let row_indices = &raw_indices[start..start + influences];
        let row_weights = &raw_weights[start..start + influences];
        let reduced = match reduce_influences(row_indices, row_weights, limit) {
            Ok(reduced) => reduced,
            Err(error) => return skip(diagnostics, error.to_string()),
        };
        if reduced.truncated.is_some() {
            truncated = reduced.truncated;
        }
        joint_indices.extend(reduced.indices);
        joint_weights.extend(reduced.weights);
    }
    if let Some(truncation) = truncated {
        diagnostics.push(Diagnostic::InfluenceTruncated {
            path: path_text.clone(),
            original: truncation.original,
            kept: truncation.kept,
            dropped_max_weight: truncation.dropped_max_weight,
        });
    }

    // Subset indices are local; make them skeleton-global.
    if let Some(map) = &remap {
        for index in &mut joint_indices {
            let local = *index as usize;
            let Some(global) = map.get(local) else {
                diagnostics.push(Diagnostic::JointSubsetUnknown {
                    mesh: path_text.clone(),
                    joint: format!("#{local} of {}", map.len()),
                });
                return None;
            };
            *index = *global;
        }
    }
    if joint_indices
        .iter()
        .any(|index| *index as usize >= skeleton.joints.len())
    {
        return skip(
            diagnostics,
            format!(
                "it indexes a joint outside the {} joints of {}",
                skeleton.joints.len(),
                skeleton.path
            ),
        );
    }
    if let Some(index) = joint_indices
        .iter()
        .find(|index| **index as usize >= MAX_JOINTS)
    {
        return skip(
            diagnostics,
            format!("joint {index} is beyond the {MAX_JOINTS}-joint uniform"),
        );
    }

    let blend_shapes = relationship_targets(stage, path, "skel:blendShapeTargets").len();
    if blend_shapes > 0 {
        diagnostics.push(Diagnostic::BlendShapesIgnored {
            path: path_text.clone(),
            count: blend_shapes,
        });
    }

    let display_color = value(&prim, "primvars:displayColor")
        .or_else(|| value(&prim, "displayColor"))
        .and_then(|value| match value {
            SdfValue::Vec3fVec(colors) => colors.first().map(|color| [color.x, color.y, color.z]),
            SdfValue::Vec3dVec(colors) => colors
                .first()
                .map(|color| [color.x as f32, color.y as f32, color.z as f32]),
            _ => None,
        });

    Some(MeshDef {
        path: path_text,
        positions,
        normals: Some(normals),
        indices,
        skin: SkinDef {
            skeleton: skeleton_index,
            geom_bind,
            interpolation,
            influences: limit,
            joint_indices,
            joint_weights,
            method,
            truncated,
        },
        material: display_color.map(|display_color| MaterialHint {
            display_color: Some(display_color),
        }),
    })
}

/// Parent-relative rest pose from a bind pose: `inverse(bind[parent]) * bind[j]`.
///
/// `bindTransforms` are expressed in the skeleton's own space (the space
/// `geomBindTransform` maps mesh points into), which is why a root joint needs no
/// further un-parenting here.
fn derive_rest_local(bind: &[Mat4], parents: &[i32]) -> Vec<Mat4> {
    (0..bind.len())
        .map(|joint| match usize::try_from(parents[joint]) {
            Ok(parent) if parent < joint => math::inverse_or_identity(bind[parent]) * bind[joint],
            _ => bind[joint],
        })
        .collect()
}

fn subset_remap(subset: &[String], skeleton: &SkeletonDef) -> Result<Vec<u16>, String> {
    let mut map = Vec::with_capacity(subset.len());
    for joint in subset {
        let Some(index) = skeleton.joint_index(joint) else {
            return Err(joint.clone());
        };
        map.push(index as u16);
    }
    Ok(map)
}

// --- geometry helpers ------------------------------------------------------

fn triangulate(counts: &[i32], indices: &[i32]) -> Vec<u32> {
    let mut triangles = Vec::new();
    let mut offset = 0usize;
    for count in counts {
        let count = (*count).max(0) as usize;
        if count < 3 || offset + count > indices.len() {
            offset += count;
            continue;
        }
        let face = &indices[offset..offset + count];
        for corner in 1..count - 1 {
            triangles.push(face[0] as u32);
            triangles.push(face[corner] as u32);
            triangles.push(face[corner + 1] as u32);
        }
        offset += count;
    }
    triangles
}

fn compute_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut normals = vec![[0.0f32; 3]; positions.len()];
    for triangle in indices.chunks_exact(3) {
        let [a, b, c] = [
            triangle[0] as usize,
            triangle[1] as usize,
            triangle[2] as usize,
        ];
        if a >= positions.len() || b >= positions.len() || c >= positions.len() {
            continue;
        }
        let edge = |from: usize, to: usize| {
            [
                positions[to][0] - positions[from][0],
                positions[to][1] - positions[from][1],
                positions[to][2] - positions[from][2],
            ]
        };
        let ab = edge(a, b);
        let ac = edge(a, c);
        let normal = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        for vertex in [a, b, c] {
            for axis in 0..3 {
                normals[vertex][axis] += normal[axis];
            }
        }
    }
    for normal in &mut normals {
        let length = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
        if length > 0.0 {
            for axis in 0..3 {
                normal[axis] /= length;
            }
        } else {
            *normal = [0.0, 0.0, 1.0];
        }
    }
    normals
}

// --- USD value helpers -----------------------------------------------------

fn value(prim: &Prim, name: &str) -> Option<SdfValue> {
    prim.attribute(name).get::<SdfValue>().ok().flatten()
}

fn points_of(value: &SdfValue) -> Option<Vec<[f32; 3]>> {
    match value {
        SdfValue::Vec3fVec(points) => Some(
            points
                .iter()
                .map(|point| [point.x, point.y, point.z])
                .collect(),
        ),
        SdfValue::Vec3dVec(points) => Some(
            points
                .iter()
                .map(|point| [point.x as f32, point.y as f32, point.z as f32])
                .collect(),
        ),
        _ => None,
    }
}

fn ints(value: &SdfValue) -> Option<Vec<i32>> {
    match value {
        SdfValue::IntVec(indices) => Some(indices.clone()),
        _ => None,
    }
}

fn floats(value: &SdfValue) -> Option<Vec<f64>> {
    match value {
        SdfValue::FloatVec(weights) => Some(weights.iter().map(|weight| *weight as f64).collect()),
        SdfValue::DoubleVec(weights) => Some(weights.clone()),
        _ => None,
    }
}

fn matrix_of(value: &SdfValue) -> Option<Mat4> {
    match value {
        SdfValue::Matrix4d(matrix) => Some(math::from_gf(*matrix)),
        _ => None,
    }
}

fn relationship_targets(stage: &Stage, prim: &sdf::Path, name: &str) -> Vec<sdf::Path> {
    let Ok(property) = prim.append_property(name) else {
        return Vec::new();
    };
    match stage.relationship(property) {
        Ok(relationship) => relationship.targets().unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// The nearest authored `name` relationship target on `prim` or an ancestor —
/// how `skel:skeleton` and `skel:animationSource` inherit down the namespace.
fn inherited_target(stage: &Stage, prim: &sdf::Path, name: &str) -> Option<String> {
    let mut current = prim.clone();
    while !current.is_abs_root() {
        let property = current.append_property(name).ok()?;
        if let Some(target) = stage
            .relationship(property)
            .ok()?
            .targets()
            .ok()?
            .into_iter()
            .next()
        {
            return Some(target.as_str().to_owned());
        }
        current = current.parent()?;
    }
    None
}
