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
    pub times: &'a [f64],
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

/// One step of a graph. A node reads the animation as the layers before it
/// left it, so it never sees its own keys; whatever it writes at one time
/// depends on that time alone.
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
