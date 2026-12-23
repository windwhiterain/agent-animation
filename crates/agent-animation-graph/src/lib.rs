//! An animation graph: a stack of nodes over a clip.
//!
//! A node reads the animation composed so far, its own configuration and the
//! controllers the nodes before it handed on, and answers a sparse delta — the
//! keys it changes, and nothing else — together with the controllers it hands
//! on. A [`Graph`] is a stack of such nodes: each layer's delta is applied to
//! the animation the next node reads, so a node sees everything before it. The
//! [`Stack`] a graph composes is the result.
//!
//! The animation at a node's boundary is a whole clip: every joint's three
//! components keyed on their own times and joined by `agent_usd::spline`. A
//! node that needs a pose evaluates one; a node that writes keys writes them at
//! the times the graph samples. A node reads the clip as the layers before it
//! left it, and again with every placement they made left out, so a joint a
//! node asked to be somewhere is not read as a longer bone.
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
mod config;
mod controllers;
mod delta;
mod describe;
mod graph;
mod measure;
mod node;
mod nodes;
mod numeric;
mod residual;
mod rig;
mod solve;
mod span;
mod track;

pub use anchor::{Anchor, Axis, Pole};
pub use animation::{Animation, Pose};
pub use bake::{BakeReport, bake};
pub use config::{
    AnchorConfig, AxisConfig, GraphConfig, IkComponentConfig, IkConstraintConfig, IkLimitConfig,
    IkParameterConfig, IkTargetConfig, NodeConfig, OrientationConfig, PoleConfig, Times,
};
pub use controllers::{Controllers, world_basis, world_position};
pub use delta::{Delta, JointDelta};
pub use describe::{
    ClipDescription, Description, JointDescription, SkeletonDescription, describe,
};
pub use graph::{Graph, Layer, Stack};
pub use measure::{Measure, Measurement, ground, measure};
pub use node::{GraphError, Input, Node, Output};
pub use nodes::{
    Aim, DEFAULT_SOFT_LIMIT_WEIGHT, Freeze, Ik2Bone, IkComponent, IkConstraint, IkGeneral, IkLimit,
    IkLimits, IkParameter, IkTarget, Move, Orientation, Pin, Pivot, Turn,
};
pub use residual::{Residual, ResidualKind};
pub use rig::{Rig, animated_skeleton};
pub use solve::{SwingTwist, quat, swing_twist};
pub use span::Spans;
pub use track::{Curve, Track};
