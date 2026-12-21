//! An asset opened for a command: its stage, its imported scene, the skeleton
//! the command works on, and the axis rules beside it.

use std::io::Read;

use agent_animation::MainAxes;
use agent_animation_graph::{Animation, Rig};
use agent_usd::{CharacterScene, Stage};

pub struct Asset {
    pub stage: Stage,
    pub scene: CharacterScene,
    pub skeleton: usize,
    pub axes: MainAxes,
}

impl Asset {
    /// Open `path`. Without a skeleton named, the first animated one is used.
    pub fn open(path: &str, skeleton: Option<&str>) -> Result<Self, Box<dyn std::error::Error>> {
        let stage = Stage::open(path)?;
        let scene = CharacterScene::import(&stage)?;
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
        let axes = match MainAxes::beside(path) {
            Some(sidecar) => MainAxes::load(&sidecar)?,
            None => MainAxes::default(),
        };
        Ok(Self {
            stage,
            scene,
            skeleton,
            axes,
        })
    }

    /// The rig the skeleton's graph is built for.
    pub fn rig(&self) -> Rig {
        Rig::new(self.scene.skeletons[self.skeleton].clone(), self.axes.clone())
    }

    /// The clip the skeleton is bound to, as a graph's animation.
    pub fn animation(&self) -> Animation {
        Animation::of(&self.scene, self.skeleton)
    }
}

/// The text of a graph written as JSON: a file's, or standard input's for `-`.
pub fn read_graph(path: &str) -> Result<String, Box<dyn std::error::Error>> {
    if path != "-" {
        return Ok(std::fs::read_to_string(path)?);
    }
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text)?;
    Ok(text)
}
