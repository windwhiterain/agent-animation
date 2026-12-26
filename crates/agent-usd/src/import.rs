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
    BlendShapeDef, CharacterScene, ClipDef, ClipJointMap, Interpolation, JointTrack, Keys,
    MAX_INFLUENCES, MAX_JOINTS, MaterialHint, MaterialTexture, MeshDef, SkeletonDef, SkinDef,
    SkinningMethod, TextureWrap,
};

pub(crate) fn import(stage: &Stage, source: &str) -> Result<CharacterScene, ImportError> {
    let paths = collect_paths(stage)?;
    let mut diagnostics = Vec::new();
    let skeletons = import_skeletons(stage, &paths, &mut diagnostics)?;
    let clips = import_clips(stage, &paths, &mut diagnostics)?;
    let clip_maps = bind_clips(&skeletons, &clips, &mut diagnostics);
    let meshes = import_meshes(
        stage,
        source,
        &paths,
        &skeletons,
        &clips,
        &clip_maps,
        &mut diagnostics,
    )?;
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
        let (channels, channel_weights) = read_channels(stage, path, clip, diagnostics)?;
        clips.push(ClipDef {
            path: clip.to_owned(),
            joints,
            tracks,
            channels,
            channel_weights,
            stage_range,
        });
    }
    Ok(clips)
}

/// The blend shape channels a clip's weights are for and each channel's
/// weight keys: the animation's own channel names, and the `blendShapeWeights`
/// array parallel to them, read at the times that array authored itself.
///
/// The names are `blendShapeChannels` in USD's skeleton schema and
/// `blendShapes` on the animation prim of the asset this was built against;
/// either spelling is read. A clip without channels has neither.
fn read_channels(
    stage: &Stage,
    path: &sdf::Path,
    clip: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(Vec<String>, Vec<Keys<f32>>), ImportError> {
    let Ok(prim) = stage.prim(path.clone()) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let channels = value(&prim, "blendShapeChannels")
        .or_else(|| value(&prim, "blendShapes"))
        .as_ref()
        .and_then(token_names)
        .unwrap_or_default();
    if channels.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let attribute = prim.attribute("blendShapeWeights");
    let times = attribute
        .time_sample_times()
        .map_err(|error| ImportError::Usd(error.to_string()))?;
    let sample_times: Vec<Option<f64>> = if times.is_empty() {
        vec![None]
    } else {
        times.iter().copied().map(Some).collect()
    };
    let mut per_channel: Vec<Vec<f32>> = vec![Vec::new(); channels.len()];
    let mut reported = false;
    for time in sample_times {
        let array = attribute
            .get_at::<SdfValue>(time.map(TimeCode::new))
            .map_err(|error| ImportError::Usd(error.to_string()))?
            .and_then(|value| value.cast::<Vec<f32>>().ok());
        let array = match array {
            Some(array) if array.len() == channels.len() => array,
            Some(mut array) => {
                if !reported {
                    diagnostics.push(Diagnostic::ClipChannelWeights {
                        path: clip.to_owned(),
                        authored: array.len(),
                        channels: channels.len(),
                    });
                    reported = true;
                }
                array.resize(channels.len(), 0.0);
                array
            }
            None => vec![0.0; channels.len()],
        };
        for (channel, weight) in array.into_iter().enumerate() {
            per_channel[channel].push(weight);
        }
    }
    let weights = per_channel
        .into_iter()
        .map(|values| Keys {
            times: times.clone(),
            values,
        })
        .collect();
    Ok((channels, weights))
}

/// A token or string array as names.
fn token_names(value: &SdfValue) -> Option<Vec<String>> {
    match value {
        SdfValue::TokenVec(names) => Some(names.iter().map(|name| name.to_string()).collect()),
        SdfValue::StringVec(names) => Some(names.clone()),
        _ => None,
    }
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
    source: &str,
    paths: &[sdf::Path],
    skeletons: &[SkeletonDef],
    clips: &[ClipDef],
    clip_maps: &[Option<ClipJointMap>],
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
        meshes.extend(import_mesh(
            stage,
            source,
            path,
            path_text,
            prim,
            points,
            skeletons,
            clips,
            clip_maps,
            diagnostics,
        ));
    }
    Ok(meshes)
}

/// One material group of a mesh: the faces that share a `material:binding`.
struct FaceGroup {
    /// The `GeomSubset` name this group came from, if any (used to name a
    /// split mesh).
    name: Option<String>,
    /// The material prim path, `None` when no material is bound.
    material: Option<String>,
    /// Indices into the mesh's `faceVertexCounts` array.
    faces: Vec<usize>,
}

fn import_mesh(
    stage: &Stage,
    source: &str,
    path: &sdf::Path,
    path_text: String,
    prim: Prim,
    positions: Vec<[f32; 3]>,
    skeletons: &[SkeletonDef],
    clips: &[ClipDef],
    clip_maps: &[Option<ClipJointMap>],
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<MeshDef> {
    let skip = |diagnostics: &mut Vec<Diagnostic>, reason: String| {
        diagnostics.push(Diagnostic::MeshSkipped {
            path: path_text.clone(),
            reason,
        });
        Vec::new()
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
    let raw_normals = value(&prim, "normals").and_then(|value| points_of(&value));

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
                return Vec::new();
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
        return Vec::new();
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
                return Vec::new();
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

    // Blend shape targets: the channels the mesh's own `skel:blendShapes` names
    // and the displacement each of them makes.
    let channels: &[String] = clip_maps
        .get(skeleton_index)
        .and_then(|map| map.as_ref())
        .map(|map| clips[map.clip].channels.as_slice())
        .unwrap_or(&[]);
    let blend_shapes = import_blend_shapes(
        stage,
        path,
        &path_text,
        &prim,
        positions.len(),
        channels,
        diagnostics,
    );

    let display_color = value(&prim, "primvars:displayColor")
        .or_else(|| value(&prim, "displayColor"))
        .and_then(|value| match value {
            SdfValue::Vec3fVec(colors) => colors.first().map(|color| [color.x, color.y, color.z]),
            SdfValue::Vec3dVec(colors) => colors
                .first()
                .map(|color| [color.x as f32, color.y as f32, color.z as f32]),
            _ => None,
        });

    // A mesh with `GeomSubset` children bound to more than one material becomes
    // one render mesh per material group: each keeps only its own faces and
    // points, and its own material and UV set.
    let groups = mesh_face_groups(stage, path, &prim, counts.len());
    let split = groups.len() > 1;
    let mut face_offsets = Vec::with_capacity(counts.len());
    let mut offset = 0usize;
    for count in &counts {
        let count = (*count).max(0) as usize;
        let end = offset.saturating_add(count).min(face_indices.len());
        face_offsets.push((offset.min(face_indices.len()), end));
        offset = offset.saturating_add(count);
    }
    let stage_dir = std::path::Path::new(source)
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .to_path_buf();
    let mut uv_cache: std::collections::BTreeMap<String, Option<Vec<[f32; 2]>>> =
        std::collections::BTreeMap::new();
    let mut meshes = Vec::with_capacity(groups.len());
    for group in groups {
        let mesh_path = if split {
            let name = group.name.as_deref().unwrap_or("default");
            format!("{path_text}[{name}]")
        } else {
            path_text.clone()
        };

        // The old point indices this group uses, in ascending order, and the
        // map from an old index to its new one.
        let (new_points, point_map): (Vec<usize>, Option<Vec<i32>>) = if split {
            let mut used = vec![false; positions.len()];
            for &face in &group.faces {
                let Some(&(start, end)) = face_offsets.get(face) else {
                    continue;
                };
                for corner in &face_indices[start..end] {
                    if let Ok(point) = usize::try_from(*corner)
                        && point < positions.len()
                    {
                        used[point] = true;
                    }
                }
            }
            let mut points = Vec::new();
            let mut map = vec![-1i32; positions.len()];
            for (old, is_used) in used.into_iter().enumerate() {
                if is_used {
                    map[old] = points.len() as i32;
                    points.push(old);
                }
            }
            (points, Some(map))
        } else {
            ((0..positions.len()).collect(), None)
        };
        let new_positions: Vec<[f32; 3]> = new_points
            .iter()
            .map(|point| positions[*point])
            .collect();
        let new_indices = triangulate_group(&counts, &face_indices, &face_offsets, &group.faces, point_map.as_deref());
        if new_indices.is_empty() {
            continue;
        }

        let normals = match &raw_normals {
            Some(normals) if normals.len() == positions.len() => new_points
                .iter()
                .map(|point| normals[*point])
                .collect(),
            _ => {
                diagnostics.push(Diagnostic::NormalsComputed {
                    path: mesh_path.clone(),
                });
                compute_normals(&new_positions, &new_indices)
            }
        };

        let material =
            material_hint_for(stage, &stage_dir, group.material.as_deref(), display_color);
        let uv_primvar = material
            .as_ref()
            .and_then(|hint| hint.base_color_texture.as_ref())
            .map(|texture| texture.uv_primvar.clone())
            .unwrap_or_else(|| "st".to_owned());
        let uvs = uv_cache
            .entry(uv_primvar.clone())
            .or_insert_with(|| {
                read_uv_primvar(
                    &prim,
                    &uv_primvar,
                    positions.len(),
                    &counts,
                    &face_offsets,
                    &face_indices,
                )
            })
            .as_ref()
            .map(|all| {
                new_points
                    .iter()
                    .map(|point| all.get(*point).copied().unwrap_or([0.0, 0.0]))
                    .collect::<Vec<_>>()
            });

        let (new_joint_indices, new_joint_weights) = if interpolation == Interpolation::Constant {
            let count = limit as usize;
            (
                joint_indices[..count.min(joint_indices.len())].to_vec(),
                joint_weights[..count.min(joint_weights.len())].to_vec(),
            )
        } else {
            let mut indices = Vec::with_capacity(new_points.len() * limit as usize);
            let mut weights = Vec::with_capacity(new_points.len() * limit as usize);
            for point in &new_points {
                let start = *point * limit as usize;
                let end = start + limit as usize;
                indices.extend_from_slice(&joint_indices[start..end]);
                weights.extend_from_slice(&joint_weights[start..end]);
            }
            (indices, weights)
        };

        let new_shapes = if let Some(map) = &point_map {
            blend_shapes
                .iter()
                .filter_map(|shape| {
                    let mut point_indices = Vec::new();
                    let mut offsets = Vec::new();
                    for (index, offset) in shape
                        .point_indices
                        .iter()
                        .zip(shape.offsets.iter())
                    {
                        let old = *index as usize;
                        if let Some(&new) = map.get(old)
                            && new >= 0
                        {
                            point_indices.push(new as u32);
                            offsets.push(*offset);
                        }
                    }
                    if point_indices.is_empty() {
                        None
                    } else {
                        Some(BlendShapeDef {
                            channel: shape.channel.clone(),
                            point_indices,
                            offsets,
                        })
                    }
                })
                .collect()
        } else {
            blend_shapes.clone()
        };

        meshes.push(MeshDef {
            path: mesh_path,
            positions: new_positions,
            normals: Some(normals),
            uvs,
            indices: new_indices,
            skin: SkinDef {
                skeleton: skeleton_index,
                geom_bind,
                interpolation,
                influences: limit,
                joint_indices: new_joint_indices,
                joint_weights: new_joint_weights,
                method,
                truncated,
            },
            material,
            blend_shapes: new_shapes,
        });
    }
    meshes
}

// --- materials and materials' UVs -----------------------------------------

/// Group a mesh's faces by the material bound to the `GeomSubset` covering
/// them. Without subsets (or with every face under one material) this is one
/// group holding every face and the mesh's inherited material binding.
fn mesh_face_groups(
    stage: &Stage,
    path: &sdf::Path,
    prim: &Prim,
    face_count: usize,
) -> Vec<FaceGroup> {
    let mesh_material = inherited_material(stage, path);
    let all_faces = || (0..face_count).collect::<Vec<usize>>();
    let children = prim.children().unwrap_or_default();
    let mut assignments: Vec<(Option<String>, Option<String>, Vec<usize>)> = Vec::new();
    for child in &children {
        let Ok(Some(kind)) = child.type_name() else {
            continue;
        };
        if kind.as_str() != "GeomSubset" {
            continue;
        }
        let element_type = value(child, "elementType")
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| "face".to_owned());
        if element_type != "face" {
            continue;
        }
        let Some(indices) = value(child, "indices").and_then(|value| ints(&value)) else {
            continue;
        };
        let material = inherited_material(stage, child.path()).or_else(|| mesh_material.clone());
        let name = child
            .path()
            .name()
            .map(str::to_owned)
            .unwrap_or_else(|| "subset".to_owned());
        let faces = indices
            .into_iter()
            .filter_map(|index| usize::try_from(index).ok())
            .filter(|index| *index < face_count)
            .collect::<Vec<_>>();
        if !faces.is_empty() {
            assignments.push((Some(name), material, faces));
        }
    }
    if assignments.is_empty() {
        return vec![FaceGroup {
            name: None,
            material: mesh_material,
            faces: all_faces(),
        }];
    }

    // First subset covering a face owns it; uncovered faces take the mesh's own
    // inherited binding. One group per distinct material.
    let mut owner: Vec<Option<Option<String>>> = vec![None; face_count];
    let mut order: Vec<Option<String>> = Vec::new();
    let mut names: Vec<Option<String>> = Vec::new();
    for (name, material, faces) in &assignments {
        if !order.iter().any(|seen| seen == material) {
            order.push(material.clone());
            names.push(name.clone());
        }
        for face in faces {
            if owner[*face].is_none() {
                owner[*face] = Some(material.clone());
            }
        }
    }
    if !order.iter().any(|seen| seen == &mesh_material) {
        order.push(mesh_material.clone());
        names.push(None);
    }
    let mut groups: Vec<FaceGroup> = order
        .into_iter()
        .zip(names)
        .map(|(material, name)| FaceGroup {
            name,
            material,
            faces: Vec::new(),
        })
        .collect();
    for (face, slot) in owner.into_iter().enumerate() {
        let material = slot.unwrap_or_else(|| mesh_material.clone());
        if let Some(group) = groups.iter_mut().find(|group| group.material == material) {
            group.faces.push(face);
        }
    }
    groups.retain(|group| !group.faces.is_empty());
    if groups.len() == 1 {
        groups[0].name = None;
    }
    if groups.is_empty() {
        vec![FaceGroup {
            name: None,
            material: mesh_material,
            faces: all_faces(),
        }]
    } else {
        groups
    }
}

fn triangulate_group(
    counts: &[i32],
    face_indices: &[i32],
    face_offsets: &[(usize, usize)],
    faces: &[usize],
    map: Option<&[i32]>,
) -> Vec<u32> {
    let remap = |index: i32| -> u32 {
        match map {
            Some(map) => map
                .get(index.max(0) as usize)
                .copied()
                .filter(|mapped| *mapped >= 0)
                .unwrap_or(0) as u32,
            None => index as u32,
        }
    };
    let mut triangles = Vec::new();
    for &face in faces {
        let Some(&(start, end)) = face_offsets.get(face) else {
            continue;
        };
        let count = (*counts.get(face).unwrap_or(&0)).max(0) as usize;
        let end = end.min(start.saturating_add(count)).min(face_indices.len());
        if end.saturating_sub(start) < 3 {
            continue;
        }
        let corners = &face_indices[start..end];
        for corner in 1..corners.len() - 1 {
            triangles.push(remap(corners[0]));
            triangles.push(remap(corners[corner]));
            triangles.push(remap(corners[corner + 1]));
        }
    }
    triangles
}

/// The nearest `material:binding` (or preview binding) on `path` or an
/// ancestor, as the material prim path string.
fn inherited_material(stage: &Stage, path: &sdf::Path) -> Option<String> {
    inherited_target(stage, path, "material:binding")
        .or_else(|| inherited_target(stage, path, "material:binding:preview"))
}

fn material_hint_for(
    stage: &Stage,
    stage_dir: &std::path::Path,
    material_path: Option<&str>,
    display_color: Option<[f32; 3]>,
) -> Option<MaterialHint> {
    let mut hint = MaterialHint {
        display_color,
        ..MaterialHint::default()
    };
    if let Some(material_path) = material_path
        && let Ok(path) = sdf::path(material_path)
        && let Ok(material) = stage.prim(path)
    {
        if let Some(surface) = material
            .children()
            .unwrap_or_default()
            .into_iter()
            .find(|child| shader_id(child).as_deref() == Some("UsdPreviewSurface"))
        {
            let mut color = surface.attribute("inputs:diffuseColor");
            if color.get::<SdfValue>().ok().flatten().is_none()
                && color.connections().map(|c| c.is_empty()).unwrap_or(true)
            {
                color = surface.attribute("inputs:baseColor");
            }
            let connection = color
                .connections()
                .ok()
                .and_then(|connections| connections.into_iter().next());
            if let Some(connection) = connection {
                let target_path = connection
                    .split_property()
                    .map(|(prim, _)| prim)
                    .unwrap_or_else(|| connection.clone());
                if let Ok(target) = stage.prim(target_path) {
                    if shader_id(&target).as_deref() == Some("UsdUVTexture") {
                        hint.base_color_texture = read_texture(stage, stage_dir, &target);
                    }
                    // A UsdPrimvarReader_float3 reading `displayColor` is a
                    // flat colour expressed as a material input: the mesh's
                    // displayColor already carries it.
                }
            } else if let Some(value) = color.get::<SdfValue>().ok().flatten() {
                hint.base_color_factor = color3(&value);
            }
        }
    }
    if hint.display_color.is_some()
        || hint.base_color_factor.is_some()
        || hint.base_color_texture.is_some()
    {
        Some(hint)
    } else {
        None
    }
}

fn shader_id(prim: &Prim) -> Option<String> {
    value(prim, "info:id").and_then(|value| match value {
        SdfValue::Token(token) => Some(token.as_str().to_owned()),
        SdfValue::String(text) => Some(text),
        _ => None,
    })
}

fn read_texture(
    stage: &Stage,
    stage_dir: &std::path::Path,
    prim: &Prim,
) -> Option<MaterialTexture> {
    let file = value(prim, "inputs:file").and_then(|value| match value {
        SdfValue::AssetPath(asset) => Some(
            asset
                .resolved_path()
                .unwrap_or_else(|| asset.asset_path())
                .to_owned(),
        ),
        SdfValue::String(text) => Some(text),
        SdfValue::Token(token) => Some(token.as_str().to_owned()),
        _ => None,
    })?;
    if file.is_empty() {
        return None;
    }
    let resolved = if std::path::Path::new(&file).is_absolute() {
        std::path::PathBuf::from(&file)
    } else {
        stage_dir.join(&file)
    };
    let mut texture = MaterialTexture {
        file,
        path: resolved.to_string_lossy().into_owned(),
        ..MaterialTexture::default()
    };

    if let Some(connection) = prim
        .attribute("inputs:st")
        .connections()
        .ok()
        .and_then(|connections| connections.into_iter().next())
    {
        let reader_path = connection
            .split_property()
            .map(|(prim, _)| prim)
            .unwrap_or_else(|| connection.clone());
        if let Ok(reader) = stage.prim(reader_path) {
            if let Some(name) = value(&reader, "inputs:varname").and_then(|value| match value {
                SdfValue::Token(token) => Some(token.as_str().to_owned()),
                SdfValue::String(text) => Some(text),
                _ => None,
            }) {
                if !name.is_empty() {
                    texture.uv_primvar = name;
                }
            }
        }
    }
    if let Some(scale) = value(prim, "inputs:scale").as_ref().and_then(color4) {
        texture.scale = scale;
    }
    if let Some(bias) = value(prim, "inputs:bias").as_ref().and_then(color4) {
        texture.bias = bias;
    }
    texture.wrap_s = value(prim, "inputs:wrapS")
        .and_then(|value| wrap_mode(&value))
        .unwrap_or(TextureWrap::Repeat);
    texture.wrap_t = value(prim, "inputs:wrapT")
        .and_then(|value| wrap_mode(&value))
        .unwrap_or(TextureWrap::Repeat);
    let color_space = value(prim, "inputs:sourceColorSpace")
        .or_else(|| value(prim, "inputs:colorSpace"))
        .and_then(|value| match value {
            SdfValue::Token(token) => Some(token.as_str().to_ascii_lowercase()),
            SdfValue::String(text) => Some(text.to_ascii_lowercase()),
            _ => None,
        });
    texture.srgb = !matches!(
        color_space.as_deref(),
        Some("raw") | Some("linear") | Some("lin") | Some("data")
    );
    Some(texture)
}

fn wrap_mode(value: &SdfValue) -> Option<TextureWrap> {
    let text = match value {
        SdfValue::Token(token) => token.as_str().to_ascii_lowercase(),
        SdfValue::String(text) => text.to_ascii_lowercase(),
        _ => return None,
    };
    Some(match text.as_str() {
        "clamp" | "black" | "border" => TextureWrap::Clamp,
        "mirror" => TextureWrap::Mirror,
        _ => TextureWrap::Repeat,
    })
}

fn color3(value: &SdfValue) -> Option<[f32; 3]> {
    match value {
        SdfValue::Vec3f(color) => Some([color.x, color.y, color.z]),
        SdfValue::Vec3d(color) => Some([color.x as f32, color.y as f32, color.z as f32]),
        SdfValue::Vec4f(color) => Some([color.x, color.y, color.z]),
        SdfValue::Vec4d(color) => Some([color.x as f32, color.y as f32, color.z as f32]),
        SdfValue::Float(value) => Some([*value; 3]),
        SdfValue::Double(value) => Some([*value as f32; 3]),
        _ => None,
    }
}

fn color4(value: &SdfValue) -> Option<[f32; 4]> {
    match value {
        SdfValue::Vec4f(color) => Some([color.x, color.y, color.z, color.w]),
        SdfValue::Vec4d(color) => Some([
            color.x as f32,
            color.y as f32,
            color.z as f32,
            color.w as f32,
        ]),
        SdfValue::Vec3f(color) => Some([color.x, color.y, color.z, 1.0]),
        SdfValue::Vec3d(color) => Some([color.x as f32, color.y as f32, color.z as f32, 1.0]),
        SdfValue::Float(value) => Some([*value; 4]),
        SdfValue::Double(value) => Some([*value as f32; 4]),
        _ => None,
    }
}

/// Read one UV primvar as per-point texture coordinates.
///
/// `faceVarying` coordinates are authored per face corner: a point shared by
/// corners with different coordinates keeps the first corner's, since the
/// renderer's vertex has one UV.
fn read_uv_primvar(
    prim: &Prim,
    name: &str,
    points: usize,
    counts: &[i32],
    face_offsets: &[(usize, usize)],
    face_indices: &[i32],
) -> Option<Vec<[f32; 2]>> {
    let attribute_name = format!("primvars:{name}");
    let attribute = prim.attribute(&attribute_name);
    let values = value_default_or_first_sample(prim, &attribute_name).and_then(|value| match value {
        SdfValue::Vec2fVec(values) => Some(
            values
                .into_iter()
                .map(|value| [value.x, value.y])
                .collect::<Vec<_>>(),
        ),
        SdfValue::Vec2dVec(values) => Some(
            values
                .into_iter()
                .map(|value| [value.x as f32, value.y as f32])
                .collect::<Vec<_>>(),
        ),
        _ => None,
    })?;
    if values.is_empty() || points == 0 {
        return None;
    }
    let indices =
        value_default_or_first_sample(prim, &format!("primvars:{name}:indices"))
            .and_then(|value| ints(&value));
    let interpolation = attribute
        .get_metadata::<openusd::tf::Token>("interpolation")
        .ok()
        .flatten()
        .map(|token| token.as_str().to_ascii_lowercase());
    let lookup = |index: usize| -> Option<[f32; 2]> {
        let value_index = match &indices {
            Some(indices) => *indices.get(index)? as usize,
            None => index,
        };
        values.get(value_index).copied()
    };
    let mut per_point = vec![None::<[f32; 2]>; points];
    match interpolation.as_deref() {
        Some("constant") => {
            let value = lookup(0)?;
            return Some(vec![value; points]);
        }
        Some("uniform") => {
            for (face, &(start, end)) in face_offsets.iter().enumerate().take(counts.len()) {
                let value = lookup(face);
                for corner in &face_indices[start.min(end)..end] {
                    if let Ok(point) = usize::try_from(*corner)
                        && point < points
                        && per_point[point].is_none()
                    {
                        per_point[point] = value;
                    }
                }
            }
        }
        Some("faceVarying") => {
            let corner_sized = indices
                .as_ref()
                .map(|indices| indices.len() == face_indices.len())
                .unwrap_or(values.len() == face_indices.len());
            if corner_sized {
                for (corner, corner_index) in face_indices.iter().enumerate() {
                    if let Ok(point) = usize::try_from(*corner_index)
                        && point < points
                        && per_point[point].is_none()
                    {
                        per_point[point] = lookup(corner);
                    }
                }
            } else {
                for (point, slot) in per_point.iter_mut().enumerate() {
                    *slot = lookup(point);
                }
            }
        }
        _ => {
            let vertex_sized = indices
                .as_ref()
                .map(|indices| indices.len() == points)
                .unwrap_or(values.len() >= points);
            if vertex_sized {
                for (point, slot) in per_point.iter_mut().enumerate() {
                    *slot = lookup(point);
                }
            } else {
                for (corner, corner_index) in face_indices.iter().enumerate() {
                    if let Ok(point) = usize::try_from(*corner_index)
                        && point < points
                        && per_point[point].is_none()
                    {
                        per_point[point] = lookup(corner);
                    }
                }
            }
        }
    }
    if per_point.iter().all(Option::is_none) {
        return None;
    }
    Some(
        per_point
            .into_iter()
            .map(|value| value.unwrap_or([0.0, 0.0]))
            .collect(),
    )
}

/// Read a mesh's blend shape targets: one [`BlendShapeDef`] per entry of
/// `skel:blendShapeTargets`, named by the parallel `skel:blendShapes` list,
/// with the points each target moves and how far.
///
/// The names are the mesh's own list, which is a subset of the clip's channels
/// in the mesh's own order — so each name is resolved against the clip's
/// channels here, by name. A target whose channel the clip has no weight for,
/// or whose arrays disagree, is left out and reported: a blend shape nothing
/// can drive is not one this pipeline can apply.
fn import_blend_shapes(
    stage: &Stage,
    path: &sdf::Path,
    path_text: &str,
    prim: &Prim,
    points: usize,
    channels: &[String],
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<BlendShapeDef> {
    let targets = relationship_targets(stage, path, "skel:blendShapeTargets");
    if targets.is_empty() {
        return Vec::new();
    }
    let names = value(prim, "skel:blendShapes")
        .as_ref()
        .and_then(token_names)
        .unwrap_or_default();
    if names.len() != targets.len() {
        diagnostics.push(Diagnostic::BlendShapeNamesMismatch {
            mesh: path_text.to_owned(),
            names: names.len(),
            targets: targets.len(),
        });
        return Vec::new();
    }
    let mut shapes = Vec::new();
    let mut inbetweens = 0usize;
    let mut without_normals = 0usize;
    for (index, target) in targets.iter().enumerate() {
        let channel = names[index].clone();
        let Ok(target_prim) = stage.prim(target.clone()) else {
            diagnostics.push(Diagnostic::BlendShapeSkipped {
                mesh: path_text.to_owned(),
                channel,
                reason: format!("its target {target:?} could not be read"),
            });
            continue;
        };
        if target_prim
            .attributes()
            .unwrap_or_default()
            .iter()
            .any(|attribute| attribute.name().starts_with("inbetweens"))
        {
            inbetweens += 1;
        }
        if value(&target_prim, "normalOffsets").is_none() {
            without_normals += 1;
        }
        let Some(offsets) = value(&target_prim, "offsets").as_ref().and_then(points_of) else {
            diagnostics.push(Diagnostic::BlendShapeSkipped {
                mesh: path_text.to_owned(),
                channel,
                reason: "it authors no offsets".into(),
            });
            continue;
        };
        // A target with no `pointIndices` displaces every point in order.
        let indices = match value(&target_prim, "pointIndices").as_ref().and_then(ints) {
            Some(indices) => indices,
            None if offsets.len() == points => (0..points as i32).collect(),
            None => {
                diagnostics.push(Diagnostic::BlendShapeSkipped {
                    mesh: path_text.to_owned(),
                    channel,
                    reason: format!("it has {} offsets and no pointIndices", offsets.len()),
                });
                continue;
            }
        };
        if indices.len() != offsets.len() {
            diagnostics.push(Diagnostic::BlendShapeSkipped {
                mesh: path_text.to_owned(),
                channel,
                reason: format!(
                    "{} pointIndices for {} offsets",
                    indices.len(),
                    offsets.len()
                ),
            });
            continue;
        }
        if indices.iter().any(|index| *index < 0 || *index as usize >= points) {
            diagnostics.push(Diagnostic::BlendShapeSkipped {
                mesh: path_text.to_owned(),
                channel,
                reason: format!("it moves a point outside the mesh's {points}"),
            });
            continue;
        }
        if !channels.iter().any(|name| name == &channel) {
            diagnostics.push(Diagnostic::BlendShapeChannelUnknown {
                mesh: path_text.to_owned(),
                channel,
            });
            continue;
        }
        shapes.push(BlendShapeDef {
            channel,
            point_indices: indices.into_iter().map(|index| index as u32).collect(),
            offsets,
        });
    }
    if inbetweens > 0 {
        diagnostics.push(Diagnostic::BlendShapeInbetweens {
            path: path_text.to_owned(),
            count: inbetweens,
        });
    }
    if without_normals > 0 {
        diagnostics.push(Diagnostic::BlendShapeNormalsMissing {
            path: path_text.to_owned(),
            count: without_normals,
        });
    }
    shapes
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

/// A value authored either as a default or only at time samples: Blender's
/// USD exporter writes a mesh's indexed-UV array as a time sample even when
/// the geometry is static.
fn value_default_or_first_sample(prim: &Prim, name: &str) -> Option<SdfValue> {
    let attribute = prim.attribute(name);
    if let Ok(Some(value)) = attribute.get::<SdfValue>() {
        return Some(value);
    }
    let times = attribute.time_sample_times().ok()?;
    let first = *times.first()?;
    attribute
        .get_at::<SdfValue>(Some(TimeCode::new(first)))
        .ok()
        .flatten()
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
