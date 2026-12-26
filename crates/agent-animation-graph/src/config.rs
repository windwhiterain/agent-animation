//! A graph as data: what an agent writes, and what an example prints.
//!
//! ```json
//! {
//!   "times": { "start": 101, "end": 173, "step": 1 },
//!   "nodes": [
//!     { "id": "char", "type": "import", "asset": "examples/HumanFemale.walk.usdc" },
//!     { "id": "hold", "type": "freeze", "input": "char", "at": 0 },
//!     { "type": "ik_2bone", "id": "leg", "input": "hold", "root": "LLeg",
//!       "middle": "LKnee", "end": "LFoot",
//!       "target": { "controller": "foot.L" }, "pole": { "direction": [0, -1, 0] } }
//!   ]
//! }
//! ```
//!
//! The graph is a DAG: every node has a unique `id`, an `import` node brings an
//! asset's scene in and has no `input`, a `merge` node takes `inputs` and every
//! other node takes one `input`. A step node is built against its input flow's
//! rig, so the joints it names are settled against the rig it actually reads.

use std::collections::BTreeMap;

use glam::{Mat3, Vec3};
use serde::{Deserialize, Serialize};

use crate::anchor::{Anchor, Axis, Pole};
use crate::animation::{Animation, TIME_EPSILON};
use crate::graph::Graph;
use crate::node::{GraphError, Node};
use crate::nodes::{
    Aim, Blendshape, DEFAULT_BEND_GUIDE_MARGIN, DEFAULT_SOFT_LIMIT_WEIGHT, Freeze, Ik2Bone,
    IkBendGuide, IkComponent, IkConstraint, IkGeneral, IkLimit, IkLimits, IkParameter, IkTarget,
    Move, Orientation, Pin, Pivot, Turn,
};
use crate::rig::Rig;
use crate::track::Track;

/// A graph an agent can write.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GraphConfig {
    #[serde(default)]
    pub times: Times,
    pub nodes: Vec<NodeConfig>,
}

/// The times a graph writes keys at.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Times {
    /// The first time sampled. With `end`, the span the animation's own keys
    /// are read inside; without `end`, there is no span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
    /// The gap between two sampled times. A step needs a span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
}

impl Times {
    /// The times an operation samples: with `step`, strictly the uniform
    /// grid `start + k * step` inside `start..end`, independent of how sparse
    /// or non-uniform the input curves' own keys are. Without `step`, the
    /// animation's key times inside the span (or all of them).
    pub fn resolve(&self, animation: &Animation) -> Result<Vec<f64>, GraphError> {
        let span = match (self.start, self.end) {
            (Some(start), Some(end)) => {
                if !(start.is_finite() && end.is_finite() && end >= start) {
                    return Err(GraphError::Config(format!(
                        "{start}..{end} is not a span of time"
                    )));
                }
                Some((start, end))
            }
            (None, None) => None,
            _ => {
                return Err(GraphError::Config(
                    "a span needs both a start and an end".to_owned(),
                ));
            }
        };
        if let Some(step) = self.step {
            if !(step.is_finite() && step > 0.0) {
                return Err(GraphError::Config(
                    "a step is a positive number of time codes".to_owned(),
                ));
            }
            let (start, end) = span.ok_or_else(|| {
                GraphError::Config("a step needs a span to step across".to_owned())
            })?;
            let count = ((end - start) / step).floor() as usize;
            return Ok((0..=count)
                .map(|index| start + index as f64 * step)
                .filter(|time| *time <= end + TIME_EPSILON)
                .collect());
        }
        Ok(animation.key_times_in(span))
    }
}

/// One node, by kind. `id` is unique in the graph; `input` (or `inputs` on
/// `merge`) names the node whose flow this one reads.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum NodeConfig {
    /// Bring an asset's scene into the graph: its skeleton (the named prim
    /// path, or the first animated skeleton), its clip animation and the axis
    /// rules beside the asset. The only node that names an asset path.
    Import {
        id: String,
        asset: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        skeleton: Option<String>,
    },
    /// A skeleton the graph authors itself — one or more joints and the
    /// keyed curves they move on — brought in as a flow of its own, the way an
    /// `import` brings an asset, except that no file is read: it is a value of
    /// the graph. It can be merged with a character's flow, moved, turned,
    /// pinned and anchored like any joint, addressed as `<node id>:<joint>`.
    ///
    /// One joint is written `joint` with `at`/`basis` (and `translation` /
    /// `rotation` / `scale` keys); several are written `joints`, each with an
    /// optional `parent` naming a joint before it in the list. `at`/`basis`
    /// are the rest transform in the parent's frame — in the world for a root.
    Bone {
        id: String,
        /// One joint's name, with `at`/`basis`/its keyed components.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        joint: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<[f32; 3]>,
        /// Which way the joint faces: its rest linear map as three columns in
        /// the parent's frame (the identity when left out).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        basis: Option<[[f32; 3]; 3]>,
        /// The single joint's keyed components: `[time, value]` keys, in the
        /// joint's own frame.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        translation: Option<Vec<(f64, [f32; 3])>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotation: Option<Vec<(f64, [f32; 4])>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale: Option<Vec<(f64, [f32; 3])>>,
        /// Several joints: names, parents and their rest transforms and keys.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        joints: Vec<BoneJointConfig>,
    },
    /// Merge two scene flows into one: the first input's joints followed by
    /// the second's, one animation holding both inputs' tracks and the union
    /// of their ranges.
    Merge {
        id: String,
        inputs: Vec<String>,
    },
    Freeze {
        id: String,
        input: String,
        at: f64,
    },
    /// Move a joint to a world position, plus an offset over time.
    Move {
        id: String,
        input: String,
        joint: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<Track<[f32; 3]>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        emit: Option<String>,
    },
    /// Turn a joint about an axis by an angle over time.
    Turn {
        id: String,
        input: String,
        joint: String,
        axis: AxisConfig,
        angle: Track<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        emit: Option<String>,
    },
    /// Turn a joint's whole world transform about a point by an angle over
    /// time.
    Pivot {
        id: String,
        input: String,
        joint: String,
        about: AnchorConfig,
        axis: [f32; 3],
        angle: Track<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        emit: Option<String>,
    },
    /// Hold a joint's world position, its world orientation, or both.
    Pin {
        id: String,
        input: String,
        joint: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<AnchorConfig>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        orientation: Option<OrientationConfig>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        emit: Option<String>,
    },
    /// Swing a joint's stick toward a direction over time.
    Aim {
        id: String,
        input: String,
        joint: String,
        direction: Track<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        emit: Option<String>,
    },
    /// Solve a two-bone limb toward a target.
    #[serde(rename = "ik_2bone")]
    Ik2Bone {
        id: String,
        input: String,
        root: String,
        middle: String,
        end: String,
        target: AnchorConfig,
        pole: PoleConfig,
        /// Which way the middle joint faces, as far as the solved bones leave
        /// it free: the roll about the bone leading to the end is chosen to
        /// match this orientation as closely as it can. A target bone's own
        /// world orientation is written `{ "joint": "Target" }`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        orientation: Option<OrientationConfig>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        emit: Option<String>,
    },
    /// The editor: cut a stretch of each input clip, place the cuts on one
    /// output clock and blend them, in the order written, into one clip. The
    /// first input is what plays wherever no cut covers the time.
    Mix {
        id: String,
        inputs: Vec<String>,
        clips: Vec<MixClipConfig>,
    },
    /// Optimize configured animation parameters against weighted world targets,
    /// subject to constraints and limits.
    #[serde(rename = "ik_general")]
    IkGeneral {
        id: String,
        input: String,
        parameters: Vec<IkParameterConfig>,
        targets: Vec<IkTargetConfig>,
        /// What the solve must meet exactly.
        #[serde(default)]
        constraints: Vec<IkConstraintConfig>,
        /// What the solve must stay inside.
        #[serde(default)]
        limits: Vec<IkLimitConfig>,
        /// Temporary barrier guides that steer limbs off collinearity while
        /// the barrier is active and let go as `μ` approaches its floor.
        #[serde(default)]
        bend_guides: Vec<IkBendGuideConfig>,
        #[serde(default = "default_iterations")]
        iterations: usize,
        #[serde(default = "default_tolerance")]
        tolerance: f32,
        #[serde(default = "default_damping")]
        damping: f32,
        /// The barrier parameter the solve starts with.
        #[serde(default = "default_barrier")]
        barrier: f32,
        #[serde(default = "default_regularization")]
        regularization: f32,
        /// Whether each sampled time starts from the previous time's solution
        /// delta applied to this time's animation.
        #[serde(default = "default_warm_start")]
        warm_start: bool,
        /// Weight of the residual between this time's solved delta and the
        /// previous time's solved delta.
        #[serde(default = "default_warm_weight")]
        warm_weight: f32,
        /// Whether the rotation chart re-centers into the base near the cut
        /// locus, keeping the rotation vector far from the half-turn singularity.
        #[serde(default = "default_recenter")]
        recenter: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        emit: Option<String>,
    },
    /// Key blend shape channel weights. A name is a channel of the rig's clip
    /// — its full path, whose track is the weight written — or an alias of the
    /// asset's face table (`jawOpen`), which drives one channel or several,
    /// each at a base (where the channel sits when the alias is 0, its rest
    /// weight) plus the alias's scale times the track. Two names that share a
    /// channel add their weights on it. Every channel the node does not name
    /// keeps the weight the clip's rest sample carries.
    Blendshape {
        id: String,
        input: String,
        /// Channel or alias tracks, written in the graph.
        #[serde(default)]
        channels: BTreeMap<String, Track<f32>>,
        /// A file of more of the same: a JSON object of `[time, value]` keys
        /// by channel or alias name, for a list of keys too long to sit in the
        /// graph file. What `channels` names is written after the file, so it
        /// wins.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
    },
}

/// One joint of a `bone` node: its name, the joint it hangs off inside the
/// same node, its rest transform and the keys its components move on.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoneJointConfig {
    /// The joint's name.
    pub joint: String,
    /// The joint of the same node this one hangs off; a root when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Where the joint's origin sits in its parent's frame (in the world for
    /// a root) when no curve moves it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[f32; 3]>,
    /// Which way it faces: its rest linear map as three columns, in its
    /// parent's frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<[[f32; 3]; 3]>,
    /// Keyed local translation: `[time, [x, y, z]]` keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<Vec<(f64, [f32; 3])>>,
    /// Keyed local rotation, as `[time, [w, x, y, z]]` keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<Vec<(f64, [f32; 4])>>,
    /// Keyed local scale: `[time, [x, y, z]]` keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<Vec<(f64, [f32; 3])>>,
}

/// A place in the world a node anchors on.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorConfig {
    /// A fixed world position.
    Point([f32; 3]),
    /// A world position over time: a `Track`, so the bare position or its
    /// keys.
    Path(Track<[f32; 3]>),
    /// Where a joint of the animation the node reads is.
    Joint(String),
    /// A point in a joint's own frame, carried by that joint's world transform
    /// at each time.
    Frame { joint: String, offset: [f32; 3] },
    /// Where a controller a previous node handed on is.
    Controller(String),
}

/// The axis a node turns about.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisConfig {
    /// A world direction.
    World([f32; 3]),
    /// A direction in the joint's own frame.
    Local([f32; 3]),
}

/// A parameter set: a single joint, or a chain of adjacent joints moved as one
/// rigid unit. The string form optimizes translation and rotation; the object
/// form names the components explicitly.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum IkParameterConfig {
    Joint(String),
    Detailed {
        joint: String,
        #[serde(default = "default_components")]
        components: Vec<IkComponentConfig>,
    },
    /// A chain of adjacent joints, listed from its root down. Only the
    /// root's configured components are variables; the joints below it keep
    /// their local poses, so the chain moves as one unit.
    Chain {
        chain: Vec<String>,
        #[serde(default = "default_components")]
        components: Vec<IkComponentConfig>,
    },
}

/// One configurable joint-local component.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IkComponentConfig {
    Translation,
    Rotation,
    Scale,
}

/// A world position or orientation a joint is constrained to have. A
/// constraint has no weight: the solve meets it or fails, at every sampled
/// time the node is given. A contact that holds only for part of a clip is a
/// stretch cut out with a `mix`, solved on its own, and cut back in.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum IkConstraintConfig {
    Position {
        joint: String,
        position: AnchorConfig,
    },
    Orientation {
        joint: String,
        orientation: OrientationConfig,
    },
    /// The joint's own offset from its parent, as the animation gives it: the
    /// bone it sits on. Declared last, so a constraint that names a position
    /// or an orientation is read as one.
    Bone { joint: String },
}

/// A bound the solve keeps on a configured joint.
///
/// The axis bounds are kept strictly: the solve meets them or fails and says
/// which joint is off and by how much. The swing-twist bound is soft: the
/// solve draws the joint back inside it, and breaks it only when a contact
/// needs it to.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum IkLimitConfig {
    /// Inclusive bounds on the three axes of a component of the joint's local
    /// pose, in the units the component is kept in: scene units, factors, or
    /// radians of rotation from the joint's rest pose, as the rotation vector
    /// of the change, axis by axis in the joint's parent frame. `null` leaves
    /// an axis unbounded.
    Axes {
        joint: String,
        component: IkComponentConfig,
        #[serde(default)]
        min: [Option<f64>; 3],
        #[serde(default)]
        max: [Option<f64>; 3],
    },
    /// A soft bound on a joint's rotation, measured on its swing-twist split:
    /// how far the joint may twist about an axis, and how far it may swing off
    /// it.
    ///
    /// The measure is the joint's own rotation from its rest pose, split on
    /// the axis: the twist about it and the swing off it. The bound is soft:
    /// the solve draws the joint back inside it, and breaks it only when a
    /// contact needs it to.
    SwingTwist {
        joint: String,
        /// The axis the joint twists about, in the joint's own frame: the
        /// joint's stick — the direction its bone follows — when it is not
        /// given.
        #[serde(default)]
        axis: Option<[f64; 3]>,
        /// The cone the swing may open to, in radians.
        #[serde(default)]
        swing: Option<f64>,
        /// The range the twist may take, in radians.
        #[serde(default)]
        twist: Option<(f64, f64)>,
        /// How hard the bound is held.
        #[serde(default)]
        weight: Option<f64>,
        /// The level the bound is held at: a bound at a higher level than a
        /// target is what the target gives way to.
        #[serde(default)]
        priority: u32,
    },
}

/// A weighted world position or orientation target. Its weight is a `Track`,
/// so a target can fade in and out over clip time.
///
/// A target's `priority` is the level of the hierarchy it sits at: a larger
/// number is a higher priority. All of a node's targets and soft bounds at
/// one priority are solved together as one weighted loss, and each level
/// leaves what it reached held for the levels below — so a target at a higher
/// priority than another is met first and never given up to it. Every target
/// at the same priority is the one weighted loss the node has always solved;
/// leaving `priority` out is that.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum IkTargetConfig {
    Position {
        joint: String,
        position: AnchorConfig,
        #[serde(default = "full")]
        weight: Track<f32>,
        #[serde(default)]
        priority: u32,
    },
    Orientation {
        joint: String,
        orientation: OrientationConfig,
        #[serde(default = "full")]
        weight: Track<f32>,
        #[serde(default)]
        priority: u32,
    },
}

/// A temporary bend guide on a three-joint limb (`root`, `middle`, `end`).
///
/// It adds a temporary logarithmic-barrier row of its own (separate from
/// strict limit rows): the signed bend sine, positive with the middle joint on
/// the pole side, is pulled above `-sin(margin)`. The boundary sits past straight, so a straight
/// limb starts with positive slack and a pull toward the pole. This guide's
/// own barrier parameter anneals to exact zero in the early sweeps and the
/// remaining sweeps polish the original program alone, so it is not a minimum
/// bend limit and does not change the converged point's KKT conditions.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IkBendGuideConfig {
    /// Three adjacent joint names: limb root, bending joint, limb end.
    /// `middle` must have a configured rotation parameter.
    pub chain: [String; 3],
    /// Which side of the limb the guide bends toward.
    pub pole: PoleConfig,
    /// Radians past straight where the auxiliary barrier boundary sits
    /// (default `0.05`, positive and below π/2).
    #[serde(default = "default_bend_guide_margin")]
    pub margin: f64,
}

impl IkBendGuideConfig {
    fn resolve(&self, rig: &Rig) -> Result<IkBendGuide, GraphError> {
        Ok(IkBendGuide {
            chain: [
                joint(rig, &self.chain[0])?,
                joint(rig, &self.chain[1])?,
                joint(rig, &self.chain[2])?,
            ],
            pole: self.pole.resolve(rig)?,
            margin: self.margin,
        })
    }
}

/// Which way the middle joint of a limb is pushed.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoleConfig {
    /// A world direction.
    Direction([f32; 3]),
    /// Toward a place in the world, from the limb's root.
    Toward(AnchorConfig),
}

/// One cut of one input clip, placed on a mix's clock.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MixClipConfig {
    /// The input this cut takes from, one of the mix's `inputs`.
    pub input: String,
    /// The stretch of the clip cut out: its own time. The whole clip when left
    /// out.
    #[serde(rename = "from", default, skip_serializing_if = "Option::is_none")]
    pub from: Option<f64>,
    #[serde(rename = "to", default, skip_serializing_if = "Option::is_none")]
    pub to: Option<f64>,
    /// Where the cut sits on the output clock. The previous cut's end, and the
    /// first sampled time for the first cut, when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    /// Output time per input time: 2 plays the cut at half speed, 0.5 at
    /// double. One when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stretch: Option<f64>,
    /// How long the cut takes on the output clock: an alternative to
    /// `stretch`, which it sets to `duration / (to - from)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    /// The output-time window the cut eases in across, over what is under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<BlendConfig>,
}

/// A transition window, in output time: the stretch a cut's weight rises from
/// 0 to 1 across.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BlendConfig {
    /// `[start, end]` in output time, eased smooth.
    Window([f64; 2]),
    /// The same with the easing named.
    Shape {
        from: f64,
        to: f64,
        #[serde(default)]
        ease: Ease,
    },
}

/// How a blend window carries a cut from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    /// Smoothstep: starts and ends at rest.
    #[default]
    Smooth,
    /// A straight ramp.
    Linear,
}

impl Ease {
    /// The weight `u` of the way across the window, `u` in 0..1.
    pub fn ease(self, u: f64) -> f64 {
        let u = u.clamp(0.0, 1.0);
        match self {
            Self::Linear => u,
            Self::Smooth => u * u * (3.0 - 2.0 * u),
        }
    }
}

/// Which way a pinned joint faces.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrientationConfig {
    /// The basis a controller a previous node handed on stands for.
    Controller(String),
    /// A joint's own world orientation at each time, in the animation the node
    /// reads.
    Joint(String),
    /// The joint's own world orientation at the first sampled time.
    Reference,
    /// A world linear map as its three columns: the joint's world transform is
    /// to have exactly this orientation. A reflection on a chain that mirrors a
    /// side.
    World([[f32; 3]; 3]),
}

fn full() -> Track<f32> {
    Track::held(1.0)
}

fn default_iterations() -> usize {
    24
}

fn default_tolerance() -> f32 {
    1.0e-4
}

fn default_damping() -> f32 {
    1.0e-3
}

fn default_barrier() -> f32 {
    0.1
}

fn default_bend_guide_margin() -> f64 {
    DEFAULT_BEND_GUIDE_MARGIN
}

fn default_regularization() -> f32 {
    1.0
}

fn default_warm_start() -> bool {
    true
}

fn default_warm_weight() -> f32 {
    0.0
}

fn default_recenter() -> bool {
    true
}

fn default_components() -> Vec<IkComponentConfig> {
    vec![IkComponentConfig::Translation, IkComponentConfig::Rotation]
}

fn component(component: IkComponentConfig) -> IkComponent {
    match component {
        IkComponentConfig::Translation => IkComponent::Translation,
        IkComponentConfig::Rotation => IkComponent::Rotation,
        IkComponentConfig::Scale => IkComponent::Scale,
    }
}

impl IkParameterConfig {
    fn resolve(&self, rig: &Rig) -> Result<IkParameter, GraphError> {
        match self {
            Self::Joint(name) => Ok(IkParameter {
                chain: vec![joint(rig, name)?],
                components: vec![IkComponent::Translation, IkComponent::Rotation],
            }),
            Self::Detailed {
                joint: name,
                components,
            } => Ok(IkParameter {
                chain: vec![joint(rig, name)?],
                components: components
                    .iter()
                    .map(|component| self::component(*component))
                    .collect(),
            }),
            Self::Chain { chain, components } => Ok(IkParameter {
                chain: chain
                    .iter()
                    .map(|name| joint(rig, name))
                    .collect::<Result<_, _>>()?,
                components: components
                    .iter()
                    .map(|component| self::component(*component))
                    .collect(),
            }),
        }
    }
}

impl IkTargetConfig {
    fn resolve(&self, rig: &Rig) -> Result<IkTarget, GraphError> {
        Ok(match self {
            Self::Position {
                joint: name,
                position,
                weight,
                priority,
            } => IkTarget::Position {
                joint: joint(rig, name)?,
                anchor: position.resolve(rig)?,
                weight: weight.clone(),
                priority: *priority,
            },
            Self::Orientation {
                joint: name,
                orientation,
                weight,
                priority,
            } => IkTarget::Orientation {
                joint: joint(rig, name)?,
                orientation: orientation.resolve(rig)?,
                weight: weight.clone(),
                priority: *priority,
            },
        })
    }
}

impl AnchorConfig {
    fn resolve(&self, rig: &Rig) -> Result<Anchor, GraphError> {
        Ok(match self {
            Self::Point(point) => Anchor::Point(Vec3::from_array(*point)),
            Self::Path(path) => Anchor::Path(path.clone()),
            Self::Joint(name) => Anchor::Joint(joint(rig, name)?),
            Self::Frame {
                joint: name,
                offset,
            } => Anchor::Frame {
                joint: joint(rig, name)?,
                offset: Vec3::from_array(*offset),
            },
            Self::Controller(name) => Anchor::Controller(name.clone()),
        })
    }
}

impl PoleConfig {
    fn resolve(&self, rig: &Rig) -> Result<Pole, GraphError> {
        Ok(match self {
            Self::Direction(vector) => Pole::Direction(direction(*vector)?),
            Self::Toward(anchor) => Pole::Toward(anchor.resolve(rig)?),
        })
    }
}

impl NodeConfig {
    /// The node's unique id.
    pub fn id(&self) -> &str {
        match self {
            Self::Import { id, .. }
            | Self::Bone { id, .. }
            | Self::Merge { id, .. }
            | Self::Mix { id, .. }
            | Self::Freeze { id, .. }
            | Self::Move { id, .. }
            | Self::Turn { id, .. }
            | Self::Pivot { id, .. }
            | Self::Pin { id, .. }
            | Self::Aim { id, .. }
            | Self::Ik2Bone { id, .. }
            | Self::IkGeneral { id, .. }
            | Self::Blendshape { id, .. } => id,
        }
    }

    /// The id of the node this step reads, or `None` for an `import`, `merge`
    /// or `mix` node (whose inputs are its `inputs` list).
    pub fn input(&self) -> Option<&str> {
        match self {
            Self::Import { .. } | Self::Bone { .. } | Self::Merge { .. } | Self::Mix { .. } => None,
            Self::Freeze { input, .. }
            | Self::Move { input, .. }
            | Self::Turn { input, .. }
            | Self::Pivot { input, .. }
            | Self::Pin { input, .. }
            | Self::Aim { input, .. }
            | Self::Ik2Bone { input, .. }
            | Self::IkGeneral { input, .. }
            | Self::Blendshape { input, .. } => Some(input),
        }
    }

    /// Which times this node reads besides the ones it is asked for, and
    /// whether its answer at one sampled time follows from the times before
    /// it: what a composition that answers a few times on their own
    /// ([`Graph::compose_at`]) pulls through the graph.
    ///
    /// A node that reads nothing else is its own answer at each sampled time:
    /// - `freeze` reads its input at `at` and nowhere else;
    /// - `pin` and `ik_general` read the clip's first sampled pose for an
    ///   orientation `reference`;
    /// - `ik_general` with `warm_start` starts each sampled time's solve from
    ///   the sampled time before it, so its answer at one time depends on the
    ///   times up to it.
    pub fn time_reads(&self) -> crate::node::TimeReads {
        use crate::node::TimeReads;
        match self {
            Self::Freeze { at, .. } => TimeReads {
                fixed: Some(*at),
                ..TimeReads::default()
            },
            Self::Pin { orientation, .. } | Self::Ik2Bone { orientation, .. } => TimeReads {
                first: matches!(orientation, Some(OrientationConfig::Reference)),
                ..TimeReads::default()
            },
            Self::IkGeneral {
                warm_start,
                targets,
                constraints,
                ..
            } => TimeReads {
                chain: *warm_start,
                first: targets.iter().any(|target| {
                    matches!(
                        target,
                        IkTargetConfig::Orientation {
                            orientation: OrientationConfig::Reference,
                            ..
                        }
                    )
                }) || constraints.iter().any(|constraint| {
                    matches!(
                        constraint,
                        IkConstraintConfig::Orientation {
                            orientation: OrientationConfig::Reference,
                            ..
                        }
                    )
                }),
                fixed: None,
            },
            _ => TimeReads::default(),
        }
    }

    /// Every node id this one reads: none for an `import`, the input list for
    /// a `merge` or a `mix`, and the one `input` for a step.
    pub fn inputs(&self) -> Vec<&str> {
        match self {
            Self::Import { .. } | Self::Bone { .. } => Vec::new(),
            Self::Merge { inputs, .. } => inputs.iter().map(String::as_str).collect(),
            Self::Mix { inputs, .. } => inputs.iter().map(String::as_str).collect(),
            _ => self.input().into_iter().collect(),
        }
    }

    /// What the node is called in a configuration file.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Import { .. } => "import",
            Self::Bone { .. } => "bone",
            Self::Merge { .. } => "merge",
            Self::Mix { .. } => "mix",
            Self::Freeze { .. } => "freeze",
            Self::Move { .. } => "move",
            Self::Turn { .. } => "turn",
            Self::Pivot { .. } => "pivot",
            Self::Pin { .. } => "pin",
            Self::Aim { .. } => "aim",
            Self::Ik2Bone { .. } => "ik_2bone",
            Self::IkGeneral { .. } => "ik_general",
            Self::Blendshape { .. } => "blendshape",
        }
    }

    /// The joints a `bone` node authors: its `joints` list when written, or
    /// the one `joint` with the node's own `at`/`basis` and keys.
    pub fn bone_joints(&self) -> Result<Vec<BoneJointConfig>, GraphError> {
        let Self::Bone {
            id,
            joint,
            at,
            basis,
            translation,
            rotation,
            scale,
            joints,
        } = self
        else {
            return Err(GraphError::Config(format!(
                "{} node {} is not a bone",
                self.kind(),
                self.id()
            )));
        };
        if !joints.is_empty() {
            if joint.is_some()
                || at.is_some()
                || basis.is_some()
                || translation.is_some()
                || rotation.is_some()
                || scale.is_some()
            {
                return Err(GraphError::Config(format!(
                    "bone node {id} writes both joint and joints; write one or the other"
                )));
            }
            return Ok(joints.clone());
        }
        let name = joint.clone().ok_or_else(|| {
            GraphError::Config(format!("bone node {id} needs a joint or a joints list"))
        })?;
        Ok(vec![BoneJointConfig {
            joint: name,
            parent: None,
            at: *at,
            basis: *basis,
            translation: translation.clone(),
            rotation: rotation.clone(),
            scale: scale.clone(),
        }])
    }

    /// Build a step node for `rig`. `import`, `merge` and `mix` change which
    /// flow a step reads rather than writing a delta, so the graph runs them
    /// itself.
    pub fn build(&self, rig: &Rig) -> Result<Box<dyn Node>, GraphError> {
        Ok(match self {
            Self::Import { .. } | Self::Bone { .. } | Self::Merge { .. } | Self::Mix { .. } => {
                return Err(GraphError::Config(format!(
                    "{} node {} does not build against one rig",
                    self.kind(),
                    self.id()
                )));
            }
            Self::Freeze { at, .. } => Box::new(Freeze { at: *at }),
            Self::Move {
                joint: name,
                to,
                by,
                emit,
                ..
            } => Box::new(Move {
                joint: joint(rig, name)?,
                to: to.map(Vec3::from_array),
                by: by.clone(),
                emit: emit.clone(),
            }),
            Self::Turn {
                joint: name,
                axis: axis_config,
                angle,
                emit,
                ..
            } => Box::new(Turn {
                joint: joint(rig, name)?,
                axis: match axis_config {
                    AxisConfig::World(axis) => Axis::World(direction(*axis)?),
                    AxisConfig::Local(axis) => Axis::Local(direction(*axis)?),
                },
                angle: angle.clone(),
                emit: emit.clone(),
            }),
            Self::Pivot {
                joint: name,
                about,
                axis,
                angle,
                emit,
                ..
            } => Box::new(Pivot {
                joint: joint(rig, name)?,
                about: about.resolve(rig)?,
                axis: direction(*axis)?,
                angle: angle.clone(),
                emit: emit.clone(),
            }),
            Self::Pin {
                joint: name,
                position,
                orientation,
                emit,
                ..
            } => Box::new(Pin {
                joint: joint(rig, name)?,
                position: position
                    .as_ref()
                    .map(|anchor| anchor.resolve(rig))
                    .transpose()?,
                orientation: orientation
                    .as_ref()
                    .map(|orientation| orientation.resolve(rig))
                    .transpose()?,
                emit: emit.clone(),
            }),
            Self::Aim {
                joint: name,
                direction: aim,
                emit,
                ..
            } => Box::new(Aim {
                joint: joint(rig, name)?,
                direction: aim.clone(),
                emit: emit.clone(),
            }),
            Self::Ik2Bone {
                root,
                middle,
                end,
                target,
                pole,
                orientation,
                emit,
                ..
            } => Box::new(Ik2Bone {
                root: joint(rig, root)?,
                middle: joint(rig, middle)?,
                end: joint(rig, end)?,
                target: target.resolve(rig)?,
                pole: pole.resolve(rig)?,
                orientation: orientation
                    .as_ref()
                    .map(|orientation| orientation.resolve(rig))
                    .transpose()?,
                emit: emit.clone(),
            }),
            Self::IkGeneral {
                parameters,
                targets,
                constraints,
                limits,
                bend_guides,
                iterations,
                tolerance,
                damping,
                barrier,
                regularization,
                warm_start,
                warm_weight,
                recenter,
                emit,
                ..
            } => Box::new(IkGeneral {
                parameters: parameters
                    .iter()
                    .map(|parameter| parameter.resolve(rig))
                    .collect::<Result<_, _>>()?,
                targets: targets
                    .iter()
                    .map(|target| target.resolve(rig))
                    .collect::<Result<_, _>>()?,
                constraints: constraints
                    .iter()
                    .map(|constraint| constraint.resolve(rig))
                    .collect::<Result<_, _>>()?,
                limits: limits
                    .iter()
                    .map(|limit| limit.resolve(rig))
                    .collect::<Result<_, _>>()?,
                bend_guides: bend_guides
                    .iter()
                    .map(|guide| guide.resolve(rig))
                    .collect::<Result<_, _>>()?,
                iterations: *iterations,
                tolerance: *tolerance,
                damping: *damping,
                barrier: *barrier,
                regularization: *regularization,
                warm_start: *warm_start,
                warm_weight: *warm_weight,
                recenter: *recenter,
                emit: emit.clone(),
            }),
            Self::Blendshape { channels, from, .. } => {
                let mut tracks: BTreeMap<String, Track<f32>> = BTreeMap::new();
                if let Some(path) = from {
                    let text = std::fs::read_to_string(path).map_err(|error| {
                        GraphError::Config(format!(
                            "blendshape node {}: {path}: {error}",
                            self.id()
                        ))
                    })?;
                    let file: BTreeMap<String, Track<f32>> =
                        serde_json::from_str(&text).map_err(|error| {
                            GraphError::Config(format!(
                                "blendshape node {}: {path}: {error}",
                                self.id()
                            ))
                        })?;
                    tracks.extend(file);
                }
                tracks.extend(channels.clone());
                // Two names may drive the same channel — two aliases that
                // share a lip, a blink and a squint that share a lid — and
                // their weights add on it: each is a delta from the base the
                // channel sits at when nothing is keyed.
                let mut resolved: BTreeMap<usize, (f32, Vec<(f32, Track<f32>)>)> = BTreeMap::new();
                for (name, track) in &tracks {
                    for (channel, base, scale) in face_channels(rig, name)? {
                        let entry = resolved.entry(channel).or_insert((base, Vec::new()));
                        if (entry.0 - base).abs() > 1.0e-6 {
                            return Err(GraphError::Config(format!(
                                "blendshape node {}: {name} puts {} at {base}, but another name puts it at {}",
                                self.id(),
                                rig.channel_name(channel),
                                entry.0
                            )));
                        }
                        entry.1.push((scale, track.clone()));
                    }
                }
                Box::new(Blendshape {
                    channels: resolved
                        .into_iter()
                        .map(|(channel, (base, contributions))| (channel, base, contributions))
                        .collect(),
                })
            }
        })
    }
}

impl IkConstraintConfig {
    fn resolve(&self, rig: &Rig) -> Result<IkConstraint, GraphError> {
        Ok(match self {
            Self::Position {
                joint: name,
                position,
            } => IkConstraint::Position {
                joint: joint(rig, name)?,
                anchor: position.resolve(rig)?,
            },
            Self::Orientation {
                joint: name,
                orientation,
            } => IkConstraint::Orientation {
                joint: joint(rig, name)?,
                orientation: orientation.resolve(rig)?,
            },
            Self::Bone { joint: name } => IkConstraint::Bone {
                joint: joint(rig, name)?,
            },
        })
    }
}

impl IkLimitConfig {
    fn resolve(&self, rig: &Rig) -> Result<IkLimit, GraphError> {
        Ok(match self {
            Self::Axes {
                joint: name,
                component: kind,
                min,
                max,
            } => IkLimit::Axes {
                joint: joint(rig, name)?,
                component: component(*kind),
                bounds: IkLimits {
                    min: *min,
                    max: *max,
                },
            },
            Self::SwingTwist {
                joint: name,
                axis,
                swing,
                twist,
                weight,
                priority,
            } => IkLimit::SwingTwist {
                joint: joint(rig, name)?,
                axis: axis.map(|axis| Vec3::from_array(axis.map(|value| value as f32))),
                swing: *swing,
                twist: *twist,
                weight: weight.unwrap_or(DEFAULT_SOFT_LIMIT_WEIGHT),
                priority: *priority,
            },
        })
    }
}

impl OrientationConfig {
    fn resolve(&self, rig: &Rig) -> Result<Orientation, GraphError> {
        Ok(match self {
            Self::Controller(name) => Orientation::Controller(name.clone()),
            Self::Joint(name) => Orientation::Joint(joint(rig, name)?),
            Self::Reference => Orientation::Reference,
            Self::World(columns) => Orientation::World(Mat3::from_cols(
                Vec3::from_array(columns[0]),
                Vec3::from_array(columns[1]),
                Vec3::from_array(columns[2]),
            )),
        })
    }
}

impl GraphConfig {
    /// Read a graph from JSON, checking that its ids and inputs form a DAG.
    pub fn from_json(text: &str) -> Result<Self, GraphError> {
        let config: Self =
            serde_json::from_str(text).map_err(|error| GraphError::Config(error.to_string()))?;
        crate::graph::topological_order(&config.nodes)?;
        Ok(config)
    }

    /// The graph as JSON.
    pub fn to_json(&self) -> Result<String, GraphError> {
        serde_json::to_string_pretty(self).map_err(|error| GraphError::Config(error.to_string()))
    }

    /// Build the DAG: every joint reference is looked up when the graph
    /// runs, against the rig of the flow that node reads.
    pub fn build(&self) -> Result<Graph, GraphError> {
        Graph::new(self.times.clone(), self.nodes.clone())
    }
}

impl Graph {
    /// Read a graph from JSON.
    pub fn from_json(text: &str) -> Result<Self, GraphError> {
        GraphConfig::from_json(text)?.build()
    }
}

/// The index of a joint the configuration names.
fn joint(rig: &Rig, name: &str) -> Result<usize, GraphError> {
    rig.joint(name)
        .ok_or_else(|| GraphError::UnknownJoint(name.to_owned()))
}

/// What a name in a `blendshape` node keys: a channel of the rig's clip (by
/// its full path), or an alias of the asset's face table — one or more
/// channels, each with the base it sits at and the scale the alias puts on
/// it.
fn face_channels(rig: &Rig, name: &str) -> Result<Vec<(usize, f32, f32)>, GraphError> {
    if let Some(channel) = rig.channel(name) {
        return Ok(vec![(channel, 0.0, 1.0)]);
    }
    if let Some(targets) = rig.face().targets(name) {
        let mut resolved = Vec::with_capacity(targets.len());
        for target in targets {
            let channel = rig.channel(&target.channel).ok_or_else(|| {
                GraphError::Config(format!(
                    "face alias {name} names {}, which the rig's clip does not have",
                    target.channel
                ))
            })?;
            resolved.push((channel, target.base, target.scale));
        }
        return Ok(resolved);
    }
    Err(GraphError::UnknownChannel(with_nearest(rig, name)))
}

/// `name`, and the names the rig does have that look like it: the nearest
/// channels and aliases, so a typo says what it might have meant.
fn with_nearest(rig: &Rig, name: &str) -> String {
    let near = nearest(rig, name);
    if near.is_empty() {
        return name.to_owned();
    }
    format!("{name}; the rig has {}", near.join(", "))
}

/// Up to five channels and aliases whose last `:`-separated part, or whole
/// name, matches `name`'s.
fn nearest(rig: &Rig, name: &str) -> Vec<String> {
    let tail = name.rsplit(':').next().unwrap_or(name).to_ascii_lowercase();
    if tail.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<String> = rig
        .channels()
        .iter()
        .map(String::as_str)
        .chain(rig.face().names())
        .filter(|candidate| {
            let last = candidate
                .rsplit(':')
                .next()
                .unwrap_or(candidate)
                .to_ascii_lowercase();
            last == tail || last.contains(&tail) || candidate.to_ascii_lowercase().contains(&tail)
        })
        .map(str::to_owned)
        .collect();
    hits.truncate(5);
    hits
}

/// A world direction a configuration gives: finite, and not zero.
fn direction(vector: [f32; 3]) -> Result<Vec3, GraphError> {
    let vector = Vec3::from_array(vector);
    if !vector.is_finite() || vector.length_squared() <= 1.0e-12 {
        return Err(GraphError::Config(
            "an axis or a direction must be finite and not zero".to_owned(),
        ));
    }
    Ok(vector.normalize())
}
