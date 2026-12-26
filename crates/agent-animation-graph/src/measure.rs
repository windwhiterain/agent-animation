//! Numbers over a stretch of an animation: what a picture cannot tell an agent.

use agent_usd::CharacterScene;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::animation::Animation;
use crate::node::GraphError;
use crate::rig::Rig;

/// One thing to measure, at every time asked for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "measure", rename_all = "snake_case")]
pub enum Measure {
    /// How far a joint is from a world position: how far a foot slipped from
    /// where it was planted, how far an effector fell short of its target.
    Distance { joint: String, to: [f32; 3] },
    /// How high a joint is above a ground level.
    Height { joint: String, ground: f32 },
    /// How far two joints are from each other.
    Between { a: String, b: String },
    /// The angle at `b` between the bones to `a` and to `c`, in degrees. A
    /// knee's flexion is 180° minus it.
    Angle { a: String, b: String, c: String },
    /// A blend shape channel's weight: the number a `blendshape` node wrote,
    /// or the one the clip's rest sample carries.
    Weight { channel: String },
}

/// One measure's samples, and the least and greatest of them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Measurement {
    pub measure: Measure,
    pub samples: Vec<(f64, f32)>,
    pub min: Option<f32>,
    pub max: Option<f32>,
}

/// Measure `animation` at every one of `times`.
pub fn measure(
    rig: &Rig,
    animation: &Animation,
    measure: &Measure,
    times: &[f64],
) -> Result<Measurement, GraphError> {
    let joint = |name: &str| {
        rig.joint(name)
            .ok_or_else(|| GraphError::UnknownJoint(name.to_owned()))
    };
    let probe = match measure {
        Measure::Distance { joint: name, to } => Probe::Distance {
            joint: joint(name)?,
            to: Vec3::from_array(*to),
        },
        Measure::Height {
            joint: name,
            ground,
        } => Probe::Height {
            joint: joint(name)?,
            ground: *ground,
        },
        Measure::Between { a, b } => Probe::Between {
            a: joint(a)?,
            b: joint(b)?,
        },
        Measure::Angle { a, b, c } => Probe::Angle {
            a: joint(a)?,
            b: joint(b)?,
            c: joint(c)?,
        },
        Measure::Weight { channel: name } => Probe::Weight {
            channel: rig
                .channel(name)
                .ok_or_else(|| GraphError::UnknownChannel(name.to_owned()))?,
        },
    };
    let mut samples = Vec::with_capacity(times.len());
    for &time in times {
        let pose = animation.pose(rig, time);
        let at = |joint: usize| pose.world[joint].w_axis.truncate();
        let value = match &probe {
            Probe::Distance { joint, to } => at(*joint).distance(*to),
            Probe::Height { joint, ground } => at(*joint).z - ground,
            Probe::Between { a, b } => at(*a).distance(at(*b)),
            Probe::Angle { a, b, c } => (at(*a) - at(*b))
                .angle_between(at(*c) - at(*b))
                .to_degrees(),
            Probe::Weight { channel } => animation.channel(*channel, time),
        };
        samples.push((time, value));
    }
    let min = samples.iter().map(|(_, value)| *value).reduce(f32::min);
    let max = samples.iter().map(|(_, value)| *value).reduce(f32::max);
    Ok(Measurement {
        measure: measure.clone(),
        samples,
        min,
        max,
    })
}

/// A measure with its joints looked up.
enum Probe {
    Distance { joint: usize, to: Vec3 },
    Height { joint: usize, ground: f32 },
    Between { a: usize, b: usize },
    Angle { a: usize, b: usize, c: usize },
    Weight { channel: usize },
}

/// The lowest skinned point of a skeleton at `time`: the ground its feet are
/// on. A mesh that is not skinned is left out.
pub fn ground(scene: &CharacterScene, skeleton: usize, time: f64) -> f32 {
    let pose = scene.evaluate(skeleton, time);
    let mut ground = f32::INFINITY;
    for mesh in &scene.meshes {
        // A stage with more than one skeleton has meshes bound to each; only
        // this skeleton's meshes can be skinned by its pose.
        if mesh.skin.skeleton != skeleton {
            continue;
        }
        let influences = mesh.skin.influences as usize;
        if influences == 0 {
            continue;
        }
        let rows = mesh
            .skin
            .joint_indices
            .chunks(influences)
            .zip(mesh.skin.joint_weights.chunks(influences));
        for (point, (indices, weights)) in mesh.positions.iter().zip(rows) {
            let point = mesh.skin.geom_bind * Vec3::from_array(*point).extend(1.0);
            let mut skinned = glam::Vec4::ZERO;
            let mut total = 0.0;
            for (joint, weight) in indices.iter().zip(weights) {
                skinned += pose.skinning[*joint as usize] * point * *weight;
                total += *weight;
            }
            if total > 0.0 {
                ground = ground.min(skinned.z / total);
            }
        }
    }
    ground
}
