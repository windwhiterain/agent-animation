//! The rig a graph works on: one skeleton, its axis rules, and the controllers
//! a joint has at a pose.

use std::collections::HashMap;

use agent_animation::{FaceAliases, MainAxes, joint_controllers};
use agent_editor::Controller;
use agent_usd::{CharacterScene, JointPose, SkeletonDef};
use glam::{Mat4, Vec3};

/// The first skeleton the stage animates: the one a graph is written against.
pub fn animated_skeleton(scene: &CharacterScene) -> Option<usize> {
    scene
        .skeletons
        .iter()
        .position(|skeleton| skeleton.clip.is_some())
}

/// A skeleton, the axis rules that say which way each joint's stick points,
/// and the blend shape channels its clip speaks.
#[derive(Clone, Debug)]
pub struct Rig {
    skeleton: SkeletonDef,
    axes: MainAxes,
    face: FaceAliases,
    channels: Vec<String>,
    paths: HashMap<String, usize>,
    short: HashMap<String, usize>,
    /// Qualified names (`import_id:joint path` and `import_id:short`), which
    /// disambiguate the parts of a merged rig whose joint names collide.
    qualified: HashMap<String, usize>,
}

impl Rig {
    pub fn new(skeleton: SkeletonDef, axes: MainAxes) -> Self {
        let mut paths = HashMap::new();
        let mut short = HashMap::new();
        for (index, name) in skeleton.joints.iter().enumerate() {
            // The first joint carrying a name is the one an unqualified name
            // resolves to, the same rule `short` follows: a merged rig may
            // repeat a name from a second part, which `id:name` addresses.
            paths.entry(name.clone()).or_insert(index);
            // The first joint whose last path component is this name, which is
            // the one `SkeletonDef::joint_index` answers with.
            short
                .entry(name.rsplit('/').next().unwrap_or(name).to_owned())
                .or_insert(index);
        }
        Self {
            skeleton,
            axes,
            face: FaceAliases::default(),
            channels: Vec::new(),
            paths,
            short,
            qualified: HashMap::new(),
        }
    }

    /// Add the qualified names of every part: `id:joint` and `id:short` resolve
    /// to the part's joint, so two parts sharing a joint name can both be
    /// addressed.
    pub fn with_parts(mut self, parts: &[crate::part::Part]) -> Self {
        for part in parts {
            for local in 0..part.joint_count {
                let global = part.joint_offset + local;
                let Some(name) = self.skeleton.joints.get(global) else {
                    continue;
                };
                self.qualified
                    .insert(format!("{}:{name}", part.id), global);
                let short = name.rsplit('/').next().unwrap_or(name);
                self.qualified
                    .entry(format!("{}:{short}", part.id))
                    .or_insert(global);
            }
        }
        self
    }

    /// The same rig with the blend shape channels its clip speaks, in the
    /// order a weight is indexed by.
    pub fn with_channels(mut self, channels: Vec<String>) -> Self {
        self.channels = channels;
        self
    }

    /// The same rig with the asset's face alias table: the short names a key
    /// may be written in, and the channels each drives.
    pub fn with_face(mut self, face: FaceAliases) -> Self {
        self.face = face;
        self
    }

    pub fn skeleton(&self) -> &SkeletonDef {
        &self.skeleton
    }

    pub fn axes(&self) -> &MainAxes {
        &self.axes
    }

    /// The asset's face alias table.
    pub fn face(&self) -> &FaceAliases {
        &self.face
    }

    /// The blend shape channels the rig's clip speaks, in the order a weight
    /// is indexed by.
    pub fn channels(&self) -> &[String] {
        &self.channels
    }

    /// The index of a blend shape channel, by its full name.
    pub fn channel(&self, name: &str) -> Option<usize> {
        self.channels.iter().position(|channel| channel == name)
    }

    /// A channel's name.
    pub fn channel_name(&self, channel: usize) -> &str {
        self.channels
            .get(channel)
            .map(String::as_str)
            .unwrap_or("#?")
    }

    /// The index of a joint named by its path, by a part-qualified name
    /// (`id:joint`), or by the last component of it.
    pub fn joint(&self, name: &str) -> Option<usize> {
        self.paths
            .get(name)
            .or_else(|| self.qualified.get(name))
            .or_else(|| self.short.get(name))
            .copied()
    }

    /// A joint's path.
    pub fn name(&self, joint: usize) -> &str {
        self.skeleton
            .joints
            .get(joint)
            .map(String::as_str)
            .unwrap_or("#?")
    }

    /// A joint's rest pose: where it falls when nothing drives it.
    pub fn rest(&self, joint: usize) -> JointPose {
        self.skeleton
            .rest_local
            .get(joint)
            .map(|matrix| JointPose::from_matrix(*matrix))
            .unwrap_or(JointPose::IDENTITY)
    }

    /// The turn a joint's pose is turned by from its rest pose, as the vector
    /// of that turn in the joint's own frame: the quantity a joint's own
    /// limits are measured in.
    pub fn rest_turn(&self, joint: usize, rotation: [f64; 4]) -> Vec3 {
        let rest = crate::solve::quat(self.rest(joint).rotation);
        crate::solve::rotation_vector(rest.conjugate() * crate::solve::quat(rotation))
    }

    /// The axis a joint's swing-twist split is taken about, in the joint's own
    /// frame: the joint's stick — the direction its bone follows.
    pub fn twist_axis(&self, joint: usize, local: &[JointPose], world: &[Mat4]) -> Vec3 {
        let parent_world = match usize::try_from(self.skeleton().parents[joint]) {
            Ok(parent) if parent < joint => world[parent],
            _ => self.skeleton().to_world,
        };
        crate::solve::stick(self, joint, local[joint], parent_world)
    }

    /// The joint's two controllers — R3, then SO3 — for a pose that has `local`
    /// at `joint` under a parent sitting at `parent_world`.
    pub fn controllers(
        &self,
        joint: usize,
        local: JointPose,
        parent_world: Mat4,
    ) -> Vec<Controller> {
        joint_controllers(&self.skeleton, joint, &self.axes, local, parent_world)
    }
}
