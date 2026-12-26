//! What a node is: an animation in, a sparse delta and controllers out.

use agent_usd::ImportError;
use thiserror::Error;

use crate::animation::Animation;
use crate::controllers::Controllers;
use crate::delta::Delta;
use crate::residual::Residual;
use crate::rig::Rig;

/// Everything a node reads: the rig the animation belongs to, the animation
/// composed so far, the same animation without the placements, the controllers
/// the nodes before it handed on, and the times it writes keys at.
pub struct Input<'a> {
    pub rig: &'a Rig,
    /// The animation as the layers before this node left it.
    pub animation: &'a Animation,
    /// The animation as the layers before this node left it, with every
    /// placement a layer made left out. A node that must not read a placement
    /// as a change to a joint's bone — the length of a limb's bones — reads
    /// them here.
    pub unplaced: &'a Animation,
    pub controllers: &'a Controllers,
    /// The times this node is asked to answer — all of its sampled times in a
    /// composition of the whole clock, a subset of them when only some times
    /// were asked for (`Graph::compose_at`).
    pub times: &'a [f64],
    /// The first sampled time of the clip this node reads: what an orientation
    /// `reference` is read at. It is the first of `times` when the whole clock
    /// is composed; when a few times are answered on their own it stays the
    /// clip's first sampled time, so a reference means the same pose it means
    /// in the whole composition.
    pub first: f64,
}

/// What a node answers: the keys it changes, the handles it hands on, and how
/// far its answer ended from what it asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    pub delta: Delta,
    pub controllers: Controllers,
    /// What the node asked for and did not get, at the sampled times: a target
    /// it could not meet, a bound its answer leans on. Each carries the weight
    /// its term is held at, where it has one. Empty for a node that asks for
    /// nothing and writes what it is told.
    pub residuals: Vec<Residual>,
}

/// Which times a node reads besides the ones it is asked for, and whether its
/// own answer at one sampled time follows from the times before it.
///
/// A composition of the whole clock never needs to know: it hands every node
/// its whole sampled list and every read lands inside it. Answering one time
/// on its own (`Graph::compose_at`) does, and this is how a node says so:
///
/// - a node with `chain` starts its solve at a sampled time from the answer at
///   the sampled time before it, so answering a time means answering every
///   sampled time up to it, in order — the solve is pulled back along the
///   times it depends on;
/// - a node with `first` reads the clip's first sampled pose (an orientation
///   `reference`), so that time is asked of its input as well;
/// - a node with `fixed` reads its input at one time whatever time it is asked
///   for (`freeze`), so that one time is what its input is asked for.
///
/// Everything else a node reads is the time it is asked for, and each time is
/// its own answer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TimeReads {
    pub chain: bool,
    pub first: bool,
    pub fixed: Option<f64>,
}

/// One step of a graph. A node reads the animation as the layers before it
/// left it, so it never sees its own keys; a node that keeps nothing between
/// times writes at one time what depends on that time alone, and a node whose
/// answer at one time follows from the times before it says so in
/// [`NodeConfig::time_reads`](crate::NodeConfig::time_reads).
pub trait Node {
    /// What the node is called in a configuration file.
    fn kind(&self) -> &'static str;

    fn apply(&self, input: Input<'_>) -> Result<Output, GraphError>;
}

/// Why a graph could not be built or composed.
#[derive(Debug, Error)]
pub enum GraphError {
    #[error("the rig has no joint {0}")]
    UnknownJoint(String),
    #[error("the rig has no blend shape channel {0}")]
    UnknownChannel(String),
    #[error("no node before this one handed on a controller named {0}")]
    MissingController(String),
    #[error("the controller {0} is not a position")]
    NotAPosition(String),
    #[error("the controller {0} is not an orientation")]
    NotAnOrientation(String),
    #[error("joint {0} has a singular transform")]
    Singular(String),
    #[error("joint {0} cannot be turned in the world: the chain above it is not uniformly scaled")]
    NotUniform(String),
    #[error("a two-bone limb needs two bones of non-zero length")]
    Limb,
    #[error("node {id}: {source}")]
    Node {
        id: String,
        #[source]
        source: Box<GraphError>,
    },
    #[error("invalid graph: {0}")]
    Config(String),
    #[error(transparent)]
    Import(#[from] ImportError),
}

impl GraphError {
    /// Say which node of the graph failed.
    pub(crate) fn at(self, id: &str) -> Self {
        Self::Node {
            id: id.to_owned(),
            source: Box::new(self),
        }
    }
}
