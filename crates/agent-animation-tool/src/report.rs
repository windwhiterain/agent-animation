//! What each layer of a graph did: how many keys it wrote, how far it moved
//! and turned the joints it wrote, the corner it added to a joint's path, what
//! its solve asked for and did not get, and the soft bounds its answer leans
//! on.
//!
//! `layers` prints all of it, and `run` prints the same lines beside a bake,
//! so the graph an author is about to keep says what it moved, what it missed
//! and what held it.

use std::collections::BTreeMap;

use agent_animation_graph::{Animation, Layer, Residual, ResidualKind, Rig, Stack};
use glam::{Mat3, Vec3};

use crate::corner::corners;

/// The farthest one layer took a joint from where it found it, or the corner
/// it added: which joint, how much, and when.
#[derive(Clone, Copy)]
pub struct Extreme {
    pub joint: usize,
    pub value: f32,
    pub time: f64,
}

/// One layer's line: what it wrote, how far it moved it, what it added, what
/// its solve asked for and did not get, and the bounds it leaned on.
pub struct Summary {
    pub index: usize,
    pub kind: &'static str,
    pub keys: usize,
    pub written: Vec<usize>,
    pub moved: Option<Extreme>,
    pub turned: Option<Extreme>,
    pub corner: Option<Extreme>,
    /// The worst of each kind of target a layer did not meet, in kind order.
    /// A constraint is what a solve must meet and does, or fails: it is not a
    /// wish a summary is about, and `layers --at` lists those.
    pub unmet: Vec<Residual>,
    /// Every soft bound the layer's answer leans on: one per joint, the
    /// hardest pulling first. A bound is a penalty, not a wall, so an answer
    /// that is held by one sits a hair past it — a residual too small to tell
    /// from a bound nobody touches. Its weight times that hair is what it
    /// pulls with, and that is what it is holding back.
    pub held: Vec<Residual>,
}

/// Every layer's summary, or only the one `selected` names. Each layer is
/// compared against the animation and rig of its own input flow, so a layer
/// in a DAG branch is measured against what it really read.
pub fn summarize(stack: &Stack, times: &[f64], selected: Option<usize>) -> Vec<Summary> {
    let mut summaries = Vec::new();
    for (index, layer) in stack.layers().iter().enumerate() {
        if selected.is_some_and(|only| only != index) {
            continue;
        }
        let rig = stack.layer_rig(index);
        let before_animation = stack.layer_before(index);
        let mut after_animation = before_animation.clone();
        after_animation.apply(&layer.delta);
        let before = trace(rig, before_animation, times);
        let after = trace(rig, &after_animation, times);
        summaries.push(summarize_layer(
            index,
            stack.kinds().get(index).copied().unwrap_or("node"),
            layer,
            rig,
            times,
            &before,
            &after,
        ));
    }
    summaries
}

/// How far a layer moved and turned the joints it wrote, and the corner it
/// added, as the clauses a line of the report carries: empty for a layer that
/// moved nothing it wrote.
pub fn motion(rig: &Rig, summary: &Summary) -> String {
    let mut line = String::new();
    if let Some(moved) = summary.moved {
        line.push_str(&format!(
            "  moved {} {:.2} cm at {:.0}",
            short(rig, moved.joint),
            moved.value,
            moved.time
        ));
    }
    if let Some(turned) = summary.turned {
        line.push_str(&format!(
            "  turned {} {:.1} deg at {:.0}",
            short(rig, turned.joint),
            turned.value,
            turned.time
        ));
    }
    if let Some(corner) = summary.corner {
        line.push_str(&format!(
            "  corner {} {:.2} cm at {:.0}",
            short(rig, corner.joint),
            corner.value,
            corner.time
        ));
    }
    line
}

/// What a layer's solve asked for and did not get, one clause per kind:
/// `None` for a layer that got everything, or that asked for nothing.
pub fn unmet(rig: &Rig, summary: &Summary) -> Option<String> {
    if summary.unmet.is_empty() {
        return None;
    }
    Some(
        summary
            .unmet
            .iter()
            .map(|residual| {
                format!(
                    "{} {} {:.4} {} at {:.0}",
                    residual_text(residual.kind),
                    short(rig, residual.joint),
                    residual.error,
                    residual_unit(residual.kind),
                    residual.time
                )
            })
            .collect::<Vec<_>>()
            .join("; "),
    )
}

/// The soft bounds a layer's answer leans on, hardest pulling first: `None`
/// for a layer its bounds held nothing back in.
///
/// A bound is a penalty, and the answer that leans on it sits just past it,
/// so the number that says a bound is at work is not how far past it the
/// joint is — that is a hair — but what it pulls with, `weight · error`.
pub fn held(rig: &Rig, summary: &Summary) -> Option<String> {
    if summary.held.is_empty() {
        return None;
    }
    Some(
        summary
            .held
            .iter()
            .map(|residual| {
                format!(
                    "{} {:.4} rad at {:.0}, pulling {:.0}",
                    short(rig, residual.joint),
                    residual.error,
                    residual.time,
                    pull(residual)
                )
            })
            .collect::<Vec<_>>()
            .join("; "),
    )
}

/// What a term does to the solve: the weight it is held at times the error it
/// ended with. A constraint has no weight and no pull to give.
pub fn pull(residual: &Residual) -> f64 {
    residual.weight.unwrap_or(0.0) * residual.error
}

/// A joint's name without the path above it, as `jumps` prints it.
pub fn short(rig: &Rig, joint: usize) -> String {
    let name = rig.name(joint);
    name.rsplit('/').next().unwrap_or(name).to_owned()
}

pub fn residual_text(kind: ResidualKind) -> &'static str {
    match kind {
        ResidualKind::PositionTarget => "position target",
        ResidualKind::OrientationTarget => "orientation target",
        ResidualKind::PositionConstraint => "position constraint",
        ResidualKind::OrientationConstraint => "orientation constraint",
        ResidualKind::Bone => "bone",
        ResidualKind::Limit => "limit",
    }
}

pub fn residual_json(kind: ResidualKind) -> &'static str {
    match kind {
        ResidualKind::PositionTarget => "position_target",
        ResidualKind::OrientationTarget => "orientation_target",
        ResidualKind::PositionConstraint => "position_constraint",
        ResidualKind::OrientationConstraint => "orientation_constraint",
        ResidualKind::Bone => "bone",
        ResidualKind::Limit => "limit",
    }
}

pub fn residual_unit(kind: ResidualKind) -> &'static str {
    match kind {
        ResidualKind::PositionTarget | ResidualKind::PositionConstraint | ResidualKind::Bone => "cm",
        ResidualKind::OrientationTarget
        | ResidualKind::OrientationConstraint
        | ResidualKind::Limit => "rad",
    }
}

pub fn json_residual(rig: &Rig, residual: &Residual) -> serde_json::Value {
    serde_json::json!({
        "joint": short(rig, residual.joint),
        "kind": residual_json(residual.kind),
        "unit": residual_unit(residual.kind),
        "error": residual.error,
        "weight": residual.weight,
        // The pull a term puts on the solve, and nothing for a constraint,
        // which has no weight to be held at.
        "pull": residual.weight.map(|_| pull(residual)),
        "time": residual.time,
        // The level of the priority hierarchy the term sits at; a constraint
        // is met at every level and has none.
        "priority": residual.priority,
    })
}

pub fn json_extreme(rig: &Rig, extreme: Extreme) -> serde_json::Value {
    serde_json::json!({
        "joint": short(rig, extreme.joint),
        "value": extreme.value,
        "time": extreme.time,
    })
}

/// Every joint's world place and linear map at every sampled time.
struct Trace {
    places: Vec<Vec<Vec3>>,
    bases: Vec<Vec<Mat3>>,
}

fn trace(rig: &Rig, animation: &Animation, times: &[f64]) -> Trace {
    let joints = rig.skeleton().joints.len();
    let mut places = vec![vec![Vec3::ZERO; times.len()]; joints];
    let mut bases = vec![vec![Mat3::IDENTITY; times.len()]; joints];
    for (sample, &time) in times.iter().enumerate() {
        let pose = animation.pose(rig, time);
        for joint in 0..joints {
            places[joint][sample] = pose.world[joint].w_axis.truncate();
            bases[joint][sample] = Mat3::from_mat4(pose.world[joint]);
        }
    }
    Trace { places, bases }
}

fn summarize_layer(
    index: usize,
    kind: &'static str,
    layer: &Layer,
    rig: &Rig,
    times: &[f64],
    before: &Trace,
    after: &Trace,
) -> Summary {
    let written = layer
        .delta
        .joints()
        .map(|(joint, _)| joint)
        .collect::<Vec<_>>();
    let mut moved = None;
    let mut turned = None;
    for &joint in &written {
        if joint >= before.places.len() {
            continue;
        }
        for (sample, &time) in times.iter().enumerate() {
            moved = keep(
                moved,
                Extreme {
                    joint,
                    value: before.places[joint][sample].distance(after.places[joint][sample]),
                    time,
                },
            );
            turned = keep(
                turned,
                Extreme {
                    joint,
                    value: turned_between(before.bases[joint][sample], after.bases[joint][sample]),
                    time,
                },
            );
        }
    }
    let mut unmet: BTreeMap<ResidualKind, &Residual> = BTreeMap::new();
    let mut held: BTreeMap<usize, &Residual> = BTreeMap::new();
    for residual in &layer.residuals {
        // A constraint is what the solve must meet and does, or it fails: a
        // summary of a layer is its targets and the bounds its answer leans
        // on. Constraints are in `layers --at`.
        match residual.kind {
            ResidualKind::PositionConstraint
            | ResidualKind::OrientationConstraint
            | ResidualKind::Bone => continue,
            ResidualKind::Limit => {
                // One per joint, the time it pulled hardest: a bound is what
                // an answer leans on, not a target it missed, so it is ranked
                // by what it pulls with and not by how far past it a joint
                // sits.
                held.entry(residual.joint)
                    .and_modify(|kept| {
                        if pull(residual) > pull(kept) {
                            *kept = residual;
                        }
                    })
                    .or_insert(residual);
                continue;
            }
            _ => {}
        }
        unmet
            .entry(residual.kind)
            .and_modify(|kept| {
                if residual.error > kept.error {
                    *kept = residual;
                }
            })
            .or_insert(residual);
    }
    let mut held = held.into_values().collect::<Vec<_>>();
    held.sort_by(|left, right| pull(right).total_cmp(&pull(left)));
    Summary {
        index,
        kind,
        keys: layer.delta.key_count(),
        written,
        moved,
        turned,
        corner: added_corner(before, after, rig.skeleton().joints.len(), times),
        unmet: unmet.into_values().cloned().collect(),
        held: held.into_iter().cloned().collect(),
    }
}

/// Keep the larger of what was kept and a candidate. A candidate of nothing —
/// a joint that did not move, or a corner that did not grow — leaves what was
/// kept alone.
fn keep(kept: Option<Extreme>, candidate: Extreme) -> Option<Extreme> {
    if candidate.value > 0.0 && kept.is_none_or(|held| candidate.value > held.value) {
        Some(candidate)
    } else {
        kept
    }
}

/// How far a joint's world basis turned, in degrees: the largest angle any of
/// its three axes turned, so a scale or a mirror the chain carries is not
/// counted as a turn.
fn turned_between(before: Mat3, after: Mat3) -> f32 {
    let mut angle = 0.0_f32;
    for (left, right) in [
        (before.x_axis, after.x_axis),
        (before.y_axis, after.y_axis),
        (before.z_axis, after.z_axis),
    ] {
        angle = angle.max(left.normalize_or_zero().angle_between(right.normalize_or_zero()));
    }
    angle.to_degrees()
}

/// The corner a layer added: the joint and the time where a joint's path is a
/// sharper corner after the layer than it was before it. A layer that only
/// writes a smooth motion adds none.
fn added_corner(before: &Trace, after: &Trace, joints: usize, times: &[f64]) -> Option<Extreme> {
    let mut worst = None;
    for joint in 0..joints {
        let was = corners(&before.places[joint]);
        for (was, now) in was.iter().zip(&corners(&after.places[joint])) {
            worst = keep(
                worst,
                Extreme {
                    joint,
                    value: now.spike - was.spike,
                    time: times[now.at],
                },
            );
        }
    }
    worst
}
