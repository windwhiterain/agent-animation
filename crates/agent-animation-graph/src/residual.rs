//! What a node asked for and how far its answer ended from it: the residuals
//! of a solve, listed so that an author can see which of a layer's wishes it
//! paid for and which it only reached for.

/// What a residual is the error of, and so what its number is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ResidualKind {
    /// A position target: scene units, centimetres in this rig.
    PositionTarget,
    /// An orientation target: radians, the angle the joint's world basis is
    /// turned from the one asked for. Where the chain above it carries a
    /// mirror or a scale the two bases are not rotations of each other, and
    /// the error is the length of the nine-entry difference the loss measures
    /// there instead.
    OrientationTarget,
    /// A position constraint: scene units.
    PositionConstraint,
    /// An orientation constraint: radians, measured as an orientation target.
    OrientationConstraint,
    /// A bone constraint: scene units, how far the joint's own translation is
    /// from the offset the animation gave it.
    Bone,
    /// How far past its soft bound a joint was pushed: radians. A joint inside
    /// its bound has no row and is not listed.
    Limit,
}

/// One thing a node asked a joint for at one sampled time, and how far the
/// answer ended from it.
///
/// A constraint's residual is what the solve left unmet: the solve fails
/// rather than answering with one over its tolerance, so a listed constraint
/// residual is one the solve met. A target's is what the solve chose not to
/// meet — zero for a target the layer paid for, and positive for one it could
/// not pay for with the joints it was allowed to move.
#[derive(Clone, Debug, PartialEq)]
pub struct Residual {
    pub time: f64,
    pub joint: usize,
    pub kind: ResidualKind,
    /// The error, in the unit `kind` says.
    pub error: f64,
}
