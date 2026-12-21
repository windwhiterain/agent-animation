//! One joint's {T, R} curves as the scene evaluates them, and the point every
//! key gets.
//!
//! A clip keys a joint's translation and rotation on their own times, and
//! `agent_usd::spline` joins each component's keys with its own curve. Drawn in
//! the world — the only place a controller can be dragged — they are:
//!
//! - **T** — where the joint is: its world position over the clip.
//! - **R** — which way its stick points: the trail of the arrow the SO3
//!   controller draws. `agent-editor` already draws a stick for a joint: an
//!   arrow from the joint along `C.axis`, `GizmoStyle::arrow_length` long (the
//!   host sizes that in pixels). The rotation curve rides exactly that arrow,
//!   so at any time its point is where that arrow's tip would be.
//! - **twist** — how far the joint is rolled about that stick. A twist leaves
//!   the arrow's tip where it is, so it is drawn where the gizmo draws it: on
//!   the dial, at `GizmoStyle::dial_radius` from the joint, at the twist angle.
//!   Its trail is sampled beside the swing's, and carries the angle at each
//!   sample so the layer can colour it red/white/blue the way the dial is.
//!
//! # The key point, and what hangs off it
//!
//! Every key — of either component — is a **point at the joint's own
//! position** at that key's time: the position point. It is an editor point
//! with the joint's two controllers read at that time, so it is picked,
//! outlined, dragged and `Tab`-switched exactly like the joint itself; dragging
//! its R3 writes that translation key, its SO3 that rotation key.
//!
//! The rotation of a rotation key is *shown* around its position point the way
//! the SO3 gizmo shows it: a **swing** point where the stick arrow's tip is,
//! and a **twist** point on the dial — the marker at the twist angle — with a
//! line from the position point to each. Both are drawing, not handles: they
//! are drawn by the curve layer and cannot be clicked.
//!
//! Node points live in their own half of the id space (bit 30), under the pick
//! ids `agent-editor` keeps for the switches, so a node cannot be mistaken for a
//! joint's point; see [`node_point_id`].
//!
//! # The time layer
//!
//! Each of the two curves also carries a time curve — see [`crate::time`] —
//! and that curve's control points are points too ([`TimeNode`]): one on the
//! curve, at the position the curve has at the control point's parameter, with
//! an R3 that slides it along the curve and an R1 that says when in the clip
//! it applies. The curves above are the ones as authored; a remapped one is
//! the same curve read through its time curve, and is drawn beside it.

use agent_editor::{
    Controller, Frame, Index, Point, PointId, R1, R1Context, R3, SO3, SO3Context, SchemaId,
};
use agent_usd::spline;
use agent_usd::{CharacterScene, JointPose, JointTrack, Keys, SkeletonDef};
use glam::{Mat3, Mat4, Quat, Vec3};

use crate::axes::MainAxes;
use crate::time::{TimeComponent, TimeCurve, TimeCurves};
/// The schema a key point's group names: a colour per controller, R3 then
/// SO3 — the translation colour and the rotation colour.
pub const KEY_SCHEMA: SchemaId = SchemaId::new(2);

/// The schema a time curve's control point names: a colour per controller, R3
/// then R1 — the parameter's colour and the time's.
pub const TIME_SCHEMA: SchemaId = SchemaId::new(3);
/// Samples between two neighbouring translation keys. A cubic segment is
/// drawn faithfully at this density, and the cost is one chain evaluation per
/// sample.
const TRANSLATION_STEPS: usize = 8;

/// The arc a rotation segment is cut into: a tenth of a radian a step, so a
/// swing reads as a curve and not as a polygon.
const ROTATION_STEP: f32 = 0.1;
const MIN_ROTATION_STEPS: usize = 8;
const MAX_ROTATION_STEPS: usize = 64;

/// How far a key's time may sit outside the played range and still be on the
/// curve: the stage's own range and the keys come from the same file, so they
/// are equal where they meet — but they went through different arithmetic.
const TIME_EPSILON: f64 = 1.0e-9;

/// Marks a pick id as a curve point's rather than a joint's. It sits below
/// `agent_editor::SWITCH_BASE`, whose ids belong to the switches.
const NODE_FLAG: u32 = 1 << 30;
/// Marks a curve point as a time curve's control point rather than a key.
const TIME_FLAG: u32 = 1 << 29;
/// Which of the two curves a time control point rides: set for the rotation.
const ROTATION_FLAG: u32 = 1 << 28;
/// The most joints and the most keys a curve point's id can name: bits 16–27
/// for the joint, 0–15 for the key or the control point.
const MAX_ENCODED_JOINT: usize = 0x0fff;
const MAX_ENCODED_KEY: usize = 0xffff;
/// The point id of the point at `joint`'s key number `key` — one key time of
/// either component, in the order [`key_times`] gives them.
///
/// The id carries what it names — `node | joint << 16 | key` — so a point
/// handed back by the editor still says which key it edits after the keys
/// around it have moved. `None` for a joint or key that does not fit the
/// encoding; such a key gets a point on no curve.
pub fn node_point_id(joint: usize, key: usize) -> Option<PointId> {
    if joint > MAX_ENCODED_JOINT || key > MAX_ENCODED_KEY {
        return None;
    }
    Some(PointId::new(
        NODE_FLAG | ((joint as u32) << 16) | key as u32,
    ))
}

/// The point id of control point `index` of `joint`'s time curve for
/// `component`.
///
/// It carries what it names — `node | time | rotation | joint << 16 | index`
/// — so a point handed back by the editor still says which control point of
/// which curve it edits, and no key point's id can be mistaken for it.
pub fn time_point_id(joint: usize, component: TimeComponent, index: usize) -> Option<PointId> {
    if joint > MAX_ENCODED_JOINT || index > MAX_ENCODED_KEY {
        return None;
    }
    let rotation = match component {
        TimeComponent::Translation => 0,
        TimeComponent::Rotation => ROTATION_FLAG,
    };
    Some(PointId::new(
        NODE_FLAG | TIME_FLAG | rotation | ((joint as u32) << 16) | index as u32,
    ))
}

/// What a key point's id names: the joint and the key index. `None` for a
/// joint's own point, and for a time curve's control point.
pub fn curve_node_of(id: PointId) -> Option<(usize, usize)> {
    if id.0 & (NODE_FLAG | TIME_FLAG) != NODE_FLAG {
        return None;
    }
    Some((
        ((id.0 >> 16) & MAX_ENCODED_JOINT as u32) as usize,
        (id.0 & MAX_ENCODED_KEY as u32) as usize,
    ))
}

/// What a time control point's id names: the joint, the curve it rides and
/// the control point's index. `None` for anything else.
pub fn time_node_of(id: PointId) -> Option<(usize, TimeComponent, usize)> {
    if id.0 & (NODE_FLAG | TIME_FLAG) != NODE_FLAG | TIME_FLAG {
        return None;
    }
    let component = if id.0 & ROTATION_FLAG == 0 {
        TimeComponent::Translation
    } else {
        TimeComponent::Rotation
    };
    Some((
        ((id.0 >> 16) & MAX_ENCODED_JOINT as u32) as usize,
        component,
        (id.0 & MAX_ENCODED_KEY as u32) as usize,
    ))
}
/// The joint a point belongs to: the joint a joint's own point stands for
/// (its id is the joint index plus one), or the joint whose curve a key point
/// or a time control point edits. Whether the skeleton has such a joint is the
/// caller's question.
pub fn joint_of(id: PointId) -> Option<usize> {
    if id.0 & NODE_FLAG != 0 {
        return Some(((id.0 >> 16) & MAX_ENCODED_JOINT as u32) as usize);
    }
    id.0.checked_sub(1).map(|joint| joint as usize)
}
/// The times one joint's two components are keyed at, rising and without
/// repeats, inside `range`: one key point per time, because that is where a
/// key is. A time both components are keyed at is one point, not two.
pub(crate) fn key_times(track: &JointTrack, range: Option<(f64, f64)>) -> Vec<f64> {
    let inside = |time: f64| match range {
        Some((start, end)) => {
            time.is_finite() && time >= start - TIME_EPSILON && time <= end + TIME_EPSILON
        }
        None => time.is_finite(),
    };
    let mut times = track
        .translations
        .times
        .iter()
        .chain(&track.rotations.times)
        .copied()
        .filter(|time| inside(*time))
        .collect::<Vec<_>>();
    times.sort_by(f64::total_cmp);
    times.dedup();
    times
}

/// The places a curve goes: the polyline the scene evaluates between the keys,
/// and nothing else.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve {
    /// World-space samples, from the first key to the last.
    pub points: Vec<Vec3>,
    /// The parameter each sample is taken at, parallel to `points`: a key time
    /// for a curve as authored, the time curve's parameter for a remapped one.
    pub parameters: Vec<f64>,
}
/// The twist markers' trail: where the dial's marker is over the clip, with the
/// twist angle at each sample so a layer can colour it the way the gizmo
/// colours the dial.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TwistCurve {
    /// World-space samples, parallel to `angles`.
    pub points: Vec<Vec3>,
    /// The twist angle at each point, in radians.
    pub angles: Vec<f32>,
}

/// One key time's point: where the joint is there, with the joint's own two
/// controllers read at that time.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveNode {
    /// The time the key is authored at.
    pub time: f64,
    /// The joint's world position there — the point the editor draws.
    pub position: Vec3,
    /// The point itself: R3 and SO3 at this time, as the joint has them.
    pub point: Point,
}

/// What a rotation key's swing and twist look like beside its point: the two
/// ends the SO3 gizmo would draw, and the twist angle so a layer can colour it.
///
/// Drawn from [`CurveNode::position`] with a line each; not handles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyMarkers {
    /// The rotation key's time.
    pub time: f64,
    /// The joint's world position there — the point the lines start at.
    pub position: Vec3,
    /// Where the stick arrow's tip is: the swing.
    pub swing: Vec3,
    /// Where the dial's marker is: the twist about the stick.
    pub twist: Vec3,
    /// The twist angle in radians, positive the way the dial turns.
    pub twist_angle: f32,
}

/// One control point of a time curve, as the editor gets it: a point on the
/// curve at the control point's parameter, carrying the two controllers that
/// edit it.
///
/// R3 is the parameter. Its data is where the handle is in the world, and the
/// build puts it exactly on the curve; a drag moves it freely, and its
/// projection onto the neighbourhood of the curve is the new parameter. R1 is
/// the time: when in the clip the control point applies, kept inside the
/// played range.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeNode {
    /// Which of the joint's two curves this control point's time curve rides.
    pub component: TimeComponent,
    /// Its index among that time curve's control points.
    pub index: usize,
    /// When in the clip it applies.
    pub time: f64,
    /// Where the curve is read at that time.
    pub parameter: f64,
    /// Where the curve is at that parameter — the point the editor draws.
    pub position: Vec3,
    /// The point itself: R3 for the parameter, R1 for the time.
    pub point: Point,
}

/// A joint's curves, its key points, and the swing and twist each rotation key
/// carries. Any of them may be empty: a clip need not key both components, and
/// a joint it does not animate has none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JointCurves {
    /// Index of the joint in its skeleton.
    pub joint: usize,
    /// Where the joint is over the clip.
    pub translation: Curve,
    /// Which way its stick points over the clip: the swing.
    pub rotation: Curve,
    /// Which way, and how far, it twists over the clip.
    pub twist: TwistCurve,
    /// One point per key time, rising.
    pub nodes: Vec<CurveNode>,
    /// One entry per rotation key, rising.
    pub markers: Vec<KeyMarkers>,
    /// The time curves in force: one per curve above. A time curve with no
    /// control points is the identity, and so are its remapped curves below.
    pub time: TimeCurves,
    /// The control points of those time curves: the translation's, then the
    /// rotation's.
    pub time_nodes: Vec<TimeNode>,
    /// The translation curve read through its time curve, sampled over the
    /// clip. Empty while that time curve is the identity, which is when it
    /// would be the curve above.
    pub remapped_translation: Curve,
    /// The swing read through its time curve. Empty while that is the
    /// identity.
    pub remapped_rotation: Curve,
    /// The twist read through the rotation's time curve, sampled beside
    /// `remapped_rotation`.
    pub remapped_twist: TwistCurve,
}
/// Everything one joint's two curves are sampled from.
struct Source<'a> {
    scene: &'a CharacterScene,
    skeleton: usize,
    definition: &'a SkeletonDef,
    joint: usize,
    axes: &'a MainAxes,
    /// The joint's keys in the clip.
    track: &'a JointTrack,
}

impl Source<'_> {
    /// The joint's world transform at `time`.
    fn world(&self, time: f64) -> Option<Mat4> {
        self.scene.joint_world(self.skeleton, self.joint, time)
    }

    /// The parent joint's world transform at `time` — the skeleton's own, for
    /// a root.
    fn parent_world(&self, time: f64) -> Mat4 {
        match usize::try_from(self.definition.parents[self.joint]) {
            Ok(parent) if parent < self.joint => self
                .scene
                .joint_world(self.skeleton, parent, time)
                .unwrap_or(self.definition.to_world),
            _ => self.definition.to_world,
        }
    }
}

/// The joint's two controllers for a pose that has `local` at `joint` under a
/// parent sitting at `parent_world` — what a point carries, for the joint's own
/// point and for every one of its key points.
///
/// R3 is the joint's translation minus its rest translation, in the parent's
/// own coordinates; SO3 is the joint's rotation relative to rest, about the
/// stick the axis rules pick.
pub fn joint_controllers(
    skeleton: &SkeletonDef,
    joint: usize,
    axes: &MainAxes,
    local: JointPose,
    parent_world: Mat4,
) -> Vec<Controller> {
    // Where the joint rests in its parent's frame, and how far the pose is
    // from that.
    let rest = Vec3::from_array(rest_translation(skeleton, joint).map(|value| value as f32));
    let context = Frame::new(
        parent_world.transform_point3(rest),
        Mat3::from_mat4(parent_world),
    );
    let edited = Vec3::from_array(local.translation.map(|value| value as f32)) - rest;
    let stick = stick(skeleton, joint, parent_world, axes);
    vec![
        Controller::r3(context, R3::new(edited)),
        Controller::so3(
            SO3Context::new(stick.linear, stick.axis, stick.scale),
            // The joint's own rotation, relative to rest: identity when the rig
            // has not been touched, so the gizmo shows nothing.
            SO3::new(quat(rest_rotation(skeleton, joint)).conjugate() * quat(local.rotation)),
        ),
    ]
}

/// Everything one joint's two curves are sampled from: the scene, the joint's
/// keys in the clip, and the axis rules. `None` where the skeleton has no such
/// joint, or no clip that animates it.
fn source_of<'a>(
    scene: &'a CharacterScene,
    skeleton: usize,
    joint: usize,
    axes: &'a MainAxes,
) -> Option<Source<'a>> {
    let definition = scene.skeletons.get(skeleton)?;
    if joint >= definition.joints.len() {
        return None;
    }
    // The joint's keys: the clip's slot for it, if the skeleton has a clip and
    // the clip animates this joint.
    let (clip_index, slot) = scene
        .clip_maps
        .get(skeleton)
        .and_then(|map| map.as_ref())
        .and_then(|map| {
            map.joints
                .get(joint)
                .copied()
                .flatten()
                .map(|slot| (map.clip, slot))
        })?;
    let track = scene.clips.get(clip_index)?.tracks.get(slot)?;
    Some(Source {
        scene,
        skeleton,
        definition,
        joint,
        axes,
        track,
    })
}

/// Where the tip of the stick arrow is at `time` — a point on the joint's
/// rotation curve, the way [`build`] samples it.
pub(crate) fn swing_at(
    scene: &CharacterScene,
    skeleton: usize,
    joint: usize,
    axes: &MainAxes,
    arrow: f32,
    dial: f32,
    time: f64,
) -> Option<Vec3> {
    let source = source_of(scene, skeleton, joint, axes)?;
    rotation_sample(&source, arrow, dial, time).map(|sample| sample.swing)
}

/// The squared distance between two points, in f64.
///
/// A handle dragged off the curve can be far from it, and then the squared
/// distance in f32 is too coarse to tell a foot from a point a thousandth of
/// a unit beside it — the difference the projection is looking for.
pub(crate) fn squared_distance(a: Vec3, b: Vec3) -> f64 {
    let (dx, dy, dz) = (
        f64::from(a.x - b.x),
        f64::from(a.y - b.y),
        f64::from(a.z - b.z),
    );
    dx * dx + dy * dy + dz * dz
}

/// How many steps the foot of a projection is refined on the curve itself.
const REFINE_STEPS: usize = 32;

/// The parameter of the point on a curve nearest to `handle`, looking only
/// within `window` of `around`.
///
/// `parameters` and `points` are the sampled curve and `at` evaluates the
/// curve itself at a parameter. The samples are chords, and the foot of the
/// perpendicular on a chord is not quite the foot on the curve — by up to a
/// hundredth of a sample, which is enough to make a handle that is standing
/// still on the curve creep along it. So the polyline finds the foot, and a
/// golden-section search on the curve itself refines it.
pub(crate) fn project_parameter(
    parameters: &[f64],
    points: &[Vec3],
    at: impl Fn(f64) -> Option<Vec3>,
    handle: Vec3,
    around: f64,
    window: f64,
) -> f64 {
    let start = crate::time::project(parameters, points, handle, around, window);
    let (Some(&first), Some(&last)) = (parameters.first(), parameters.last()) else {
        return start;
    };
    if last <= first || !start.is_finite() {
        return start;
    }
    // A sample either side of the polyline's foot, and never out of the
    // neighbourhood or off the curve.
    let index = parameters.partition_point(|parameter| *parameter < start);
    let spacing = match (index.checked_sub(1), parameters.get(index)) {
        (Some(before), Some(after)) => after - parameters[before],
        (Some(before), None) => last - parameters[before],
        (None, Some(after)) => after - first,
        (None, None) => return start,
    };
    let mut low = (start - spacing).max(first).max(around - window.abs());
    let mut high = (start + spacing).min(last).min(around + window.abs());
    if high <= low {
        return start;
    }
    let distance = |parameter: f64| {
        at(parameter).map_or(f64::INFINITY, |point| {
            // In f64: a handle far from the curve has a squared distance so
            // large that f32 cannot see the difference between a foot and a
            // point a thousandth of a unit beside it.
            squared_distance(point, handle)
        })
    };
    const RATIO: f64 = 0.618_033_988_749_894_9;
    let mut left = high - RATIO * (high - low);
    let mut right = low + RATIO * (high - low);
    let mut left_distance = distance(left);
    let mut right_distance = distance(right);
    for _ in 0..REFINE_STEPS {
        if left_distance <= right_distance {
            high = right;
            right = left;
            right_distance = left_distance;
            left = high - RATIO * (high - low);
            left_distance = distance(left);
        } else {
            low = left;
            left = right;
            left_distance = right_distance;
            right = low + RATIO * (high - low);
            right_distance = distance(right);
        }
    }
    let refined = (low + high) * 0.5;
    if distance(refined) <= distance(start) {
        refined
    } else {
        start
    }
}

/// Samples `joint`'s curves over the stretch of the clip that plays, builds the
/// point of every key, and the swing/twist markers of every rotation key.
///
/// `arrow` is how long the controller draws the stick (the rotation curve rides
/// it) and `dial` the radius of its dial (where the twist curve lives).
///
/// `time` is the joint's two time curves. A curve's time curve is seeded the
/// first time that curve is on screen — one control point per key, each at its
/// own time, which is the identity — and is its own from then on.
pub(crate) fn build(
    scene: &CharacterScene,
    skeleton: usize,
    joint: usize,
    axes: &MainAxes,
    arrow: f32,
    dial: f32,
    time: &mut TimeCurves,
) -> JointCurves {
    let empty = JointCurves {
        joint,
        ..JointCurves::default()
    };
    let Some(source) = source_of(scene, skeleton, joint, axes) else {
        return empty;
    };
    // What plays. A clip can carry keys outside it — a stray rest pose before
    // the animation starts — and those are drawn nowhere, or the curve grows a
    // tail to a pose the clip does not play.
    let range = played_range(scene, skeleton, joint);
    let (rotation, twist, markers) = rotation_trail(&source, arrow, dial, range);
    let translation = translation_curve(&source, range);
    // Seeded once, then the control points are the time curve's own: a key
    // that appears later does not renumber them.
    if time.translation.keys.is_empty() {
        time.translation = TimeCurve::seeded(&component_anchors(&source.track.translations, range));
    }
    if time.rotation.keys.is_empty() {
        time.rotation = TimeCurve::seeded(&component_anchors(&source.track.rotations, range));
    }
    let (remapped_rotation, remapped_twist) =
        remapped_rotation(&source, arrow, dial, range, &time.rotation);
    JointCurves {
        joint,
        translation,
        rotation,
        twist,
        nodes: nodes(&source, range),
        markers,
        time: time.clone(),
        time_nodes: time_nodes(&source, arrow, dial, range, time),
        remapped_translation: remapped_translation(&source, range, &time.translation),
        remapped_rotation,
        remapped_twist,
    }
}

/// The stretch of the clip a joint's curves are drawn over: what the stage
/// says plays, cut down to the keys it has. `None` where the skeleton has no
/// clip or the clip does not animate the joint.
pub(crate) fn played_range(
    scene: &CharacterScene,
    skeleton: usize,
    joint: usize,
) -> Option<(f64, f64)> {
    let map = scene.clip_maps.get(skeleton)?.as_ref()?;
    let clip = scene.clips.get(map.clip)?;
    map.joints.get(joint)?.as_ref()?;
    clip.playback_range()
}
/// A component's keys, when they line up with their values and rise: the only
/// shape a curve can be drawn from. `locate` holds anything else at its first
/// value, so there would be no keys to put a point on.
fn usable<V>(keys: &Keys<V>) -> bool {
    keys.times.len() == keys.values.len()
        && keys
            .times
            .iter()
            .enumerate()
            .all(|(index, time)| time.is_finite() && (index == 0 || *time > keys.times[index - 1]))
}

/// The times a curve is sampled at: every key inside the range, and the
/// range's own start and end where they fall between two keys.
fn anchors(times: &[f64], range: Option<(f64, f64)>) -> Vec<f64> {
    let inside = |time: f64| match range {
        Some((start, end)) => time >= start - TIME_EPSILON && time <= end + TIME_EPSILON,
        None => true,
    };
    let kept = times
        .iter()
        .copied()
        .filter(|time| inside(*time))
        .collect::<Vec<_>>();
    let (Some(&first_kept), Some(&last_kept)) = (kept.first(), kept.last()) else {
        return Vec::new();
    };
    let first_time = times[0];
    let last_time = times[times.len() - 1];
    let (start, end) = match range {
        Some((start, end)) => (
            start.clamp(first_time, last_time),
            end.clamp(first_time, last_time),
        ),
        None => (first_time, last_time),
    };
    let mut anchors = Vec::with_capacity(kept.len() + 2);
    if start < first_kept {
        anchors.push(start);
    }
    anchors.extend(kept);
    if end > last_kept {
        anchors.push(end);
    }
    anchors
}

/// The times a component's curve is sampled at: every key inside the range,
/// and the range's own start and end where they fall between two keys. Empty
/// for a component no curve can be drawn from.
fn component_anchors<V>(keys: &Keys<V>, range: Option<(f64, f64)>) -> Vec<f64> {
    if usable(keys) {
        anchors(&keys.times, range)
    } else {
        Vec::new()
    }
}

/// The joint's path over the range: where it is, eight steps a segment.
fn translation_curve(source: &Source<'_>, range: Option<(f64, f64)>) -> Curve {
    let keys = &source.track.translations;
    let mut curve = Curve::default();
    if !usable(keys) {
        return curve;
    }
    let anchors = anchors(&keys.times, range);
    let mut previous: Option<(f64, Vec3)> = None;
    for time in anchors {
        let Some(world) = source.world(time) else {
            return Curve::default();
        };
        let point = world.w_axis.truncate();
        if let Some((from, from_point)) = previous {
            for step in 1..TRANSLATION_STEPS {
                let at = from + (time - from) * step as f64 / TRANSLATION_STEPS as f64;
                if let Some(world) = source.world(at) {
                    curve.parameters.push(at);
                    curve.points.push(world.w_axis.truncate());
                }
            }
            let _ = from_point;
        }
        curve.parameters.push(time);
        curve.points.push(point);
        previous = Some((time, point));
    }
    curve
}
/// The swing and the twist of one moment, and where they hang from.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RotationSample {
    position: Vec3,
    swing: Vec3,
    twist: Vec3,
    angle: f32,
}

/// The swing and the twist at one time, computed the way `agent-editor`'s SO3
/// gizmo draws them: the arrow's tip along the stick, and the dial's marker at
/// the twist angle on the swung frame's dial.
fn rotation_sample(
    source: &Source<'_>,
    arrow: f32,
    dial: f32,
    time: f64,
) -> Option<RotationSample> {
    let local = spline::pose(source.track, time)?;
    let world = source.world(time)?;
    let position = world.w_axis.truncate();
    let stick = stick(
        source.definition,
        source.joint,
        source.parent_world(time),
        source.axes,
    );
    let context = SO3Context::new(stick.linear, stick.axis, stick.scale);
    let data = SO3::new(
        quat(rest_rotation(source.definition, source.joint)).conjugate() * quat(local.rotation),
    );
    let decomposition = data.decompose_in(&context);
    let basis = context.world(data.rotation.normalize());
    let swung = context.align() * decomposition.swing;
    let u = (basis * (swung * Vec3::X)).normalize_or_zero();
    let v = (basis * (swung * Vec3::Y)).normalize_or_zero();
    let angle = decomposition.angle;
    Some(RotationSample {
        position,
        swing: position + stick_direction(world, context.axis) * arrow,
        twist: position + (u * angle.cos() + v * angle.sin()) * dial,
        angle,
    })
}

/// The rotation curves — the swing's trail and the twist's — and the markers of
/// every rotation key. Both trails are sampled at the same times: a segment is
/// cut by how far the stick turns, so a swing reads as an arc.
fn rotation_trail(
    source: &Source<'_>,
    arrow: f32,
    dial: f32,
    range: Option<(f64, f64)>,
) -> (Curve, TwistCurve, Vec<KeyMarkers>) {
    let keys = &source.track.rotations;
    let mut swing = Curve::default();
    let mut twist = TwistCurve::default();
    let mut markers = Vec::new();
    if !usable(keys) {
        return (swing, twist, markers);
    }
    let anchors = anchors(&keys.times, range);
    let keyed = |time: f64| {
        keys.times
            .binary_search_by(|sample| sample.total_cmp(&time))
            .is_ok()
    };
    let push = |swing: &mut Curve, twist: &mut TwistCurve, time: f64, sample: &RotationSample| {
        swing.parameters.push(time);
        swing.points.push(sample.swing);
        twist.points.push(sample.twist);
        twist.angles.push(sample.angle);
    };
    let mut previous: Option<(f64, RotationSample)> = None;
    for time in anchors {
        let Some(sample) = rotation_sample(source, arrow, dial, time) else {
            return (Curve::default(), TwistCurve::default(), Vec::new());
        };
        if let Some((from, from_sample)) = previous {
            let turned = stick_of(from_sample).angle_between(stick_of(sample));
            let count = ((turned / ROTATION_STEP).ceil() as usize)
                .clamp(MIN_ROTATION_STEPS, MAX_ROTATION_STEPS);
            for step in 1..count {
                let at = from + (time - from) * step as f64 / count as f64;
                if let Some(sample) = rotation_sample(source, arrow, dial, at) {
                    push(&mut swing, &mut twist, at, &sample);
                }
            }
        }
        push(&mut swing, &mut twist, time, &sample);
        if keyed(time) {
            markers.push(KeyMarkers {
                time,
                position: sample.position,
                swing: sample.swing,
                twist: sample.twist,
                twist_angle: sample.angle,
            });
        }
        previous = Some((time, sample));
    }
    (swing, twist, markers)
}

/// Which way a rotation sample's stick points: the swing, as a direction.
fn stick_of(sample: RotationSample) -> Vec3 {
    (sample.swing - sample.position).normalize_or_zero()
}

/// The control points of the joint's two time curves, as the editor gets
/// them: one point on the curve at the control point's parameter, carrying the
/// two controllers that edit it.
fn time_nodes(
    source: &Source<'_>,
    arrow: f32,
    dial: f32,
    range: Option<(f64, f64)>,
    time: &TimeCurves,
) -> Vec<TimeNode> {
    let Some((start, end)) = range else {
        return Vec::new();
    };
    // The clock an R1 is drawn as covers the stretch of the clip that plays.
    let context = R1Context::new(start as f32, end as f32);
    let mut nodes = Vec::new();
    for (component, curve) in [
        (TimeComponent::Translation, &time.translation),
        (TimeComponent::Rotation, &time.rotation),
    ] {
        for (index, key) in curve.keys.iter().enumerate() {
            let Some(id) = time_point_id(source.joint, component, index) else {
                continue;
            };
            // On the curve, at the parameter: where the joint is for the
            // translation, where the stick's tip is for the rotation.
            let position = match component {
                TimeComponent::Translation => source
                    .world(key.parameter)
                    .map(|world| world.w_axis.truncate()),
                TimeComponent::Rotation => {
                    rotation_sample(source, arrow, dial, key.parameter).map(|sample| sample.swing)
                }
            };
            let Some(position) = position else {
                continue;
            };
            let mut point = Point::new(
                id,
                TIME_SCHEMA,
                R3::new(position),
                vec![
                    // The parameter. The build puts the handle exactly on the
                    // curve; a drag moves it freely and its projection onto
                    // the curve's neighbourhood is the new parameter.
                    Controller::r3(Frame::new(position, Mat3::IDENTITY), R3::new(Vec3::ZERO)),
                    // The time: when in the clip this control point applies.
                    Controller::r1(context, R1::new(key.time as f32)),
                ],
            );
            // The point reads as a position on the curve; `Tab` gives the time.
            point.current_controller = Index::new(0);
            nodes.push(TimeNode {
                component,
                index,
                time: key.time,
                parameter: key.parameter,
                position,
                point,
            });
        }
    }
    nodes
}

/// The clip times a remapped curve is sampled at: the two ends of the played
/// range, and every control point time between them — where the curve is
/// known, and where its speed changes.
fn remap_times(time: &TimeCurve, range: Option<(f64, f64)>) -> Vec<f64> {
    let Some((start, end)) = range else {
        return Vec::new();
    };
    let mut times = vec![start, end];
    times.extend(
        time.keys
            .iter()
            .map(|key| key.time)
            .filter(|time| *time > start && *time < end),
    );
    times.sort_by(f64::total_cmp);
    times.dedup();
    times
}

/// The mean distance between a curve's anchors: what one key's worth of
/// parameter is.
fn anchor_spacing(anchors: &[f64]) -> f64 {
    match (anchors.first(), anchors.last()) {
        (Some(first), Some(last)) if anchors.len() > 1 => {
            (last - first) / (anchors.len() - 1) as f64
        }
        _ => 0.0,
    }
}

/// How finely a stretch of a remapped curve is cut: as many steps as the
/// original curve takes over the parameters the stretch covers, and never
/// fewer than it takes over one key.
fn remap_steps(time: &TimeCurve, from: f64, to: f64, spacing: f64, steps: usize) -> usize {
    let covered = (time.at(to) - time.at(from)).abs();
    if !spacing.is_finite() || spacing <= 0.0 || !covered.is_finite() {
        return steps;
    }
    ((covered / spacing * steps as f64).ceil() as usize).clamp(steps, MAX_ROTATION_STEPS)
}

/// The translation curve read through its time curve: where the joint is at
/// each clip time, which is where it was at the parameter the time curve
/// names. Empty while the time curve is the identity — the curve itself is
/// then the remapped one, and drawing it twice would be drawing it twice.
fn remapped_translation(source: &Source<'_>, range: Option<(f64, f64)>, time: &TimeCurve) -> Curve {
    let mut curve = Curve::default();
    if time.is_identity() {
        return curve;
    }
    let anchors = component_anchors(&source.track.translations, range);
    if anchors.is_empty() {
        return curve;
    }
    let spacing = anchor_spacing(&anchors);
    let mut previous: Option<f64> = None;
    for at in remap_times(time, range) {
        if let Some(from) = previous {
            let count = remap_steps(time, from, at, spacing, TRANSLATION_STEPS);
            for step in 1..count {
                let between = from + (at - from) * step as f64 / count as f64;
                let parameter = time.at(between);
                if let Some(world) = source.world(parameter) {
                    curve.parameters.push(parameter);
                    curve.points.push(world.w_axis.truncate());
                }
            }
        }
        let parameter = time.at(at);
        if let Some(world) = source.world(parameter) {
            curve.parameters.push(parameter);
            curve.points.push(world.w_axis.truncate());
        }
        previous = Some(at);
    }
    curve
}

/// The swing and the twist read through the rotation's time curve. Empty
/// while that time curve is the identity.
fn remapped_rotation(
    source: &Source<'_>,
    arrow: f32,
    dial: f32,
    range: Option<(f64, f64)>,
    time: &TimeCurve,
) -> (Curve, TwistCurve) {
    let mut swing = Curve::default();
    let mut twist = TwistCurve::default();
    if time.is_identity() {
        return (swing, twist);
    }
    let anchors = component_anchors(&source.track.rotations, range);
    if anchors.is_empty() {
        return (swing, twist);
    }
    let spacing = anchor_spacing(&anchors);
    let push = |swing: &mut Curve, twist: &mut TwistCurve, time: f64, sample: &RotationSample| {
        swing.parameters.push(time);
        swing.points.push(sample.swing);
        twist.points.push(sample.twist);
        twist.angles.push(sample.angle);
    };
    let mut previous: Option<(f64, RotationSample)> = None;
    for at in remap_times(time, range) {
        let parameter = time.at(at);
        let Some(sample) = rotation_sample(source, arrow, dial, parameter) else {
            return (Curve::default(), TwistCurve::default());
        };
        if let Some((from, from_sample)) = previous {
            let turned = stick_of(from_sample).angle_between(stick_of(sample));
            let steps = ((turned / ROTATION_STEP).ceil() as usize)
                .clamp(MIN_ROTATION_STEPS, MAX_ROTATION_STEPS);
            let count = remap_steps(time, from, at, spacing, steps);
            for step in 1..count {
                let between = from + (at - from) * step as f64 / count as f64;
                let parameter = time.at(between);
                if let Some(sample) = rotation_sample(source, arrow, dial, parameter) {
                    push(&mut swing, &mut twist, parameter, &sample);
                }
            }
        }
        push(&mut swing, &mut twist, parameter, &sample);
        previous = Some((at, sample));
    }
    (swing, twist)
}
/// The point of every key time: the joint's position there, and its two
/// controllers read at that time.
fn nodes(source: &Source<'_>, range: Option<(f64, f64)>) -> Vec<CurveNode> {
    let mut nodes = Vec::new();
    for (key, time) in key_times(source.track, range).into_iter().enumerate() {
        let Some(id) = node_point_id(source.joint, key) else {
            continue;
        };
        let Some(world) = source.world(time) else {
            continue;
        };
        let Some(local) = spline::pose(source.track, time) else {
            continue;
        };
        let position = world.w_axis.truncate();
        let mut point = Point::new(
            id,
            KEY_SCHEMA,
            R3::new(position),
            joint_controllers(
                source.definition,
                source.joint,
                source.axes,
                local,
                source.parent_world(time),
            ),
        );
        // The point reads as a position point; `Tab` gives the rotation.
        point.current_controller = Index::new(0);
        nodes.push(CurveNode {
            time,
            position,
            point,
        });
    }
    nodes
}

/// What an SO3 controller is read in: the joint's rest basis in the world, and
/// the stick in the joint's own local space.
///
/// `linear` is everything the joint cannot edit — the parent chain and its
/// rest rotation — and `scale` is the joint's own local scale, kept apart on
/// purpose: the edited rotation goes *between* them, because a joint turns its
/// own scale with it. `axis` is the one thing no matrix can say: where the bone
/// points in the joint's own coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stick {
    pub linear: Mat3,
    pub scale: Mat3,
    pub axis: Vec3,
}

/// The joint's stick for a pose in which its parent sits at `parent_world`.
pub(crate) fn stick(
    skeleton: &SkeletonDef,
    joint: usize,
    parent_world: Mat4,
    axes: &MainAxes,
) -> Stick {
    let rest = JointPose::from_matrix(skeleton.rest_local[joint]);
    Stick {
        linear: Mat3::from_mat4(parent_world) * Mat3::from_quat(quat(rest.rotation)),
        scale: Mat3::from_diagonal(Vec3::from_array(rest.scale.map(|value| value as f32))),
        axis: stick_axis(skeleton, joint, axes),
    }
}

/// The stick's direction in the joint's own space. The rule names a world
/// direction in the bind pose; the controller needs it in the joint's own
/// space, which is the bind basis inverted. A joint with no bone to follow
/// keeps its own Z.
pub(crate) fn stick_axis(skeleton: &SkeletonDef, joint: usize, axes: &MainAxes) -> Vec3 {
    let bind = Mat3::from_mat4(skeleton.to_world * skeleton.bind[joint]);
    match axes.axis(skeleton, joint) {
        Some(direction)
            if direction.length_squared() > 1.0e-8 && bind.determinant().abs() > 1.0e-9 =>
        {
            (bind.inverse() * direction).normalize_or_zero()
        }
        _ => Vec3::Z,
    }
}

/// Where the stick points in the world for a joint world matrix: the same
/// vector the SO3 gizmo draws as its arrow.
fn stick_direction(world: Mat4, axis: Vec3) -> Vec3 {
    (Mat3::from_mat4(world) * axis).normalize_or_zero()
}

/// A joint's rest rotation — the zero the SO3 controller edits around.
pub(crate) fn rest_rotation(skeleton: &SkeletonDef, joint: usize) -> [f64; 4] {
    skeleton
        .rest_local
        .get(joint)
        .map(|matrix| JointPose::from_matrix(*matrix).rotation)
        .unwrap_or([1.0, 0.0, 0.0, 0.0])
}

/// A joint's rest translation, in its parent's coordinates — the zero the R3
/// controller edits around.
pub(crate) fn rest_translation(skeleton: &SkeletonDef, joint: usize) -> [f64; 3] {
    skeleton
        .rest_local
        .get(joint)
        .map(|matrix| JointPose::from_matrix(*matrix).translation)
        .unwrap_or([0.0; 3])
}

/// USD's `(w, x, y, z)` quaternion as a glam one.
pub(crate) fn quat(rotation: [f64; 4]) -> Quat {
    let [w, x, y, z] = rotation;
    Quat::from_xyzw(x as f32, y as f32, z as f32, w as f32).normalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_ids_say_what_they_name_and_stay_out_of_the_joints_way() {
        for (joint, key) in [
            (0, 0),
            (1, 0),
            (65, 29),
            (MAX_ENCODED_JOINT, MAX_ENCODED_KEY),
        ] {
            let id = node_point_id(joint, key).expect("encodable");
            assert_eq!(curve_node_of(id), Some((joint, key)));
            assert_eq!(joint_of(id), Some(joint));
        }
        // A joint's own point is its index plus one, and never reads as a key.
        for joint in [0u32, 1, 65, 1000] {
            let id = PointId::new(joint + 1);
            assert_eq!(curve_node_of(id), None);
            assert_eq!(joint_of(id), Some(joint as usize));
        }
        assert_eq!(joint_of(PointId::new(0)), None, "no point has id zero");
        assert_eq!(node_point_id(MAX_ENCODED_JOINT + 1, 0), None);
        assert_eq!(node_point_id(0, MAX_ENCODED_KEY + 1), None);
        // The joint's top bit sits well under the flags: it must not be
        // mistaken for one, and two joints never share an id.
        let top = node_point_id(MAX_ENCODED_JOINT, 0).unwrap();
        assert_eq!(curve_node_of(top), Some((MAX_ENCODED_JOINT, 0)));
        assert_ne!(node_point_id(3, 7), node_point_id(4, 7));
        assert_ne!(node_point_id(3, 7), node_point_id(3, 8));
        // Every curve point's id is a point's, not a switch's.
        assert!(top.0 < agent_editor::SWITCH_BASE);
    }

    #[test]
    fn time_ids_say_which_curve_and_which_control_point() {
        for joint in [0usize, 1, 65, MAX_ENCODED_JOINT] {
            for index in [0usize, 1, 29, MAX_ENCODED_KEY] {
                for component in [TimeComponent::Translation, TimeComponent::Rotation] {
                    let id = time_point_id(joint, component, index).expect("encodable");
                    assert_eq!(time_node_of(id), Some((joint, component, index)));
                    assert_eq!(joint_of(id), Some(joint));
                    assert!(id.0 < agent_editor::SWITCH_BASE);
                    // A time control point is never a key, and a key never a
                    // time control point.
                    assert_eq!(curve_node_of(id), None);
                    assert_eq!(time_node_of(node_point_id(joint, index).unwrap()), None);
                }
            }
        }
        // The two curves' control points never share an id.
        let translation = time_point_id(3, TimeComponent::Translation, 7).unwrap();
        let rotation = time_point_id(3, TimeComponent::Rotation, 7).unwrap();
        assert_ne!(translation, rotation);
        assert_ne!(translation, node_point_id(3, 7).unwrap());
        // A joint's own point is not a time control point either.
        assert_eq!(time_node_of(PointId::new(4)), None);
        assert_eq!(
            time_point_id(MAX_ENCODED_JOINT + 1, TimeComponent::Rotation, 0),
            None
        );
        assert_eq!(
            time_point_id(0, TimeComponent::Rotation, MAX_ENCODED_KEY + 1),
            None
        );
    }
}
