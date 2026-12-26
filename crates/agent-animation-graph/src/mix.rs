//! The timeline: cuts of clips placed on one clock and blended into one clip.
//!
//! A `mix` node is the editor, not a step: an animation is a clip — curves of
//! value against parameter, with no time of their own and no opacity — and
//! where a clip plays, how fast, and what it fades over is this node's work.
//! Its inputs are clips; each cut takes a stretch `[from, to]` of one input,
//! places it at `at` on the output clock (optionally stretched), and is laid
//! over what is already composed, in the order the cuts are written. The first
//! input is what plays wherever no cut covers the time.
//!
//! A cut is a hard replacement over its span unless it carries a `blend`
//! window: an output-time window across which its weight rises from 0 to 1
//! over whatever is under it — the transition of an editor, and the same
//! window on the cut placed after it is how one cut hands back to the clip
//! beneath.

use agent_usd::JointPose;

use crate::animation::{Animation, TIME_EPSILON};
use crate::config::{BlendConfig, Ease, MixClipConfig};
use crate::controllers::Controllers;
use crate::delta::Delta;
use crate::graph::Flow;
use crate::node::GraphError;
use crate::rig::Rig;
use crate::solve::{quat, usd};

/// Where one cut sits on the output clock, resolved against the clip it takes:
/// everything about a cut that is not its samples.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CutTime {
    /// The input this cut takes from, one of the mix's `inputs`.
    pub input: String,
    from: f64,
    to: f64,
    at: f64,
    /// Output time per input time: 1 plays the cut as it was, 2 halves its
    /// speed, 0.5 doubles it.
    stretch: f64,
    /// The output-time window `[w0, w1]` the cut eases in across, and how.
    blend: Option<(f64, f64, Ease)>,
}

impl CutTime {
    /// The output time the cut ends at.
    fn end(&self) -> f64 {
        self.at + (self.to - self.from) * self.stretch
    }

    /// How much of this cut shows at an output time: nothing outside its span,
    /// and eased up from 0 to 1 across its blend window inside it.
    pub(crate) fn weight(&self, time: f64) -> f64 {
        if time < self.at - TIME_EPSILON || time > self.end() + TIME_EPSILON {
            return 0.0;
        }
        let Some((w0, w1, ease)) = self.blend else {
            return 1.0;
        };
        if time <= w0 {
            0.0
        } else if time >= w1 {
            1.0
        } else {
            ease.ease((time - w0) / (w1 - w0))
        }
    }

    /// The time in the clip this cut came from that an output time reads.
    pub(crate) fn source_time(&self, time: f64) -> f64 {
        self.from + (time - self.at) / self.stretch
    }
}

/// One cut, resolved against the clip it takes.
struct Cut<'a> {
    flow: &'a Flow,
    time: CutTime,
}

/// Where every cut sits on the clock, against the clip ranges `range_of` names
/// (a cut that names no `from`/`to` takes the whole stretch of its clip) and
/// the first time the clock samples at.
pub(crate) fn cut_times(
    ids: &[String],
    clips: &[MixClipConfig],
    range_of: &mut dyn FnMut(&str) -> Result<(f64, f64), GraphError>,
    clock_first: f64,
) -> Result<Vec<CutTime>, GraphError> {
    let mut times: Vec<CutTime> = Vec::with_capacity(clips.len());
    for clip in clips {
        if !ids.iter().any(|id| *id == clip.input) {
            return Err(GraphError::Config(format!(
                "a mix cut names input {} which is not one of the mix's inputs",
                clip.input
            )));
        }
        let range = range_of(&clip.input)?;
        let from = clip.from.unwrap_or(range.0);
        let to = clip.to.unwrap_or(range.1);
        if !(from.is_finite() && to.is_finite()) || to <= from + TIME_EPSILON {
            return Err(GraphError::Config(format!(
                "a cut of {} must run forward: from {from} to {to}",
                clip.input
            )));
        }
        let stretch = match (clip.stretch, clip.duration) {
            (Some(_), Some(_)) => {
                return Err(GraphError::Config(format!(
                    "a cut of {} takes stretch or duration, not both",
                    clip.input
                )));
            }
            (None, None) => 1.0,
            (Some(stretch), None) => stretch,
            (None, Some(duration)) => duration / (to - from),
        };
        if !(stretch.is_finite() && stretch > 0.0) {
            return Err(GraphError::Config(format!(
                "a cut of {} needs a positive stretch, got {stretch}",
                clip.input
            )));
        }
        let at = clip.at.unwrap_or_else(|| {
            times
                .last()
                .map(|cut: &CutTime| cut.end())
                .unwrap_or(clock_first)
        });
        if !at.is_finite() {
            return Err(GraphError::Config(format!(
                "a cut of {} sits at a non-finite time",
                clip.input
            )));
        }
        let blend = match &clip.blend {
            None => None,
            Some(BlendConfig::Window([w0, w1])) => Some((*w0, *w1, Ease::Smooth)),
            Some(BlendConfig::Shape { from, to, ease }) => Some((*from, *to, *ease)),
        };
        if let Some((w0, w1, _)) = blend {
            if !(w0.is_finite() && w1.is_finite()) || w1 <= w0 + TIME_EPSILON {
                return Err(GraphError::Config(format!(
                    "a blend window of {} must rise: from {w0} to {w1}",
                    clip.input
                )));
            }
        }
        times.push(CutTime {
            input: clip.input.clone(),
            from,
            to,
            at,
            stretch,
            blend,
        });
    }
    Ok(times)
}

/// The stretch the cuts cover: from the earliest one's start to the latest
/// one's end.
pub(crate) fn hull(times: &[CutTime]) -> Option<(f64, f64)> {
    times.iter().fold(None, |span, cut| {
        let (start, end) = (cut.at, cut.end());
        Some(match span {
            Some((first, last)) => (first.min(start), last.max(end)),
            None => (start, end),
        })
    })
}

/// The stretch a mix covers, from the clip ranges alone: the span it hands on,
/// worked out without composing it.
pub(crate) fn mix_span(
    ids: &[String],
    clips: &[MixClipConfig],
    range_of: &mut dyn FnMut(&str) -> Result<(f64, f64), GraphError>,
    clock_first: f64,
) -> Result<Option<(f64, f64)>, GraphError> {
    Ok(hull(&cut_times(ids, clips, range_of, clock_first)?))
}

/// Mix the cuts of `sources` (parallel to `ids`) over `base` (the first
/// input), sampling the output at `wanted` — the times asked for, a subset of
/// the clock `clock` the cuts are laid on when a few times are answered on
/// their own (`Graph::compose_at`).
///
/// The output is a clip of its own: every joint and every channel keyed at
/// every sampled time of the stretch its cuts cover — from the earliest cut's
/// start to the latest one's end — and no controllers, since a handle a branch
/// handed on means nothing once the clips are cut together. The stretch is the
/// flow's `span`: a node after the mix reads only those times, so a stretch
/// cut out of a clip can be solved on its own and cut back in by another mix.
pub(crate) fn mix(
    base: &Flow,
    ids: &[String],
    clips: &[MixClipConfig],
    sources: &[&Flow],
    clock: &[f64],
    wanted: &[f64],
) -> Result<Flow, GraphError> {
    let rig = &base.rig;
    for flow in sources {
        same_rig(rig, &flow.rig).map_err(GraphError::Config)?;
    }
    let clock_first = clock.first().copied().unwrap_or(0.0);
    let mut range_of = |name: &str| -> Result<(f64, f64), GraphError> {
        let index = ids.iter().position(|id| id == name).ok_or_else(|| {
            GraphError::Config(format!(
                "a mix cut names input {name} which is not one of the mix's inputs"
            ))
        })?;
        clip_range(name, &sources[index].animation)
    };
    let times = cut_times(ids, clips, &mut range_of, clock_first)?;
    let Some(span) = hull(&times) else {
        return Ok(Flow {
            span: None,
            ..base.clone()
        });
    };
    let cuts: Vec<Cut<'_>> = times
        .into_iter()
        .map(|time| {
            let index = ids.iter().position(|id| *id == time.input).unwrap_or(0);
            Cut {
                flow: sources[index],
                time,
            }
        })
        .collect();
    let sampled: Vec<f64> = wanted
        .iter()
        .copied()
        .filter(|time| *time >= span.0 - TIME_EPSILON && *time <= span.1 + TIME_EPSILON)
        .collect();
    if sampled.is_empty() {
        return Err(GraphError::Config(format!(
            "a mix over {}..{} samples no time",
            span.0, span.1
        )));
    }
    let joints = rig.skeleton().joints.len();
    let channels = base.animation.channel_tracks().len();
    let mut delta = Delta::new();
    for &time in &sampled {
        let mut poses = (0..joints)
            .map(|joint| base.animation.local(rig, joint, time))
            .collect::<Vec<_>>();
        let mut weights = (0..channels)
            .map(|channel| base.animation.channel(channel, time))
            .collect::<Vec<_>>();
        for cut in &cuts {
            let shown = cut.time.weight(time);
            if shown <= 0.0 {
                continue;
            }
            let at = cut.time.source_time(time);
            for (joint, pose) in poses.iter_mut().enumerate() {
                *pose = blend(*pose, cut.flow.animation.local(rig, joint, at), shown);
            }
            let named = cut.flow.animation.channel_tracks().len();
            for (channel, weight) in weights.iter_mut().enumerate() {
                if channel < named {
                    let value = cut.flow.animation.channel(channel, at);
                    *weight += (value - *weight) * shown as f32;
                }
            }
        }
        for (joint, pose) in poses.iter().enumerate() {
            delta.key_pose(joint, time, *pose);
        }
        for (channel, weight) in weights.iter().enumerate() {
            delta.key_channel(channel, time, *weight);
        }
    }
    let mut animation = base.animation.clone();
    animation.apply_operation(&delta, &sampled, None, true);
    animation.set_range(Some(span));
    Ok(Flow {
        scene: base.scene.clone(),
        skeleton: base.skeleton,
        rig: base.rig.clone(),
        animation,
        unplaced: base.unplaced.clone(),
        controllers: Controllers::default(),
        parts: base.parts.clone(),
        span: Some(span),
    })
}

/// The stretch of an input's clip a cut takes when it names no `from`/`to`:
/// the clip's playback range, or the times its keys hold.
fn clip_range(input: &str, animation: &Animation) -> Result<(f64, f64), GraphError> {
    if let Some(range) = animation.range() {
        return Ok(range);
    }
    let keys = animation.key_times();
    match (keys.first(), keys.last()) {
        (Some(first), Some(last)) if *last > *first + TIME_EPSILON => Ok((*first, *last)),
        _ => Err(GraphError::Config(format!(
            "a mix cut of {input} names no from/to and that clip has no stretch to cut"
        ))),
    }
}

/// The pose of a joint part way from `under` to `over`: positions and scales
/// lerp, rotations slerp the short way round.
fn blend(under: JointPose, over: JointPose, weight: f64) -> JointPose {
    if weight >= 1.0 {
        return over;
    }
    let a = quat(under.rotation);
    let mut b = quat(over.rotation);
    if a.dot(b) < 0.0 {
        b = -b;
    }
    JointPose {
        translation: lerp(under.translation, over.translation, weight),
        rotation: usd(a.slerp(b, weight as f32).normalize()),
        scale: lerp(under.scale, over.scale, weight),
    }
}

fn lerp(from: [f64; 3], to: [f64; 3], weight: f64) -> [f64; 3] {
    [
        from[0] + (to[0] - from[0]) * weight,
        from[1] + (to[1] - from[1]) * weight,
        from[2] + (to[2] - from[2]) * weight,
    ]
}

/// Two flows can be cut together when they are the same rig — the same joints
/// in the same hierarchy. Two characters are `merge`d first, and then their
/// cuts are on one rig.
fn same_rig(left: &Rig, right: &Rig) -> Result<(), String> {
    let a = left.skeleton();
    let b = right.skeleton();
    if a.joints == b.joints && a.parents == b.parents {
        Ok(())
    } else {
        Err(format!(
            "a mix cuts clips of one rig: {} joints of {} do not match {} joints of {}; merge \
             characters first",
            b.joints.len(),
            b.path,
            a.joints.len(),
            a.path
        ))
    }
}
