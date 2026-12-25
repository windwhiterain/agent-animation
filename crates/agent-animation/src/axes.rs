//! Which way each joint's stick points: the axis the SO3 controller's swing and
//! twist are about.
//!
//! Swing-twist is the joystick decomposition of a robot joint — swing tilts the
//! stick, twist rolls it — so the controller's Z has to be the stick's direction
//! at rest. A rig's own local axes are an export artifact and say nothing about
//! that (this rig builds bones on +Z, Maya builds them on +X, Blender on +Y, and
//! a shoulder's bind bone points sideways), so the axis cannot come from the
//! joint's rotation. It can be derived — the bone the joint drives — but a rig
//! has joints where only the rigger knows (a head follows its neck, not the eyes
//! hanging off it), so an asset may ship a sidecar rule table:
//!
//! ```json
//! {
//!   "default": { "bone": "child" },
//!   "joints": {
//!     "Hips/Torso/Chest/UpChest/LShldr": { "bone": "parent" },
//!     "Hips/Torso/Chest/UpChest/Neck/Head": { "bone": "parent" },
//!     "Hips/Torso/Chest/UpChest/LShldr/LArm/LElbow/LHand": { "vector": [0, 0, 1] }
//!   }
//! }
//! ```
//!
//! Rules are keyed by joint path (the skeleton's own `joints` names), so they
//! survive re-imports. `child` is the longest bone leaving the joint, `parent`
//! the bone arriving, and a `vector` is a world-space direction in the bind pose,
//! used verbatim — list the mirrored joint too if it needs its own.
//!
//! The sidecar is the asset's own configuration file, so it holds the other
//! thing a session edits but USD has no place for: the time curves (see
//! [`crate::time`]), under a `time` key this module reads past.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use agent_usd::SkeletonDef;
use glam::Vec3;
use serde::Deserialize;

/// What a joint's stick follows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum AxisRule {
    /// The longest bone leaving the joint in the bind pose — the limb it drives.
    #[default]
    ChildBone,
    /// The bone arriving at the joint (a shoulder follows its clavicle, an elbow
    /// its upper arm).
    ParentBone,
    /// A world-space direction in the bind pose, taken as given.
    Vector(Vec3),
}

/// The rule table an asset ships with. Empty means "derive everything".
#[derive(Clone, Debug, Default)]
pub struct MainAxes {
    default: AxisRule,
    joints: BTreeMap<String, AxisRule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AxesFile {
    #[serde(default)]
    version: Option<u32>,
    #[serde(default)]
    default: Option<RuleFile>,
    #[serde(default)]
    joints: BTreeMap<String, RuleFile>,
    /// The time curves share the file; they are [`crate::time`]'s to read.
    #[serde(default, rename = "time")]
    _time: Option<serde::de::IgnoredAny>,
    /// So do the face aliases; they are [`crate::face`]'s to read.
    #[serde(default, rename = "face")]
    _face: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleFile {
    #[serde(default)]
    bone: Option<String>,
    #[serde(default)]
    vector: Option<[f32; 3]>,
}

impl MainAxes {
    /// The rule a joint gets: its own entry, else the file's default, else the
    /// derived child-bone rule.
    pub fn rule(&self, joint: &str) -> AxisRule {
        self.joints.get(joint).copied().unwrap_or(self.default)
    }

    /// The rule unlisted joints get.
    pub fn default_rule(&self) -> AxisRule {
        self.default
    }

    /// How many joints the table overrides.
    pub fn len(&self) -> usize {
        self.joints.len()
    }

    pub fn is_empty(&self) -> bool {
        self.joints.is_empty() && self.default == AxisRule::default()
    }

    /// Every rule name that no joint of this skeleton answers to — a typo in the
    /// sidecar is worth saying out loud.
    pub fn unknown(&self, skeleton: &SkeletonDef) -> Vec<String> {
        self.joints
            .keys()
            .filter(|name| !skeleton.joints.iter().any(|joint| joint == *name))
            .cloned()
            .collect()
    }

    /// Reads a rule table from JSON.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let file: AxesFile =
            serde_json::from_str(text).map_err(|error| format!("invalid axis table: {error}"))?;
        if let Some(version) = file.version
            && version != 1
        {
            return Err(format!("unsupported axis table version {version}"));
        }
        let default = match file.default {
            Some(rule) => rule.into_rule()?,
            None => AxisRule::default(),
        };
        let mut joints = BTreeMap::new();
        for (name, rule) in file.joints {
            joints.insert(name, rule.into_rule()?);
        }
        Ok(Self { default, joints })
    }

    /// Reads a rule table from a file.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Self::from_json(&text)
    }

    /// The sidecar an asset is expected to ship: `name.axes.json` beside it, or
    /// `name.usdc.axes.json` if that is how it was named.
    pub fn beside(asset: impl AsRef<Path>) -> Option<PathBuf> {
        Self::candidates(asset)
            .into_iter()
            .find(|path| path.is_file())
    }

    /// Where a sidecar is written for an asset that ships none: the first name
    /// [`MainAxes::beside`] looks for.
    pub fn sidecar(asset: impl AsRef<Path>) -> PathBuf {
        Self::candidates(asset)
            .into_iter()
            .next()
            .expect("an asset always has a first sidecar name")
    }

    fn candidates(asset: impl AsRef<Path>) -> Vec<PathBuf> {
        let asset = asset.as_ref();
        let mut candidates = vec![asset.with_extension("axes.json")];
        let mut appended = asset.as_os_str().to_owned();
        appended.push(".axes.json");
        candidates.push(PathBuf::from(appended));
        candidates
    }

    /// The direction a joint's stick points in the bind pose, in world space.
    ///
    /// `None` when the rule cannot be resolved (a leaf asked for a child bone, a
    /// root asked for a parent, a degenerate bone): the caller then leaves the
    /// joint's own frame alone.
    pub fn axis(&self, skeleton: &SkeletonDef, joint: usize) -> Option<Vec3> {
        let base = skeleton.to_world;
        let position = |index: usize| (base * skeleton.bind[index]).w_axis.truncate();
        match self.rule(&skeleton.joints[joint]) {
            AxisRule::ChildBone => {
                let mut longest: Option<(f32, Vec3)> = None;
                for (child, parent) in skeleton.parents.iter().enumerate() {
                    if *parent != joint as i32 {
                        continue;
                    }
                    let offset = position(child) - position(joint);
                    let length = offset.length();
                    if longest.is_none_or(|(best, _)| length > best) {
                        longest = Some((length, offset));
                    }
                }
                match longest {
                    Some((_, offset)) => Some(offset),
                    // A leaf's stick carries on along the bone that arrives.
                    None => parent_bone(skeleton, joint, position),
                }
            }
            AxisRule::ParentBone => parent_bone(skeleton, joint, position),
            AxisRule::Vector(vector) => {
                (vector.length_squared() > 1.0e-8 && vector.is_finite()).then_some(vector)
            }
        }
    }
}

fn parent_bone(
    skeleton: &SkeletonDef,
    joint: usize,
    position: impl Fn(usize) -> Vec3,
) -> Option<Vec3> {
    match usize::try_from(skeleton.parents[joint]) {
        Ok(parent) if parent < joint => Some(position(joint) - position(parent)),
        _ => None,
    }
}

impl RuleFile {
    fn into_rule(self) -> Result<AxisRule, String> {
        match (self.bone.as_deref(), self.vector) {
            (Some("child"), None) => Ok(AxisRule::ChildBone),
            (Some("parent"), None) => Ok(AxisRule::ParentBone),
            (Some(other), None) => {
                Err(format!("unknown bone rule {other:?}, want child or parent"))
            }
            (None, Some(vector)) => {
                let vector = Vec3::from_array(vector);
                if vector.length_squared() <= 1.0e-8 || !vector.is_finite() {
                    return Err("an axis vector must be finite and non-zero".into());
                }
                Ok(AxisRule::Vector(vector))
            }
            (Some(_), Some(_)) => Err("a rule takes either `bone` or `vector`, not both".into()),
            (None, None) => Err("a rule needs `bone` or `vector`".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_table_reads_and_falls_back() {
        let axes = MainAxes::from_json(
            r#"{
                "version": 1,
                "default": { "bone": "parent" },
                "joints": { "Hips/Torso": { "vector": [0, 1, 0] } }
            }"#,
        )
        .expect("the table parses");
        assert_eq!(axes.rule("Hips/Torso"), AxisRule::Vector(Vec3::Y));
        assert_eq!(axes.rule("Anything/Else"), AxisRule::ParentBone);
    }

    #[test]
    fn a_sidecar_with_time_curves_still_reads_its_axis_rules() {
        // The time curves share the file; the rules are read past them.
        let axes = MainAxes::from_json(
            r#"{
                "version": 1,
                "default": { "bone": "child" },
                "joints": { "Hips/Torso": { "bone": "parent" } },
                "time": { "Hips/Torso": { "translation": [[0, 0], [1, 2]] } }
            }"#,
        )
        .expect("the table parses");
        assert_eq!(axes.rule("Hips/Torso"), AxisRule::ParentBone);
        assert_eq!(axes.rule("Anything/Else"), AxisRule::ChildBone);
    }

    #[test]
    fn nonsense_rules_are_refused() {
        for text in [
            r#"{ "joints": { "a": { "bone": "sideways" } } }"#,
            r#"{ "joints": { "a": {} } }"#,
            r#"{ "joints": { "a": { "bone": "child", "vector": [1, 0, 0] } } }"#,
            r#"{ "joints": { "a": { "vector": [0, 0, 0] } } }"#,
            r#"{ "version": 2 }"#,
            r#"{ "unknown": 1 }"#,
        ] {
            assert!(MainAxes::from_json(text).is_err(), "accepted {text}");
        }
    }
}
