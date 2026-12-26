//! Where a merged flow's joints came from.
//!
//! A flow built by `merge` is one rig for the solver, but its joints are still
//! the joints of the imported characters, in the order the merges
//! concatenated them. A [`Part`] records one imported character's slice of
//! that rig: which `import` node and asset it came from, its skeleton prim
//! path, its joint range, the transform folded into its roots, and the blend
//! shape channels of its own clip. `run --out` uses the parts to write every
//! character's animation back into that character's own skeleton and clip.

use agent_usd::{JointTrack, Keys};
use glam::Mat4;

use crate::animation::Animation;
use crate::graph::Flow;
use crate::merge::fold_track;

/// One imported character inside a flow.
#[derive(Clone, Debug)]
pub struct Part {
    /// The `import` node's id: also the qualified-name prefix (`b:Hips`) and
    /// the top-level prim name an extra character is copied under.
    pub id: String,
    /// The asset the import opened.
    pub asset: String,
    /// The skeleton prim path inside that asset.
    pub skeleton: String,
    /// The first joint of this part in the flow's skeleton.
    pub joint_offset: usize,
    /// How many joints the part's skeleton has.
    pub joint_count: usize,
    /// The transform left-multiplied onto this part's roots to place it in the
    /// flow's skeleton frame (`flow.to_world^-1 * asset.to_world`);
    /// `Mat4::IDENTITY` for a single import or an unchanged first input.
    pub fold: Mat4,
    /// The blend shape channels of this part's own clip, in its clip's order.
    pub channels: Vec<String>,
}

impl Flow {
    /// The imported characters this flow's skeleton is made of.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// The animation of one part, in that part's own skeleton joint order and
    /// with its roots un-folded back into its asset's frame, so it can be
    /// written into the part's own clip.
    pub fn part_animation(&self, index: usize) -> Option<Animation> {
        let part = self.parts.get(index)?;
        let definition = self.rig.skeleton();
        let mut tracks = Vec::with_capacity(part.joint_count);
        let mut meta = crate::animation::AnimationMeta::default();
        for local in 0..part.joint_count {
            let global = part.joint_offset + local;
            let mut track: JointTrack = self
                .animation
                .tracks()
                .get(global)
                .cloned()
                .unwrap_or_default();
            let root = definition.parents.get(global).copied().unwrap_or(-1) < 0;
            if root && part.fold != Mat4::IDENTITY {
                track = fold_track(&track, part.fold.inverse());
            }
            tracks.push(track);
            meta.time_curves.push(
                self.animation
                    .meta
                    .time_curves
                    .get(global)
                    .cloned()
                    .unwrap_or_default(),
            );
            meta.origins.push(
                self.animation
                    .meta
                    .origins
                    .get(global)
                    .copied()
                    .unwrap_or_default(),
            );
        }
        let mut channels = Vec::with_capacity(part.channels.len());
        for name in &part.channels {
            let channel = self.rig.channel(name);
            channels.push(
                channel
                    .and_then(|channel| self.animation.channel_tracks().get(channel).cloned())
                    .unwrap_or_else(|| Keys::constant(0.0)),
            );
            meta.channel_time_curves.push(
                channel
                    .and_then(|channel| {
                        self.animation
                            .meta
                            .channel_time_curves
                            .get(channel)
                            .cloned()
                    })
                    .unwrap_or_default(),
            );
            meta.channel_origins.push(
                channel
                    .and_then(|channel| self.animation.meta.channel_origins.get(channel).copied())
                    .unwrap_or_default(),
            );
        }
        Some(Animation::from_parts(
            tracks,
            channels,
            self.animation.range(),
            meta,
        ))
    }
}
