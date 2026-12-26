//! General IK: a constrained least-squares problem over the configured joint
//! components, solved as one coupled system — a damped Gauss–Newton interior
//! point method whose strict limits are a logarithmic barrier, whose equality
//! constraints are an augmented Lagrangian, and whose soft limits are a
//! penalty.

use std::collections::{BTreeMap, BTreeSet};

use agent_usd::JointPose;
#[cfg(test)]
use glam::Quat;
use glam::{DMat3, DMat4, DQuat, DVec3, Mat3, Mat4, Vec3};

use crate::anchor::{Anchor, Pole, controller_basis};
use crate::animation::Pose;
use crate::node::{GraphError, Input, Node, Output};
use crate::nodes::emit;
use crate::numeric::{
    dcompose, dexponential, dmat4, dpose_matrix, dquat, drotation_vector, dswing_twist, dusd,
    left_jacobian, left_jacobian_inverse, skew, swing_twist_jacobian,
};
use crate::residual::{Residual, ResidualKind};
use crate::rig::Rig;
use crate::track::Track;

/// One joint-local component an [`IkGeneral`] node may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum IkComponent {
    Translation,
    Rotation,
    Scale,
}

/// One rigid unit the solve may move, and the components of its local
/// animation parameters to optimize.
///
/// A single joint is a chain of length one. A longer chain names adjacent
/// joints from its root down, each the child of the one before it, and the
/// solve moves the whole chain through its root: the root's configured
/// components are the variables, and every joint below it keeps its local
/// pose from the animation, so the chain bends at no joint inside it. A
/// longer chain therefore leaves the solve fewer degrees of freedom; a later
/// layer that names a joint on its own or in a shorter chain unlocks it.
#[derive(Clone, Debug, PartialEq)]
pub struct IkParameter {
    /// The chain's joints, from its root down: each joint after the first is
    /// the child of the one before it.
    pub chain: Vec<usize>,
    /// The root's local components to optimize.
    pub components: Vec<IkComponent>,
}

impl IkParameter {
    /// The joint that carries the chain's variables.
    pub fn root(&self) -> usize {
        self.chain[0]
    }
}

/// A weighted target in the world. Position residuals are three dimensional;
/// orientation residuals compare the nine entries of the world linear map, so
/// they also work for a mirrored chain.
///
/// `priority` is the level of the hierarchy the target sits at: a larger
/// number is a higher priority. Targets and soft bounds at one priority are
/// one level and are solved together as one weighted loss; each level leaves
/// what it reached held for the levels below it.
#[derive(Clone, Debug, PartialEq)]
pub enum IkTarget {
    Position {
        joint: usize,
        anchor: Anchor,
        weight: Track<f32>,
        priority: u32,
    },
    Orientation {
        joint: usize,
        orientation: crate::nodes::Orientation,
        weight: Track<f32>,
        priority: u32,
    },
}

/// What a joint is constrained to be. A constraint has no weight: the solve
/// meets it exactly, within `tolerance`, or fails. It is in force at every
/// time the node samples: a constraint that holds only for part of a clip is a
/// stretch cut out with a `mix`, solved on its own, and cut back in.
#[derive(Clone, Debug, PartialEq)]
pub enum IkConstraint {
    /// The joint's origin at a place in the world.
    Position { joint: usize, anchor: Anchor },
    /// The joint's world linear map.
    Orientation {
        joint: usize,
        orientation: crate::nodes::Orientation,
    },
    /// The joint's own offset from its parent, as the animation gives it: the
    /// bone it sits on. A joint whose offset is anything else is a joint off
    /// its bone, and a limb that is not rigid is not a limb.
    Bone { joint: usize },
}

/// Inclusive bounds on the three axes of one component of a joint's local
/// pose. `None` leaves an axis unbounded.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IkLimits {
    pub min: [Option<f64>; 3],
    pub max: [Option<f64>; 3],
}

/// A bound the solve keeps on a configured root component.
///
/// The axis bounds are kept strictly: the solve meets them or fails and says
/// which joint is off and by how much. The swing-twist bound is soft: the
/// solve draws the joint back inside it, and breaks it only when a contact
/// needs it to.
///
/// A rotation is measured in radians from the joint's rest pose, in the
/// joint's own frame: as the rotation vector of the change for the axis
/// bounds, and as the swing and the twist about an axis for the swing-twist
/// one. A knee that bends about its local X reads as a bound on X, with Y and
/// Z held near zero to keep it a hinge, or as a twist about X with a swing of
/// its own to keep the hinge a hinge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IkLimit {
    /// Inclusive bounds on the three axes of one component of a joint's local
    /// pose. `None` leaves an axis unbounded.
    Axes {
        joint: usize,
        component: IkComponent,
        bounds: IkLimits,
    },
    /// A soft bound on a joint's rotation, measured on its swing-twist split:
    /// the joint's own rotation from its rest pose, split on its axis.
    SwingTwist {
        joint: usize,
        /// The axis the joint twists about, in the joint's own frame: the
        /// joint's stick when it is not given.
        axis: Option<Vec3>,
        /// The cone the swing may open to, in radians.
        swing: Option<f64>,
        /// The range the twist may take, in radians.
        twist: Option<(f64, f64)>,
        /// How hard the bound is held.
        weight: f64,
        /// The level the bound is held at: a larger number is a higher
        /// priority, and a bound above a target is what the target gives way
        /// to.
        priority: u32,
    },
}

/// How far past straight a bend guide's auxiliary barrier boundary sits by default.
pub const DEFAULT_BEND_GUIDE_MARGIN: f64 = 0.05;

/// A temporary barrier guide that steers a three-joint limb off collinearity
/// while its guide barrier is active, without holding the answer at a minimum
/// bend once the guide is released.
///
/// While its own barrier parameter `guide_mu` is positive, the guide adds one
/// logarithmic-barrier row of its own (separate from strict limit rows and
/// their `μ`): the signed bend sine `axis · (u × v)` of the upper and lower
/// bone directions, positive with the middle joint on the pole side, pulled
/// above `-sin(margin)`. Because that boundary sits `margin`
/// radians past straight on the opposite side, a straight limb has positive
/// slack and a non-zero pull toward the pole.
///
/// `guide_mu` anneals to exact zero within the first third of `iterations`
/// (at most eight sweeps). At zero the guide has no gradient, Hessian, merit
/// term or boundary step cap, and convergence stopping is only checked after
/// release — so the guide shapes the approach and cannot move the converged
/// point of the original loss and constraints.
#[derive(Clone, Debug, PartialEq)]
pub struct IkBendGuide {
    /// Adjacent joints `[root, middle, end]` of one limb. `middle`'s rotation
    /// must be a configured parameter, since bending there is what the guide
    /// moves.
    pub chain: [usize; 3],
    /// Which side of the limb the guide bends toward.
    pub pole: Pole,
    /// Radians past straight at which the auxiliary boundary sits; positive
    /// and below π/2. Not a lower bound on the solved bend angle.
    pub margin: f64,
}

/// How hard a soft limit is held when the configuration does not say.
///
/// A contact is pressed at a weight that rises as far as it takes by the time
/// the solve has stopped giving up on it, and a soft limit is held at a
/// hundred thousand: strong enough that the joint keeps its shape against the
/// motion's own targets, weak enough that a contact which cannot be met
/// otherwise pushes through it — and is reported for pushing through it.
pub const DEFAULT_SOFT_LIMIT_WEIGHT: f64 = 1.0e5;

/// How hard a contact is pressed at most.
///
/// The weight a contact is held at rises while its violation stops falling, and
/// it has to rise past the weight a soft limit is held at — and further: a soft
/// limit is broken by however much the joint is over it, while a contact is
/// broken by a hair, so the contact's weight has to be the soft limit's times
/// the ratio between the two to press the contact back inside the tolerance.
/// A ceiling below that leaves the contact lost to a bound that is only a
/// preference.
/// The penalty the augmented Lagrangian starts its equality constraints at.
/// The multipliers beside it press a contact home as they accumulate, so it
/// stays moderate rather than climbing to infinity to hold a constraint by
/// itself — which is what would take the conditioning of the whole system with
/// it. It rises a decade at a time only when the sweeps stop paying.
const CONSTRAINT_PENALTY: f64 = 10.0;

const CONTACT_WEIGHT_CEILING: f64 = 1.0e8;

/// The penalty a hierarchy's held rows carry in the merit its levels descend.
///
/// The rows of the levels above are not held by a penalty — every step is
/// projected into their null space and meets them exactly to first order —
/// but by what the line search charges a row that drifts off them. A level's
/// own targets can be far from met where the level starts, so the charge is
/// large: at `CONSTRAINT_PENALTY`, where a contact starts, the merit would
/// trade the rows above away for those targets.
const HELD_PENALTY: f64 = 1.0e4;

/// A numerical inverse-kinematics node, and a constraint solver.
///
/// The program is a constrained least squares over the configured components
/// — translation and scale have one variable per local axis, and rotation has
/// the three axes of a rotation vector in the joint's parent frame:
///
/// ```text
/// minimize   Σ wᵢ ‖target residual ᵢ‖²  +  γ Σ ‖parameter − its value in the animation‖²
///            + θ Σ ‖delta − the previous time's delta‖²
/// subject to joint = constraint           (equality)
///            limit ≤ parameter ≤ limit    (inequality)
///            swing ≤ its cone, twist ∈ its range   (soft: a penalty, not a bound)
/// ```
///
/// It is solved as one coupled system. Every variable of every parameter unit
/// is in the same program, and each sweep builds the global Gauss–Newton
/// Hessian of the loss, the barrier over the limits and the soft limits,
/// together with the constraints' Jacobian — `H = J_rᵀ·J_r + ρ·J_cᵀ·J_c`,
/// MuJoCo's Newton Hessian — which is symmetric positive definite and
/// Cholesky-factorized with no pivoting, so the step is `−H⁻¹·(g + J_cᵀ·(λ +
/// ρ·c))`. The constraints are therefore coupled across every bone they touch:
/// a contact on an ankle is moved by the hip, the leg and the ankle's own
/// translation in one step. A bone whose variables cannot move a target or a
/// constraint has no column in it, sees no gradient from it, and stays where
/// the animation has it. A chain parameter is still one unit: only its root's
/// configured components are variables, and the joints below it keep their
/// local poses, so the chain moves rigidly and the solve has fewer degrees of
/// freedom.
///
/// The strict limits are kept satisfied by a logarithmic barrier, so at a
/// barrier parameter `μ` the program is the loss less `μ·ln` of each limit's
/// slack, plus the soft penalties, plus the constraints held as an augmented
/// Lagrangian — the multipliers `λ` beside a penalty `ρ`. The weight a limit
/// carries is `μ / slack²`, so it adjusts itself: nothing far from a bound,
/// dominant at one. A step is taken as far as the fraction-to-boundary rule
/// keeps every slack positive, then backtracked until the merit falls, and
/// the multipliers update on the point the step landed on (`λ += ρ·c`): a
/// contact is pressed home by its multiplier rather than by a penalty
/// climbing to infinity, and `ρ` rises a decade only while a violation has
/// not fallen to a quarter of what it was. `μ` is lowered a decade every
/// third sweep and again when three sweeps stop paying; the solve stops when
/// the KKT residual — the gradient with the multipliers in it, the constraint
/// rows, the limit violation and `m·μ` — is within `tolerance` on two sweeps
/// running, when the iterations run out, or when nothing moves — and it fails,
/// naming what is off, when a constraint is not met.
///
/// A swing-twist limit is not one of those: it is a penalty on what is past
/// it, not a barrier over it, so it is not part of what the solve stops at. It
/// is held at a weight of its own, the penalty is nothing while the joint is
/// inside the bound, and a contact that needs the room pushes through it — the
/// solve still meets the contact, and the bound that was broken is reported
/// with the joint and how far past it the solve went.
///
/// A weight says how much two rows trade against each other; `priority` says
/// which rows are not to be traded at all. Rows at one priority — targets and
/// soft bounds alike — are one level and one weighted loss, and a node whose
/// rows all share a priority is one level and one program. A node that sets
/// priorities is solved from the highest one down: each level is the same
/// program with the rows above held at what they reached — a target's joint
/// where that level left it, a bound widened by the violation it left — as
/// equality rows whose null space every step is projected into, and starts
/// from the pose the level above ended at. A held row is met within
/// `tolerance` or the solve fails, so no level is paid for with a level above
/// it. Each level is solved as the one solve is: the regularizer and the
/// temporal prior sit in its loss and choose within what that level's rows
/// leave.
///
/// Every sampled time is solved as its own program, and writes only components
/// that changed, besides the bones it puts back. With `warm_start` on, a solve
/// starts from the previous time's solution *delta* — that solution relative
/// to the animation it was solved from — applied to the animation this time is
/// solved from. The clip is still solved as the motion it is, and a later layer
/// can keep the warm start without carrying the previous frame's pose over the
/// current frame's animation.
///
/// The limb keeps the bones the animation gave it. From each position target
/// or constraint up to the topmost configured joint below it, a joint's offset
/// is read — and written back — with every placement a layer before made left
/// out, the rule [`super::Ik2Bone`] keeps. A `move` or `pin` on the end of a
/// limb then says where the limb is to reach, not how long its bones are.
/// Where the topmost configured joint was placed is where it is; the limb
/// starts from there. That walk is what a placement *means* — which offset is
/// the bone — and it decides no part of what the solve may move: every
/// configured component of a parameter unit's root is a variable, wherever it
/// sits in the chain, and no component of a joint locked below that root is.
#[derive(Clone, Debug, PartialEq)]
pub struct IkGeneral {
    pub parameters: Vec<IkParameter>,
    /// What the loss is: weighted targets, each a term of the sum.
    pub targets: Vec<IkTarget>,
    /// What the solve must meet exactly, at every sampled time the node is
    /// given.
    pub constraints: Vec<IkConstraint>,
    /// What the solve must stay inside, at every sampled time. A limit names
    /// a component of a parameter unit's root.
    pub limits: Vec<IkLimit>,
    /// Temporary barrier guides that steer limbs off collinearity while the
    /// barrier is active and let go as `μ` approaches its floor.
    pub bend_guides: Vec<IkBendGuide>,
    /// Maximum number of barrier iterations, each one Newton step.
    pub iterations: usize,
    /// The tolerance the solve stops at: the constraint rows and the limit
    /// violation, in the units their rows are kept in, with `m·μ` held below
    /// it as the barrier comes down; a solve without constraints stops when
    /// the loss's residual is this small.
    pub tolerance: f32,
    /// The damping the normal matrix starts with, relative to its diagonal;
    /// raised when no step is accepted.
    pub damping: f32,
    /// The barrier parameter the solve starts with, lowered a decade at a
    /// time as the steps stop paying.
    pub barrier: f32,
    /// Weight of the residual back to the input animation parameters.
    pub regularization: f32,
    /// Whether each sampled time starts from the previous time's solution
    /// delta applied to this time's animation. The delta is the previous
    /// solution relative to the animation it was solved from, so the warm
    /// start carries the previous time's correction, not its whole pose, and
    /// does not overwrite the motion between the two times. Off, every time
    /// starts from the animation it is handed at that time.
    pub warm_start: bool,
    /// Weight of the residual between this time's solved delta and the
    /// previous time's solved delta, in the same variables. It turns the delta
    /// warm start into a temporal prior: among equally valid poses it keeps
    /// the correction moving smoothly from the time before instead of jumping
    /// between branches. In force when `warm_start` is true and a previous
    /// time's delta exists.
    pub warm_weight: f32,
    /// Whether the rotation chart re-centers into the parameterization base when
    /// a rotation variable stalls near the half-turn cut locus, keeping the
    /// rotation vector far from the singularity. The regularizer and prior still
    /// measure from the fixed animation base.
    pub recenter: bool,
    /// Emit the first parameter unit's root controllers under this name.
    pub emit: Option<String>,
}

impl Default for IkGeneral {
    fn default() -> Self {
        Self {
            parameters: Vec::new(),
            targets: Vec::new(),
            constraints: Vec::new(),
            limits: Vec::new(),
            bend_guides: Vec::new(),
            iterations: 24,
            tolerance: 1.0e-4,
            damping: 1.0e-3,
            barrier: 0.1,
            regularization: 1.0,
            warm_start: true,
            warm_weight: 0.0,
            recenter: true,
            emit: None,
        }
    }
}

impl IkGeneral {
    fn validate(&self, rig: &Rig) -> Result<(), GraphError> {
        if self.parameters.is_empty() {
            return Err(GraphError::Config(
                "ik_general needs at least one animation parameter".to_owned(),
            ));
        }
        if self.targets.is_empty() && self.constraints.is_empty() {
            return Err(GraphError::Config(
                "ik_general needs at least one target or constraint".to_owned(),
            ));
        }
        if self.iterations == 0 {
            return Err(GraphError::Config(
                "ik_general iterations must be positive".to_owned(),
            ));
        }
        if !(self.tolerance.is_finite() && self.tolerance >= 0.0) {
            return Err(GraphError::Config(
                "ik_general tolerance must be finite and non-negative".to_owned(),
            ));
        }
        if !(self.damping.is_finite() && self.damping >= 0.0) {
            return Err(GraphError::Config(
                "ik_general damping must be finite and non-negative".to_owned(),
            ));
        }
        if !(self.barrier.is_finite() && self.barrier > 0.0) {
            return Err(GraphError::Config(
                "ik_general barrier must be finite and positive".to_owned(),
            ));
        }
        if !(self.regularization.is_finite() && self.regularization >= 0.0) {
            return Err(GraphError::Config(
                "ik_general regularization must be finite and non-negative".to_owned(),
            ));
        }
        if !(self.warm_weight.is_finite() && self.warm_weight >= 0.0) {
            return Err(GraphError::Config(
                "ik_general warm_weight must be finite and non-negative".to_owned(),
            ));
        }

        let mut variables = BTreeSet::new();
        let mut configured = BTreeSet::new();
        for parameter in &self.parameters {
            if parameter.chain.is_empty() {
                return Err(GraphError::Config(
                    "ik_general parameter needs at least one joint".to_owned(),
                ));
            }
            if parameter.components.is_empty() {
                return Err(GraphError::Config(format!(
                    "ik_general parameter {} has no components",
                    parameter.root()
                )));
            }
            let mut chain = BTreeSet::new();
            for (index, &joint) in parameter.chain.iter().enumerate() {
                if !chain.insert(joint) {
                    return Err(GraphError::Config(format!(
                        "ik_general repeats joint {joint} in one chain"
                    )));
                }
                if !configured.insert(joint) {
                    return Err(GraphError::Config(format!(
                        "ik_general configures joint {joint} in more than one parameter"
                    )));
                }
                if index > 0 {
                    let parent = usize::try_from(rig.skeleton().parents[joint]).ok();
                    let previous = parameter.chain[index - 1];
                    if parent != Some(previous) {
                        return Err(GraphError::Config(format!(
                            "ik_general chain is not a chain: joint {joint} is not a child of joint {previous}"
                        )));
                    }
                }
            }
            let mut components = BTreeSet::new();
            for component in &parameter.components {
                if !components.insert(*component) {
                    return Err(GraphError::Config(format!(
                        "ik_general repeats component {component:?} on joint {}",
                        parameter.root()
                    )));
                }
                if !variables.insert((parameter.root(), *component)) {
                    return Err(GraphError::Config(format!(
                        "ik_general repeats joint {}",
                        parameter.root()
                    )));
                }
            }
        }

        for target in &self.targets {
            let weight = match target {
                IkTarget::Position { weight, .. } | IkTarget::Orientation { weight, .. } => weight,
            };
            if weight.keys().is_empty()
                || weight
                    .keys()
                    .iter()
                    .any(|(time, value)| !time.is_finite() || !value.is_finite() || *value < 0.0)
            {
                return Err(GraphError::Config(
                    "ik_general target weights must be finite and non-negative".to_owned(),
                ));
            }
        }

        for limit in &self.limits {
            match *limit {
                IkLimit::Axes {
                    joint,
                    component,
                    bounds,
                } => {
                    if !variables.contains(&(joint, component)) {
                        return Err(GraphError::Config(format!(
                            "ik_general limits must name a configured component: joint {}, {}",
                            joint,
                            component_name(component)
                        )));
                    }
                    for axis in 0..3 {
                        let (min, max) = (bounds.min[axis], bounds.max[axis]);
                        if min.is_some_and(|min| !min.is_finite())
                            || max.is_some_and(|max| !max.is_finite())
                        {
                            return Err(GraphError::Config(
                                "ik_general limits must be finite".to_owned(),
                            ));
                        }
                        if matches!((min, max), (Some(min), Some(max)) if min > max) {
                            return Err(GraphError::Config(
                                "ik_general limits must rise from min to max".to_owned(),
                            ));
                        }
                    }
                }
                IkLimit::SwingTwist {
                    joint,
                    swing,
                    twist,
                    weight,
                    ..
                } => {
                    if !variables.contains(&(joint, IkComponent::Rotation)) {
                        return Err(GraphError::Config(format!(
                            "ik_general swing-twist limits must name a configured rotation: joint {joint}"
                        )));
                    }
                    if swing.is_none() && twist.is_none() {
                        return Err(GraphError::Config(format!(
                            "ik_general swing-twist limits must bound the swing, the twist, or both: joint {joint}"
                        )));
                    }
                    if swing.is_some_and(|swing| !swing.is_finite() || swing < 0.0) {
                        return Err(GraphError::Config(format!(
                            "ik_general swing-twist limits must be finite and non-negative: joint {joint}"
                        )));
                    }
                    if let Some((min, max)) = twist {
                        if !min.is_finite() || !max.is_finite() {
                            return Err(GraphError::Config(format!(
                                "ik_general swing-twist limits must be finite: joint {joint}"
                            )));
                        }
                        if min > max {
                            return Err(GraphError::Config(format!(
                                "ik_general swing-twist limits must rise from min to max: joint {joint}"
                            )));
                        }
                    }
                    if !weight.is_finite() || weight < 0.0 {
                        return Err(GraphError::Config(format!(
                            "ik_general swing-twist limits must be held by a finite, non-negative weight: joint {joint}"
                        )));
                    }
                }
            }
        }
        for guide in &self.bend_guides {
            for index in 1..guide.chain.len() {
                let parent = usize::try_from(rig.skeleton().parents[guide.chain[index]]).ok();
                if parent != Some(guide.chain[index - 1]) {
                    return Err(GraphError::Config(format!(
                        "ik_general bend guide is not a chain: joint {} is not a child of joint {}",
                        guide.chain[index],
                        guide.chain[index - 1]
                    )));
                }
            }
            if !guide.margin.is_finite()
                || guide.margin <= 0.0
                || guide.margin >= std::f64::consts::FRAC_PI_2
            {
                return Err(GraphError::Config(
                    "ik_general bend guide margin must be positive and below pi/2 radians"
                        .to_owned(),
                ));
            }
            if !variables.contains(&(guide.chain[1], IkComponent::Rotation)) {
                return Err(GraphError::Config(format!(
                    "ik_general bend guides must configure the middle joint's rotation: joint {}",
                    guide.chain[1]
                )));
            }
        }
        Ok(())
    }

    /// The joints whose bone the solve reads, and leaves behind, with every
    /// placement left out: the limb's own bones.
    ///
    /// From each position target or constraint, every joint up to the topmost
    /// configured joint below it — the end joint itself, whatever lies
    /// between, and the configured joints under that topmost one. The topmost
    /// configured joint is where the limb starts from, so where a layer before
    /// placed it is where it is; the bones below it are how long the limb is,
    /// and a layer that placed one of them said where the limb is to reach,
    /// not how long its bones are. A joint no configured joint can move
    /// unplaces nothing.
    fn bones(&self, rig: &Rig) -> Vec<usize> {
        let configured: BTreeSet<usize> = self.parameters.iter().map(IkParameter::root).collect();
        let parent_of = |joint: usize| {
            usize::try_from(rig.skeleton().parents[joint])
                .ok()
                .filter(|parent| *parent < joint)
        };
        let configured_above = |start: usize| {
            let mut configured_above = false;
            let mut current = parent_of(start);
            while let Some(index) = current {
                configured_above |= configured.contains(&index);
                current = parent_of(index);
            }
            configured_above
        };
        let ends = self
            .targets
            .iter()
            .filter_map(|target| match target {
                IkTarget::Position { joint, .. } => Some(*joint),
                IkTarget::Orientation { .. } => None,
            })
            .chain(
                self.constraints
                    .iter()
                    .filter_map(|constraint| match constraint {
                        IkConstraint::Position { joint, .. } => Some(*joint),
                        IkConstraint::Orientation { .. } | IkConstraint::Bone { .. } => None,
                    }),
            );
        let mut bones = BTreeSet::new();
        for joint in ends {
            if !configured.iter().any(|&root| affects(rig, root, joint)) {
                continue;
            }
            let mut current = Some(joint);
            while let Some(index) = current {
                let above = parent_of(index);
                let topmost = configured.contains(&index) && !above.is_some_and(configured_above);
                if topmost {
                    break;
                }
                bones.insert(index);
                current = above;
            }
        }
        bones.into_iter().collect()
    }

    fn reference_bases(&self, input: &Input<'_>) -> BTreeMap<usize, Mat3> {
        if input.times.is_empty() {
            return BTreeMap::new();
        }
        // The clip's first sampled pose: the same pose a full composition
        // reads, even when only a few times are answered on their own.
        let pose = input.animation.pose(input.rig, input.first);
        self.targets
            .iter()
            .filter_map(|target| match target {
                IkTarget::Orientation {
                    joint,
                    orientation: crate::nodes::Orientation::Reference,
                    ..
                } => Some((*joint, Mat3::from_mat4(pose.world[*joint]))),
                _ => None,
            })
            .chain(
                self.constraints
                    .iter()
                    .filter_map(|constraint| match constraint {
                        IkConstraint::Orientation {
                            joint,
                            orientation: crate::nodes::Orientation::Reference,
                            ..
                        } => Some((*joint, Mat3::from_mat4(pose.world[*joint]))),
                        _ => None,
                    }),
            )
            .collect()
    }

    fn resolve_basis(
        &self,
        input: &Input<'_>,
        pose: &Pose,
        time: f64,
        references: &BTreeMap<usize, Mat3>,
        joint: usize,
        orientation: &crate::nodes::Orientation,
    ) -> Result<Mat3, GraphError> {
        let basis = match orientation {
            crate::nodes::Orientation::Controller(name) => controller_basis(input, name, time)?,
            crate::nodes::Orientation::Joint(source) => Mat3::from_mat4(
                *pose
                    .world
                    .get(*source)
                    .ok_or_else(|| GraphError::UnknownJoint(format!("#{source}")))?,
            ),
            crate::nodes::Orientation::Reference => *references.get(&joint).ok_or_else(|| {
                GraphError::Config(
                    "ik_general reference orientation needs a sampled time".to_owned(),
                )
            })?,
            crate::nodes::Orientation::World(basis) => *basis,
        };
        let columns = basis.to_cols_array();
        if !columns.iter().all(|value| value.is_finite()) || basis.determinant().abs() <= 1.0e-12 {
            return Err(GraphError::Config(
                "ik_general orientation target must be a finite, non-singular linear map"
                    .to_owned(),
            ));
        }
        Ok(basis)
    }

    fn resolve_targets(
        &self,
        input: &Input<'_>,
        pose: &Pose,
        time: f64,
        references: &BTreeMap<usize, Mat3>,
    ) -> Result<Vec<ResolvedTarget>, GraphError> {
        let mut resolved_targets = Vec::new();
        for target in &self.targets {
            let weight = match target {
                IkTarget::Position { weight, .. } | IkTarget::Orientation { weight, .. } => {
                    weight.at(time)
                }
            };
            if weight <= 0.0 {
                continue;
            }
            let resolved = match target {
                IkTarget::Position {
                    joint,
                    anchor,
                    priority,
                    ..
                } => {
                    let point = anchor.resolve(input, pose, time)?;
                    if !point.is_finite() {
                        return Err(GraphError::Config(
                            "ik_general resolved a non-finite position target".to_owned(),
                        ));
                    }
                    ResolvedTarget::Position {
                        joint: *joint,
                        point,
                        weight: weight.sqrt(),
                        priority: *priority,
                    }
                }
                IkTarget::Orientation {
                    joint,
                    orientation,
                    priority,
                    ..
                } => {
                    let basis =
                        self.resolve_basis(input, pose, time, references, *joint, orientation)?;
                    ResolvedTarget::Orientation {
                        joint: *joint,
                        basis,
                        weight: weight.sqrt(),
                        priority: *priority,
                    }
                }
            };
            resolved_targets.push(resolved);
        }
        Ok(resolved_targets)
    }

    fn resolve_constraints(
        &self,
        input: &Input<'_>,
        pose: &Pose,
        time: f64,
        references: &BTreeMap<usize, Mat3>,
    ) -> Result<Vec<ResolvedConstraint>, GraphError> {
        let mut resolved = Vec::new();
        for constraint in &self.constraints {
            resolved.push(match constraint {
                IkConstraint::Position { joint, anchor, .. } => {
                    let point = anchor.resolve(input, pose, time)?;
                    if !point.is_finite() {
                        return Err(GraphError::Config(
                            "ik_general resolved a non-finite position constraint".to_owned(),
                        ));
                    }
                    ResolvedConstraint::Position {
                        joint: *joint,
                        point,
                    }
                }
                IkConstraint::Orientation {
                    joint, orientation, ..
                } => {
                    let basis =
                        self.resolve_basis(input, pose, time, references, *joint, orientation)?;
                    ResolvedConstraint::Orientation {
                        joint: *joint,
                        basis,
                    }
                }
                IkConstraint::Bone { joint, .. } => ResolvedConstraint::Bone {
                    joint: *joint,
                    offset: input.unplaced.local(input.rig, *joint, time).translation,
                },
            });
        }
        Ok(resolved)
    }

    /// The variables: every configured component of every parameter unit's
    /// root.
    ///
    /// No ancestor walk is made here: whether a component is a descendant or
    /// an ancestor of something is not asked. A bone whose variables cannot
    /// move a target or a constraint simply has no gradient in it, and stays
    /// where the animation has it.
    fn variables(&self) -> Vec<Variable> {
        let mut variables = Vec::new();
        for parameter in &self.parameters {
            let root = parameter.root();
            for component in &parameter.components {
                for _ in 0..3 {
                    variables.push(Variable {
                        joint: root,
                        component: *component,
                    });
                }
            }
        }
        variables
    }

    /// Whether this node may turn `joint`: its rotation is one of the
    /// variables.
    fn rotates(&self, joint: usize) -> bool {
        self.parameters.iter().any(|parameter| {
            parameter.root() == joint && parameter.components.contains(&IkComponent::Rotation)
        })
    }

    /// The soft bounds this node configures, resolved at one time: the
    /// swing-twist split of every joint whose rotation this node may move.
    fn soft_bounds(&self, rig: &Rig, base: &Pose) -> Vec<ResolvedSoftLimit> {
        let mut soft = Vec::new();
        for limit in &self.limits {
            let IkLimit::SwingTwist {
                joint,
                axis,
                swing,
                twist,
                weight,
                priority,
            } = *limit
            else {
                continue;
            };
            if !self.rotates(joint) {
                continue;
            }
            let axis = axis
                .unwrap_or_else(|| rig.twist_axis(joint, &base.local, &base.world))
                .as_dvec3();
            soft.push(ResolvedSoftLimit {
                joint,
                rest: dquat(rig.rest(joint).rotation),
                axis,
                swing,
                twist,
                weight,
                priority,
            });
        }
        soft
    }

    /// The program at one time: the variables, where they start in `x`, and the
    /// strict axis bounds on them. The rows, the soft bounds, the regularizer
    /// and the prior are the caller's, so that a level of a hierarchy can bring
    /// its own.
    fn program<'a>(
        &self,
        rig: &'a Rig,
        base: &'a Pose,
        targets: Vec<ResolvedTarget>,
        equalities: Vec<ResolvedConstraint>,
        soft: Vec<ResolvedSoftLimit>,
        warm: Option<&'a [f64]>,
        regularization: f32,
        warm_weight: f32,
        initial: Option<Vec<f64>>,
        penalty: f64,
        projected: bool,
        bend_poles: &[DVec3],
    ) -> Result<Problem<'a>, GraphError> {
        let mut problem = Problem {
            rig,
            base,
            param_rot: base.local.iter().map(|pose| dquat(pose.rotation)).collect(),
            recenter: self.recenter,
            variables: self.variables(),
            starts: BTreeMap::new(),
            starts_flat: Vec::new(),
            groups: Vec::new(),
            target_groups: Vec::new(),
            eq_groups: Vec::new(),
            eq_basis_inv: Vec::new(),
            base_rot_conj: Vec::new(),
            warm_exp: Vec::new(),
            targets,
            equalities,
            limits: Vec::new(),
            bends: Vec::new(),
            bend_groups: Vec::new(),
            soft,
            regularization,
            warm_weight,
            warm,
            initial,
            penalty,
            projected,
        };
        let mut start = 0;
        for parameter in &self.parameters {
            let joint = parameter.root();
            for component in &parameter.components {
                if problem
                    .variables
                    .iter()
                    .any(|variable| variable.joint == joint && variable.component == *component)
                {
                    problem.starts.insert((joint, *component), start);
                    start += 3;
                }
            }
        }
        for limit in &self.limits {
            let IkLimit::Axes {
                joint,
                component,
                bounds,
            } = *limit
            else {
                continue;
            };
            let Some(&index) = problem.starts.get(&(joint, component)) else {
                continue;
            };
            for axis in 0..3 {
                let (min, max) = (bounds.min[axis], bounds.max[axis]);
                if min.is_none() && max.is_none() {
                    continue;
                }
                problem.limits.push(match component {
                    IkComponent::Translation => ResolvedLimit::Axis {
                        index: index + axis,
                        now: base.local[joint].translation[axis],
                        min,
                        max,
                    },
                    IkComponent::Scale => ResolvedLimit::Axis {
                        index: index + axis,
                        now: base.local[joint].scale[axis],
                        min,
                        max,
                    },
                    IkComponent::Rotation => ResolvedLimit::Rotation {
                        joint,
                        rest: dquat(rig.rest(joint).rotation),
                        axis,
                        min,
                        max,
                    },
                });
            }
        }
        problem.starts_flat = problem
            .starts
            .iter()
            .map(|(&(joint, component), &start)| (joint, component, start))
            .collect();
        problem.groups = problem.starts_flat.clone();
        problem.groups.sort_unstable_by_key(|group| group.2);
        problem.target_groups = problem
            .targets
            .iter()
            .map(|target| {
                let k = match *target {
                    ResolvedTarget::Position { joint, .. }
                    | ResolvedTarget::Orientation { joint, .. } => joint,
                };
                problem
                    .groups
                    .iter()
                    .copied()
                    .filter(|&(joint, _, _)| affects(rig, joint, k))
                    .collect()
            })
            .collect();
        problem.eq_groups = problem
            .equalities
            .iter()
            .map(|constraint| {
                let k = match *constraint {
                    ResolvedConstraint::Position { joint, .. }
                    | ResolvedConstraint::Orientation { joint, .. }
                    | ResolvedConstraint::Bone { joint, .. } => joint,
                };
                problem
                    .groups
                    .iter()
                    .copied()
                    .filter(|&(joint, _, _)| affects(rig, joint, k))
                    .collect()
            })
            .collect();
        problem.eq_basis_inv = problem
            .equalities
            .iter()
            .map(|constraint| match *constraint {
                ResolvedConstraint::Orientation { basis, .. } => Some(basis.as_dmat3().inverse()),
                _ => None,
            })
            .collect();
        problem.base_rot_conj = base
            .local
            .iter()
            .map(|pose| dquat(pose.rotation).conjugate())
            .collect();
        let n_vars = problem.variables.len();
        problem.warm_exp = problem
            .starts_flat
            .iter()
            .map(|&(joint, component, start)| {
                if component == IkComponent::Rotation && warm_weight > 0.0 {
                    if let Some(warm) = warm.filter(|w| w.len() == n_vars) {
                        let _ = joint;
                        return dexponential(DVec3::new(
                            warm[start],
                            warm[start + 1],
                            warm[start + 2],
                        ));
                    }
                }
                DQuat::IDENTITY
            })
            .collect();
        if !self.bend_guides.is_empty() {
            let start = problem.start();
            let local0 = problem.poses(&start);
            let world0 = compose_f64(rig, &local0)?;
            for (index, guide) in self.bend_guides.iter().enumerate() {
                let [root, middle, end] = guide.chain;
                let root_position = world0[root].w_axis.truncate();
                let middle_position = world0[middle].w_axis.truncate();
                let end_position = world0[end].w_axis.truncate();
                let upper = unit_or(middle_position - root_position, DVec3::Z);
                let lower = unit_or(end_position - middle_position, DVec3::Z);
                let pole = bend_poles.get(index).copied().unwrap_or(DVec3::ZERO);
                let lateral = pole - upper * pole.dot(upper);
                let hanging = lower - upper * lower.dot(upper);
                let side = unit_or(lateral, unit_or(hanging, upper.any_orthonormal_vector()));
                let side = unit_or(
                    side - upper * side.dot(upper),
                    upper.any_orthonormal_vector(),
                );
                // With `side` the pole direction across the upper bone, the
                // middle joint lies on the pole side of the chord iff
                // `(side x upper) · (u x v)` is positive.
                let axis = unit_or(side.cross(upper), DVec3::X);
                problem.bends.push(ResolvedBend {
                    chain: guide.chain,
                    axis,
                    bound: -guide.margin.sin(),
                });
                problem.bend_groups.push(
                    problem
                        .groups
                        .iter()
                        .copied()
                        .filter(|&(joint, _, _)| {
                            affects(rig, joint, root)
                                || affects(rig, joint, middle)
                                || affects(rig, joint, end)
                        })
                        .collect(),
                );
            }
        }
        Ok(problem)
    }

    /// The program at one time, built and solved.
    ///
    /// A node whose targets and soft bounds all sit at one priority is one
    /// level: one weighted loss over all of them, solved as one program.
    ///
    /// A node that sets priorities has a hierarchy, solved from the highest
    /// priority down. Each level is the same program with the rows of the
    /// levels above held: a position target's joint where that level left it,
    /// an orientation target's linear map as it left it, a soft bound widened
    /// by the violation that level left — each an equality row of the levels
    /// below, held by a null-space projection of the step (`projected_step`)
    /// rather than by a penalty, so every sweep meets them exactly to first
    /// order — and every level starts where the one above ended. A level is
    /// solved as the node's one solve is: its own rows in the loss, with the
    /// regularizer and the temporal prior beside them, which choose within
    /// what those rows leave.
    fn solve_at(
        &self,
        rig: &Rig,
        base: &Pose,
        targets: Vec<ResolvedTarget>,
        equalities: Vec<ResolvedConstraint>,
        time: f64,
        warm: Option<&[f64]>,
        bend_poles: &[DVec3],
    ) -> Result<SolveAnswer, GraphError> {
        let soft = self.soft_bounds(rig, base);
        if self.variables().is_empty() {
            let problem = self.program(
                rig,
                base,
                targets,
                equalities,
                soft,
                warm,
                self.regularization,
                self.warm_weight,
                None,
                CONSTRAINT_PENALTY,
                false,
                bend_poles,
            )?;
            let residuals = problem.residuals(&base.local, time)?;
            return Ok(SolveAnswer {
                local: base.local.clone(),
                delta: Vec::new(),
                residuals,
            });
        }
        let mut priorities: BTreeSet<u32> = targets.iter().map(ResolvedTarget::priority).collect();
        priorities.extend(soft.iter().map(|limit| limit.priority));
        if priorities.len() <= 1 {
            let mut problem = self.program(
                rig,
                base,
                targets,
                equalities,
                soft,
                warm,
                self.regularization,
                self.warm_weight,
                None,
                CONSTRAINT_PENALTY,
                false,
                bend_poles,
            )?;
            return self.solve(&mut problem, time);
        }
        let mut levels: Vec<u32> = priorities.into_iter().collect();
        levels.sort_unstable_by(|left, right| right.cmp(left));
        // What the levels solved so far hold: the constraints the node was
        // given, and the rows each level left.
        let mut held = equalities.clone();
        let mut loosed: Vec<ResolvedSoftLimit> = Vec::new();
        let mut initial: Option<Vec<f64>> = None;
        let mut answer = None;
        for level in levels {
            let rows: Vec<ResolvedTarget> = targets
                .iter()
                .filter(|target| target.priority() == level)
                .copied()
                .collect();
            let bounds: Vec<ResolvedSoftLimit> = soft
                .iter()
                .filter(|limit| limit.priority == level)
                .copied()
                .collect();
            let mut program_soft = loosed.clone();
            program_soft.extend(bounds.iter().copied());
            let mut program = self.program(
                rig,
                base,
                rows.clone(),
                held.clone(),
                program_soft,
                warm,
                self.regularization,
                self.warm_weight,
                initial.clone(),
                HELD_PENALTY,
                true,
                bend_poles,
            )?;
            let solved = self.solve(&mut program, time)?;
            let world = compose_f64(rig, &solved.local)?;
            for target in &rows {
                held.push(match *target {
                    ResolvedTarget::Position { joint, .. } => ResolvedConstraint::Position {
                        joint,
                        point: world[joint].w_axis.truncate().as_vec3(),
                    },
                    ResolvedTarget::Orientation { joint, .. } => ResolvedConstraint::Orientation {
                        joint,
                        basis: DMat3::from_mat4(world[joint]).as_mat3(),
                    },
                });
            }
            for limit in &bounds {
                let left = soft_rows_of(limit, &solved.local);
                loosed.push(ResolvedSoftLimit {
                    swing: limit.swing.map(|bound| bound + left[0]),
                    twist: limit.twist.map(|(min, max)| (min - left[1], max + left[2])),
                    ..*limit
                });
            }
            initial = Some(solved.delta.clone());
            answer = Some(solved);
        }
        let answer = answer.expect("a hierarchy has a level");
        // Every target's residual and every bound's, against the pose the whole
        // hierarchy ended at.
        let report = self.program(
            rig,
            base,
            targets,
            equalities,
            soft,
            warm,
            self.regularization,
            self.warm_weight,
            None,
            CONSTRAINT_PENALTY,
            false,
            bend_poles,
        )?;
        let residuals = report.residuals(&answer.local, time)?;
        Ok(SolveAnswer {
            local: answer.local,
            delta: answer.delta,
            residuals,
        })
    }

    /// The solve: every variable of the program in one coupled system.
    ///
    /// Each sweep builds the global Gauss–Newton Hessian `H` of the loss, the
    /// barrier over the limits and the soft limits, and the global constraint
    /// Jacobian `J` — every constraint row's derivative over every variable,
    /// all bones at once. The constraints are not penalized bone by bone: they
    /// enter the augmented Lagrangian's KKT system through `J`, coupled across
    /// every bone they touch, and are carried by multipliers beside a moderate
    /// penalty `rho`. The constraint Jacobian enters the global Hessian
    /// `H = J_rᵀ·J_r + ρ·J_cᵀ·J_c` — MuJoCo's Newton Hessian `M̂ + Jᵀ·D·J` —
    /// symmetric positive definite and Cholesky factorized, no pivoting; the
    /// step is `−H⁻¹·(g + J_cᵀ·(λ + ρ·c))`. The step is taken as far as the
    /// fraction-to-boundary rule keeps every limit's slack positive, then
    /// backtracked until the merit falls; the multipliers update on the point
    /// the step landed on (`λ += ρ·c`), the method of multipliers, so a contact
    /// is pressed home by its multiplier rather than by a penalty climbing to
    /// infinity.
    ///
    /// The barrier over the limits is what keeps them strictly satisfied: a
    /// limit's weight is `μ / slack²`, vanishing away from the bound and
    /// dominant at it, and `μ` comes down a decade at a time as the sweeps stop
    /// paying. The solve stops when the KKT residual — the gradient with the
    /// multipliers taken out, the constraint rows, the limit violation and the
    /// barrier gap `m·μ` — is within `tolerance`, when the iterations run out,
    /// or when nothing moves; it fails, naming what is off, when a constraint
    /// is not met.
    fn solve(&self, problem: &mut Problem<'_>, time: f64) -> Result<SolveAnswer, GraphError> {
        let tolerance = self.tolerance as f64;
        let mut x = problem.start();
        let mut evaluation = problem.evaluate(&x)?;
        let m = evaluation.inequality.len();
        let p = evaluation.equality.len();
        // Without a constraint the program is a least-squares problem, and what
        // has to vanish is its residual; the barrier over the limits is still
        // there, so `μ` is lowered for the limits either way.
        let constrained = p > 0 || m > 0;
        let n = problem.variables.len();
        // `m·μ` bounds the distance to the constrained optimum, so the barrier
        // parameter is lowered well past the tolerance before the solve stops.
        let floor = if m == 0 {
            0.0
        } else {
            tolerance / (10.0 * m as f64)
        };
        let mut mu = if m == 0 {
            0.0
        } else {
            (self.barrier as f64).max(floor)
        };
        let mut damping = self.damping as f64;
        // The augmented Lagrangian: the equality constraints are carried by
        // multipliers `lambda` beside a penalty `rho`. The multipliers press a
        // contact home as they accumulate, so `rho` stays moderate instead of
        // climbing to infinity and taking the conditioning of the whole system
        // with it — the method of multipliers, MuJoCo's NoSlip primal loop.
        let projected = problem.projected;
        let mut rho = problem.penalty;
        let mut lambda = vec![0.0; p];
        // The constraint violation when the penalty last rose: the penalty
        // climbs again whenever the violation has not fallen to a quarter of
        // it, so a contact the multipliers press slowly is pressed home.
        let mut eq_at_rho = constraint_error(&evaluation.equality);
        let soft_weight: Vec<f64> = problem
            .soft
            .iter()
            .flat_map(|limit| std::iter::repeat_n(limit.weight, ROWS_PER_SOFT_LIMIT))
            .collect();
        let mut normal = vec![0.0_f64; n * n];
        let mut h_factor = vec![0.0_f64; n * n];
        let mut gradient = vec![0.0_f64; n];
        let mut curve = vec![0.0_f64; n];
        let mut slack = vec![0.0_f64; m];
        let mut z = vec![0.0_f64; m];
        let mut h_barrier = vec![0.0_f64; m];
        let mut soft_coeffs = vec![0.0_f64; evaluation.soft.len()];
        let mut g_total = vec![0.0_f64; n];
        let mut eq_coeffs = vec![0.0_f64; p];
        let mut stat = vec![0.0_f64; n];
        let mut step_buf = vec![0.0_f64; n];
        let mut trial = vec![0.0_f64; n];
        let mut trial_eval = problem.evaluate(&x)?;
        let mut chain = vec![DMat4::IDENTITY; evaluation.world.len()];
        let mut schur = SchurWorkspace::default();
        let mut col_ws = ColumnWorkspace::default();
        let mut previous = f64::INFINITY;
        let mut stalled = 0;
        let mut inside = 0;
        // Bend guides are a trajectory prior, not part of the program: their
        // own barrier parameter anneals quadratically to exact zero within
        // the first third of the sweep budget (at most eight sweeps), and the
        // remaining sweeps optimize the unguided merit only. For fewer than
        // three sweeps there is no budget to guide without biasing the answer.
        let guide_count = problem.bends.len();
        let guide_sweeps = if guide_count > 0 {
            (self.iterations / 3).min(8)
        } else {
            0
        };
        let guide_start = self.barrier as f64;
        let mut guide_mu = guide_start;
        let mut guide_released = guide_sweeps == 0;
        if guide_released {
            guide_mu = 0.0;
        }
        let mut guide_slack = vec![0.0_f64; guide_count];
        let mut guide_z = vec![0.0_f64; guide_count];
        let mut guide_h = vec![0.0_f64; guide_count];
        let mut guide_gradient = vec![0.0_f64; n];
        let mut step_gradient = vec![0.0_f64; n];

        for sweep in 0..self.iterations {
            if !guide_released {
                if sweep >= guide_sweeps {
                    guide_mu = 0.0;
                    guide_released = true;
                    // The pose carries over continuously; the numerical state
                    // of the guided merit does not. Start the original
                    // program fresh from where the guide left the limb.
                    damping = self.damping as f64;
                    rho = problem.penalty;
                    lambda.fill(0.0);
                    eq_at_rho = constraint_error(&evaluation.equality);
                    mu = if m == 0 {
                        0.0
                    } else {
                        (self.barrier as f64).max(floor)
                    };
                    previous = f64::INFINITY;
                    stalled = 0;
                    inside = 0;
                } else {
                    let t = sweep as f64 / guide_sweeps as f64;
                    guide_mu = guide_start * (1.0 - t) * (1.0 - t);
                }
            }
            // A decade less of barrier every third sweep: the weights of the
            // limits follow it down as the bones settle.
            if m > 0 && sweep > 0 && sweep % 3 == 0 && mu > floor {
                mu = (mu / 10.0).max(floor);
            }
            // The global Jacobian at `x` in closed form, sparse by row. The
            // constraint rows enter the global system below, coupled across
            // every bone they touch.
            problem.columns_into(&x, &evaluation, &mut col_ws);
            for (s, &row) in slack.iter_mut().zip(&evaluation.inequality) {
                *s = -row;
            }
            for k in 0..m {
                z[k] = mu / slack[k].max(SLACK);
            }
            // The Gauss–Newton Hessian `H` (upper triangle accumulated, then
            // mirrored) of the loss, the barrier and the soft limits, and its
            // gradient `g`. Only nonzero Jacobian entries contribute, so a
            // row that moves three variables is a 3×3 update, not `n×n`.
            normal.fill(0.0);
            gradient.fill(0.0);
            add_sparse_gradient(&col_ws.loss, &evaluation.loss, &mut gradient);
            add_sparse_hessian(&col_ws.loss, n, None, &mut normal);
            for i in 0..n {
                curve[i] = normal[i * n + i];
            }
            let scale = curve.iter().copied().fold(0.0_f64, f64::max);
            for k in 0..m {
                h_barrier[k] = z[k] / slack[k].max(SLACK);
            }
            add_sparse_gradient(&col_ws.inequality, &z, &mut gradient);
            add_sparse_hessian(&col_ws.inequality, n, Some(&h_barrier), &mut normal);
            guide_gradient.fill(0.0);
            if guide_mu > 0.0 {
                for k in 0..guide_count {
                    guide_slack[k] = -evaluation.bend[k];
                    guide_z[k] = guide_mu / guide_slack[k].max(SLACK);
                    guide_h[k] = guide_z[k] / guide_slack[k].max(SLACK);
                }
                add_sparse_gradient(&col_ws.bend, &guide_z, &mut guide_gradient);
                add_sparse_hessian(&col_ws.bend, n, Some(&guide_h), &mut normal);
            }
            for i in 0..n {
                step_gradient[i] = gradient[i] + guide_gradient[i];
            }
            for (sc, (&weight, &row)) in soft_coeffs
                .iter_mut()
                .zip(soft_weight.iter().zip(&evaluation.soft))
            {
                *sc = weight * row;
            }
            add_sparse_gradient(&col_ws.soft, &soft_coeffs, &mut gradient);
            add_sparse_hessian(&col_ws.soft, n, Some(&soft_weight), &mut normal);
            // The constraint Jacobian enters the global Hessian and gradient:
            // `H = J_rᵀ·J_r + ρ·J_cᵀ·J_c`, `g = J_rᵀ·r + J_cᵀ·(λ + ρ·c)`. This
            // is MuJoCo's Newton Hessian `M̂ + Jᵀ·D·J` with the constraint weight
            // `D = ρ`. `gradient` stays the loss gradient, for the KKT check.
            if !projected {
                for k in 0..p {
                    let (cols, vals) = col_ws.equality.row(k);
                    for (a, &ci) in cols.iter().enumerate() {
                        let scaled = rho * vals[a];
                        for (&cj, &vj) in cols[a..].iter().zip(&vals[a..]) {
                            normal[ci * n + cj] += scaled * vj;
                        }
                    }
                }
            }
            for i in 0..n {
                for j in i + 1..n {
                    normal[j * n + i] = normal[i * n + j];
                }
            }
            for i in 0..n {
                normal[i * n + i] += damping * curve[i] + scale * 1.0e-9 + 1.0e-9;
            }
            h_factor.copy_from_slice(&normal);
            if !cholesky_inplace(&mut h_factor, n) {
                damping = (damping * 10.0).min(1.0e6);
                continue;
            }
            let step: &[f64] = if projected && p > 0 {
                let Some((step, projected_lambda)) = projected_step(
                    &h_factor,
                    n,
                    &step_gradient,
                    &col_ws.equality,
                    &evaluation.equality,
                    p,
                    &mut schur,
                ) else {
                    damping = (damping * 10.0).min(1.0e6);
                    continue;
                };
                lambda.copy_from_slice(projected_lambda);
                step
            } else {
                g_total.copy_from_slice(&step_gradient);
                if !projected {
                    for k in 0..p {
                        eq_coeffs[k] = lambda[k] + rho * evaluation.equality[k];
                    }
                    add_sparse_gradient(&col_ws.equality, &eq_coeffs, &mut g_total);
                }
                for i in 0..n {
                    step_buf[i] = -g_total[i];
                }
                if !cholesky_solve_inplace(&h_factor, n, &mut step_buf) {
                    damping = (damping * 10.0).min(1.0e6);
                    continue;
                }
                &mut step_buf
            };
            if !step.iter().all(|value| value.is_finite()) {
                damping = (damping * 10.0).min(1.0e6);
                continue;
            }
            // As far as the slacks stay positive, then backtracked until the
            // merit falls.
            let mut alpha = 1.0_f64;
            for k in 0..m {
                let change = col_ws.inequality.dot(k, &step);
                if change > 0.0 {
                    alpha = alpha.min(TO_BOUNDARY * slack[k].max(0.0) / change);
                }
            }
            if guide_mu > 0.0 {
                for k in 0..guide_count {
                    let change = col_ws.bend.dot(k, &step);
                    if change > 0.0 {
                        alpha = alpha.min(TO_BOUNDARY * guide_slack[k].max(0.0) / change);
                    }
                }
            }
            let before = merit(&evaluation, mu, guide_mu, &soft_weight, &lambda, rho);
            let mut accepted: Option<f64> = None;
            if alpha > 0.0 {
                for _ in 0..24 {
                    for i in 0..n {
                        trial[i] = x[i] + alpha * step[i];
                    }
                    if problem
                        .evaluate_into(&trial, &mut trial_eval, &mut chain)
                        .is_err()
                    {
                        alpha *= 0.5;
                        continue;
                    }
                    let after = merit(&trial_eval, mu, guide_mu, &soft_weight, &lambda, rho);
                    if after.is_finite() && after < before {
                        std::mem::swap(&mut evaluation, &mut trial_eval);
                        accepted = Some(alpha);
                        break;
                    }
                    alpha *= 0.5;
                }
            }
            if let Some(taken) = accepted {
                x.copy_from_slice(&trial);
                // The multiplier update, read on the point the step landed on:
                // λ⁺ = λ + ρ·c(x_new). This is what presses a contact home
                // without the penalty having to climb.
                if !projected {
                    for k in 0..p {
                        lambda[k] += rho * evaluation.equality[k];
                    }
                }
                if taken >= 1.0 {
                    damping = (damping / 3.0).max(self.damping as f64);
                } else if taken < 0.5 {
                    damping = (damping * 10.0).min(1.0e6);
                }
            } else {
                damping = (damping * 10.0).min(1.0e6);
            }

            let eq_now = constraint_error(&evaluation.equality);
            let inequality = evaluation
                .inequality
                .iter()
                .fold(0.0_f64, |worst, &row| worst.max(row));
            // The KKT residual: the gradient with the multipliers taken out of
            // it, the constraints' own rows, the limits' violation and the
            // barrier's gap. With nothing constrained it is the loss residual.
            let stationarity = if p == 0 {
                gradient.iter().fold(0.0_f64, |m, &v| m.max(v.abs()))
            } else {
                stat.copy_from_slice(&gradient);
                for k in 0..p {
                    let lam = lambda[k];
                    let (cols, vals) = col_ws.equality.row(k);
                    for (&c, &v) in cols.iter().zip(vals) {
                        stat[c] += v * lam;
                    }
                }
                stat.iter().fold(0.0_f64, |m, &v| m.max(v.abs()))
            };
            let error = if constrained {
                stationarity.max(eq_now).max(inequality).max(m as f64 * mu)
            } else {
                squared_norm(&evaluation.loss).sqrt()
            };
            if std::env::var("IKDEBUG").is_ok() && sweep % 16 == 0 {
                eprintln!(
                    "  sweep={sweep} damp={damping:.2e} rho={rho:.2e} eq={eq_now:.4} stat={stationarity:.4} err={error:.4} mu={mu:.3}"
                );
            }
            // The penalty's own escalation, independent of the merit's stall:
            // while a constraint is still off and its violation has not fallen
            // to a quarter of what it was, raise the penalty a decade. The
            // multipliers do the pressing; this keeps them from crawling.
            if guide_mu == 0.0
                && !projected
                && p > 0
                && eq_now > tolerance
                && eq_now > 0.25 * eq_at_rho
            {
                rho = (rho * 10.0).min(CONTACT_WEIGHT_CEILING);
            }
            eq_at_rho = eq_now;
            if error <= tolerance && guide_mu == 0.0 {
                inside += 1;
                if inside >= 2 {
                    let residuals = problem.residuals(&evaluation.local, time)?;
                    return Ok(SolveAnswer {
                        delta: problem.canonical_delta(&evaluation.local),
                        local: evaluation.local.clone(),
                        residuals,
                    });
                }
            } else {
                inside = 0;
            }
            // Three sweeps that barely lower the error end this centering: ask
            // for less barrier, then for a heavier penalty, and go on.
            if guide_mu == 0.0 {
                stalled = if previous - error > 1.0e-10 * previous.max(1.0) {
                    0
                } else {
                    stalled + 1
                };
                previous = error;
                if stalled >= 3 {
                    if !constrained {
                        break;
                    }
                    if m > 0 && mu > floor {
                        mu = (mu / 10.0).max(floor);
                        stalled = 0;
                    } else if !projected && rho < CONTACT_WEIGHT_CEILING {
                        rho = (rho * 10.0).min(CONTACT_WEIGHT_CEILING);
                        stalled = 0;
                    } else if projected && damping < 1.0e6 {
                        damping = (damping * 10.0).min(1.0e6);
                        stalled = 0;
                    } else {
                        break;
                    }
                }
            }
            // Re-center the rotation chart away from the cut locus, but only at
            // a genuine singularity stall (high damping) — not a transient
            // overshoot the solve recovers from on its own. The absolute pose is
            // unchanged; the adaptive damping and convergence counters reset so
            // the solve restarts cleanly in the new chart. The multipliers,
            // penalty and barrier are conjugate to absolute rows and carry over;
            // the Gauss–Newton Hessian is rebuilt next sweep, so no tensor
            // transport is needed.
            if problem.recenter {
                for &(joint, component, start) in &problem.starts_flat {
                    if component != IkComponent::Rotation {
                        continue;
                    }
                    let theta = DVec3::new(x[start], x[start + 1], x[start + 2]);
                    if theta.length() > RECENTER_THRESHOLD && damping > RECENTER_DAMPING_GATE {
                        if std::env::var("IKDEBUG").is_ok() {
                            eprintln!("  RECENTER joint={joint} theta_len={:.4}", theta.length());
                        }
                        problem.param_rot[joint] = dexponential(theta) * problem.param_rot[joint];
                        x[start] = 0.0;
                        x[start + 1] = 0.0;
                        x[start + 2] = 0.0;
                        damping = self.damping as f64;
                        inside = 0;
                        stalled = 0;
                    }
                }
            }
        }

        let inequality = evaluation
            .inequality
            .iter()
            .fold(0.0_f64, |worst, &row| worst.max(row));
        if constraint_error(&evaluation.equality) <= tolerance && inequality <= tolerance {
            let residuals = problem.residuals(&evaluation.local, time)?;
            return Ok(SolveAnswer {
                delta: problem.canonical_delta(&evaluation.local),
                local: evaluation.local.clone(),
                residuals,
            });
        }
        let solved = solved_of(&evaluation);
        Err(self.unmet(problem, &solved, tolerance, time))
    }

    /// Why the last iterate does not satisfy the program.
    fn unmet(
        &self,
        problem: &Problem<'_>,
        solved: &Solved,
        tolerance: f64,
        time: f64,
    ) -> GraphError {
        let mut why = Vec::new();
        for (constraint, rows) in problem
            .equalities
            .iter()
            .zip(solved.equality.chunks_exact(ROWS_PER_CONSTRAINT))
        {
            let error = squared_norm(rows).sqrt();
            if error <= tolerance {
                continue;
            }
            let joint = match *constraint {
                ResolvedConstraint::Position { joint, .. }
                | ResolvedConstraint::Orientation { joint, .. }
                | ResolvedConstraint::Bone { joint, .. } => joint,
            };
            why.push(match constraint {
                ResolvedConstraint::Position { .. } => format!(
                    "{} is {error:.4} scene units from where it is constrained to be",
                    problem.rig.name(joint)
                ),
                ResolvedConstraint::Orientation { .. } => format!(
                    "{} is {error:.5} rad from the orientation it is constrained to have",
                    problem.rig.name(joint)
                ),
                ResolvedConstraint::Bone { .. } => format!(
                    "{} is {error:.4} scene units off the bone the animation gives it",
                    problem.rig.name(joint)
                ),
            });
        }
        let mut rows = solved.inequality.iter();
        for limit in &problem.limits {
            let (min, max) = match *limit {
                ResolvedLimit::Axis { min, max, .. } | ResolvedLimit::Rotation { min, max, .. } => {
                    (min, max)
                }
            };
            for (bound, kind) in [(min, "below"), (max, "above")] {
                if bound.is_none() {
                    continue;
                }
                let row = rows.next().copied().unwrap_or_default();
                let (joint, what, unit) = match *limit {
                    ResolvedLimit::Axis { index, .. } => {
                        let variable = problem.variables[index];
                        (
                            variable.joint,
                            component_name(variable.component),
                            "scene units",
                        )
                    }
                    ResolvedLimit::Rotation { joint, axis, .. } => (
                        joint,
                        match axis {
                            0 => "rotation about local X",
                            1 => "rotation about local Y",
                            _ => "rotation about local Z",
                        },
                        "rad",
                    ),
                };
                if row > tolerance {
                    why.push(format!(
                        "{}'s {what} is {row:.4} {unit} {kind} its limit",
                        problem.rig.name(joint)
                    ));
                } else if -row <= tolerance {
                    // Inside, but on the bound within tolerance: what keeps the
                    // constraint from being met is the limit, not the solve.
                    why.push(format!(
                        "{}'s {what} is at its limit",
                        problem.rig.name(joint)
                    ));
                }
            }
        }
        // The soft limits that are broken: what the solve could not keep, and
        // what a contact had to push through to get where it is going.
        for (index, limit) in problem.soft.iter().enumerate() {
            let rows = &solved.soft[index * ROWS_PER_SOFT_LIMIT..(index + 1) * ROWS_PER_SOFT_LIMIT];
            let joint = problem.rig.name(limit.joint);
            if limit.swing.is_some() && rows[0] > tolerance {
                why.push(format!(
                    "{joint}'s swing is {:.4} rad beyond its limit",
                    rows[0]
                ));
            }
            if limit.twist.is_some() && rows[1] > tolerance {
                why.push(format!(
                    "{joint}'s twist is {:.4} rad below its limit",
                    rows[1]
                ));
            }
            if limit.twist.is_some() && rows[2] > tolerance {
                why.push(format!(
                    "{joint}'s twist is {:.4} rad beyond its limit",
                    rows[2]
                ));
            }
        }
        GraphError::Config(format!(
            "ik_general cannot meet its constraints at time {time}: {}",
            why.join("; ")
        ))
    }
}

/// The rows one constraint contributes: a position is three, an orientation
/// is the rotation vector that carries the joint's basis to the one wanted.
const ROWS_PER_CONSTRAINT: usize = 3;

/// The rows one soft limit contributes: the swing's cone, and the twist's two
/// ends. A bound that is not given leaves its row at zero.
const ROWS_PER_SOFT_LIMIT: usize = 3;

/// A target at one time.
#[derive(Clone, Copy, Debug)]
enum ResolvedTarget {
    Position {
        joint: usize,
        point: Vec3,
        weight: f32,
        priority: u32,
    },
    Orientation {
        joint: usize,
        basis: Mat3,
        weight: f32,
        priority: u32,
    },
}

impl ResolvedTarget {
    /// The level of the hierarchy the target sits at.
    fn priority(&self) -> u32 {
        match *self {
            ResolvedTarget::Position { priority, .. }
            | ResolvedTarget::Orientation { priority, .. } => priority,
        }
    }
}

/// A constraint at one time.
#[derive(Clone, Copy, Debug)]
enum ResolvedConstraint {
    Position {
        joint: usize,
        point: Vec3,
    },
    Orientation {
        joint: usize,
        basis: Mat3,
    },
    /// The joint's offset from its parent as the animation gives it.
    Bone {
        joint: usize,
        offset: [f64; 3],
    },
}

/// A limit at one time, and the bounds it reads.
#[derive(Clone, Copy, Debug)]
enum ResolvedLimit {
    /// An axis of a translation or a scale: the animation's value plus the
    /// variable.
    Axis {
        index: usize,
        now: f64,
        min: Option<f64>,
        max: Option<f64>,
    },
    /// An axis of the rotation vector of the joint's change from its rest pose.
    Rotation {
        joint: usize,
        rest: DQuat,
        axis: usize,
        min: Option<f64>,
        max: Option<f64>,
    },
}

/// One bend guide's auxiliary inequality at one program's start pose: its row
/// is `bound - bend_value`, kept at or below zero so `θ = 0` has slack `-bound`.
#[derive(Clone, Copy, Debug)]
struct ResolvedBend {
    chain: [usize; 3],
    /// Unit rotation axis of the positive bend direction, fixed per program so
    /// its row's analytic Jacobian differentiates `bend_value` exactly.
    axis: DVec3,
    /// Lower bound on the signed bend sine: `-sin(margin)`.
    bound: f64,
}

fn unit_or(value: DVec3, fallback: DVec3) -> DVec3 {
    let length_squared = value.length_squared();
    if length_squared > 1.0e-24 {
        value / length_squared.sqrt()
    } else {
        fallback
    }
}

fn bend_value(bend: &ResolvedBend, world: &[DMat4]) -> f64 {
    let [root, middle, end] = bend.chain;
    let upper = unit_or(
        world[middle].w_axis.truncate() - world[root].w_axis.truncate(),
        DVec3::Z,
    );
    let lower = unit_or(
        world[end].w_axis.truncate() - world[middle].w_axis.truncate(),
        DVec3::Z,
    );
    bend.axis.dot(upper.cross(lower))
}

/// A soft bound on a joint's rotation at one time, measured on its
/// swing-twist split.
#[derive(Clone, Copy, Debug)]
struct ResolvedSoftLimit {
    joint: usize,
    /// The joint's rest pose: the base the swing and the twist are measured
    /// from.
    rest: DQuat,
    /// The axis the joint twists about, in the joint's own frame.
    axis: DVec3,
    /// The cone the swing may open to, in radians.
    swing: Option<f64>,
    /// The range the twist may take, in radians.
    twist: Option<(f64, f64)>,
    /// How hard the bound is held.
    weight: f64,
    /// The level of the hierarchy the bound sits at.
    priority: u32,
}

/// The rows one soft bound contributes at a pose: how far the swing is past
/// its cone, and how far the twist is below and above its range — each at zero
/// inside the bound.
fn soft_rows_of(limit: &ResolvedSoftLimit, local: &[JointPose]) -> [f64; ROWS_PER_SOFT_LIMIT] {
    let change = limit.rest.conjugate() * dquat(local[limit.joint].rotation);
    let (swing, twist) = dswing_twist(change, limit.axis);
    [
        limit
            .swing
            .map(|bound| (swing - bound).max(0.0))
            .unwrap_or(0.0),
        limit
            .twist
            .map(|(min, _)| (min - twist).max(0.0))
            .unwrap_or(0.0),
        limit
            .twist
            .map(|(_, max)| (twist - max).max(0.0))
            .unwrap_or(0.0),
    ]
}

#[derive(Clone, Copy, Debug)]
struct Variable {
    joint: usize,
    component: IkComponent,
}

/// The program at one time.
struct Problem<'a> {
    rig: &'a Rig,
    base: &'a Pose,
    /// The re-centerable rotation parameterization base, per joint: the local
    /// rotation is `exp(θ)·param_rot[joint]`. Starts at the animation's rotation;
    /// re-centering absorbs a turn into it so θ stays far from the cut locus.
    /// `base` stays the fixed animation reference the regularizer and prior use.
    param_rot: Vec<DQuat>,
    recenter: bool,
    variables: Vec<Variable>,
    /// Where each moved component's three variables start in `x`.
    starts: BTreeMap<(usize, IkComponent), usize>,
    /// `(joint, component, start)` in `starts` key order, for row and pose
    /// passes that must match `starts` iteration order without a BTree walk.
    starts_flat: Vec<(usize, IkComponent, usize)>,
    /// `starts_flat` sorted by `start`, so sparse Jacobian columns are
    /// emitted in ascending order.
    groups: Vec<(usize, IkComponent, usize)>,
    /// For each target and equality constraint, the `groups` entries that can
    /// affect it (in ascending `start` order). Static across a problem's solve.
    target_groups: Vec<Vec<(usize, IkComponent, usize)>>,
    eq_groups: Vec<Vec<(usize, IkComponent, usize)>>,
    /// Precomputed `basis.inverse()` per Orientation equality constraint.
    eq_basis_inv: Vec<Option<DMat3>>,
    /// `dquat(base.rotation).conjugate()` per joint.
    base_rot_conj: Vec<DQuat>,
    /// `exp(warm_theta)` per `starts_flat` entry (identity when not a warm rotation).
    warm_exp: Vec<DQuat>,
    targets: Vec<ResolvedTarget>,
    equalities: Vec<ResolvedConstraint>,
    limits: Vec<ResolvedLimit>,
    /// Auxiliary bend-guide rows, appended after `limits` in inequality rows.
    bends: Vec<ResolvedBend>,
    bend_groups: Vec<Vec<(usize, IkComponent, usize)>>,
    /// The soft bounds: what the solve prefers to keep and may break when a
    /// contact needs it to.
    soft: Vec<ResolvedSoftLimit>,
    regularization: f32,
    warm_weight: f32,
    /// The previous time's solution as its variables relative to its own base:
    /// the delta this time's solve starts from, applied to this time's base.
    warm: Option<&'a [f64]>,
    /// Where a level of a hierarchy starts: the level above's answer, as its
    /// variables relative to this base. `None` for the first level, which
    /// starts where `warm` says.
    initial: Option<Vec<f64>>,
    /// The penalty the equality constraints start at. A node's own constraints
    /// start at `CONSTRAINT_PENALTY`; a level of a hierarchy holds the rows of
    /// the levels above at a penalty of its own, because those rows are met
    /// within `tolerance` or the solve fails.
    penalty: f64,
    /// Whether the equality rows are held by a null-space projection of every
    /// step rather than by an augmented Lagrangian: the step solves
    /// `H·δ + g + Jᵀ·λ = 0`, `J·δ = −c` exactly, so the rows are met to first
    /// order by each sweep, with no penalty to escalate and no multiplier to
    /// accumulate. A hierarchy's levels are projected; a node's one solve is
    /// not.
    projected: bool,
}

/// The program's rows at a point, and the poses they come from.
struct Evaluation {
    local: Vec<JointPose>,
    world: Vec<DMat4>,
    loss: Vec<f64>,
    equality: Vec<f64>,
    inequality: Vec<f64>,
    /// Auxiliary bend-guide rows: `-bend.bound - bend sine`, kept below zero
    /// only while the guide's own barrier parameter is non-zero.
    bend: Vec<f64>,
    /// How far each soft limit is from being inside its bound.
    soft: Vec<f64>,
}

/// A Jacobian block in compressed sparse row form: row `r` owns
/// `cols[row_ptr[r]..row_ptr[r + 1]]` and `values[row_ptr[r]..row_ptr[r + 1]]`,
/// with columns in ascending order and exact-zero entries omitted. Most
/// rows of the program touch only one joint or one chain of three variables,
/// so a sweep's Hessian and Schur products only visit the entries that exist.
#[derive(Default)]
struct SparseRows {
    row_ptr: Vec<usize>,
    cols: Vec<usize>,
    values: Vec<f64>,
}

impl SparseRows {
    #[inline]
    fn row(&self, r: usize) -> (&[usize], &[f64]) {
        let (a, b) = (self.row_ptr[r], self.row_ptr[r + 1]);
        (&self.cols[a..b], &self.values[a..b])
    }

    /// Dot product of row `r` with a dense vector, in ascending column order
    /// (the order a dense sum visits it, with zero terms omitted).
    #[inline]
    fn dot(&self, r: usize, dense: &[f64]) -> f64 {
        let (cols, values) = self.row(r);
        dot_sparse(cols, values, dense)
    }

    fn row_count(&self) -> usize {
        self.row_ptr.len() - 1
    }
}

#[inline]
fn dot_sparse(cols: &[usize], values: &[f64], dense: &[f64]) -> f64 {
    cols.iter().zip(values).map(|(&c, &v)| v * dense[c]).sum()
}

/// Accumulate `Jᵀ·diag(scales)·J`'s upper triangle into `normal` (`n×n`
/// row-major) from a sparse block; rows with no entries cost nothing.
fn add_sparse_hessian(block: &SparseRows, n: usize, scales: Option<&[f64]>, normal: &mut [f64]) {
    for r in 0..block.row_count() {
        let scale = scales.map_or(1.0, |s| s[r]);
        if scale == 0.0 {
            continue;
        }
        let (cols, values) = block.row(r);
        let len = cols.len();
        for a in 0..len {
            let ci = cols[a];
            let scaled = values[a] * scale;
            for b in a..len {
                normal[ci * n + cols[b]] += scaled * values[b];
            }
        }
    }
}

/// Accumulate `Jᵀ·coeffs` into `gradient` from a sparse block, summing rows
/// in the same ascending order a dense sum visits them.
fn add_sparse_gradient(block: &SparseRows, coeffs: &[f64], gradient: &mut [f64]) {
    for r in 0..block.row_count() {
        let coeff = coeffs[r];
        let (cols, values) = block.row(r);
        for (&c, &v) in cols.iter().zip(values) {
            gradient[c] += v * coeff;
        }
    }
}

/// Row-by-row builder for [`SparseRows`].
/// Reusable row-by-row writer into a [`SparseRows`] buffer.
struct SparseBuilder<'a> {
    rows: &'a mut SparseRows,
}

impl<'a> SparseBuilder<'a> {
    fn begin(rows: &'a mut SparseRows) -> Self {
        rows.row_ptr.clear();
        rows.row_ptr.push(0);
        rows.cols.clear();
        rows.values.clear();
        Self { rows }
    }

    #[inline]
    fn push(&mut self, col: usize, value: f64) {
        if value != 0.0 {
            self.rows.cols.push(col);
            self.rows.values.push(value);
        }
    }

    fn end_row(&mut self) {
        if let Some(&start) = self.rows.row_ptr.last() {
            debug_assert!(
                self.rows.cols[start..].windows(2).all(|w| w[0] < w[1]),
                "sparse Jacobian row columns must be strictly ascending"
            );
        }
        self.rows.row_ptr.push(self.rows.values.len());
    }

    fn finish(self, row_count: usize) {
        debug_assert_eq!(self.rows.cols.len(), self.rows.values.len());
        debug_assert_eq!(self.rows.row_ptr.len(), row_count + 1);
    }
}

/// The rows' exact Jacobians at a point, sparse by row.
#[cfg(test)]
struct Columns {
    loss: SparseRows,
    equality: SparseRows,
    inequality: SparseRows,
    soft: SparseRows,
}

/// Buffers for building and holding one sweep's sparse Jacobian blocks.
#[derive(Default)]
struct ColumnWorkspace {
    loss: SparseRows,
    equality: SparseRows,
    inequality: SparseRows,
    bend: SparseRows,
    soft: SparseRows,
    parent_linear: Vec<DMat3>,
    local_quat: Vec<DQuat>,
    local_r3: Vec<DMat3>,
    local_m4: Vec<DMat4>,
    jl: Vec<DMat3>,
    after_path: Vec<usize>,
    blocks_pos: Vec<(usize, [f64; 9])>,
    blocks_lin: Vec<(usize, [[f64; 9]; 3])>,
    blocks_ori: Vec<(usize, [[f64; 3]; 3])>,
}

/// Reusable buffers for `projected_step`'s Schur complement.
#[derive(Default)]
struct SchurWorkspace {
    w: Vec<f64>,
    s: Vec<f64>,
    rhs: Vec<f64>,
    trial: Vec<f64>,
    u: Vec<f64>,
    kept: Vec<usize>,
    lambda: Vec<f64>,
}

/// The iterate a solve last accepted: its rows.
struct Solved {
    equality: Vec<f64>,
    inequality: Vec<f64>,
    soft: Vec<f64>,
}

/// One solve's answer: the local pose and the variables it solved with, which
/// are its delta from the pose it started from, and how far the answer ended
/// from what the program asked for. The next sampled time's warm start applies
/// that delta to its own pose instead of taking this pose whole.
struct SolveAnswer {
    local: Vec<JointPose>,
    delta: Vec<f64>,
    residuals: Vec<Residual>,
}

fn solved_of(evaluation: &Evaluation) -> Solved {
    Solved {
        equality: evaluation.equality.clone(),
        inequality: evaluation.inequality.clone(),
        soft: evaluation.soft.clone(),
    }
}

#[cfg(test)]
const FINITE_DIFFERENCE: f64 = 1.0e-3;

/// How large a rotation variable's turn may grow before its chart re-centers.
const RECENTER_THRESHOLD: f64 = 0.8 * std::f64::consts::PI;

/// Re-center only above this damping: a genuine singularity stall (steps refused
/// for the ill-conditioned left Jacobian), not a transient overshoot (low
/// damping, steps accepted) the solve recovers from without help.
const RECENTER_DAMPING_GATE: f64 = 1.0;

/// The least slack a limit starts with, in its row's units.
const SLACK: f64 = 1.0e-2;

/// How far towards a bound a step may take a slack.
const TO_BOUNDARY: f64 = 0.995;

impl Problem<'_> {
    /// The point the solve starts from: the level above's answer where there
    /// is a hierarchy, else the previous time's solution variables — its delta
    /// from its own base — applied to this time's base, or the animation's own
    /// pose when there is none.
    fn start(&self) -> Vec<f64> {
        if let Some(initial) = &self.initial {
            if initial.len() == self.variables.len() {
                return initial.clone();
            }
        }
        match self.warm {
            Some(warm) if warm.len() == self.variables.len() => warm.to_vec(),
            _ => vec![0.0; self.variables.len()],
        }
    }

    /// The solution delta in canonical form — relative to the fixed animation
    /// base, not the re-centerable parameterization base — so the warm start
    /// applies it to the next time's animation correctly. Rotation is the
    /// rotation vector of the absolute change from the animation; translation
    /// and scale are already canonical.
    fn canonical_delta(&self, local: &[JointPose]) -> Vec<f64> {
        let mut delta = vec![0.0; self.variables.len()];
        for &(joint, component, start) in &self.starts_flat {
            match component {
                IkComponent::Translation => {
                    for axis in 0..3 {
                        delta[start + axis] = local[joint].translation[axis]
                            - self.base.local[joint].translation[axis];
                    }
                }
                IkComponent::Scale => {
                    for axis in 0..3 {
                        delta[start + axis] =
                            local[joint].scale[axis] - self.base.local[joint].scale[axis];
                    }
                }
                IkComponent::Rotation => {
                    let change = drotation_vector(
                        dquat(local[joint].rotation)
                            * dquat(self.base.local[joint].rotation).conjugate(),
                    );
                    for axis in 0..3 {
                        delta[start + axis] = change[axis];
                    }
                }
            }
        }
        delta
    }

    /// The local poses at `x`: the animation's, moved by the variables.
    fn poses(&self, x: &[f64]) -> Vec<JointPose> {
        let mut local = Vec::with_capacity(self.base.local.len());
        self.poses_into(x, &mut local);
        local
    }

    fn poses_into(&self, x: &[f64], local: &mut Vec<JointPose>) {
        local.clear();
        local.extend_from_slice(&self.base.local);
        for &(joint, component, start) in &self.starts_flat {
            match component {
                IkComponent::Translation => {
                    for axis in 0..3 {
                        local[joint].translation[axis] =
                            self.base.local[joint].translation[axis] + x[start + axis];
                    }
                }
                IkComponent::Scale => {
                    for axis in 0..3 {
                        local[joint].scale[axis] =
                            self.base.local[joint].scale[axis] + x[start + axis];
                    }
                }
                IkComponent::Rotation => {
                    let theta = DVec3::new(x[start], x[start + 1], x[start + 2]);
                    local[joint].rotation = dusd(dexponential(theta) * self.param_rot[joint]);
                }
            }
        }
    }

    /// The loss's rows: the weighted target residuals and the weighted
    /// difference of every moved parameter from the animation.
    fn loss(&self, x: &[f64], local: &[JointPose], world: &[DMat4]) -> Vec<f64> {
        let mut rows = Vec::new();
        self.loss_into(x, local, world, &mut rows);
        rows
    }

    fn loss_into(&self, x: &[f64], local: &[JointPose], world: &[DMat4], rows: &mut Vec<f64>) {
        rows.clear();
        for target in &self.targets {
            match *target {
                ResolvedTarget::Position {
                    joint,
                    point,
                    weight,
                    ..
                } => {
                    let delta = world[joint].w_axis.truncate() - point.as_dvec3();
                    rows.extend(delta.to_array().map(|value| value * weight as f64));
                }
                ResolvedTarget::Orientation {
                    joint,
                    basis,
                    weight,
                    ..
                } => {
                    let delta = DMat3::from_mat4(world[joint]) - basis.as_dmat3();
                    rows.extend(delta.to_cols_array().map(|value| value * weight as f64));
                }
            }
        }

        // Without this term a redundant chain (for example, three joints
        // reaching one point) has infinitely many equally good answers. The
        // regularizer chooses the one nearest the animation it was given.
        let weight = (self.regularization as f64).sqrt();
        if weight > 0.0 {
            for &(joint, component, _) in &self.starts_flat {
                for axis in 0..3 {
                    let delta = match component {
                        IkComponent::Translation => {
                            local[joint].translation[axis]
                                - self.base.local[joint].translation[axis]
                        }
                        IkComponent::Scale => {
                            local[joint].scale[axis] - self.base.local[joint].scale[axis]
                        }
                        IkComponent::Rotation => {
                            let before_conj = self.base_rot_conj[joint];
                            let after = dquat(local[joint].rotation);
                            drotation_vector(after * before_conj)[axis]
                        }
                    };
                    rows.push(delta * weight);
                }
            }
        }
        if self.warm_weight > 0.0 {
            if let Some(warm) = self.warm.filter(|warm| warm.len() == x.len()) {
                let weight = (self.warm_weight as f64).sqrt();
                for (&(joint, component, start), &before) in
                    self.starts_flat.iter().zip(&self.warm_exp)
                {
                    match component {
                        IkComponent::Translation | IkComponent::Scale => {
                            for axis in 0..3 {
                                rows.push((x[start + axis] - warm[start + axis]) * weight);
                            }
                        }
                        IkComponent::Rotation => {
                            // The current delta in canonical form (the absolute
                            // change from the animation), so re-centering the chart
                            // does not move what the prior measures.
                            let now = dquat(local[joint].rotation) * self.base_rot_conj[joint];
                            let delta = drotation_vector(now * before.conjugate());
                            rows.extend(delta.to_array().map(|value| value * weight));
                        }
                    }
                }
            }
        }
    }

    /// The equality rows: what each constraint is away from being met.
    fn equality_rows(&self, local: &[JointPose], world: &[DMat4]) -> Result<Vec<f64>, GraphError> {
        let mut rows = Vec::new();
        self.equality_rows_into(local, world, &mut rows)?;
        Ok(rows)
    }

    fn equality_rows_into(
        &self,
        local: &[JointPose],
        world: &[DMat4],
        rows: &mut Vec<f64>,
    ) -> Result<(), GraphError> {
        rows.clear();
        for (ci, constraint) in self.equalities.iter().enumerate() {
            match *constraint {
                ResolvedConstraint::Position { joint, point } => {
                    let delta = world[joint].w_axis.truncate() - point.as_dvec3();
                    rows.extend(delta.to_array());
                }
                ResolvedConstraint::Orientation { joint, .. } => {
                    let basis_inv = self.eq_basis_inv[ci].unwrap();
                    let error = orientation_error_with_inv(world[joint], basis_inv)
                        .ok_or_else(|| GraphError::NotUniform(self.rig.name(joint).to_owned()))?;
                    rows.extend(error.to_array());
                }
                ResolvedConstraint::Bone { joint, offset } => {
                    let translation = local[joint].translation;
                    rows.extend((0..3).map(|axis| translation[axis] - offset[axis]));
                }
            }
        }
        Ok(())
    }

    /// The inequality rows, each to be kept at zero or below: a lower bound
    /// first, then an upper.
    fn inequality_rows(&self, x: &[f64], local: &[JointPose]) -> Vec<f64> {
        let mut rows = Vec::new();
        self.inequality_rows_into(x, local, &mut rows);
        rows
    }

    fn inequality_rows_into(&self, x: &[f64], local: &[JointPose], rows: &mut Vec<f64>) {
        rows.clear();
        for limit in &self.limits {
            let (value, min, max) = match *limit {
                ResolvedLimit::Axis {
                    index,
                    now,
                    min,
                    max,
                } => (now + x[index], min, max),
                ResolvedLimit::Rotation {
                    joint,
                    rest,
                    axis,
                    min,
                    max,
                } => {
                    let change = drotation_vector(rest.conjugate() * dquat(local[joint].rotation));
                    (change[axis], min, max)
                }
            };
            if let Some(min) = min {
                rows.push(min - value);
            }
            if let Some(max) = max {
                rows.push(value - max);
            }
        }
    }

    /// One row per bend guide to be kept at zero or below while the guide is
    /// active: `bound - bend sine`, so a straight limb (`bend sine = 0`) has
    /// positive slack `-bound`.
    fn bend_rows_into(&self, world: &[DMat4], rows: &mut Vec<f64>) {
        rows.clear();
        for bend in &self.bends {
            rows.push(bend.bound - bend_value(bend, world));
        }
    }

    /// The soft limit rows: how far each is from being inside its bound. A
    /// limit that is inside is at zero, and a bound that is not given leaves
    /// its row at zero too.
    ///
    /// The measure is the joint's own rotation from its rest pose, split on
    /// the joint's axis: the twist about the axis and the swing off it.
    fn soft_rows(&self, local: &[JointPose]) -> Vec<f64> {
        let mut rows = Vec::with_capacity(self.soft.len() * ROWS_PER_SOFT_LIMIT);
        self.soft_rows_into(local, &mut rows);
        rows
    }

    fn soft_rows_into(&self, local: &[JointPose], rows: &mut Vec<f64>) {
        rows.clear();
        for limit in &self.soft {
            rows.extend(soft_rows_of(limit, local));
        }
    }

    fn evaluate(&self, x: &[f64]) -> Result<Evaluation, GraphError> {
        let local = self.poses(x);
        let world = compose_f64(self.rig, &local)?;
        let equality = self.equality_rows(&local, &world)?;
        let inequality = self.inequality_rows(x, &local);
        let mut bend = Vec::new();
        self.bend_rows_into(&world, &mut bend);
        let soft = self.soft_rows(&local);
        let loss = self.loss(x, &local, &world);
        Ok(Evaluation {
            local,
            world,
            loss,
            equality,
            inequality,
            bend,
            soft,
        })
    }

    /// Same evaluation as `evaluate`, writing into `out`'s existing buffers.
    fn evaluate_into(
        &self,
        x: &[f64],
        out: &mut Evaluation,
        chain: &mut Vec<DMat4>,
    ) -> Result<(), GraphError> {
        self.poses_into(x, &mut out.local);
        compose_f64_into(self.rig, &out.local, chain, &mut out.world)?;
        self.equality_rows_into(&out.local, &out.world, &mut out.equality)?;
        self.inequality_rows_into(x, &out.local, &mut out.inequality);
        self.bend_rows_into(&out.world, &mut out.bend);
        self.soft_rows_into(&out.local, &mut out.soft);
        self.loss_into(x, &out.local, &out.world, &mut out.loss);
        Ok(())
    }

    /// What the program asked for at `local` and how far that pose ended from
    /// it: every target's residual, every constraint's, and the residual of
    /// every soft limit the joint was pushed past.
    ///
    /// A target's residual is what the solve chose not to meet — zero for a
    /// target the layer paid for and positive for one it could not pay for
    /// with the joints it may move. A constraint's is what the solve left
    /// unmet: on an answer that is the tolerance's business, not a failure.
    ///
    /// A target and a soft limit carry the weight their term is held at, as
    /// the configuration wrote it, so that a reader can tell what the term
    /// did to the solve and not only how far it ended from its mark: an error
    /// times its weight is the pull it puts on the variables, and a bound
    /// that held something back sits just past its bound and is the pull of
    /// what it held. A constraint has no weight and no pull to give.
    fn residuals(&self, local: &[JointPose], time: f64) -> Result<Vec<Residual>, GraphError> {
        let world = compose_f64(self.rig, local)?;
        let mut residuals = Vec::new();
        for target in &self.targets {
            match *target {
                ResolvedTarget::Position {
                    joint,
                    point,
                    weight,
                    priority,
                } => residuals.push(Residual {
                    time,
                    joint,
                    kind: ResidualKind::PositionTarget,
                    error: (world[joint].w_axis.truncate() - point.as_dvec3()).length(),
                    // The row is scaled by the square root of the weight the
                    // loss is written with: a target is held at its weight,
                    // and a residual says that weight, not the row's factor.
                    weight: Some(f64::from(weight) * f64::from(weight)),
                    priority: Some(priority),
                }),
                ResolvedTarget::Orientation {
                    joint,
                    basis,
                    weight,
                    priority,
                } => residuals.push(Residual {
                    time,
                    joint,
                    kind: ResidualKind::OrientationTarget,
                    error: orientation_distance(world[joint], basis.as_dmat3()),
                    weight: Some(f64::from(weight) * f64::from(weight)),
                    priority: Some(priority),
                }),
            }
        }
        for constraint in &self.equalities {
            let (joint, kind, error) = match *constraint {
                ResolvedConstraint::Position { joint, point } => (
                    joint,
                    ResidualKind::PositionConstraint,
                    (world[joint].w_axis.truncate() - point.as_dvec3()).length(),
                ),
                ResolvedConstraint::Orientation { joint, basis } => (
                    joint,
                    ResidualKind::OrientationConstraint,
                    orientation_error(world[joint], basis.as_dmat3())
                        .map_or(f64::INFINITY, |error| error.length()),
                ),
                ResolvedConstraint::Bone { joint, offset } => {
                    let translation = local[joint].translation;
                    (
                        joint,
                        ResidualKind::Bone,
                        (0..3)
                            .map(|axis| (translation[axis] - offset[axis]).powi(2))
                            .sum::<f64>()
                            .sqrt(),
                    )
                }
            };
            residuals.push(Residual {
                time,
                joint,
                kind,
                error,
                weight: None,
                priority: None,
            });
        }
        let rows = self.soft_rows(local);
        for (index, limit) in self.soft.iter().enumerate() {
            let error = rows[index * ROWS_PER_SOFT_LIMIT..(index + 1) * ROWS_PER_SOFT_LIMIT]
                .iter()
                .copied()
                .fold(0.0_f64, f64::max);
            if error > 0.0 {
                residuals.push(Residual {
                    time,
                    joint: limit.joint,
                    kind: ResidualKind::Limit,
                    error,
                    weight: Some(limit.weight),
                    priority: Some(limit.priority),
                });
            }
        }
        Ok(residuals)
    }

    /// The rows' exact Jacobians at `(x, evaluation)`, in closed form in the
    /// variables `poses` applies. Each block's rows follow the order of its
    /// residual rows in `loss`, `equality_rows`, `inequality_rows` and
    /// `soft_rows`. Derivatives that can only touch one joint or the chain
    /// below a joint are written only into those columns, leaving the rest
    /// at zero.
    #[cfg(test)]
    fn columns(&self, x: &[f64], evaluation: &Evaluation) -> Columns {
        let mut ws = ColumnWorkspace::default();
        self.columns_into(x, evaluation, &mut ws);
        Columns {
            loss: std::mem::take(&mut ws.loss),
            equality: std::mem::take(&mut ws.equality),
            inequality: std::mem::take(&mut ws.inequality),
            soft: std::mem::take(&mut ws.soft),
        }
    }

    fn columns_into(&self, x: &[f64], evaluation: &Evaluation, ws: &mut ColumnWorkspace) {
        let local = &evaluation.local;
        let world = &evaluation.world;
        let parents = &self.rig.skeleton().parents;
        let to_world_linear = DMat3::from_mat4(dmat4(self.rig.skeleton().to_world));
        ws.parent_linear.clear();
        ws.parent_linear.extend((0..local.len()).map(|joint| {
            match usize::try_from(parents[joint]) {
                Ok(parent) if parent < joint => DMat3::from_mat4(world[parent]),
                _ => to_world_linear,
            }
        }));
        ws.local_quat.clear();
        ws.local_quat
            .extend(local.iter().map(|pose| dquat(pose.rotation)));
        ws.local_r3.clear();
        ws.local_r3
            .extend(ws.local_quat.iter().map(|&q| DMat3::from_quat(q)));
        ws.local_m4.clear();
        ws.local_m4.extend(local.iter().map(dpose_matrix));
        ws.jl.clear();
        ws.jl.resize(x.len(), DMat3::IDENTITY);
        for &(_, component, start) in &self.groups {
            if component == IkComponent::Rotation {
                ws.jl[start] = left_jacobian(DVec3::new(x[start], x[start + 1], x[start + 2]));
            }
        }
        let jl = &ws.jl;
        let parent_linear = &ws.parent_linear;
        let local_quat = &ws.local_quat;
        let local_r3 = &ws.local_r3;
        let local_m4 = &ws.local_m4;
        let groups = &self.groups;
        // Loss rows: targets, regularizer, temporal prior.
        let loss_len = evaluation.loss.len();
        let mut lb = SparseBuilder::begin(&mut ws.loss);
        for (ti, target) in self.targets.iter().enumerate() {
            let t_groups = &self.target_groups[ti];
            match *target {
                ResolvedTarget::Position {
                    joint: k, weight, ..
                } => {
                    let weight = f64::from(weight);
                    let blocks = &mut ws.blocks_pos;
                    blocks.clear();
                    for &(joint, component, start) in t_groups.iter() {
                        let after = if component == IkComponent::Translation {
                            DMat4::IDENTITY
                        } else {
                            after_of(joint, k, parents, local_m4, &mut ws.after_path)
                        };
                        blocks.push((
                            start,
                            position_jac_of(
                                parent_linear[joint],
                                local_r3[joint],
                                local[joint].scale,
                                after,
                                jl[start],
                                component,
                            )
                            .to_cols_array(),
                        ));
                    }
                    for r in 0..3 {
                        for &(start, cols) in blocks.iter() {
                            for a in 0..3 {
                                lb.push(start + a, cols[a * 3 + r] * weight);
                            }
                        }
                        lb.end_row();
                    }
                }
                ResolvedTarget::Orientation {
                    joint: k, weight, ..
                } => {
                    let weight = f64::from(weight);
                    let blocks = &mut ws.blocks_lin;
                    blocks.clear();
                    for &(joint, component, start) in groups
                        .iter()
                        .filter(|&&(joint, _, _)| affects(self.rig, joint, k))
                    {
                        let after = if component == IkComponent::Translation {
                            DMat4::IDENTITY
                        } else {
                            after_of(joint, k, parents, local_m4, &mut ws.after_path)
                        };
                        blocks.push((
                            start,
                            linear_jac_of(
                                parent_linear[joint],
                                local_r3[joint],
                                local[joint].scale,
                                after,
                                jl[start],
                                component,
                            )
                            .map(|m| m.to_cols_array()),
                        ));
                    }
                    for r in 0..9 {
                        for &(start, ref cols) in blocks.iter() {
                            for a in 0..3 {
                                lb.push(start + a, cols[a][r] * weight);
                            }
                        }
                        lb.end_row();
                    }
                }
            }
        }
        let reg_weight = (self.regularization as f64).sqrt();
        if reg_weight > 0.0 {
            for &(joint, component, start) in &self.starts_flat {
                if component == IkComponent::Rotation {
                    let phi = drotation_vector(local_quat[joint] * self.base_rot_conj[joint]);
                    let cols =
                        ((left_jacobian_inverse(phi) * jl[start]) * reg_weight).to_cols_array();
                    for r in 0..3 {
                        for a in 0..3 {
                            lb.push(start + a, cols[a * 3 + r]);
                        }
                        lb.end_row();
                    }
                } else {
                    for r in 0..3 {
                        lb.push(start + r, reg_weight);
                        lb.end_row();
                    }
                }
            }
        }
        if self.warm_weight > 0.0 {
            if self.warm.is_some_and(|warm| warm.len() == x.len()) {
                let weight = (self.warm_weight as f64).sqrt();
                for (&(joint, component, start), &before) in
                    self.starts_flat.iter().zip(&self.warm_exp)
                {
                    if component == IkComponent::Rotation {
                        let now = local_quat[joint] * self.base_rot_conj[joint];
                        let phi = drotation_vector(now * before.conjugate());
                        let cols =
                            ((left_jacobian_inverse(phi) * jl[start]) * weight).to_cols_array();
                        for r in 0..3 {
                            for a in 0..3 {
                                lb.push(start + a, cols[a * 3 + r]);
                            }
                            lb.end_row();
                        }
                    } else {
                        for r in 0..3 {
                            lb.push(start + r, weight);
                            lb.end_row();
                        }
                    }
                }
            }
        }
        lb.finish(loss_len);

        // Equality rows: position, orientation and bone offsets.
        let equality_len = evaluation.equality.len();
        let mut eb = SparseBuilder::begin(&mut ws.equality);
        for (ci, constraint) in self.equalities.iter().enumerate() {
            let c_groups = &self.eq_groups[ci];
            match *constraint {
                ResolvedConstraint::Position { joint: k, .. } => {
                    let blocks = &mut ws.blocks_pos;
                    blocks.clear();
                    for &(joint, component, start) in c_groups.iter() {
                        let after = if component == IkComponent::Translation {
                            DMat4::IDENTITY
                        } else {
                            after_of(joint, k, parents, local_m4, &mut ws.after_path)
                        };
                        blocks.push((
                            start,
                            position_jac_of(
                                parent_linear[joint],
                                local_r3[joint],
                                local[joint].scale,
                                after,
                                jl[start],
                                component,
                            )
                            .to_cols_array(),
                        ));
                    }
                    for r in 0..3 {
                        for &(start, cols) in blocks.iter() {
                            for a in 0..3 {
                                eb.push(start + a, cols[a * 3 + r]);
                            }
                        }
                        eb.end_row();
                    }
                }
                ResolvedConstraint::Orientation { joint: k, .. } => {
                    let basis_inv = self.eq_basis_inv[ci].unwrap();
                    let change = DMat3::from_mat4(world[k]) * basis_inv;
                    let rotation = DQuat::from_mat3(&change).normalize();
                    let phi = drotation_vector(rotation);
                    let r_c_t = DMat3::from_quat(rotation).transpose();
                    let j_inv = left_jacobian_inverse(phi);
                    ws.blocks_ori.clear();
                    for &(joint, component, start) in c_groups.iter() {
                        let after = if component == IkComponent::Translation {
                            DMat4::IDENTITY
                        } else {
                            after_of(joint, k, parents, local_m4, &mut ws.after_path)
                        };
                        let lin = linear_jac_of(
                            parent_linear[joint],
                            local_r3[joint],
                            local[joint].scale,
                            after,
                            jl[start],
                            component,
                        );
                        let mut dphi_cols = [[0.0; 3]; 3];
                        for a in 0..3 {
                            let m = (lin[a] * basis_inv * r_c_t).to_cols_array();
                            let omega = DVec3::new(m[5] - m[7], m[6] - m[2], m[1] - m[3]) * 0.5;
                            dphi_cols[a] = (j_inv * omega).to_array();
                        }
                        ws.blocks_ori.push((start, dphi_cols));
                    }
                    for r in 0..3 {
                        for &(start, ref dphi) in ws.blocks_ori.iter() {
                            for a in 0..3 {
                                eb.push(start + a, dphi[a][r]);
                            }
                        }
                        eb.end_row();
                    }
                }
                ResolvedConstraint::Bone { joint, .. } => {
                    let start = self.starts.get(&(joint, IkComponent::Translation)).copied();
                    for r in 0..3 {
                        if let Some(start) = start {
                            eb.push(start + r, 1.0);
                        }
                        eb.end_row();
                    }
                }
            }
        }
        eb.finish(equality_len);

        // Inequality rows: strict axis and rotation bounds.
        let inequality_len = evaluation.inequality.len();
        let mut ib = SparseBuilder::begin(&mut ws.inequality);
        for limit in &self.limits {
            match *limit {
                ResolvedLimit::Axis {
                    index, min, max, ..
                } => {
                    if min.is_some() {
                        ib.push(index, -1.0);
                        ib.end_row();
                    }
                    if max.is_some() {
                        ib.push(index, 1.0);
                        ib.end_row();
                    }
                }
                ResolvedLimit::Rotation {
                    joint,
                    rest,
                    axis,
                    min,
                    max,
                } => {
                    let row_derivative =
                        self.starts
                            .get(&(joint, IkComponent::Rotation))
                            .map(|&start| {
                                let phi = drotation_vector(rest.conjugate() * local_quat[joint]);
                                let cols = (left_jacobian_inverse(phi)
                                    * DMat3::from_quat(rest).transpose()
                                    * jl[start])
                                    .to_cols_array();
                                (start, [cols[axis], cols[3 + axis], cols[6 + axis]])
                            });
                    if min.is_some() {
                        if let Some((start, d)) = row_derivative {
                            for a in 0..3 {
                                ib.push(start + a, -d[a]);
                            }
                        }
                        ib.end_row();
                    }
                    if max.is_some() {
                        if let Some((start, d)) = row_derivative {
                            for a in 0..3 {
                                ib.push(start + a, d[a]);
                            }
                        }
                        ib.end_row();
                    }
                }
            }
        }
        ib.finish(inequality_len);

        let bend_len = evaluation.bend.len();
        let mut bb = SparseBuilder::begin(&mut ws.bend);
        for (index, bend) in self.bends.iter().enumerate() {
            let [root, middle, end] = bend.chain;
            let d_upper = world[middle].w_axis.truncate() - world[root].w_axis.truncate();
            let d_lower = world[end].w_axis.truncate() - world[middle].w_axis.truncate();
            let length_upper = d_upper.length().max(1.0e-12);
            let length_lower = d_lower.length().max(1.0e-12);
            let u = d_upper / length_upper;
            let v = d_lower / length_lower;
            let project_u =
                (DMat3::IDENTITY - DMat3::from_cols(u * u.x, u * u.y, u * u.z)) / length_upper;
            let project_v =
                (DMat3::IDENTITY - DMat3::from_cols(v * v.x, v * v.y, v * v.z)) / length_lower;
            let skew_u = skew(u);
            let skew_v = skew(v);
            for &(joint, component, start) in &self.bend_groups[index] {
                let position_block = |target: usize, path: &mut Vec<usize>| {
                    let after = if component == IkComponent::Translation {
                        DMat4::IDENTITY
                    } else {
                        after_of(joint, target, parents, local_m4, path)
                    };
                    position_jac_of(
                        parent_linear[joint],
                        local_r3[joint],
                        local[joint].scale,
                        after,
                        jl[start],
                        component,
                    )
                };
                let j_root = position_block(root, &mut ws.after_path);
                let j_middle = position_block(middle, &mut ws.after_path);
                let j_end = position_block(end, &mut ws.after_path);
                let derivative = -skew_v * (project_u * (j_middle - j_root))
                    + skew_u * (project_v * (j_end - j_middle));
                let d_value = derivative.transpose() * bend.axis;
                for a in 0..3 {
                    bb.push(start + a, -d_value[a]);
                }
            }
            bb.end_row();
        }
        bb.finish(bend_len);

        // Soft limit rows: swing and twist hinges. A limit inside its bounds
        // has zero rows and zero derivatives.
        let soft_len = evaluation.soft.len();
        let mut sb = SparseBuilder::begin(&mut ws.soft);
        for (index, limit) in self.soft.iter().enumerate() {
            let base_row = index * ROWS_PER_SOFT_LIMIT;
            let active = |offset: usize| evaluation.soft[base_row + offset] > 0.0;
            let start = self
                .starts
                .get(&(limit.joint, IkComponent::Rotation))
                .copied();
            let compute = |start: usize| -> (DVec3, DVec3) {
                let change = limit.rest.conjugate() * local_quat[limit.joint];
                let phi = drotation_vector(change);
                let j_phi_t = (left_jacobian_inverse(phi)
                    * DMat3::from_quat(limit.rest).transpose()
                    * jl[start])
                    .transpose();
                let (d_swing, d_twist) = swing_twist_jacobian(phi, limit.axis);
                (j_phi_t * d_swing, j_phi_t * d_twist)
            };
            let rows = match start {
                Some(start)
                    if evaluation.soft[base_row..base_row + ROWS_PER_SOFT_LIMIT]
                        .iter()
                        .any(|&row| row > 0.0) =>
                {
                    let (swing, twist) = compute(start);
                    [
                        if active(0) {
                            swing.to_array()
                        } else {
                            [0.0; 3]
                        },
                        if active(1) {
                            (twist * -1.0).to_array()
                        } else {
                            [0.0; 3]
                        },
                        if active(2) {
                            twist.to_array()
                        } else {
                            [0.0; 3]
                        },
                    ]
                }
                _ => [[0.0; 3]; ROWS_PER_SOFT_LIMIT],
            };
            for row in rows {
                if let Some(start) = start {
                    for a in 0..3 {
                        sb.push(start + a, row[a]);
                    }
                }
                sb.end_row();
            }
        }
        sb.finish(soft_len);
    }

    /// The rows' Jacobians by central differences, for checking the analytic
    /// `columns` against finite differences in tests. Orientation rows use
    /// the raw rotation vector of `world·basis⁻¹` without the uniformity
    /// gate so perturbed samples never fail.
    #[cfg(test)]
    fn numeric_columns(
        &self,
        x: &[f64],
    ) -> (Vec<Vec<f64>>, Vec<Vec<f64>>, Vec<Vec<f64>>, Vec<Vec<f64>>) {
        let raw = |x: &[f64]| -> [Vec<f64>; 4] {
            let local = self.poses(x);
            let world = compose_f64(self.rig, &local).unwrap();
            let mut eq = Vec::new();
            for constraint in &self.equalities {
                match *constraint {
                    ResolvedConstraint::Position { joint, point } => {
                        let d = world[joint].w_axis.truncate() - point.as_dvec3();
                        eq.extend(d.to_array());
                    }
                    ResolvedConstraint::Orientation { joint, basis } => {
                        let change = DMat3::from_mat4(world[joint]) * basis.as_dmat3().inverse();
                        let r = DQuat::from_mat3(&change).normalize();
                        eq.extend(drotation_vector(r).to_array());
                    }
                    ResolvedConstraint::Bone { joint, offset } => {
                        let t = local[joint].translation;
                        eq.extend((0..3).map(|a| t[a] - offset[a]));
                    }
                }
            }
            [
                self.loss(x, &local, &world),
                eq,
                self.inequality_rows(x, &local),
                self.soft_rows(&local),
            ]
        };
        let n = self.variables.len();
        let base = raw(x);
        let mut out: [Vec<Vec<f64>>; 4] =
            std::array::from_fn(|b| vec![vec![0.0; n]; base[b].len()]);
        for index in 0..n {
            let mut plus = x.to_vec();
            plus[index] += FINITE_DIFFERENCE;
            let plus = raw(&plus);
            let mut minus = x.to_vec();
            minus[index] -= FINITE_DIFFERENCE;
            let minus = raw(&minus);
            for b in 0..4 {
                for k in 0..out[b].len() {
                    out[b][k][index] = (plus[b][k] - minus[b][k]) / (2.0 * FINITE_DIFFERENCE);
                }
            }
        }
        let [l, e, i, s] = out;
        (l, e, i, s)
    }
}

fn after_of(
    joint: usize,
    k: usize,
    parents: &[i32],
    local_m4: &[DMat4],
    path: &mut Vec<usize>,
) -> DMat4 {
    path.clear();
    let mut node = k;
    while node != joint {
        path.push(node);
        match usize::try_from(parents[node]) {
            Ok(parent) if parent < node => node = parent,
            _ => break,
        }
    }
    let mut after = DMat4::IDENTITY;
    for &node in path.iter().rev() {
        after *= local_m4[node];
    }
    after
}

fn position_jac_of(
    parent_linear_j: DMat3,
    local_r3_j: DMat3,
    scale_arr: [f64; 3],
    after: DMat4,
    jl: DMat3,
    component: IkComponent,
) -> DMat3 {
    match component {
        IkComponent::Translation => parent_linear_j,
        IkComponent::Scale => {
            let c = after.w_axis.truncate();
            let p = parent_linear_j * local_r3_j;
            DMat3::from_cols(p.x_axis * c.x, p.y_axis * c.y, p.z_axis * c.z)
        }
        IkComponent::Rotation => {
            let c = after.w_axis.truncate();
            let scale = DVec3::from_array(scale_arr);
            let lever = local_r3_j * (scale * c);
            -parent_linear_j * skew(lever) * jl
        }
    }
}

fn linear_jac_of(
    parent_linear_j: DMat3,
    local_r3_j: DMat3,
    scale_arr: [f64; 3],
    after: DMat4,
    jl: DMat3,
    component: IkComponent,
) -> [DMat3; 3] {
    match component {
        IkComponent::Translation => [DMat3::ZERO; 3],
        IkComponent::Scale => {
            let m_after = DMat3::from_mat4(after);
            let p = parent_linear_j * local_r3_j;
            let m = m_after.to_cols_array();
            let make = |pcol: DVec3, a: usize| {
                DMat3::from_cols(pcol * m[a], pcol * m[3 + a], pcol * m[6 + a])
            };
            [make(p.x_axis, 0), make(p.y_axis, 1), make(p.z_axis, 2)]
        }
        IkComponent::Rotation => {
            let m_after = DMat3::from_mat4(after);
            let scale = DVec3::from_array(scale_arr);
            let m = (local_r3_j * DMat3::from_diagonal(scale)) * m_after;
            [
                parent_linear_j * skew(jl.x_axis) * m,
                parent_linear_j * skew(jl.y_axis) * m,
                parent_linear_j * skew(jl.z_axis) * m,
            ]
        }
    }
}

/// Compose local poses into world transforms, failing on a non-finite one.
fn compose(rig: &Rig, local: &[JointPose]) -> Result<Vec<Mat4>, GraphError> {
    let definition = rig.skeleton();
    let mut chain = vec![Mat4::IDENTITY; definition.joints.len()];
    for joint in 0..definition.joints.len() {
        chain[joint] = match usize::try_from(definition.parents[joint]) {
            Ok(parent) if parent < joint => chain[parent] * local[joint].matrix(),
            _ => local[joint].matrix(),
        };
    }
    let world = chain
        .iter()
        .map(|matrix| definition.to_world * *matrix)
        .collect::<Vec<_>>();
    if world.iter().any(|matrix| !matrix.is_finite()) {
        return Err(GraphError::Config(
            "ik_general produced a non-finite joint transform".to_owned(),
        ));
    }
    Ok(world)
}

/// Compose local poses into world transforms in `f64` for the solve's row
/// evaluation: the same composition as [`compose`], at the precision the
/// solve's rows and convergence check need. The authoring side stays `f32`.
fn compose_f64(rig: &Rig, local: &[JointPose]) -> Result<Vec<DMat4>, GraphError> {
    dcompose(
        &rig.skeleton().parents,
        dmat4(rig.skeleton().to_world),
        local,
    )
    .map_err(|()| GraphError::Config("ik_general produced a non-finite joint transform".to_owned()))
}

fn compose_f64_into(
    rig: &Rig,
    local: &[JointPose],
    chain: &mut Vec<DMat4>,
    world: &mut Vec<DMat4>,
) -> Result<(), GraphError> {
    let definition = rig.skeleton();
    let to_world = dmat4(definition.to_world);
    chain.clear();
    chain.resize(local.len(), DMat4::IDENTITY);
    for joint in 0..local.len() {
        let matrix = dpose_matrix(&local[joint]);
        chain[joint] = match usize::try_from(definition.parents[joint]) {
            Ok(parent) if parent < joint => chain[parent] * matrix,
            _ => matrix,
        };
    }
    world.clear();
    world.extend(chain.iter().map(|matrix| to_world * *matrix));
    if world.iter().any(|matrix| !matrix.is_finite()) {
        return Err(GraphError::Config(
            "ik_general produced a non-finite joint transform".to_owned(),
        ));
    }
    Ok(())
}

/// Whether `joint` is `target` or one of its ancestors.
fn affects(rig: &Rig, joint: usize, target: usize) -> bool {
    let mut current = Some(target);
    while let Some(index) = current {
        if index == joint {
            return true;
        }
        current = usize::try_from(rig.skeleton().parents[index]).ok();
    }
    false
}

/// The rotation vector that carries `basis` to the joint's world linear map:
/// what an orientation constraint has left to meet. `None` when the map is
/// not a rotation of the basis — a chain that scales or mirrors cannot carry
/// the constraint at all.
fn orientation_error(world: DMat4, basis: DMat3) -> Option<DVec3> {
    orientation_error_with_inv(world, basis.inverse())
}

fn orientation_error_with_inv(world: DMat4, basis_inv: DMat3) -> Option<DVec3> {
    let change = DMat3::from_mat4(world) * basis_inv;
    let columns = change.to_cols_array();
    if !columns.iter().all(|value| value.is_finite()) || change.determinant() <= 0.0 {
        return None;
    }
    let rotation = DQuat::from_mat3(&change).normalize();
    let got = DMat3::from_quat(rotation).to_cols_array();
    (got.iter()
        .zip(columns)
        .all(|(got, want)| (got - want).abs() <= 1.0e-3))
    .then(|| drotation_vector(rotation))
}

/// How far a world linear map is from the basis an orientation target asks
/// for: the angle of the rotation between them where the chain the joint
/// hangs from carries a rotation, and the length of the nine-entry difference
/// the loss measures there where it does not — a chain that mirrors or scales.
fn orientation_distance(world: DMat4, basis: DMat3) -> f64 {
    match orientation_error(world, basis) {
        Some(change) => change.length(),
        None => {
            let difference = DMat3::from_mat4(world) - basis;
            difference
                .to_cols_array()
                .iter()
                .map(|value| value * value)
                .sum::<f64>()
                .sqrt()
        }
    }
}

/// How far the worst constraint is from being met: the length of its rows,
/// which is the distance the joint it constrains is off by.
fn constraint_error(rows: &[f64]) -> f64 {
    rows.chunks_exact(ROWS_PER_CONSTRAINT)
        .map(|rows| squared_norm(rows).sqrt())
        .fold(0.0_f64, f64::max)
}

/// The dot product of two rows.
fn squared_norm(values: &[f64]) -> f64 {
    values.iter().map(|value| value * value).sum()
}

fn component_name(component: IkComponent) -> &'static str {
    match component {
        IkComponent::Translation => "translation",
        IkComponent::Rotation => "rotation",
        IkComponent::Scale => "scale",
    }
}

fn same_translation(left: [f64; 3], right: [f64; 3]) -> bool {
    let scale = left
        .iter()
        .chain(&right)
        .fold(1.0_f64, |scale, value| scale.max(value.abs()));
    left.iter()
        .zip(right)
        .all(|(left, right)| (left - right).abs() <= 1.0e-6 * scale)
}

/// Whether a solved rotation is the one the animation already has, to within
/// what a contact's tolerance can see.
///
/// A key that is not written leaves the animation at the pose it had, so the
/// threshold here is a distance the solve is allowed to lose. Read in single
/// precision at a millionth it is a few thousandths of a radian, and at the
/// end of a leg that is a foot a millimetre off a mark the solve met to ten
/// microns. In double precision at a hundred-millionth of that it is three
/// ten-millionths of a radian, under a micron at a metre and still far above
/// the noise of the comparison.
fn same_rotation(left: [f64; 4], right: [f64; 4]) -> bool {
    (dquat(left).dot(dquat(right)).abs() - 1.0).abs() <= 1.0e-14
}

/// The merit a global step lowers: the loss, the barrier over every limit, the
/// soft limits at their weights, and the equality constraints as the augmented
/// Lagrangian holds them — the multipliers beside a penalty `rho`. The line
/// search decreases this; the multipliers are updated after the step lands,
/// the method of multipliers MuJoCo's NoSlip primal loop uses, so a contact is
/// pressed home by its multiplier rather than by a penalty climbing to infinity.
fn merit(
    evaluation: &Evaluation,
    mu: f64,
    guide_mu: f64,
    soft_weight: &[f64],
    lambda: &[f64],
    rho: f64,
) -> f64 {
    let loss = 0.5 * squared_norm(&evaluation.loss);
    let barrier = evaluation
        .inequality
        .iter()
        .map(|&row| {
            let slack = -row;
            -mu * slack.max(SLACK).ln() + (mu / SLACK) * (-slack).max(0.0)
        })
        .sum::<f64>();
    let guide = if guide_mu > 0.0 {
        evaluation
            .bend
            .iter()
            .map(|&row| {
                let slack = -row;
                -guide_mu * slack.max(SLACK).ln() + (guide_mu / SLACK) * (-slack).max(0.0)
            })
            .sum::<f64>()
    } else {
        0.0
    };
    let soft = evaluation
        .soft
        .iter()
        .zip(soft_weight)
        .map(|(&row, &weight)| 0.5 * weight * row * row)
        .sum::<f64>();
    let constraints = evaluation
        .equality
        .iter()
        .zip(lambda)
        .map(|(&row, &multiplier)| multiplier * row + 0.5 * rho * row * row)
        .sum::<f64>();
    loss + barrier + guide + soft + constraints
}

/// The Gauss–Newton step with the equality rows held exactly: the minimizer
/// of `½·δᵀ·H·δ + gᵀ·δ` over the directions that keep `J·δ = −c`, in the
/// metric `H` — the null-space projection of the step, by the Schur
/// complement.
///
/// `h_factor` is the Cholesky factor `L` of `H` (`n×n` row-major, lower
/// triangle) and `equality` is `J` (`p×n` row-major). With `W = H⁻¹·Jᵀ` and
/// `S = J·W`, `S·λ = c − J·H⁻¹·g` and `δ = −H⁻¹·g − W·λ`. Rows whose Jacobian
/// is zero are left out of `S`; a `S` that is still rank-deficient is
/// factorized with a small jitter.
fn projected_step<'a>(
    h_factor: &[f64],
    n: usize,
    gradient: &[f64],
    equality: &SparseRows,
    residual: &[f64],
    p: usize,
    ws: &'a mut SchurWorkspace,
) -> Option<(&'a [f64], &'a [f64])> {
    ws.u.clear();
    ws.u.extend_from_slice(gradient);
    if !cholesky_solve_inplace(h_factor, n, &mut ws.u) {
        return None;
    }
    ws.kept.clear();
    ws.kept
        .extend((0..p).filter(|&k| squared_norm(equality.row(k).1) > 1.0e-18));
    ws.lambda.clear();
    ws.lambda.resize(p, 0.0);
    ws.lambda.fill(0.0);
    if ws.kept.is_empty() {
        for value in &mut ws.u {
            *value = -*value;
        }
        return Some((&ws.u, &ws.lambda));
    }
    let q = ws.kept.len();
    // Row `a` of `w` is `H⁻¹` applied to kept row `a` of `J` (one column of
    // `W = H⁻¹·Jᵀ`, stored contiguously).
    ws.w.clear();
    ws.w.resize(q * n, 0.0);
    for (a, &k) in ws.kept.iter().enumerate() {
        let wa = &mut ws.w[a * n..(a + 1) * n];
        let (cols, vals) = equality.row(k);
        for (&c, &v) in cols.iter().zip(vals) {
            wa[c] = v;
        }
        if !cholesky_solve_inplace(h_factor, n, wa) {
            return None;
        }
    }
    ws.s.clear();
    ws.s.resize(q * q, 0.0);
    for (a, &ka) in ws.kept.iter().enumerate() {
        let (cols, vals) = equality.row(ka);
        for b in 0..q {
            ws.s[a * q + b] = dot_sparse(cols, vals, &ws.w[b * n..(b + 1) * n]);
        }
    }
    ws.rhs.clear();
    ws.rhs.resize(q, 0.0);
    for (a, &ka) in ws.kept.iter().enumerate() {
        ws.rhs[a] = residual[ka] - equality.dot(ka, &ws.u);
    }
    let scale = (0..q)
        .map(|a| ws.s[a * q + a].abs())
        .fold(0.0_f64, f64::max)
        .max(1.0);
    let SchurWorkspace {
        w, s, rhs, trial, ..
    } = ws;
    trial.clear();
    trial.resize(q * q, 0.0);
    let mut factored = false;
    for attempt in 0..10 {
        trial.copy_from_slice(s);
        if attempt > 0 {
            let eps = scale * 10.0_f64.powi(-11 + attempt as i32);
            for a in 0..q {
                trial[a * q + a] += eps;
            }
        }
        if cholesky_inplace(trial, q) {
            factored = true;
            break;
        }
    }
    if !factored || !cholesky_solve_inplace(trial, q, rhs) {
        return None;
    }
    for (a, &k) in ws.kept.iter().enumerate() {
        ws.lambda[k] = rhs[a];
    }
    for value in &mut ws.u {
        *value = -*value;
    }
    for a in 0..ws.kept.len() {
        let coef = rhs[a];
        let wa = &w[a * n..(a + 1) * n];
        for i in 0..n {
            ws.u[i] -= wa[i] * coef;
        }
    }
    Some((&ws.u, &ws.lambda))
}

/// Cholesky factorization of a symmetric positive-definite row-major
/// `n×n` matrix: the lower triangle `L` with `L·Lᵀ = A`, factorized in place
/// over the lower triangle. MuJoCo's Newton solver factorizes its SPD Hessian
/// this way: an SPD system needs no pivoting, which is what keeps the
/// factorization stable on an ill-conditioned system.
/// In-place lower-triangle Cholesky: `l` starts as the row-major `A` and its
/// lower triangle ends as `L`. `false` when a pivot is non-positive or not
/// finite.
fn cholesky_inplace(l: &mut [f64], n: usize) -> bool {
    for i in 0..n {
        for j in 0..=i {
            let sum = l[i * n + j]
                - l[i * n..i * n + j]
                    .iter()
                    .zip(&l[j * n..j * n + j])
                    .map(|(a, b)| a * b)
                    .sum::<f64>();
            if i == j {
                if sum <= 0.0 || !sum.is_finite() {
                    return false;
                }
                l[i * n + j] = sum.sqrt();
            } else {
                l[i * n + j] = sum / l[j * n + j];
            }
        }
    }
    true
}

/// Solve `L·Lᵀ·x = b` by forward then back substitution in place (`x` holds
/// `b` on entry and `x` on return), given the row-major lower-triangular
/// factor `L`. Both passes read contiguous rows of `L`.
fn cholesky_solve_inplace(l: &[f64], n: usize, x: &mut [f64]) -> bool {
    if l.len() != n * n || x.len() != n {
        return false;
    }
    for i in 0..n {
        let sum = x[i]
            - l[i * n..i * n + i]
                .iter()
                .zip(&x[..i])
                .map(|(a, b)| a * b)
                .sum::<f64>();
        let diag = l[i * n + i];
        if diag == 0.0 {
            return false;
        }
        x[i] = sum / diag;
    }
    for k in (0..n).rev() {
        let diag = l[k * n + k];
        if diag == 0.0 {
            return false;
        }
        let xk = x[k] / diag;
        x[k] = xk;
        for (i, &lik) in l[k * n..k * n + k].iter().enumerate() {
            x[i] -= lik * xk;
        }
    }
    true
}

impl Node for IkGeneral {
    fn kind(&self) -> &'static str {
        "ik_general"
    }

    fn apply(&self, input: Input<'_>) -> Result<Output, GraphError> {
        let joint_count = input.rig.skeleton().joints.len();
        let out_of_range = self
            .parameters
            .iter()
            .flat_map(|parameter| parameter.chain.iter().copied())
            .chain(self.targets.iter().map(|target| match target {
                IkTarget::Position { joint, .. } | IkTarget::Orientation { joint, .. } => *joint,
            }))
            .chain(self.constraints.iter().map(|constraint| match constraint {
                IkConstraint::Position { joint, .. }
                | IkConstraint::Orientation { joint, .. }
                | IkConstraint::Bone { joint, .. } => *joint,
            }))
            .chain(self.limits.iter().map(|limit| match limit {
                IkLimit::Axes { joint, .. } | IkLimit::SwingTwist { joint, .. } => *joint,
            }))
            .chain(self.bend_guides.iter().flat_map(|guide| guide.chain))
            .any(|joint| joint >= joint_count);
        if out_of_range {
            return Err(GraphError::UnknownJoint("#out of range".to_owned()));
        }
        self.validate(input.rig)?;
        let mut output = Output::default();
        if input.times.is_empty() {
            return Ok(output);
        }
        let references = self.reference_bases(&input);
        let bones = self.bones(input.rig);
        // The variables the solve of the time before this one ended with: its
        // delta from that time's base, applied to this time's base as the
        // start so a clip is solved as the motion it is and not as a row of
        // unrelated problems, without carrying the previous pose over this
        // time's motion.
        let mut warm: Option<Vec<f64>> = None;
        let timing = std::env::var("IK_TIMING").is_ok();
        let apply_start = std::time::Instant::now();
        let mut solve_time = std::time::Duration::ZERO;
        let mut solve_count = 0usize;
        for &time in input.times {
            let placed = input.animation.pose(input.rig, time);
            // The pose the solve works on: the animation as it is, with the
            // limb's own bones where a layer before placed them. Only its
            // local poses are read; the targets and constraints are resolved
            // from `placed`.
            let mut base = placed.clone();
            for &joint in &bones {
                base.local[joint].translation =
                    input.unplaced.local(input.rig, joint, time).translation;
            }
            let targets = self.resolve_targets(&input, &placed, time, &references)?;
            let equalities = self.resolve_constraints(&input, &placed, time, &references)?;
            let mut bend_poles = Vec::with_capacity(self.bend_guides.len());
            for guide in &self.bend_guides {
                let direction = match &guide.pole {
                    Pole::Direction(direction) => direction.as_dvec3().normalize_or_zero(),
                    Pole::Toward(anchor) => {
                        let point = anchor.resolve(&input, &placed, time)?;
                        let root = placed.world[guide.chain[0]].w_axis.truncate();
                        (point - root).as_dvec3().normalize_or_zero()
                    }
                };
                bend_poles.push(direction);
            }
            // A bone a layer before placed goes back to the offset the
            // animation gives it, whether or not there is anything to solve at
            // this time: the limb keeps its length either way, and a placement
            // a layer before made says where the limb is to reach, not how
            // long its bones are.
            for &joint in &bones {
                let optimized = self.parameters.iter().any(|parameter| {
                    parameter.root() == joint
                        && parameter.components.contains(&IkComponent::Translation)
                });
                let bone = base.local[joint].translation;
                if !optimized && !same_translation(placed.local[joint].translation, bone) {
                    output.delta.key_translation(joint, time, bone);
                }
            }
            if targets.is_empty() && equalities.is_empty() {
                continue;
            }
            // The warm start is a shortcut, not a requirement: a solve that
            // starts from the time before and cannot meet its constraints is
            // tried again from the animation's own pose.
            let solve_start = std::time::Instant::now();
            let answer = match self.solve_at(
                input.rig,
                &base,
                targets.clone(),
                equalities.clone(),
                time,
                warm.as_deref(),
                &bend_poles,
            ) {
                Ok(answer) => answer,
                Err(_) if warm.is_some() => self.solve_at(
                    input.rig,
                    &base,
                    targets,
                    equalities,
                    time,
                    None,
                    &bend_poles,
                )?,
                Err(error) => return Err(error),
            };
            solve_time += solve_start.elapsed();
            solve_count += 1;
            let SolveAnswer {
                local,
                delta,
                residuals,
            } = answer;
            if self.warm_start {
                warm = Some(delta);
            }
            output.residuals.extend(residuals);
            let world = compose(input.rig, &local)?;
            for parameter in &self.parameters {
                let joint = parameter.root();
                for component in &parameter.components {
                    let before = base.local[joint];
                    let after = local[joint];
                    match component {
                        IkComponent::Translation
                            if !same_translation(before.translation, after.translation) =>
                        {
                            output.delta.key_translation(joint, time, after.translation);
                        }
                        IkComponent::Translation
                            if !same_translation(
                                placed.local[joint].translation,
                                before.translation,
                            ) =>
                        {
                            output
                                .delta
                                .key_translation(joint, time, before.translation);
                        }
                        IkComponent::Rotation
                            if !same_rotation(before.rotation, after.rotation) =>
                        {
                            output.delta.key_rotation(joint, time, after.rotation);
                        }
                        IkComponent::Scale if !same_translation(before.scale, after.scale) => {
                            output.delta.key_scale(joint, time, after.scale);
                        }
                        _ => {}
                    }
                }
            }
            if self.emit.is_some() {
                let joint = self.parameters[0].root();
                let parent = match usize::try_from(input.rig.skeleton().parents[joint]) {
                    Ok(parent) if parent < joint => world[parent],
                    _ => input.rig.skeleton().to_world,
                };
                emit(
                    &mut output,
                    &self.emit,
                    input.rig,
                    joint,
                    time,
                    local[joint],
                    parent,
                );
            }
        }
        if timing {
            eprintln!(
                "ik_general timing: solve_at {solve_time:?} across {solve_count} solves, apply total {:?}",
                apply_start.elapsed()
            );
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::Animation;
    use crate::config::{GraphConfig, IkComponentConfig};
    use crate::controllers::Controllers;
    use crate::delta::Delta;
    use crate::nodes::Orientation;
    use crate::rig::Rig;
    use crate::solve::{quat, rotation_vector};
    use crate::track::Track;
    use agent_animation::MainAxes;
    use agent_usd::{CharacterScene, SkeletonDef};

    fn fixture(rest: &[[f64; 3]]) -> (Rig, Animation) {
        let scene = scene(rest, false);
        let rig = Rig::new(scene.skeletons[0].clone(), MainAxes::default());
        let animation = Animation::of(&scene, 0);
        (rig, animation)
    }

    /// The same rig, with a clip that keys every joint's rest pose at 0. The
    /// animation the nodes read then has keys for every joint, as a real
    /// clip's has, so a key a test writes into it is read back.
    fn clipped(rest: &[[f64; 3]]) -> (Rig, Animation) {
        let scene = scene(rest, true);
        let rig = Rig::new(scene.skeletons[0].clone(), MainAxes::default());
        let animation = Animation::of(&scene, 0);
        assert!(
            animation
                .tracks()
                .iter()
                .all(|track| track.rotations.times == [0.0])
        );
        (rig, animation)
    }

    fn scene(rest: &[[f64; 3]], with_clip: bool) -> CharacterScene {
        let count = rest.len();
        let parents = (0..count)
            .map(|joint| if joint == 0 { -1 } else { joint as i32 - 1 })
            .collect();
        let rest_local = rest
            .iter()
            .map(|translation| {
                JointPose {
                    translation: *translation,
                    ..JointPose::IDENTITY
                }
                .matrix()
            })
            .collect();
        let skeleton = SkeletonDef {
            path: "/Rig".to_owned(),
            joints: (0..count).map(|joint| format!("J{joint}")).collect(),
            parents,
            bind: vec![Mat4::IDENTITY; count],
            rest_local,
            to_world: Mat4::IDENTITY,
            clip: with_clip.then(|| "/Rig/Anim".to_owned()),
        };
        let rest_pose = rest
            .iter()
            .map(|translation| JointPose {
                translation: *translation,
                ..JointPose::IDENTITY
            })
            .collect::<Vec<_>>();
        let clips = with_clip
            .then(|| {
                vec![agent_usd::ClipDef {
                    path: "/Rig/Anim".to_owned(),
                    joints: skeleton.joints.clone(),
                    tracks: rest_pose
                        .iter()
                        .map(|pose| agent_usd::JointTrack {
                            translations: agent_usd::Keys {
                                times: vec![0.0],
                                values: vec![pose.translation],
                            },
                            rotations: agent_usd::Keys {
                                times: vec![0.0],
                                values: vec![pose.rotation],
                            },
                            scales: agent_usd::Keys::constant(pose.scale),
                        })
                        .collect(),
                    channels: Vec::new(),
                    channel_weights: Vec::new(),
                    stage_range: None,
                }]
            })
            .unwrap_or_default();
        let clip_maps = match clips.is_empty() {
            true => vec![None],
            false => vec![Some(agent_usd::ClipJointMap {
                clip: 0,
                joints: (0..count).map(Some).collect(),
            })],
        };
        let scene = CharacterScene {
            skeletons: vec![skeleton],
            clips,
            meshes: Vec::new(),
            diagnostics: Vec::new(),
            clip_maps,
            authored_layers: Default::default(),
        };
        scene
    }

    fn apply(rig: &Rig, animation: &Animation, node: &IkGeneral, times: &[f64]) -> Output {
        node.apply(Input {
            rig,
            animation,
            unplaced: animation,
            controllers: &Controllers::new(),
            times,
            first: times.first().copied().unwrap_or(0.0),
        })
        .unwrap()
    }

    fn solved_local(
        rig: &Rig,
        animation: &Animation,
        output: &Output,
        time: f64,
    ) -> Vec<JointPose> {
        let mut local = animation.pose(rig, time).local;
        for (joint, keys) in output.delta.joints() {
            if let Some(index) = keys
                .translation()
                .times
                .iter()
                .position(|key| (*key - time).abs() < 1.0e-9)
            {
                local[joint].translation = keys.translation().values[index];
            }
            if let Some(index) = keys
                .rotation()
                .times
                .iter()
                .position(|key| (*key - time).abs() < 1.0e-9)
            {
                local[joint].rotation = keys.rotation().values[index];
            }
            if let Some(index) = keys
                .scale()
                .times
                .iter()
                .position(|key| (*key - time).abs() < 1.0e-9)
            {
                local[joint].scale = keys.scale().values[index];
            }
        }
        local
    }

    fn position_target(joint: usize, point: Vec3, weight: f32) -> IkTarget {
        IkTarget::Position {
            joint,
            anchor: Anchor::Point(point),
            weight: Track::held(weight),
            priority: 0,
        }
    }

    /// A position target at a priority level of its own.
    fn priority_target(joint: usize, point: Vec3, weight: f32, priority: u32) -> IkTarget {
        IkTarget::Position {
            joint,
            anchor: Anchor::Point(point),
            weight: Track::held(weight),
            priority,
        }
    }

    fn rotation_parameter(joint: usize) -> IkParameter {
        IkParameter {
            chain: vec![joint],
            components: vec![IkComponent::Rotation],
        }
    }

    #[test]
    fn solves_a_translation_parameter_exactly() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0]]);
        let target = Vec3::new(1.0, 2.0, 3.0);
        let node = IkGeneral {
            parameters: vec![IkParameter {
                chain: vec![0],
                components: vec![IkComponent::Translation],
            }],
            targets: vec![position_target(0, target, 1.0)],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[4.0]);
        let local = solved_local(&rig, &animation, &output, 4.0);
        let world = compose(&rig, &local).unwrap();
        assert!((world[0].w_axis.truncate() - target).length() < 1.0e-4);
        assert_eq!(output.delta.joints().count(), 1);
        assert_eq!(
            output
                .delta
                .joints()
                .next()
                .unwrap()
                .1
                .translation()
                .times
                .len(),
            1
        );
        assert!(
            output
                .delta
                .joints()
                .next()
                .unwrap()
                .1
                .rotation()
                .times
                .is_empty()
        );
    }

    #[test]
    fn solves_a_rotation_parameter() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0]]);
        let basis = Mat3::from_quat(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![IkTarget::Orientation {
                joint: 0,
                orientation: Orientation::World(basis),
                weight: Track::held(1.0),
                priority: 0,
            }],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        let local = solved_local(&rig, &animation, &output, 0.0);
        let world = compose(&rig, &local).unwrap()[0];
        assert!(
            (Mat3::from_mat4(world) - basis)
                .to_cols_array()
                .iter()
                .fold(0.0_f32, |sum, value| sum + value * value)
                .sqrt()
                < 1.0e-3
        );
        assert!(
            output
                .delta
                .joints()
                .next()
                .unwrap()
                .1
                .translation()
                .times
                .is_empty()
        );
    }

    #[test]
    fn solves_scale_without_changing_bone_translation() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 1.0]]);
        let basis = Mat3::from_diagonal(Vec3::new(2.0, 3.0, 4.0));
        let node = IkGeneral {
            parameters: vec![IkParameter {
                chain: vec![0],
                components: vec![IkComponent::Scale],
            }],
            targets: vec![IkTarget::Orientation {
                joint: 0,
                orientation: Orientation::World(basis),
                weight: Track::held(1.0),
                priority: 0,
            }],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        let local = solved_local(&rig, &animation, &output, 0.0);
        let world = compose(&rig, &local).unwrap();
        let pose = crate::animation::Pose { local, world };
        assert!(
            (Mat3::from_mat4(pose.world[0]) - basis)
                .to_cols_array()
                .iter()
                .fold(0.0_f32, |sum, value| sum + value * value)
                .sqrt()
                < 1.0e-3
        );
        assert_eq!(pose.local[0].translation, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn solves_multiple_joints_and_targets_without_stretching_bones() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]]);
        let end_target = Vec3::new(1.0, 0.0, 1.0);
        let height = std::f32::consts::FRAC_1_SQRT_2;
        let middle_target = Vec3::new(height * 0.5, height, height * 0.5);
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0), rotation_parameter(1)],
            targets: vec![
                position_target(2, end_target, 1.0),
                position_target(1, middle_target, 0.5),
            ],
            iterations: 512,
            tolerance: 1.0e-5,
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        let local = solved_local(&rig, &animation, &output, 0.0);
        let world = compose(&rig, &local).unwrap();
        let pose = crate::animation::Pose { local, world };
        let initial_end = Vec3::new(0.0, 0.0, 2.0);
        let initial_middle = Vec3::new(0.0, 0.0, 1.0);
        assert!(
            (pose.world[2].w_axis.truncate() - end_target).length()
                < (initial_end - end_target).length() * 0.1
        );
        assert!(
            (pose.world[1].w_axis.truncate() - middle_target).length()
                < (initial_middle - middle_target).length() * 0.2
        );
        for joint in 0..3 {
            assert!(
                output.delta.joints().all(|(index, _)| index != joint)
                    || output
                        .delta
                        .joints()
                        .find(|(index, _)| *index == joint)
                        .unwrap()
                        .1
                        .translation()
                        .times
                        .is_empty()
            );
        }
        assert_eq!(pose.local[1].translation, [0.0, 0.0, 1.0]);
        assert_eq!(pose.local[2].translation, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn solves_a_chain_end_target() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]]);
        let target = Vec3::new(1.0, 0.0, 1.0);
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0), rotation_parameter(1)],
            targets: vec![position_target(2, target, 1.0)],
            iterations: 128,
            tolerance: 1.0e-5,
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        let local = solved_local(&rig, &animation, &output, 0.0);
        let world = compose(&rig, &local).unwrap();
        assert!((world[2].w_axis.truncate() - target).length() < 2.0e-3);
    }

    #[test]
    fn a_descendant_parameter_cannot_soften_an_ancestor_target() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let node = IkGeneral {
            parameters: vec![rotation_parameter(1)],
            targets: vec![position_target(0, Vec3::X, 1.0)],
            ..IkGeneral::default()
        };
        assert!(apply(&rig, &animation, &node, &[0.0]).delta.is_empty());
    }

    #[test]
    fn zero_weight_writes_nothing_and_targets_are_time_independent() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0]]);
        let node = IkGeneral {
            parameters: vec![IkParameter {
                chain: vec![0],
                components: vec![IkComponent::Translation],
            }],
            targets: vec![position_target(0, Vec3::Y, 0.0)],
            ..IkGeneral::default()
        };
        assert!(apply(&rig, &animation, &node, &[0.0]).delta.is_empty());

        let mut fading = node.clone();
        fading.targets = vec![IkTarget::Position {
            joint: 0,
            anchor: Anchor::Point(Vec3::Y),
            weight: Track::through(vec![(1.0, 0.0), (3.0, 1.0)]),
            priority: 0,
        }];
        assert!(apply(&rig, &animation, &fading, &[1.0]).delta.is_empty());
        assert!(!apply(&rig, &animation, &fading, &[3.0]).delta.is_empty());
    }

    #[test]
    fn rejects_bad_parameter_sets_and_weights() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0]]);
        let mut node = IkGeneral {
            parameters: vec![rotation_parameter(0), rotation_parameter(0)],
            targets: vec![position_target(0, Vec3::X, 1.0)],
            ..IkGeneral::default()
        };
        assert!(
            node.apply(Input {
                rig: &rig,
                animation: &animation,
                unplaced: &animation,
                controllers: &Controllers::new(),
                times: &[0.0],
                first: 0.0,
            })
            .is_err()
        );

        node.parameters = vec![rotation_parameter(0)];
        node.targets = vec![position_target(0, Vec3::X, -1.0)];
        assert!(
            node.apply(Input {
                rig: &rig,
                animation: &animation,
                unplaced: &animation,
                controllers: &Controllers::new(),
                times: &[0.0],
                first: 0.0,
            })
            .is_err()
        );
    }

    /// A layer before placed the end of a limb where it is to reach. The
    /// solve takes the limb's bone from the animation — a unit up — not from
    /// the placement, reaches the target with the bone it has, and leaves the
    /// offset it solved with: the ankle is not left hanging off the shin's
    /// axis to make up the distance.
    #[test]
    fn a_placed_end_says_where_the_limb_reaches_not_how_long_its_bones_are() {
        let (rig, unplaced) = clipped(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        // J1 placed a unit along +X as well as a unit up: its offset from J0
        // is now the diagonal, √2 long.
        let mut placed = unplaced.clone();
        let mut delta = Delta::new();
        delta.place(1, 0.0, [1.0, 0.0, 1.0]);
        placed.apply(&delta);
        assert_eq!(placed.local(&rig, 1, 0.0).translation, [1.0, 0.0, 1.0]);

        let target = Vec3::new(0.0, 1.0, 0.0);
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![position_target(1, target, 1.0)],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = node
            .apply(Input {
                rig: &rig,
                animation: &placed,
                unplaced: &unplaced,
                controllers: &Controllers::new(),
                times: &[0.0],
                first: 0.0,
            })
            .expect("the solve");
        let keys: BTreeMap<_, _> = output.delta.joints().collect();
        assert_eq!(keys.len(), 2, "the rotation and the bone are both keyed");
        let bone = keys[&1];
        assert_eq!(bone.translation().times, vec![0.0]);
        assert_eq!(bone.translation().values, vec![[0.0, 0.0, 1.0]]);
        assert!(bone.rotation().times.is_empty());
        assert!(keys[&0].translation().times.is_empty());

        let local = solved_local(&rig, &placed, &output, 0.0);
        let world = compose(&rig, &local).unwrap();
        assert!((world[1].w_axis.truncate() - target).length() < 1.0e-4);
    }

    /// The joint the solve starts from keeps where a layer before placed it:
    /// a body moved by `move` is where it is, and the limb below it reaches
    /// from there.
    #[test]
    fn the_topmost_configured_joint_keeps_its_placement() {
        let (rig, unplaced) = clipped(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]]);
        let mut placed = unplaced.clone();
        let mut delta = Delta::new();
        // J0 moved a unit along +X, J2 placed at J1 plus a unit along +X.
        delta.place(0, 0.0, [1.0, 0.0, 0.0]);
        delta.place(2, 0.0, [1.0, 0.0, 1.0]);
        placed.apply(&delta);

        let node = IkGeneral {
            parameters: vec![rotation_parameter(0), rotation_parameter(1)],
            targets: vec![position_target(2, Vec3::new(2.0, 1.0, 0.0), 1.0)],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = node
            .apply(Input {
                rig: &rig,
                animation: &placed,
                unplaced: &unplaced,
                controllers: &Controllers::new(),
                times: &[0.0],
                first: 0.0,
            })
            .expect("the solve");
        let keys: BTreeMap<_, _> = output.delta.joints().collect();
        assert!(
            keys[&0].translation().times.is_empty(),
            "where J0 was placed is where it is"
        );
        assert_eq!(keys[&2].translation().values, vec![[0.0, 0.0, 1.0]]);
        assert!(
            keys.get(&1)
                .map_or(true, |keys| keys.translation().times.is_empty()),
            "J1's offset is the animation's already"
        );
        let local = solved_local(&rig, &placed, &output, 0.0);
        assert_eq!(local[0].translation, [1.0, 0.0, 0.0]);
        let world = compose(&rig, &local).unwrap();
        assert!((world[2].w_axis.truncate() - Vec3::new(2.0, 1.0, 0.0)).length() < 1.0e-4);
    }

    /// A `path` anchor is where it says at each time: the same solve reaches
    /// a different point at every sampled time.
    #[test]
    fn a_path_anchor_moves_with_time() {
        let (rig, animation) = clipped(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let config = GraphConfig::from_json(
            r#"{
              "times": { "start": 0, "end": 2, "step": 2 },
              "nodes": [
              { "id": "src", "type": "import", "asset": "unused.usda" },
              {
                "id": "solve",
                "input": "src",
                "type": "ik_general",
                "parameters": [{ "joint": "J0", "components": ["rotation"] }],
                "targets": [{
                  "joint": "J1",
                  "position": { "path": [[0, [0, 1, 0]], [2, [1, 0, 0]]] },
                  "weight": 1
                }],
                "regularization": 0
              }]
            }"#,
        )
        .unwrap();
        let node = config.nodes[1].build(&rig).unwrap();
        for (time, point) in [(0.0, Vec3::Y), (2.0, Vec3::X)] {
            let output = node
                .apply(Input {
                    rig: &rig,
                    animation: &animation,
                    unplaced: &animation,
                    controllers: &Controllers::new(),
                    times: &[time],
                    first: time,
                })
                .expect("the solve");
            let local = solved_local(&rig, &animation, &output, time);
            let world = compose(&rig, &local).unwrap();
            assert!(
                (world[1].w_axis.truncate() - point).length() < 1.0e-4,
                "at {time}"
            );
        }
    }

    fn position_constraint(joint: usize, point: Vec3) -> IkConstraint {
        IkConstraint::Position {
            joint,
            anchor: Anchor::Point(point),
        }
    }

    fn rotation_limit(joint: usize, min: [Option<f64>; 3], max: [Option<f64>; 3]) -> IkLimit {
        IkLimit::Axes {
            joint,
            component: IkComponent::Rotation,
            bounds: IkLimits { min, max },
        }
    }

    fn soft_swing_limit(joint: usize, swing: f64) -> IkLimit {
        IkLimit::SwingTwist {
            joint,
            axis: None,
            swing: Some(swing),
            twist: None,
            weight: DEFAULT_SOFT_LIMIT_WEIGHT,
            priority: 0,
        }
    }

    /// A soft swing-twist bound at a priority level of its own.
    fn priority_swing_limit(joint: usize, swing: f64, weight: f64, priority: u32) -> IkLimit {
        IkLimit::SwingTwist {
            joint,
            axis: None,
            swing: Some(swing),
            twist: None,
            weight,
            priority,
        }
    }

    fn change_from_rest(rig: &Rig, local: &[JointPose], joint: usize) -> Vec3 {
        rotation_vector(quat(local[joint].rotation) * quat(rig.rest(joint).rotation).conjugate())
    }

    /// A constraint is met exactly, whatever a target says: the target is the
    /// loss the solve minimizes inside the constraint, never a compromise
    /// with it.
    #[test]
    fn a_constraint_is_met_exactly_however_a_target_pulls() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![position_target(1, Vec3::X, 1.0)],
            constraints: vec![position_constraint(1, Vec3::Y)],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        let local = solved_local(&rig, &animation, &output, 0.0);
        let world = compose(&rig, &local).unwrap();
        assert!(
            (world[1].w_axis.truncate() - Vec3::Y).length() < 1.0e-4,
            "{local:?}"
        );
    }

    /// An orientation constraint is met too, and is the rotation that carries
    /// the joint's basis to the one wanted.
    #[test]
    fn an_orientation_constraint_is_met() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let basis = Mat3::from_quat(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: Vec::new(),
            constraints: vec![IkConstraint::Orientation {
                joint: 0,
                orientation: Orientation::World(basis),
            }],
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        let local = solved_local(&rig, &animation, &output, 0.0);
        let world = compose(&rig, &local).unwrap();
        assert!(
            (Mat3::from_mat4(world[0]) - basis)
                .to_cols_array()
                .iter()
                .fold(0.0_f32, |sum, value| sum + value * value)
                .sqrt()
                < 1.0e-4
        );
    }

    /// A limit the target would cross stops the joint at the bound: the
    /// multiplier of the bound is what balances the target's pull there.
    #[test]
    fn a_limit_stops_the_joint_at_its_bound() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let bound = 30f64.to_radians();
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![position_target(1, -Vec3::Y, 1.0)],
            limits: vec![rotation_limit(
                0,
                [Some(-bound), None, None],
                [Some(bound), None, None],
            )],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        let local = solved_local(&rig, &animation, &output, 0.0);
        let change = change_from_rest(&rig, &local, 0);
        assert!((change.x as f64 - bound).abs() < 1.0e-3, "{change:?}");
        assert!(
            change.y.abs() < 1.0e-3 && change.z.abs() < 1.0e-3,
            "{change:?}"
        );
        // The target needed a quarter turn; the bone stopped short of it.
        let world = compose(&rig, &local).unwrap();
        assert!((world[1].w_axis.truncate() + Vec3::Y).length() > 0.9);
    }

    /// A limit that leaves a target reachable is not felt: its multiplier
    /// goes to nothing and the target is met as if it were free.
    #[test]
    fn a_limit_far_from_the_solution_is_not_felt() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![position_target(1, -Vec3::Y, 1.0)],
            limits: vec![rotation_limit(
                0,
                [None, None, None],
                [None, Some(0.2), None],
            )],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        let local = solved_local(&rig, &animation, &output, 0.0);
        let world = compose(&rig, &local).unwrap();
        assert!((world[1].w_axis.truncate() + Vec3::Y).length() < 1.0e-4);
    }

    #[test]
    fn a_constraint_that_cannot_be_met_is_an_error() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: Vec::new(),
            constraints: vec![position_constraint(1, 2.0 * Vec3::Y)],
            ..IkGeneral::default()
        };
        let error = node
            .apply(Input {
                rig: &rig,
                animation: &animation,
                unplaced: &animation,
                controllers: &Controllers::new(),
                times: &[3.0],
                first: 3.0,
            })
            .unwrap_err();
        let message = error.to_string();
        assert!(
            message.contains("cannot meet its constraints at time 3"),
            "{message}"
        );
        assert!(
            message.contains("J1 is") && message.contains("from where it is constrained to be"),
            "{message}"
        );
    }

    #[test]
    fn a_limit_that_blocks_a_constraint_is_an_error_naming_both() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: Vec::new(),
            constraints: vec![position_constraint(1, -Vec3::Y)],
            limits: vec![rotation_limit(
                0,
                [None, None, None],
                [Some(0.5), None, None],
            )],
            ..IkGeneral::default()
        };
        let error = node
            .apply(Input {
                rig: &rig,
                animation: &animation,
                unplaced: &animation,
                controllers: &Controllers::new(),
                times: &[0.0],
                first: 0.0,
            })
            .unwrap_err();
        let message = error.to_string();
        assert!(message.contains("J1 is"), "{message}");
        assert!(
            message.contains("J0's rotation about local X") && message.contains("its limit"),
            "{message}"
        );
    }

    #[test]
    fn rejects_a_limit_on_an_unconfigured_component() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![position_target(1, -Vec3::Y, 1.0)],
            limits: vec![IkLimit::Axes {
                joint: 1,
                component: IkComponent::Translation,
                bounds: IkLimits::default(),
            }],
            ..IkGeneral::default()
        };
        assert!(
            node.apply(Input {
                rig: &rig,
                animation: &animation,
                unplaced: &animation,
                controllers: &Controllers::new(),
                times: &[0.0],
                first: 0.0,
            })
            .is_err()
        );
    }

    /// Constraints, limits and the barrier parameter are read from JSON like
    /// the rest of a node.
    #[test]
    fn json_config_builds_constraints_and_limits() {
        let (rig, animation) = clipped(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let config = GraphConfig::from_json(
            r#"{
              "times": { "start": 0, "end": 0, "step": 1 },
              "nodes": [
              { "id": "src", "type": "import", "asset": "unused.usda" },
              {
                "id": "solve",
                "input": "src",
                "type": "ik_general",
                "parameters": [{ "joint": "J0", "components": ["rotation"] }],
                "targets": [],
                "constraints": [{ "joint": "J1", "position": { "point": [0, 1, 0] } }],
                "limits": [{ "joint": "J0", "component": "rotation", "min": [null, -0.1, -0.1], "max": [null, 0.1, 0.1] }],
                "barrier": 0.2,
                "regularization": 0
              }]
            }"#,
        )
        .unwrap();
        let node = config.nodes[1].build(&rig).unwrap();
        let output = node
            .apply(Input {
                rig: &rig,
                animation: &animation,
                unplaced: &animation,
                controllers: &Controllers::new(),
                times: &[0.0],
                first: 0.0,
            })
            .expect("the solve");
        let mut local = animation.pose(&rig, 0.0).local;
        for (joint, keys) in output.delta.joints() {
            if let Some(index) = keys
                .rotation()
                .times
                .iter()
                .position(|key| (*key - 0.0).abs() < 1.0e-9)
            {
                local[joint].rotation = keys.rotation().values[index];
            }
        }
        let world = compose(&rig, &local).unwrap();
        assert!((world[1].w_axis.truncate() - Vec3::Y).length() < 1.0e-4);
        let change = change_from_rest(&rig, &local, 0);
        assert!(change.y.abs() <= 0.1 && change.z.abs() <= 0.1, "{change:?}");
    }

    #[test]
    fn json_config_builds_the_general_node() {
        let (_rig, _) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let config = GraphConfig::from_json(
            r#"{
              "times": {"start": 0, "end": 2, "step": 1},
              "nodes": [
              { "id": "src", "type": "import", "asset": "unused.usda" },
              {
                "id": "solve",
                "input": "src",
                "type": "ik_general",
                "parameters": [
                  "J0",
                  {"joint": "J1", "components": ["rotation"]}
                ],
                "targets": [
                  {"joint": "J1", "position": {"point": [1, 0, 1]}, "weight": 1, "priority": 2},
                  {"joint": "J0", "orientation": "reference", "weight": 0.1}
                ],
                "limits": [
                  {"joint": "J0", "swing": 0.5, "priority": 1}
                ]
              }]
            }"#,
        )
        .unwrap();
        let graph = config.build().unwrap();
        assert_eq!(config.nodes[1].kind(), "ik_general");
        assert_eq!(
            graph.times(&Animation::default()).unwrap(),
            vec![0.0, 1.0, 2.0]
        );
        // A priority the configuration sets is kept and read back; one it does
        // not set is the lowest level there is.
        let text = config.to_json().unwrap().replace(' ', "");
        assert!(text.contains("\"priority\":2"), "{text}");
        assert!(text.contains("\"priority\":1"), "{text}");
        assert!(text.contains("\"priority\":0"), "{text}");

        assert_eq!(IkComponentConfig::Scale, IkComponentConfig::Scale);
    }

    #[test]
    fn a_target_the_layer_reaches_is_a_residual_of_nothing() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        // On the unit sphere joint 0 swings joint 1 on, so the layer can reach
        // it: the residual is the tolerance the solve stopped at.
        let target = Vec3::new(1.0, 0.0, 0.0);
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![position_target(1, target, 1.0)],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        assert_eq!(output.residuals.len(), 1);
        let residual = &output.residuals[0];
        assert_eq!(residual.time, 0.0);
        assert_eq!(residual.joint, 1);
        assert_eq!(residual.kind, ResidualKind::PositionTarget);
        assert!(
            residual.error < 1.0e-3,
            "the target is met to {}",
            residual.error
        );
    }

    #[test]
    fn a_target_past_the_reach_of_the_layer_is_a_residual() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        // Joint 1 swings on a unit sphere about joint 0, and joint 0 may only
        // turn. A target five units out is the length of the sphere short, and
        // the residual is what the layer could not pay for.
        let target = Vec3::new(5.0, 0.0, 1.0);
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![position_target(1, target, 1.0)],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        assert_eq!(output.residuals.len(), 1);
        let residual = &output.residuals[0];
        assert_eq!(residual.kind, ResidualKind::PositionTarget);
        let shortfall = target.length() - 1.0;
        assert!(
            (residual.error - shortfall as f64).abs() < 0.05,
            "the layer ends {} from a target it is {shortfall} short of",
            residual.error
        );
        assert_eq!(residual.weight, Some(1.0));
    }

    /// A soft bound the answer leans on is a residual of its own, and the
    /// weight it carries is what says so: the bound holds the target back by
    /// sitting a hair past its bound, so the error it reports is small while
    /// `weight · error` is the pull it is holding. A bound nothing pushes
    /// against has no row at all.
    #[test]
    fn a_bound_the_answer_leans_on_is_a_residual_with_its_weight() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let bound = 30f64.to_radians();
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![position_target(1, Vec3::new(1.0, 0.0, 0.0), 1.0)],
            limits: vec![soft_swing_limit(0, bound)],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        let limit = output
            .residuals
            .iter()
            .find(|residual| residual.kind == ResidualKind::Limit)
            .expect("the bound the target pushes past is a residual");
        assert_eq!(limit.joint, 0);
        assert!(
            limit.error > 0.0 && limit.error < 1.0e-3,
            "a bound the answer leans on sits a hair past it: {}",
            limit.error
        );
        assert_eq!(limit.weight, Some(DEFAULT_SOFT_LIMIT_WEIGHT));
        let target = output
            .residuals
            .iter()
            .find(|residual| residual.kind == ResidualKind::PositionTarget)
            .expect("the target is a residual too");
        // The bound presses with its weight times its hair, and what it presses
        // against is the target's own pull: `weight · error` balances on both
        // sides. The target's error is the whole miss, the bound's is nothing —
        // and it is the weight on the bound's row that says which of the two
        // the answer was made of.
        let press = limit.weight.unwrap() * limit.error;
        let pull = target.weight.unwrap() * target.error;
        assert!(
            press > 0.5 * pull && press < 2.0 * pull,
            "the bound presses {press} against a target pulling {pull}"
        );
    }

    /// A bound the solve stays inside is not felt and not listed, however it
    /// was asked for.
    #[test]
    fn a_bound_the_answer_stays_inside_is_not_a_residual() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![position_target(1, Vec3::new(1.0, 0.0, 0.0), 1.0)],
            limits: vec![soft_swing_limit(0, 120f64.to_radians())],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        assert!(
            output
                .residuals
                .iter()
                .all(|residual| residual.kind != ResidualKind::Limit),
            "a bound the answer is inside has no row"
        );
        let target = output
            .residuals
            .iter()
            .find(|residual| residual.kind == ResidualKind::PositionTarget)
            .expect("the target is a residual");
        assert!(target.error < 1.0e-3, "{}", target.error);
    }

    /// Two targets at different priorities do not split the difference: the
    /// higher one is met exactly, its joint held where it left it, and the
    /// lower one takes what is left.
    #[test]
    fn a_higher_priority_target_is_met_and_the_lower_one_yields() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let high = Vec3::new(1.0, 0.0, 0.0);
        let low = Vec3::new(0.0, 1.0, 0.0);
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![
                priority_target(1, high, 1.0, 1),
                priority_target(1, low, 1.0, 0),
            ],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        let local = solved_local(&rig, &animation, &output, 0.0);
        let world = compose(&rig, &local).unwrap();
        let place = world[1].w_axis.truncate();
        assert!((place - high).length() < 1.0e-3, "{place:?}");
        let mut errors = output
            .residuals
            .iter()
            .filter(|residual| residual.kind == ResidualKind::PositionTarget)
            .map(|residual| residual.error)
            .collect::<Vec<_>>();
        errors.sort_by(f64::total_cmp);
        assert_eq!(errors.len(), 2);
        assert!(
            errors[0] < 1.0e-3,
            "the higher target is met: {}",
            errors[0]
        );
        let apart = (high - low).length() as f64;
        assert!(
            (errors[1] - apart).abs() < 1.0e-2,
            "the lower one is {} from a target {apart} away",
            errors[1]
        );

        // At one priority the same two targets are one weighted loss and
        // split the difference between them.
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![position_target(1, high, 1.0), position_target(1, low, 1.0)],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        let local = solved_local(&rig, &animation, &output, 0.0);
        let world = compose(&rig, &local).unwrap();
        assert!((world[1].w_axis.truncate() - high).length() > 0.5);
        assert!((world[1].w_axis.truncate() - low).length() > 0.5);
    }

    /// A soft bound below a target gives way to it: the target is met and the
    /// bound is reported broken by what the target needed.
    #[test]
    fn a_soft_bound_below_a_target_gives_way_to_it() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let target = Vec3::new(1.0, 0.0, 0.0);
        let bound = 30f64.to_radians();
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![priority_target(1, target, 1.0, 1)],
            limits: vec![priority_swing_limit(0, bound, DEFAULT_SOFT_LIMIT_WEIGHT, 0)],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        let local = solved_local(&rig, &animation, &output, 0.0);
        let world = compose(&rig, &local).unwrap();
        assert!((world[1].w_axis.truncate() - target).length() < 1.0e-3);
        let limit = output
            .residuals
            .iter()
            .find(|residual| residual.kind == ResidualKind::Limit)
            .expect("the bound the target crossed is a residual");
        let past = 90f64.to_radians() - bound;
        assert!(
            (limit.error - past).abs() < 0.05,
            "the bound is {} past where {past} was asked",
            limit.error
        );
    }

    /// The same bound at the target's own priority is what the target gives way
    /// to: one priority is one weighted loss, and the bound is held a hundred
    /// thousand strong.
    #[test]
    fn a_soft_bound_at_the_same_priority_is_kept() {
        let (rig, animation) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let target = Vec3::new(1.0, 0.0, 0.0);
        let bound = 30f64.to_radians();
        let node = IkGeneral {
            parameters: vec![rotation_parameter(0)],
            targets: vec![priority_target(1, target, 1.0, 0)],
            limits: vec![priority_swing_limit(0, bound, DEFAULT_SOFT_LIMIT_WEIGHT, 0)],
            regularization: 0.0,
            ..IkGeneral::default()
        };
        let output = apply(&rig, &animation, &node, &[0.0]);
        let local = solved_local(&rig, &animation, &output, 0.0);
        let world = compose(&rig, &local).unwrap();
        assert!((world[1].w_axis.truncate() - target).length() > 0.5);
        let limit = output
            .residuals
            .iter()
            .find(|residual| residual.kind == ResidualKind::Limit);
        assert!(
            limit.is_none_or(|limit| limit.error < 0.05),
            "the bound is kept"
        );
    }

    /// The closed-form Jacobians agree with central differences on every
    /// row kind: position and orientation targets, position, orientation and
    /// bone constraints, translation/scale/rotation axis bounds, swing and
    /// twist hinges both active and inactive, the regularizer (with a
    /// re-centered chart and a non-identity base), and the warm prior.
    #[test]
    fn analytic_columns_match_central_differences() {
        let (rig, animation) = fixture(&[
            [0.0, 0.0, 0.0],
            [0.5, 0.1, 0.0],
            [0.4, -0.1, 0.1],
            [0.3, 0.2, -0.1],
        ]);
        for with_scale in [false, true] {
            let mut base = animation.pose(&rig, 0.0);
            for (j, pose) in base.local.iter_mut().enumerate() {
                let angle = 0.3 * (j as f64 + 1.0);
                pose.rotation = dusd(DQuat::from_axis_angle(
                    DVec3::new(0.4, 0.7, -0.3).normalize(),
                    angle,
                ));
                if with_scale {
                    pose.scale = [1.1, 0.9, 1.2];
                }
            }
            let mut c0 = vec![IkComponent::Translation, IkComponent::Rotation];
            let mut c1 = vec![IkComponent::Translation, IkComponent::Rotation];
            if with_scale {
                c0.push(IkComponent::Scale);
                c1.push(IkComponent::Scale);
            }
            let node = IkGeneral {
                parameters: vec![
                    IkParameter {
                        chain: vec![0],
                        components: c0,
                    },
                    IkParameter {
                        chain: vec![1],
                        components: c1,
                    },
                    IkParameter {
                        chain: vec![2],
                        components: vec![IkComponent::Rotation],
                    },
                ],
                limits: vec![
                    IkLimit::Axes {
                        joint: 0,
                        component: IkComponent::Translation,
                        bounds: IkLimits {
                            min: [Some(-0.3), None, Some(-0.2)],
                            max: [Some(0.3), Some(0.25), None],
                        },
                    },
                    rotation_limit(
                        1,
                        [Some(-1.0), None, Some(-0.9)],
                        [Some(1.1), Some(0.8), None],
                    ),
                ],
                regularization: 0.7,
                warm_weight: 0.4,
                ..IkGeneral::default()
            };

            let targets = vec![
                ResolvedTarget::Position {
                    joint: 3,
                    point: Vec3::new(1.0, 0.4, -0.2),
                    weight: 2.5,
                    priority: 0,
                },
                ResolvedTarget::Orientation {
                    joint: 2,
                    basis: DMat3::from_quat(DQuat::from_axis_angle(
                        DVec3::new(0.2, 0.9, 0.3).normalize(),
                        0.6,
                    ))
                    .as_mat3(),
                    weight: 1.5,
                    priority: 0,
                },
                ResolvedTarget::Position {
                    joint: 1,
                    point: Vec3::new(0.3, 0.2, 0.1),
                    weight: 0.8,
                    priority: 0,
                },
            ];
            let mut equalities = vec![
                ResolvedConstraint::Position {
                    joint: 3,
                    point: Vec3::new(1.1, 0.3, -0.1),
                },
                ResolvedConstraint::Bone {
                    joint: 2,
                    offset: [0.4, -0.1, 0.1],
                },
                ResolvedConstraint::Bone {
                    joint: 1,
                    offset: [0.5, 0.1, 0.0],
                },
            ];
            if !with_scale {
                equalities.push(ResolvedConstraint::Orientation {
                    joint: 2,
                    basis: DMat3::from_quat(DQuat::from_axis_angle(
                        DVec3::new(-0.3, 0.6, 0.4).normalize(),
                        0.45,
                    ))
                    .as_mat3(),
                });
            }
            let soft = vec![
                ResolvedSoftLimit {
                    joint: 1,
                    rest: dquat(rig.rest(1).rotation),
                    axis: DVec3::new(0.2, 1.0, 0.1).normalize(),
                    swing: Some(0.45),
                    twist: Some((-0.5, 0.55)),
                    weight: 1.0e5,
                    priority: 0,
                },
                ResolvedSoftLimit {
                    joint: 2,
                    rest: dquat(rig.rest(2).rotation),
                    axis: DVec3::new(1.0, 0.1, 0.2).normalize(),
                    swing: Some(2.5),
                    twist: Some((-2.0, 2.0)),
                    weight: 1.0e5,
                    priority: 0,
                },
            ];
            let warm: Vec<f64> = (0..node.variables().len())
                .map(|i| 0.03 * (i as f64 - 5.0))
                .collect();
            let mut problem = node
                .program(
                    &rig,
                    &base,
                    targets,
                    equalities,
                    soft,
                    Some(&warm),
                    node.regularization,
                    node.warm_weight,
                    None,
                    CONSTRAINT_PENALTY,
                    false,
                    &[],
                )
                .unwrap();
            problem.param_rot[2] =
                dexponential(DVec3::new(0.25, -0.15, 0.1)) * problem.param_rot[2];

            let groups_snapshot: Vec<(usize, IkComponent, usize)> = problem
                .starts
                .iter()
                .map(|(&(joint, component), &start)| (joint, component, start))
                .collect();
            let n = node.variables().len();
            for turn in [0.25_f64, 0.65] {
                let mut x = vec![0.0; n];
                for &(joint, component, start) in &groups_snapshot {
                    for a in 0..3 {
                        x[start + a] = match component {
                            IkComponent::Translation => 0.04 * ((a + joint + 1) as f64).sin(),
                            IkComponent::Scale => 0.03 * ((a + joint) as f64).cos(),
                            IkComponent::Rotation => {
                                turn * ((a * 2 + joint + 1) as f64 * 1.7).sin()
                            }
                        };
                    }
                }
                let eval = problem.evaluate(&x).unwrap();
                assert!(eval.soft.iter().any(|&row| row > 0.0));
                assert!(eval.soft.iter().any(|&row| row == 0.0));
                let analytic = problem.columns(&x, &eval);
                let numeric = problem.numeric_columns(&x);
                let mut failures = Vec::new();
                let check = |name: &str,
                             sparse: &SparseRows,
                             cols: &[Vec<f64>],
                             failures: &mut Vec<String>| {
                    assert_eq!(sparse.row_count(), cols.len());
                    for (r, row) in cols.iter().enumerate() {
                        let (cs, vs) = sparse.row(r);
                        let mut dense_row = vec![0.0; n];
                        for (&c, &v) in cs.iter().zip(vs) {
                            dense_row[c] = v;
                        }
                        for (c, &want) in row.iter().enumerate() {
                            let got = dense_row[c];
                            let tol = 3.0e-3 * want.abs().max(got.abs()).max(1.0);
                            if (got - want).abs() > tol {
                                failures.push(format!(
                                    "{name}[{r}][{c}]: analytic {got:.6} vs numeric {want:.6}"
                                ));
                            }
                        }
                    }
                };
                check("loss", &analytic.loss, &numeric.0, &mut failures);
                check("equality", &analytic.equality, &numeric.1, &mut failures);
                check(
                    "inequality",
                    &analytic.inequality,
                    &numeric.2,
                    &mut failures,
                );
                check("soft", &analytic.soft, &numeric.3, &mut failures);
                assert!(
                    failures.is_empty(),
                    "with_scale={with_scale} turn={turn}: {} mismatches, first 12:\n{}",
                    failures.len(),
                    failures[..failures.len().min(12)].join("\n")
                );
            }
        }
    }
}
