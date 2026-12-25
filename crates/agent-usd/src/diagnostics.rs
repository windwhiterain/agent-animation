//! Everything the importer refuses to swallow quietly, and the one error type.

use std::fmt;

use thiserror::Error;

/// Something the importer handled in a lossy or surprising way.
///
/// Import never fails because of one of these: the affected mesh or skeleton is
/// either imported with the loss recorded here, or left out while the rest of
/// the stage still loads. The list is the only place such events are visible —
/// there are no silent `return None`s in the import path.
#[derive(Clone, Debug, PartialEq)]
pub enum Diagnostic {
    /// A prim that looks like a skinned mesh (it has `points`) was left out.
    MeshSkipped { path: String, reason: String },
    /// A `Skeleton` could not be used (no joints, or arrays that disagree).
    SkeletonSkipped { path: String, reason: String },
    /// A skeleton was missing a pose array and had it derived from the other.
    SkeletonRepaired { path: String, reason: String },
    /// The mesh asks for a skinning method this importer cannot produce.
    SkinningMethodUnsupported { path: String, method: String },
    /// A `SkelAnimation` could not be used (its arrays disagree with its joints).
    ClipSkipped { path: String, reason: String },
    /// One of a clip's joint-transform arrays does not have one value per
    /// joint; USD's identity for that component is used where it does not fit.
    ClipComponentLength {
        path: String,
        component: &'static str,
        authored: usize,
        joints: usize,
    },
    /// A prim has `points` but no joint influences, so it is not skinned at all.
    MeshNotSkinned { path: String },
    /// A mesh exceeded [`MAX_INFLUENCES`](crate::MAX_INFLUENCES); only that many
    /// of the heaviest influences were kept (and renormalised).
    InfluenceTruncated {
        path: String,
        original: u8,
        kept: u8,
        dropped_max_weight: f32,
    },
    /// The mesh authored no `normals` (or a wrong-sized array), so normals were
    /// computed from the triangles.
    NormalsComputed { path: String },
    /// The mesh's `skel:blendShapes` and `skel:blendShapeTargets` disagree in
    /// length, so none of its blend shapes could be named; they were left out.
    BlendShapeNamesMismatch {
        mesh: String,
        names: usize,
        targets: usize,
    },
    /// One blend shape target could not be read and was left out.
    BlendShapeSkipped {
        mesh: String,
        channel: String,
        reason: String,
    },
    /// The mesh names a blend shape channel its clip has no weight for.
    BlendShapeChannelUnknown { mesh: String, channel: String },
    /// Blend shape targets carry in-between shapes, which are not applied.
    BlendShapeInbetweens { path: String, count: usize },
    /// Blend shape targets author no `normalOffsets`, so a morphed normal is
    /// not known and the mesh's own normals are what there is.
    BlendShapeNormalsMissing { path: String, count: usize },
    /// A clip's `blendShapeWeights` does not have one weight per channel; the
    /// channels past the end read as zero.
    ClipChannelWeights {
        path: String,
        authored: usize,
        channels: usize,
    },
    /// `skel:joints` reordered or subset the skeleton's joints; indices were
    /// remapped to skeleton-global ones.
    JointSubsetRemapped { mesh: String, subset: usize },
    /// `skel:joints` names a joint the bound skeleton does not have; the mesh
    /// was left out.
    JointSubsetUnknown { mesh: String, joint: String },
    /// Neither `primvars:skel:geomBindTransform` nor `skel:geomBindTransform` is
    /// authored, so an identity transform is assumed (usually wrong).
    GeomBindMissing { path: String },
    /// The mesh authored no `skel:skeleton`; the only skeleton in the stage was
    /// used.
    SkeletonInferred { mesh: String, skeleton: String },
    /// A skeleton has no `skel:animationSource` and no clip to fall back on, so
    /// it evaluates at its rest pose.
    SkeletonWithoutClip { path: String },
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MeshSkipped { path, reason } => {
                write!(formatter, "mesh {path} skipped: {reason}")
            }
            Self::SkeletonSkipped { path, reason } => {
                write!(formatter, "skeleton {path} skipped: {reason}")
            }
            Self::SkeletonRepaired { path, reason } => {
                write!(formatter, "skeleton {path} repaired: {reason}")
            }
            Self::SkinningMethodUnsupported { path, method } => {
                write!(
                    formatter,
                    "mesh {path} uses {method} skinning, which is not supported"
                )
            }
            Self::ClipSkipped { path, reason } => {
                write!(formatter, "clip {path} skipped: {reason}")
            }
            Self::ClipComponentLength {
                path,
                component,
                authored,
                joints,
            } => write!(
                formatter,
                "clip {path}: {component} has {authored} values for {joints} joints; \
                 the identity was used where it does not fit"
            ),
            Self::MeshNotSkinned { path } => {
                write!(formatter, "mesh {path} has no skin influences")
            }
            Self::InfluenceTruncated {
                path,
                original,
                kept,
                dropped_max_weight,
            } => write!(
                formatter,
                "mesh {path} has {original} influences per vertex, kept {kept} \
                 (largest dropped weight {dropped_max_weight})"
            ),
            Self::NormalsComputed { path } => {
                write!(formatter, "mesh {path} normals were computed")
            }
            Self::BlendShapeNamesMismatch {
                mesh,
                names,
                targets,
            } => write!(
                formatter,
                "mesh {mesh} names {names} blend shape channels for {targets} targets; \
                 none of them was read"
            ),
            Self::BlendShapeSkipped {
                mesh,
                channel,
                reason,
            } => write!(
                formatter,
                "mesh {mesh} blend shape {channel} skipped: {reason}"
            ),
            Self::BlendShapeChannelUnknown { mesh, channel } => write!(
                formatter,
                "mesh {mesh} names blend shape channel {channel}, which its clip does not have"
            ),
            Self::BlendShapeInbetweens { path, count } => write!(
                formatter,
                "mesh {path} has {count} blend shapes with in-betweens, which are not applied"
            ),
            Self::BlendShapeNormalsMissing { path, count } => write!(
                formatter,
                "mesh {path} has {count} blend shapes with no normalOffsets; its own normals are used"
            ),
            Self::ClipChannelWeights {
                path,
                authored,
                channels,
            } => write!(
                formatter,
                "clip {path}: blendShapeWeights has {authored} values for {channels} channels"
            ),
            Self::JointSubsetRemapped { mesh, subset } => write!(
                formatter,
                "mesh {mesh} skins through a {subset}-joint subset; indices were remapped"
            ),
            Self::JointSubsetUnknown { mesh, joint } => {
                write!(formatter, "mesh {mesh} binds unknown joint {joint}")
            }
            Self::GeomBindMissing { path } => {
                write!(
                    formatter,
                    "mesh {path} has no geomBindTransform; identity assumed"
                )
            }
            Self::SkeletonInferred { mesh, skeleton } => write!(
                formatter,
                "mesh {mesh} authored no skel:skeleton; bound to {skeleton}"
            ),
            Self::SkeletonWithoutClip { path } => {
                write!(
                    formatter,
                    "skeleton {path} has no animation clip; using its rest pose"
                )
            }
        }
    }
}

/// Why a stage could not be imported.
///
/// A partly-usable stage does not produce this: what could not be read is
/// reported through [`Diagnostic`] instead.
#[derive(Debug, Error)]
pub enum ImportError {
    #[error("cannot open USD stage {path}: {message}")]
    Open { path: String, message: String },
    #[error("USD read failed: {0}")]
    Usd(String),
    #[error("skeleton {0} is out of range")]
    SkeletonIndex(usize),
    #[error("malformed skin influences: {0}")]
    Influences(String),
    #[error("clip has no joint {0}")]
    UnknownJoint(String),
    #[error("clip has no blend shape channel {0}")]
    UnknownChannel(String),
    #[error("{0} is not a finite blend shape weight")]
    Weight(f32),
    #[error("clip {path} cannot be keyed: {reason}")]
    Clip { path: String, reason: String },
    #[error("{0} is not a usable time code")]
    Time(f64),
    #[error("{0} is not implemented yet")]
    Unsupported(&'static str),
}

impl From<openusd::Error> for ImportError {
    fn from(error: openusd::Error) -> Self {
        Self::Usd(error.to_string())
    }
}
