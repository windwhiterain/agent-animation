//! An animation graph: a DAG of nodes over imported scenes.
//!
//! An `import` node brings a scene in from an asset (or an in-memory override
//! passed to [`Graph::compose_with`]) and a `merge` node joins two flows into
//! one skeleton and animation. Every other node names its `input` flow, reads
//! that flow's rig, animation and controllers, and answers a sparse delta —
//! the keys it changes, and nothing else — together with the controllers it
//! hands on. The graph runs in topological order, applying each layer's delta
//! to its flow. The [`Stack`] a graph composes holds the layers and the final
//! flow.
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
mod merge;
mod measure;
mod node;
mod nodes;
mod numeric;
mod part;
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
    BlendShapeDescription, ChannelDescription, ClipDescription, Description, JointDescription,
    SkeletonDescription, describe,
};
pub use graph::{Flow, Graph, Layer, Stack, Window};
pub use measure::{Measure, Measurement, ground, measure};
pub use node::{GraphError, Input, Node, Output};
pub use part::Part;
pub use nodes::{
    Aim, Blendshape, DEFAULT_SOFT_LIMIT_WEIGHT, Freeze, Ik2Bone, IkComponent, IkConstraint,
    IkGeneral, IkLimit, IkLimits, IkParameter, IkTarget, Move, Orientation, Pin, Pivot, Turn,
};
pub use residual::{Residual, ResidualKind};
pub use rig::{Rig, animated_skeleton};
pub use solve::{SwingTwist, quat, swing_twist};
pub use span::Spans;
pub use track::{Curve, Track};
