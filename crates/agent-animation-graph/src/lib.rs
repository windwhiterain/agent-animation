//! An animation graph: a DAG of nodes over imported scenes.
//!
//! An `import` node brings a scene in from an asset (or an in-memory override
//! passed to [`Graph::compose_with`]) and a `merge` node joins two flows into
//! one skeleton and animation. Every other node names its `input` flow, reads
//! that flow's rig, animation and controllers, and answers a delta that is
//! sparse over joints and components — together with the controllers it hands
//! on. The graph runs in topological order, stacking each layer's delta onto
//! its flow. The [`Stack`] a graph composes holds the layers and the final
//! flow.
//!
//! Each animation curve (a joint's translation, rotation or scale, or a blend
//! shape channel's weight) maps `time -> parameter -> value`: its own
//! [`TimeCurve`] into its own value keys joined by `agent_usd::spline`. An
//! authored curve is sparse, non-uniform and editable; a component a step node
//! writes is instead materialised as a dense uniform [`CurveOrigin::Sampled`]
//! curve on the operation's sample grid, while untouched curves keep their
//! authored keys and time curves. Sampling times come from the graph's `Times`
//! configuration — strictly uniform when `step` is set, never the union of
//! input key times. A node reads the clip as the layers before it left it, and
//! again with every placement they made left out, so a joint a node asked to be
//! somewhere is not read as a longer bone.
//!
//! Controllers are `agent-editor`'s. A named handle is one joint's controllers
//! after a node's edit — R3 for where it is, SO3 for which way it faces — keyed
//! at every time the node runs, so a later node can anchor on one at the time it
//! is working on, and an editor can put a point on it.
//!
//! `SPEC.md` is where the requirements come from; `docs/animation-graph.md`
//! records the shape and the reasons for it.

mod anchor;
mod animation;
mod bake;
mod cache;
mod config;mod controllers;
mod delta;
mod describe;
mod graph;
mod measure;
mod merge;
mod mix;
mod node;
mod nodes;
mod numeric;
mod part;
mod residual;
mod rig;
mod solve;
mod track;

pub use agent_animation::{TimeCurve, TimeKey};
pub use anchor::{Anchor, Axis, Pole};
pub use animation::{Animation, CurveComponent, CurveOrigin, CurveSummary, Pose};
pub use bake::{BakeReport, bake};
pub use cache::{Cache, DEFAULT_CAPACITY, Entry};
pub use config::{
    AnchorConfig, AxisConfig, BlendConfig, BoneJointConfig, Ease, GraphConfig,
    IkBendGuideConfig, IkComponentConfig, IkConstraintConfig, IkLimitConfig, IkParameterConfig,
    IkTargetConfig, MixClipConfig, NodeConfig, OrientationConfig, PoleConfig, Times,
};
pub use controllers::{Controllers, world_basis, world_position};
pub use delta::{Delta, JointDelta};
pub use describe::{
    BlendShapeDescription, ChannelDescription, ClipDescription, Description, JointDescription,
    SkeletonDescription, describe,
};
pub use graph::{Flow, Graph, Layer, Stack, Window};
pub use measure::{Measure, Measurement, ground, measure};
pub use node::{GraphError, Input, Node, Output, TimeReads};
pub use nodes::{
    Aim, Blendshape, DEFAULT_BEND_GUIDE_MARGIN, DEFAULT_SOFT_LIMIT_WEIGHT, Freeze, Ik2Bone,
    IkBendGuide, IkComponent, IkConstraint, IkGeneral, IkLimit, IkLimits, IkParameter, IkTarget,
    Move, Orientation, Pin, Pivot, Turn,
};
pub use part::Part;
pub use residual::{Residual, ResidualKind};
pub use rig::{Rig, animated_skeleton};
pub use solve::{SwingTwist, quat, swing_twist};
pub use track::{Curve, Track};
