//! The face's vocabulary: a short name a key is written in — ARKit's `jawOpen`
//! — and the channels of this asset it drives.
//!
//! The table lives in the asset's sidecar, beside the axis rules and the time
//! curves (`name.axes.json`), because which channels an eye blink is made of
//! is a property of the rig and not of a graph:
//!
//! ```json
//! { "version": 1,
//!   "face": { "aliases": {
//!     "jawOpen": [{ "channel": "HumanFemale:Anim:Face:Mouth:JawDrop", "scale": 1.0 }],
//!     "eyeBlinkLeft": [
//!       { "channel": "HumanFemale:Anim:Face:Eyes:LEye:Lids:TLidInnUD",
//!         "base": 1.05, "scale": -1.3 },
//!       { "channel": "HumanFemale:Anim:Face:Eyes:LEye:Lids:BLidInnUD",
//!         "base": -0.7214, "scale": 0.9714 }
//!     ]
//!   } } }
//! ```
//!
//! An alias names one channel or several: the channel sits at `base` — where
//! it rests when the alias is 0, which is the clip's rest weight, or 0 where
//! the row leaves it out — and a weight of 1 adds `scale`. That turns a
//! [0, 1] weight on the name into the asset's own channel, which is signed,
//! may go past 1 and rests at an expression rather than at zero. A row of the
//! table is a claim about the rig, and a claim is checked against a render,
//! not by being written down.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

/// One channel an alias drives: its name in the clip's channel list, where the
/// channel sits when the alias is 0, and what a weight of 1 on the alias adds
/// to it.
///
/// The asset's channels rest at an expression, not at zero — the clip's
/// weight sample — so a name that speaks [0, 1] needs a base as well as a
/// scale: `base` is the channel's value at alias 0 (normally its rest weight)
/// and `scale` is the change a weight of 1 makes.
#[derive(Clone, Debug, PartialEq)]
pub struct AliasTarget {
    pub channel: String,
    pub base: f32,
    pub scale: f32,
}

/// The alias table: short names to key against, and the channels each drives.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceAliases {
    aliases: BTreeMap<String, Vec<AliasTarget>>,
}

impl FaceAliases {
    /// The channels an alias drives, or `None` when the table has no such
    /// name.
    pub fn targets(&self, alias: &str) -> Option<&[AliasTarget]> {
        self.aliases.get(alias).map(Vec::as_slice)
    }

    /// The alias names, sorted.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.aliases.keys().map(String::as_str)
    }

    /// Adds the aliases of `other` that this table does not already have: a
    /// name in both is one alias, and the first table's row stands.
    pub fn extend_from(&mut self, other: &FaceAliases) {
        for (alias, targets) in &other.aliases {
            self.aliases
                .entry(alias.clone())
                .or_insert_with(|| targets.clone());
        }
    }

    /// How many aliases the table has.
    pub fn len(&self) -> usize {
        self.aliases.len()
    }

    pub fn is_empty(&self) -> bool {
        self.aliases.is_empty()
    }

    /// Reads the table out of sidecar text: its `face.aliases` section, past
    /// the axis rules and the time curves. `Err` for text that is not a
    /// sidecar, a version other than 1, or an alias that drives nothing.
    pub fn from_sidecar(text: &str) -> Result<Self, String> {
        let file: Sidecar =
            serde_json::from_str(text).map_err(|error| format!("invalid face table: {error}"))?;
        if let Some(version) = file.version
            && version != 1
        {
            return Err(format!("unsupported sidecar version {version}"));
        }
        let mut aliases = BTreeMap::new();
        if let Some(face) = file.face {
            for (alias, targets) in face.aliases {
                if alias.trim().is_empty() {
                    return Err("an alias needs a name".to_owned());
                }
                if targets.is_empty() {
                    return Err(format!("alias {alias} drives no channel"));
                }
                let mut resolved = Vec::with_capacity(targets.len());
                for target in targets {
                    if target.channel.trim().is_empty() {
                        return Err(format!("alias {alias} names an empty channel"));
                    }
                    if !target.scale.is_finite() {
                        return Err(format!(
                            "alias {alias}'s scale for {} is not a number",
                            target.channel
                        ));
                    }
                    if !target.base.is_finite() {
                        return Err(format!(
                            "alias {alias}'s base for {} is not a number",
                            target.channel
                        ));
                    }
                    resolved.push(AliasTarget {
                        channel: target.channel,
                        base: target.base,
                        scale: target.scale,
                    });
                }
                aliases.insert(alias, resolved);
            }
        }
        Ok(Self { aliases })
    }

    /// Reads the table from a sidecar file.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Self::from_sidecar(&text)
    }
}

fn one() -> f32 {
    1.0
}

/// The sidecar's shape as this module reads it: its version and its `face`
/// section. The axis rules and the time curves beside them are other modules'
/// to read.
#[derive(Deserialize)]
struct Sidecar {
    #[serde(default)]
    version: Option<u32>,
    #[serde(default)]
    face: Option<FaceFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FaceFile {
    #[serde(default)]
    aliases: BTreeMap<String, Vec<AliasFile>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AliasFile {
    channel: String,
    #[serde(default)]
    base: f32,
    #[serde(default = "one")]
    scale: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_reads_a_channel_and_a_scaled_pair() {
        let aliases = FaceAliases::from_sidecar(
            r#"{
                "version": 1,
                "default": { "bone": "child" },
                "time": { "clips": {} },
                "face": { "aliases": {
                    "jawOpen": [{ "channel": "M:JawDrop", "scale": 1.0 }],
                    "eyeBlinkLeft": [
                        { "channel": "E:TLidUD", "scale": -0.8 },
                        { "channel": "E:BLidUD", "scale": 0.3 }
                    ]
                } }
            }"#,
        )
        .expect("the table parses");
        assert_eq!(aliases.len(), 2);
        assert_eq!(
            aliases.targets("jawOpen"),
            Some(&[AliasTarget {
                channel: "M:JawDrop".to_owned(),
                base: 0.0,
                scale: 1.0
            }][..])
        );
        assert_eq!(aliases.targets("eyeBlinkLeft").map(<[_]>::len), Some(2));
        assert_eq!(aliases.targets("nope"), None);
        assert_eq!(aliases.names().collect::<Vec<_>>(), vec!["eyeBlinkLeft", "jawOpen"]);
    }

    #[test]
    fn a_sidecar_without_a_face_section_has_no_aliases() {
        let aliases = FaceAliases::from_sidecar(r#"{ "version": 1, "joints": {} }"#)
            .expect("a sidecar without aliases parses");
        assert!(aliases.is_empty());
    }

    #[test]
    fn an_alias_that_drives_nothing_or_names_nothing_is_an_error() {
        assert!(FaceAliases::from_sidecar(r#"{ "face": { "aliases": { "x": [] } } }"#).is_err());
        assert!(
            FaceAliases::from_sidecar(
                r#"{ "face": { "aliases": { "x": [{ "channel": " " }] } } }"#
            )
            .is_err()
        );
        assert!(
            FaceAliases::from_sidecar(r#"{ "version": 2, "face": { "aliases": {} } }"#).is_err()
        );
    }
}
