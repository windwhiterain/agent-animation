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
    ///
    /// A soft bound is a penalty, not a wall: the answer leans on it by
    /// sitting just past it, as far past as the pull it is holding, divided
    /// by its weight. So a row's error is small — hundredths of a radian —
    /// even where the bound is what the answer was made of, and the row's
    /// `weight` is what says how hard it pulls: `weight · error`.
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
    /// The weight the term this residual is the error of is held at: a
    /// target's weight at this time, or the weight a soft bound carries. A
    /// constraint is met or not and has no weight, so its residual has none.
    ///
    /// It is what turns an error into what the term does to the solve, and
    /// the one number a reader needs to tell a wish paid for from a wish that
    /// pulled: a term's pull is `weight · error`. A weight is squared in the
    /// loss — `docs/animation-graph.md`, "What a weight weighs" — so a weight
    /// of one in a position target, measured in centimetres, is not a weight
    /// of one beside an orientation target measured in radians.
    pub weight: Option<f64>,
    /// The priority level the term sits at: a target's or a soft bound's
    /// `priority`, a larger number a higher level of the hierarchy. A
    /// constraint is met at every level or the solve fails, so it sits in no
    /// level and has none.
    pub priority: Option<u32>,
}
