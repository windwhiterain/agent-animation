//! General IK: an interior-point solve of a constrained least-squares problem
//! over the configured joint components, worked through one independent block
//! per parameter unit.

use std::collections::{BTreeMap, BTreeSet};

use agent_usd::JointPose;
use glam::{DMat3, DMat4, DQuat, DVec3, Mat3, Mat4, Vec3};
#[cfg(test)]
use glam::Quat;

use crate::anchor::{Anchor, controller_basis};
use crate::animation::Pose;
use crate::node::{GraphError, Input, Node, Output};
use crate::nodes::emit;
use crate::rig::Rig;
use crate::numeric::{dcompose, dmat4, dquat, dexponential, drotation_vector, dswing_twist, dusd};
use crate::solve::quat;
use crate::span::Spans;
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
#[derive(Clone, Debug, PartialEq)]
pub enum IkTarget {
    Position {
        joint: usize,
        anchor: Anchor,
        weight: Track<f32>,
    },
    Orientation {
        joint: usize,
        orientation: crate::nodes::Orientation,
        weight: Track<f32>,
    },
}

/// What a joint is constrained to be. A constraint has no weight: the solve
/// meets it exactly, within `tolerance`, or fails. It is in force only inside
/// its `active` spans, and outside them it is absent.
#[derive(Clone, Debug, PartialEq)]
pub enum IkConstraint {
    /// The joint's origin at a place in the world.
    Position {
        joint: usize,
        anchor: Anchor,
        active: Spans,
    },
    /// The joint's world linear map.
    Orientation {
        joint: usize,
        orientation: crate::nodes::Orientation,
        active: Spans,
    },
    /// The joint's own offset from its parent, as the animation gives it: the
    /// bone it sits on. A joint whose offset is anything else is a joint off
    /// its bone, and a limb that is not rigid is not a limb.
    Bone {
        joint: usize,
        active: Spans,
    },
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
    },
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
const CONTACT_WEIGHT_CEILING: f64 = 1.0e8;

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
/// It is solved by the interior-point method, one parameter unit at a time. Every
/// parameter unit is a block of its own, holding its root's variables and
/// nothing else, and the blocks are solved in turn until the constraints are
/// met. A chain parameter is one such unit: only its root's configured
/// components are variables, and the joints below it keep their local poses,
/// so the chain moves rigidly and the solve has fewer degrees of freedom. No
/// step couples one block's variables to another's: a block is built from its
/// own columns, and a unit whose variables cannot move a target or a
/// constraint sees no gradient in it and stays where the animation has it.
///
/// The limits are kept strictly satisfied and entered as a logarithmic
/// barrier, so at a barrier parameter `μ` the program solved is the loss, less
/// `μ·ln` of each limit's slack, plus the constraint violations at a penalty
/// above their weights. The weight a limit carries is `μ / slack²`, so it
/// adjusts itself: nothing far from a bound, dominant at one. A block's step
/// is a damped Gauss–Newton step on its own subproblem — the loss's Hessian is
/// its Gauss–Newton one — as far as the fraction-to-boundary rule and a
/// decrease of the block's merit allow. The weight a constraint is penalized
/// with is the block's own, and it rises when the violation the block can see
/// stops falling. When the sweeps stop paying, `μ` is lowered a decade at a
/// time, and the solve stops when the constraint rows, the limit violation and
/// `m·μ` are within `tolerance`, when the iterations run out, or when nothing
/// moves — and it fails, naming what is off, when a constraint is not met.
///
/// A swing-twist limit is not one of those: it is a penalty on what is past
/// it, not a barrier over it, so it is not part of what the solve stops at. It
/// is held at a weight of its own, the penalty is nothing while the joint is
/// inside the bound, and a contact that needs the room pushes through it — the
/// solve still meets the contact, and the bound that was broken is reported
/// with the joint and how far past it the solve went.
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
    /// What the solve must meet exactly, at every sampled time inside the
    /// constraint's own spans.
    pub constraints: Vec<IkConstraint>,
    /// What the solve must stay inside, at every sampled time. A limit names
    /// a component of a parameter unit's root.
    pub limits: Vec<IkLimit>,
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
            iterations: 24,
            tolerance: 1.0e-4,
            damping: 1.0e-3,
            barrier: 0.1,
            regularization: 1.0,
            warm_start: true,
            warm_weight: 0.0,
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
        let configured: BTreeSet<usize> = self
            .parameters
            .iter()
            .map(IkParameter::root)
            .collect();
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
            .chain(self.constraints.iter().filter_map(|constraint| match constraint {
                IkConstraint::Position { joint, .. } => Some(*joint),
                IkConstraint::Orientation { .. } | IkConstraint::Bone { .. } => None,
            }));
        let mut bones = BTreeSet::new();
        for joint in ends {
            if !configured.iter().any(|&root| affects(rig, root, joint)) {
                continue;
            }
            let mut current = Some(joint);
            while let Some(index) = current {
                let above = parent_of(index);
                let topmost =
                    configured.contains(&index) && !above.is_some_and(configured_above);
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
        let Some(&time) = input.times.first() else {
            return BTreeMap::new();
        };
        let pose = input.animation.pose(input.rig, time);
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
            .chain(self.constraints.iter().filter_map(|constraint| match constraint {
                IkConstraint::Orientation {
                    joint,
                    orientation: crate::nodes::Orientation::Reference,
                    ..
                } => Some((*joint, Mat3::from_mat4(pose.world[*joint]))),
                _ => None,
            }))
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
        if !columns.iter().all(|value| value.is_finite()) || basis.determinant().abs() <= 1.0e-12
        {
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
                IkTarget::Position { joint, anchor, .. } => {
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
                    }
                }
                IkTarget::Orientation {
                    joint, orientation, ..
                } => {
                    let basis =
                        self.resolve_basis(input, pose, time, references, *joint, orientation)?;
                    ResolvedTarget::Orientation {
                        joint: *joint,
                        basis,
                        weight: weight.sqrt(),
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
            // A constraint outside its spans is not in this time's program at
            // all: not a hard row, and not a soft one either.
            let active = match constraint {
                IkConstraint::Position { active, .. }
                | IkConstraint::Orientation { active, .. }
                | IkConstraint::Bone { active, .. } => active,
            };
            if !active.contains(time) {
                continue;
            }
            resolved.push(match constraint {
                IkConstraint::Position { joint, anchor, .. } => {
                    let point = anchor.resolve(input, pose, time)?;
                    if !point.is_finite() {
                        return Err(GraphError::Config(
                            "ik_general resolved a non-finite position constraint".to_owned(),
                        ));
                    }
                    ResolvedConstraint::Position { joint: *joint, point }
                }
                IkConstraint::Orientation {
                    joint,
                    orientation,
                    ..
                } => {
                    let basis =
                        self.resolve_basis(input, pose, time, references, *joint, orientation)?;
                    ResolvedConstraint::Orientation { joint: *joint, basis }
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
    /// move a target or a constraint simply has no gradient in it, and the
    /// block that holds them stays where the animation has it.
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

    /// The program at one time, built and solved.
    fn solve_at(
        &self,
        rig: &Rig,
        base: &Pose,
        targets: Vec<ResolvedTarget>,
        equalities: Vec<ResolvedConstraint>,
        time: f64,
        warm: Option<&[f64]>,
    ) -> Result<SolveAnswer, GraphError> {
        let mut problem = Problem {
            rig,
            base,
            variables: self.variables(),
            starts: BTreeMap::new(),
            targets,
            equalities,
            limits: Vec::new(),
            soft: Vec::new(),
            regularization: self.regularization,
            warm_weight: self.warm_weight,
            warm,
        };
        if problem.variables.is_empty() {
            return Ok(SolveAnswer {
                local: base.local.clone(),
                delta: Vec::new(),
            });
        }
        let mut start = 0;
        for parameter in &self.parameters {
            let joint = parameter.root();
            for component in &parameter.components {
                if problem.variables.iter().any(|variable| {
                    variable.joint == joint && variable.component == *component
                }) {
                    problem.starts.insert((joint, *component), start);
                    start += 3;
                }
            }
        }
        for limit in &self.limits {
            match *limit {
                IkLimit::Axes {
                    joint,
                    component,
                    bounds,
                } => {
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
                IkLimit::SwingTwist {
                    joint,
                    axis,
                    swing,
                    twist,
                    weight,
                } => {
                    if !problem.starts.contains_key(&(joint, IkComponent::Rotation)) {
                        continue;
                    }
                    let axis = axis
                        .unwrap_or_else(|| rig.twist_axis(joint, &base.local, &base.world))
                        .as_dvec3();
                    problem.soft.push(ResolvedSoftLimit {
                        joint,
                        rest: dquat(rig.rest(joint).rotation),
                        axis,
                        swing,
                        twist,
                        weight,
                    });
                }
            }
        }
        self.solve(&problem, time)
    }

    /// The blocks the solve works through: one per parameter unit, holding
    /// its root's variables and nothing else. Each carries its own weight on
    /// the constraints it can move, and the limits that bound its own
    /// variables.
    fn blocks(&self, problem: &Problem<'_>) -> Vec<Block> {
        let mut blocks: Vec<Block> = Vec::new();
        for parameter in &self.parameters {
            let root = parameter.root();
            let variables = (0..problem.variables.len())
                .filter(|&index| problem.variables[index].joint == root)
                .collect::<Vec<_>>();
            if variables.is_empty() {
                continue;
            }
            // The limit rows this bone carries, in the order the rows are
            // built: a limit's own bone is the one whose variables it bounds.
            let mut limits = Vec::new();
            let mut row = 0;
            for limit in &problem.limits {
                let (joint, min, max) = match *limit {
                    ResolvedLimit::Axis { index, min, max, .. } => {
                        (problem.variables[index].joint, min, max)
                    }
                    ResolvedLimit::Rotation { joint, min, max, .. } => (joint, min, max),
                };
                for bound in [min, max] {
                    if bound.is_none() {
                        continue;
                    }
                    if joint == root {
                        limits.push(row);
                    }
                    row += 1;
                }
            }
            // The soft limit rows this bone carries: a soft limit is bounded
            // by its own bone's rotation, and by no other bone's.
            let mut soft = Vec::new();
            let mut soft_weight = vec![0.0; problem.soft.len() * ROWS_PER_SOFT_LIMIT];
            for (index, limit) in problem.soft.iter().enumerate() {
                if limit.joint != root {
                    continue;
                }
                let start = index * ROWS_PER_SOFT_LIMIT;
                for row in start..start + ROWS_PER_SOFT_LIMIT {
                    soft.push(row);
                    soft_weight[row] = limit.weight;
                }
            }
            blocks.push(Block {
                variables,
                weight: 1.0,
                violation: f64::INFINITY,
                rows: Vec::new(),
                limits,
                soft,
                soft_weight,
            });
        }
        blocks
    }

    /// The solve: one block per parameter unit, each solved on its own.
    ///
    /// A bone's block holds that bone's variables and nothing else. In turn,
    /// each block takes a damped Gauss–Newton step on its own subproblem — the
    /// loss, the barrier over the limits, and the constraints it can move at a
    /// penalty whose weight the block carries itself — with a line search that
    /// keeps every slack positive and the subproblem's merit falling. The
    /// weight is the constraint's own dynamic one: it rises each time the
    /// violation this bone can see stops falling, so a bone pressed against a
    /// contact is pressed harder rather than settling. No step couples one
    /// bone's variables to another's: a bone whose variables cannot move a
    /// constraint has no column in it, sees no gradient from it, and stays
    /// where the animation has it. The bones take turns, carrying their results
    /// over, until the constraints are met — the chain enters only in
    /// evaluating where a bone is, never in deciding what a bone solves.
    ///
    /// The barrier over the limits is what makes each block a small
    /// constrained program: a limit's weight is `μ / slack²`, so it vanishes
    /// away from the bound and dominates at it, and `μ` comes down as the
    /// sweeps stop paying. The weight on a constraint rises when the violation
    /// a block can see stops falling, which is the constraint's weight adjusted
    /// dynamically — per bone, by itself.
    fn solve(&self, problem: &Problem<'_>, time: f64) -> Result<SolveAnswer, GraphError> {
        let tolerance = self.tolerance as f64;
        let mut x = problem.start();
        let mut evaluation = problem.evaluate(&x)?;
        let m = evaluation.inequality.len();
        // Without a constraint the program is a least-squares problem, and what
        // has to vanish is its residual; the barrier over the limits is still
        // there, so `μ` is lowered for the limits either way.
        let constrained = !evaluation.equality.is_empty() || m > 0;
        let mut blocks = self.blocks(problem);
        // `m·μ` bounds the distance to the constrained optimum, so the barrier
        // parameter is lowered well past the tolerance before the solve stops.
        let floor = if m == 0 {
            0.0
        } else {
            tolerance / (10.0 * m as f64)
        };
        let mut mu = (self.barrier as f64).max(floor);
        let mut damping = self.damping as f64;
        let mut solved = solved_of(&evaluation);
        let mut previous = f64::INFINITY;
        let mut stalled = 0;
        let mut inside = 0;
        let mut moved;

        for sweep in 0..self.iterations {
            // A decade less of barrier every third sweep: the weights of the
            // limits follow it down as the bones settle.
            if m > 0 && sweep > 0 && sweep % 3 == 0 && mu > floor {
                mu = (mu / 10.0).max(floor);
            }
            moved = false;
            for block in blocks.iter_mut() {
                // This bone's own columns, at the pose the bones before it
                // left it: nothing here reads another bone's variables, and
                // nothing here steps them.
                let columns = problem.columns(&x, &block.variables)?;
                if columns.is_zero() {
                    // The bone cannot move anything that is being asked
                    // for: it stays where the animation has it.
                    continue;
                }
                let count = block.variables.len();
                // The equality rows this bone's variables can move, and the
                // limits that bound them: its own subproblem, out of the
                // whole program's rows. A row it cannot move is another
                // bone's.
                block.rows = (0..evaluation.equality.len())
                    .filter(|&k| (0..count).any(|i| columns.equality[i][k] != 0.0))
                    .collect();
                // The weight the block's constraints are held at: a violation
                // that stops falling asks for a heavier one. It is raised
                // before the step as well as after it: a soft limit's penalty
                // can hold the merit still, the step that would press the
                // contact is refused for raising it, and a block whose weight
                // never rises never presses the contact at all — a contact
                // then lost to a bound that is only a preference.
                let violation = block
                    .rows
                    .iter()
                    .fold(0.0_f64, |worst, &k| worst.max(evaluation.equality[k].abs()));
                if violation > 0.25 * block.violation {
                    block.weight = (block.weight * 10.0).min(CONTACT_WEIGHT_CEILING);
                }
                block.violation = violation;
                let slack: Vec<f64> =
                    evaluation.inequality.iter().map(|&row| -row).collect();
                let z: Vec<f64> = slack
                    .iter()
                    .map(|&slack| mu / slack.max(SLACK))
                    .collect();
                // The block's own subproblem, linearized here: the loss's
                // Gauss–Newton block, the barrier's rows, and the
                // constraints at the block's own weight.
                let mut matrix = vec![vec![0.0; count]; count];
                let mut right = vec![0.0; count];
                let mut scale = 0.0_f64;
                for i in 0..count {
                    let curve = dot(&columns.loss[i], &columns.loss[i]);
                    scale = scale.max(curve);
                    for j in 0..=i {
                        let mut entry = dot(&columns.loss[i], &columns.loss[j]);
                        for &k in &block.rows {
                            entry += block.weight
                                * columns.equality[i][k]
                                * columns.equality[j][k];
                        }
                        for &k in &block.limits {
                            let weight = z[k] / slack[k].max(SLACK);
                            entry += weight
                                * columns.inequality[i][k]
                                * columns.inequality[j][k];
                        }
                        for &k in &block.soft {
                            entry += block.soft_weight[k] * columns.soft[i][k] * columns.soft[j][k];
                        }
                        matrix[i][j] = entry;
                        matrix[j][i] = entry;
                    }
                    matrix[i][i] += damping * curve + scale * 1.0e-9;
                    let mut row = dot(&columns.loss[i], &evaluation.loss);
                    for &k in &block.rows {
                        row += block.weight * evaluation.equality[k] * columns.equality[i][k];
                    }
                    for &k in &block.limits {
                        row += z[k] * columns.inequality[i][k];
                    }
                    for &k in &block.soft {
                        row += block.soft_weight[k] * evaluation.soft[k] * columns.soft[i][k];
                    }
                    right[i] = -row;
                }
                let Some(step) = solve_linear(&matrix, &right) else {
                    continue;
                };
                if !step.iter().all(|value| value.is_finite()) {
                    continue;
                }
                // As far as the slacks stay positive, then backtracked
                // until the block's own merit falls.
                let mut alpha = 1.0_f64;
                for &k in &block.limits {
                    let change = (0..count)
                        .map(|i| columns.inequality[i][k] * step[i])
                        .sum::<f64>();
                    if change > 0.0 {
                        // A limit that is already broken is never broken
                        // further: such a step may only take it back
                        // inside.
                        alpha = alpha.min(TO_BOUNDARY * slack[k].max(0.0) / change);
                    }
                }
                if alpha <= 0.0 {
                    continue;
                }
                let before = block_merit(&evaluation, mu, block);
                let mut accepted = None;
                for _ in 0..16 {
                    let mut trial_x = x.clone();
                    for (i, &variable) in block.variables.iter().enumerate() {
                        trial_x[variable] += alpha * step[i];
                    }
                    let Ok(tried) = problem.evaluate(&trial_x) else {
                        alpha *= 0.5;
                        continue;
                    };
                    let after = block_merit(&tried, mu, block);
                    if after.is_finite() && after <= (1.0 - 1.0e-4 * alpha) * before {
                        accepted = Some((trial_x, tried));
                        break;
                    }
                    alpha *= 0.5;
                }
                let Some((trial_x, tried)) = accepted else {
                    continue;
                };
                x = trial_x;
                moved = true;
                evaluation = tried;
            }

            solved = solved_of(&evaluation);
            let inequality = solved
                .inequality
                .iter()
                .fold(0.0_f64, |worst, row| worst.max(*row));
            // What the sweeps have to buy: the constraints met, the limits kept
            // and the barrier's gap down — or, with nothing constrained, the
            // loss's residual gone.
            let error = if constrained {
                constraint_error(&solved.equality)
                    .max(inequality)
                    .max(m as f64 * mu)
            } else {
                squared_norm(&evaluation.loss).sqrt()
            };
            // Met twice running, and in a sweep in which no bone moved: the
            // constraints are met and every bone has settled on its own
            // subproblem, which is as far as this program carries the soft
            // targets. Stopping at the constraints alone would leave them
            // wherever the last bone that met a contact put them, and a caller
            // measuring against the same tolerance would see an answer that
            // only just made it.
            if error <= tolerance {
                inside += 1;
                if inside >= 2 && !moved {
                    return Ok(SolveAnswer {
                        local: solved.local,
                        delta: x,
                    });
                }
            } else {
                inside = 0;
            }
            // Three sweeps that barely move the error end this centering: ask
            // for less barrier, and for weightier constraints, and go on.
            stalled = if previous - error > 1.0e-10 * previous.max(1.0) {
                0
            } else {
                stalled + 1
            };
            previous = error;
            if stalled >= 3 {
                if !constrained {
                    // A least-squares program whose residual has stopped
                    // falling has gone as far as it can.
                    break;
                }
                for block in blocks.iter_mut() {
                    block.weight = (block.weight * 10.0).min(CONTACT_WEIGHT_CEILING);
                }
                if mu > floor {
                    mu = (mu / 10.0).max(floor);
                    stalled = 0;
                } else if damping <= 1.0e6 {
                    damping = if damping > 0.0 { damping * 10.0 } else { 1.0e-8 };
                    stalled = 0;
                } else {
                    break;
                }
            }
        }

        let inequality = solved
            .inequality
            .iter()
            .fold(0.0_f64, |worst, row| worst.max(*row));
        if constraint_error(&solved.equality) <= tolerance && inequality <= tolerance {
            return Ok(SolveAnswer {
                local: solved.local,
                delta: x,
            });
        }
        Err(self.unmet(problem, &solved, tolerance, time))
    }

    /// Why the last iterate does not satisfy the program.
    fn unmet(&self, problem: &Problem<'_>, solved: &Solved, tolerance: f64, time: f64) -> GraphError {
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
                        (variable.joint, component_name(variable.component), "scene units")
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
    },
    Orientation {
        joint: usize,
        basis: Mat3,
        weight: f32,
    },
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
    variables: Vec<Variable>,
    /// Where each moved component's three variables start in `x`.
    starts: BTreeMap<(usize, IkComponent), usize>,
    targets: Vec<ResolvedTarget>,
    equalities: Vec<ResolvedConstraint>,
    limits: Vec<ResolvedLimit>,
    /// The soft bounds: what the solve prefers to keep and may break when a
    /// contact needs it to.
    soft: Vec<ResolvedSoftLimit>,
    regularization: f32,
    warm_weight: f32,
    /// The previous time's solution as its variables relative to its own base:
    /// the delta this time's solve starts from, applied to this time's base.
    warm: Option<&'a [f64]>,
}

/// The program's rows at a point, and the poses they come from.
struct Evaluation {
    local: Vec<JointPose>,
    loss: Vec<f64>,
    equality: Vec<f64>,
    inequality: Vec<f64>,
    /// How far each soft limit is from being inside its bound.
    soft: Vec<f64>,
}

/// The rows' Jacobians at one bone's variables: a column per variable of the
/// block the columns were taken for.
struct Columns {
    loss: Vec<Vec<f64>>,
    equality: Vec<Vec<f64>>,
    inequality: Vec<Vec<f64>>,
    soft: Vec<Vec<f64>>,
}

impl Columns {
    /// Whether moving the block's variables changes no row at all: the bone
    /// the block holds has nothing to do with what is being asked for.
    fn is_zero(&self) -> bool {
        self.loss
            .iter()
            .chain(&self.equality)
            .chain(&self.inequality)
            .chain(&self.soft)
            .all(|column| column.iter().all(|value| *value == 0.0))
    }
}

/// One bone's block: its variables, the weight it holds its own constraints
/// at, and the rows and limits of its own subproblem.
struct Block {
    /// The block's variables, as indices into the program's variables.
    variables: Vec<usize>,
    /// The weight the block penalizes the equality rows with: raised when the
    /// violation this bone can see stops falling.
    weight: f64,
    /// The violation the block saw when its weight was last raised.
    violation: f64,
    /// The equality rows this bone's variables can move, and the limit rows
    /// that bound them: the block's own subproblem, and nothing of another
    /// bone's.
    rows: Vec<usize>,
    limits: Vec<usize>,
    /// The soft limit rows this bone's own joints carry.
    soft: Vec<usize>,
    /// The weight each soft row is held at, by the row's own index.
    soft_weight: Vec<f64>,
}

/// The iterate a solve last accepted: its pose and its rows.
struct Solved {
    local: Vec<JointPose>,
    equality: Vec<f64>,
    inequality: Vec<f64>,
    soft: Vec<f64>,
}

/// One solve's answer: the local pose and the variables it solved with, which
/// are its delta from the pose it started from. The next sampled time's warm
/// start applies that delta to its own pose instead of taking this pose whole.
struct SolveAnswer {
    local: Vec<JointPose>,
    delta: Vec<f64>,
}

fn solved_of(evaluation: &Evaluation) -> Solved {
    Solved {
        local: evaluation.local.clone(),
        equality: evaluation.equality.clone(),
        inequality: evaluation.inequality.clone(),
        soft: evaluation.soft.clone(),
    }
}

/// The merit a bone's step lowers: the loss, the barrier over its own limits,
/// its own soft limits, and its own constraints at its own weight — nothing of
/// another bone's, which a step of this block could not change.
fn block_merit(evaluation: &Evaluation, mu: f64, block: &Block) -> f64 {
    let loss = squared_norm(&evaluation.loss);
    let barrier = block
        .limits
        .iter()
        .map(|&k| {
            let slack = -evaluation.inequality[k];
            // The barrier is defined inside the limits and nowhere else: a
            // step that leaves one is pushed back by a linear penalty that
            // rises with the violation, never waved through by a clamp.
            -mu * slack.max(SLACK).ln() + (mu / SLACK) * (-slack).max(0.0)
        })
        .sum::<f64>();
    let soft = block
        .soft
        .iter()
        .map(|&k| 0.5 * block.soft_weight[k] * evaluation.soft[k] * evaluation.soft[k])
        .sum::<f64>();
    let constraints = block
        .rows
        .iter()
        .map(|&k| {
            let row = evaluation.equality[k];
            0.5 * block.weight * row * row
        })
        .sum::<f64>();
    loss + barrier + soft + constraints
}


const FINITE_DIFFERENCE: f64 = 1.0e-3;

/// The least slack a limit starts with, in its row's units.
const SLACK: f64 = 1.0e-2;

/// How far towards a bound a step may take a slack.
const TO_BOUNDARY: f64 = 0.995;

impl Problem<'_> {
    /// The point the solve starts from: the previous time's solution variables
    /// — its delta from its own base — applied to this time's base, or the
    /// animation's own pose when there is none.
    fn start(&self) -> Vec<f64> {
        match self.warm {
            Some(warm) if warm.len() == self.variables.len() => warm.to_vec(),
            _ => vec![0.0; self.variables.len()],
        }
    }

    /// The local poses at `x`: the animation's, moved by the variables.
    fn poses(&self, x: &[f64]) -> Vec<JointPose> {
        let mut local = self.base.local.clone();
        for (&(joint, component), &start) in &self.starts {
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
                    local[joint].rotation =
                        dusd(dexponential(theta) * dquat(self.base.local[joint].rotation));
                }
            }
        }
        local
    }

    /// The loss's rows: the weighted target residuals and the weighted
    /// difference of every moved parameter from the animation.
    fn loss(&self, x: &[f64], local: &[JointPose], world: &[DMat4]) -> Vec<f64> {
        let mut rows = Vec::new();
        for target in &self.targets {
            match *target {
                ResolvedTarget::Position {
                    joint,
                    point,
                    weight,
                } => {
                    let delta = world[joint].w_axis.truncate() - point.as_dvec3();
                    rows.extend(delta.to_array().map(|value| value * weight as f64));
                }
                ResolvedTarget::Orientation {
                    joint,
                    basis,
                    weight,
                } => {
                    let delta = DMat3::from_mat4(world[joint]) - basis.as_dmat3();
                    rows.extend(
                        delta
                            .to_cols_array()
                            .map(|value| value * weight as f64),
                    );
                }
            }
        }

        // Without this term a redundant chain (for example, three joints
        // reaching one point) has infinitely many equally good answers. The
        // regularizer chooses the one nearest the animation it was given.
        let weight = (self.regularization as f64).sqrt();
        if weight > 0.0 {
            for (&(joint, component), _) in &self.starts {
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
                            let before = dquat(self.base.local[joint].rotation);
                            let after = dquat(local[joint].rotation);
                            drotation_vector(after * before.conjugate())[axis]
                        }
                    };
                    rows.push(delta * weight);
                }
            }
        }
        if self.warm_weight > 0.0 {
            if let Some(warm) = self.warm.filter(|warm| warm.len() == x.len()) {
                let weight = (self.warm_weight as f64).sqrt();
                for (&(_joint, component), &start) in &self.starts {
                    match component {
                        IkComponent::Translation | IkComponent::Scale => {
                            for axis in 0..3 {
                                rows.push((x[start + axis] - warm[start + axis]) * weight);
                            }
                        }
                        IkComponent::Rotation => {
                            let now = dexponential(DVec3::new(
                                x[start],
                                x[start + 1],
                                x[start + 2],
                            ));
                            let before = dexponential(DVec3::new(
                                warm[start],
                                warm[start + 1],
                                warm[start + 2],
                            ));
                            let delta = drotation_vector(now * before.conjugate());
                            rows.extend(
                                delta
                                    .to_array()
                                    .map(|value| value * weight),
                            );
                        }
                    }
                }
            }
        }
        rows
    }

    /// The equality rows: what each constraint is away from being met.
    fn equality_rows(&self, local: &[JointPose], world: &[DMat4]) -> Result<Vec<f64>, GraphError> {
        let mut rows = Vec::new();
        for constraint in &self.equalities {
            match *constraint {
                ResolvedConstraint::Position { joint, point } => {
                    let delta = world[joint].w_axis.truncate() - point.as_dvec3();
                    rows.extend(delta.to_array());
                }
                ResolvedConstraint::Orientation { joint, basis } => {
                    let error = orientation_error(world[joint], basis.as_dmat3())
                        .ok_or_else(|| GraphError::NotUniform(self.rig.name(joint).to_owned()))?;
                    rows.extend(error.to_array());
                }
                ResolvedConstraint::Bone { joint, offset } => {
                    let translation = local[joint].translation;
                    rows.extend((0..3).map(|axis| translation[axis] - offset[axis]));
                }
            }
        }
        Ok(rows)
    }

    /// The inequality rows, each to be kept at zero or below: a lower bound
    /// first, then an upper.
    fn inequality_rows(&self, x: &[f64], local: &[JointPose]) -> Vec<f64> {
        let mut rows = Vec::new();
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
        rows
    }

    /// The soft limit rows: how far each is from being inside its bound. A
    /// limit that is inside is at zero, and a bound that is not given leaves
    /// its row at zero too.
    ///
    /// The measure is the joint's own rotation from its rest pose, split on
    /// the joint's axis: the twist about the axis and the swing off it.
    fn soft_rows(&self, local: &[JointPose]) -> Vec<f64> {
        let mut rows = Vec::with_capacity(self.soft.len() * ROWS_PER_SOFT_LIMIT);
        for limit in &self.soft {
            let change = limit.rest.conjugate() * dquat(local[limit.joint].rotation);
            let (swing, twist) = dswing_twist(change, limit.axis);
            rows.push(
                limit.swing
                    .map(|bound| (swing - bound).max(0.0))
                    .unwrap_or(0.0),
            );
            match limit.twist {
                Some((min, max)) => {
                    rows.push((min - twist).max(0.0));
                    rows.push((twist - max).max(0.0));
                }
                None => {
                    rows.push(0.0);
                    rows.push(0.0);
                }
            }
        }
        rows
    }

    fn evaluate(&self, x: &[f64]) -> Result<Evaluation, GraphError> {
        let local = self.poses(x);
        let world = compose_f64(self.rig, &local)?;
        Ok(Evaluation {
            equality: self.equality_rows(&local, &world)?,
            inequality: self.inequality_rows(x, &local),
            soft: self.soft_rows(&local),
            loss: self.loss(x, &local, &world),
            local,
        })
    }

    /// The rows' Jacobians by central differences, one column per variable of
    /// one bone's block: the columns that block's step is built from, and no
    /// others.
    fn columns(&self, x: &[f64], variables: &[usize]) -> Result<Columns, GraphError> {
        let mut columns = Columns {
            loss: Vec::with_capacity(variables.len()),
            equality: Vec::with_capacity(variables.len()),
            inequality: Vec::with_capacity(variables.len()),
            soft: Vec::with_capacity(variables.len()),
        };
        for &index in variables {
            let mut plus = x.to_vec();
            plus[index] += FINITE_DIFFERENCE;
            let plus = self.evaluate(&plus)?;
            let mut minus = x.to_vec();
            minus[index] -= FINITE_DIFFERENCE;
            let minus = self.evaluate(&minus)?;
            let column = |plus: &[f64], minus: &[f64]| -> Vec<f64> {
                plus.iter()
                    .zip(minus)
                    .map(|(plus, minus)| (plus - minus) / (2.0 * FINITE_DIFFERENCE))
                    .collect()
            };
            columns.loss.push(column(&plus.loss, &minus.loss));
            columns
                .equality
                .push(column(&plus.equality, &minus.equality));
            columns
                .inequality
                .push(column(&plus.inequality, &minus.inequality));
            columns.soft.push(column(&plus.soft, &minus.soft));
        }
        Ok(columns)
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
/// finite-difference Jacobian needs. The authoring side stays `f32`.
fn compose_f64(rig: &Rig, local: &[JointPose]) -> Result<Vec<DMat4>, GraphError> {
    dcompose(
        &rig.skeleton().parents,
        dmat4(rig.skeleton().to_world),
        local,
    )
    .map_err(|()| {
        GraphError::Config("ik_general produced a non-finite joint transform".to_owned())
    })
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
    let change = DMat3::from_mat4(world) * basis.inverse();
    let columns = change.to_cols_array();
    if !columns.iter().all(|value| value.is_finite()) || change.determinant() <= 0.0 {
        return None;
    }
    let rotation = DQuat::from_mat3(&change).normalize();
    let got = DMat3::from_quat(rotation).to_cols_array();
    (got.iter().zip(columns).all(|(got, want)| (got - want).abs() <= 1.0e-3))
        .then(|| drotation_vector(rotation))
}

/// How far the worst constraint is from being met: the length of its rows,
/// which is the distance the joint it constrains is off by.
fn constraint_error(rows: &[f64]) -> f64 {
    rows.chunks_exact(ROWS_PER_CONSTRAINT)
        .map(|rows| squared_norm(rows).sqrt())
        .fold(0.0_f64, f64::max)
}

/// The dot product of two rows.
fn dot(left: &[f64], right: &[f64]) -> f64 {
    left.iter()
        .zip(right)
        .map(|(left, right)| left * right)
        .sum()
}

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

fn same_rotation(left: [f64; 4], right: [f64; 4]) -> bool {
    (quat(left).dot(quat(right)).abs() - 1.0).abs() <= 1.0e-6
}

/// Solve `matrix · x = right` by Gaussian elimination with partial pivoting.
/// `None` when the matrix is singular to the precision it is known at.
fn solve_linear(matrix: &[Vec<f64>], right: &[f64]) -> Option<Vec<f64>> {
    let count = right.len();
    let mut rows: Vec<Vec<f64>> = matrix
        .iter()
        .zip(right)
        .map(|(row, value)| {
            let mut row = row.clone();
            row.push(*value);
            row
        })
        .collect();
    let scale = matrix
        .iter()
        .flatten()
        .fold(0.0_f64, |scale, value| scale.max(value.abs()));
    for column in 0..count {
        let pivot = (column..count).max_by(|left, right| {
            rows[*left][column]
                .abs()
                .total_cmp(&rows[*right][column].abs())
        })?;
        if rows[pivot][column].abs() <= scale * 1.0e-12 {
            return None;
        }
        rows.swap(column, pivot);
        for target in column + 1..count {
            let factor = rows[target][column] / rows[column][column];
            if factor == 0.0 {
                continue;
            }
            for entry in column..=count {
                rows[target][entry] -= factor * rows[column][entry];
            }
        }
    }
    let mut solution = vec![0.0; count];
    for row in (0..count).rev() {
        let sum: f64 = (row + 1..count)
            .map(|column| rows[row][column] * solution[column])
            .sum();
        solution[row] = (rows[row][count] - sum) / rows[row][row];
    }
    Some(solution)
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
            let SolveAnswer { local, delta } = match self.solve_at(
                input.rig,
                &base,
                targets.clone(),
                equalities.clone(),
                time,
                warm.as_deref(),
            ) {
                Ok(answer) => answer,
                Err(_) if warm.is_some() => {
                    self.solve_at(input.rig, &base, targets, equalities, time, None)?
                }
                Err(error) => return Err(error),
            };
            if self.warm_start {
                warm = Some(delta);
            }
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
                            output.delta.key_translation(joint, time, before.translation);
                        }
                        IkComponent::Rotation if !same_rotation(before.rotation, after.rotation) => {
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
    use crate::solve::rotation_vector;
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
        assert!(animation.tracks().iter().all(|track| track.rotations.times == [0.0]));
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
        assert_eq!(
            placed.local(&rig, 1, 0.0).translation,
            [1.0, 0.0, 1.0]
        );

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
            })
            .expect("the solve");
        let keys: BTreeMap<_, _> = output.delta.joints().collect();
        assert!(
            keys[&0].translation().times.is_empty(),
            "where J0 was placed is where it is"
        );
        assert_eq!(keys[&2].translation().values, vec![[0.0, 0.0, 1.0]]);
        assert!(
            keys.get(&1).map_or(true, |keys| keys.translation().times.is_empty()),
            "J1's offset is the animation's already"
        );
        let local = solved_local(&rig, &placed, &output, 0.0);
        assert_eq!(local[0].translation, [1.0, 0.0, 0.0]);
        let world = compose(&rig, &local).unwrap();
        assert!(
            (world[2].w_axis.truncate() - Vec3::new(2.0, 1.0, 0.0)).length() < 1.0e-4
        );
    }

    /// A `path` anchor is where it says at each time: the same solve reaches
    /// a different point at every sampled time.
    #[test]
    fn a_path_anchor_moves_with_time() {
        let (rig, animation) = clipped(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let graph = GraphConfig::from_json(
            r#"{
              "times": { "start": 0, "end": 2, "step": 2 },
              "nodes": [{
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
        .unwrap()
        .build(&rig)
        .unwrap();
        let node = &graph.nodes()[0];
        for (time, point) in [(0.0, Vec3::Y), (2.0, Vec3::X)] {
            let output = node
                .apply(Input {
                    rig: &rig,
                    animation: &animation,
                    unplaced: &animation,
                    controllers: &Controllers::new(),
                    times: &[time],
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
            active: Spans::always(),
        }
    }

    fn rotation_limit(joint: usize, min: [Option<f64>; 3], max: [Option<f64>; 3]) -> IkLimit {
        IkLimit::Axes {
            joint,
            component: IkComponent::Rotation,
            bounds: IkLimits { min, max },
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
                active: Spans::always(),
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
        assert!(change.y.abs() < 1.0e-3 && change.z.abs() < 1.0e-3, "{change:?}");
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
              "nodes": [{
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
        .unwrap()
        .build(&rig)
        .unwrap();
        let output = config.nodes()[0]
            .apply(Input {
                rig: &rig,
                animation: &animation,
                unplaced: &animation,
                controllers: &Controllers::new(),
                times: &[0.0],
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
        let (rig, _) = fixture(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let config = GraphConfig::from_json(
            r#"{
              "times": {"start": 0, "end": 2, "step": 1},
              "nodes": [{
                "type": "ik_general",
                "parameters": [
                  "J0",
                  {"joint": "J1", "components": ["rotation"]}
                ],
                "targets": [
                  {"joint": "J1", "position": {"point": [1, 0, 1]}, "weight": 1},
                  {"joint": "J0", "orientation": "reference", "weight": 0.1}
                ]
              }]
            }"#,
        )
        .unwrap();
        let graph = config.build(&rig).unwrap();
        assert_eq!(graph.nodes()[0].kind(), "ik_general");
        assert_eq!(
            graph.times(&Animation::default()).unwrap(),
            vec![0.0, 1.0, 2.0]
        );

        assert_eq!(IkComponentConfig::Scale, IkComponentConfig::Scale);
    }
}
