//! An asset opened for a command: its stage, its imported scene, the skeleton
//! the command works on, and the axis rules beside it.

use std::io::Read;

use agent_animation::{FaceAliases, MainAxes};
use agent_animation_graph::{Animation, Graph, GraphConfig, NodeConfig, Rig};
use agent_usd::{CharacterScene, Stage};
use serde_json::Value;

pub struct Asset {
    pub stage: Stage,
    pub scene: CharacterScene,
    pub skeleton: usize,
    pub axes: MainAxes,
    /// The face aliases of the sidecar beside the asset: the names a
    /// `blendshape` node may write instead of a channel path.
    pub face: FaceAliases,
}

impl Asset {
    /// Open `path`. Without a skeleton named, the first animated one is used.
    pub fn open(path: &str, skeleton: Option<&str>) -> Result<Self, String> {
        let stage = Stage::open(path).map_err(|error| error.to_string())?;
        let scene = CharacterScene::import(&stage).map_err(|error| error.to_string())?;
        let skeleton = match skeleton {
            Some(path) => scene
                .skeletons
                .iter()
                .position(|definition| definition.path == path)
                .ok_or_else(|| format!("the asset has no skeleton {path}"))?,
            None => scene
                .skeletons
                .iter()
                .position(|definition| definition.clip.is_some())
                .or((!scene.skeletons.is_empty()).then_some(0))
                .ok_or("the asset has no skeleton")?,
        };
        let sidecar = MainAxes::beside(path);
        let axes = match &sidecar {
            Some(sidecar) => MainAxes::load(sidecar).map_err(|error| error.to_string())?,
            None => MainAxes::default(),
        };
        let face = match &sidecar {
            Some(sidecar) => FaceAliases::load(sidecar).map_err(|error| error.to_string())?,
            None => FaceAliases::default(),
        };
        Ok(Self {
            stage,
            scene,
            skeleton,
            axes,
            face,
        })
    }

    /// The rig the skeleton's graph is built for: its skeleton, the axis
    /// rules, and the blend shape channels its clip speaks.
    pub fn rig(&self) -> Rig {
        let channels = self
            .scene
            .clip_maps
            .get(self.skeleton)
            .and_then(|map| map.as_ref())
            .and_then(|map| self.scene.clips.get(map.clip))
            .map(|clip| clip.channels.clone())
            .unwrap_or_default();
        Rig::new(self.scene.skeletons[self.skeleton].clone(), self.axes.clone())
            .with_channels(channels)
            .with_face(self.face.clone())
    }

    /// The clip the skeleton is bound to, as a graph's animation.
    pub fn animation(&self) -> Animation {
        Animation::of(&self.scene, self.skeleton)
    }
}

/// Read a graph from a command argument: a path, JSON text, or a JSON object.
/// An import's `asset` is looked up as written first — the repository-relative
/// form graphs use — and, when that path does not exist, relative to the
/// directory holding the graph file.
pub fn load_graph(value: &Value) -> Result<Graph, String> {
    match value {
        Value::String(text) => {
            let trimmed = text.trim_start();
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                let config = GraphConfig::from_json(text).map_err(|error| error.to_string())?;
                config.build().map_err(|error| error.to_string())
            } else {
                load_graph_file(text)
            }
        }
        Value::Object(_) => {
            let text = serde_json::to_string(value).map_err(|error| error.to_string())?;
            let config = GraphConfig::from_json(&text).map_err(|error| error.to_string())?;
            config.build().map_err(|error| error.to_string())
        }
        other => Err(format!("graph must be a path, JSON text or object, not {other}")),
    }
}

fn load_graph_file(path: &str) -> Result<Graph, String> {
    let text = if path == "-" {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|error| error.to_string())?;
        text
    } else {
        std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?
    };
    let mut config = GraphConfig::from_json(&text).map_err(|error| error.to_string())?;
    if path != "-" {
        let base = std::path::Path::new(path)
            .parent()
            .filter(|directory| !directory.as_os_str().is_empty());
        if let Some(base) = base {
            for node in &mut config.nodes {
                if let NodeConfig::Import { asset, .. } = node {
                    let candidate = std::path::Path::new(asset.as_str());
                    if !candidate.is_absolute() && !candidate.exists() {
                        let beside = base.join(candidate);
                        if beside.is_file() {
                            *asset = beside.to_string_lossy().into_owned();
                        }
                    }
                }
            }
        }
    }
    config.build().map_err(|error| error.to_string())
}
