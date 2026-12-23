//! The stack: every node in turn, each layer's delta applied before the next
//! node reads the animation.

use crate::animation::Animation;
use crate::config::Times;
use crate::controllers::Controllers;
use crate::delta::Delta;
use crate::node::{GraphError, Input, Node};
use crate::residual::Residual;
use crate::rig::Rig;

/// A stack of nodes, and the times they write keys at.
pub struct Graph {
    times: Times,
    nodes: Vec<Box<dyn Node>>,
}

/// One layer of a composed stack: what a node changed, what it handed on, and
/// how far its answer ended from what it asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layer {
    pub delta: Delta,
    pub controllers: Controllers,
    /// What the node asked for and did not get, at the sampled times: the
    /// residual of every target, constraint and pushed soft limit it had.
    pub residuals: Vec<Residual>,
}

/// A composed graph: every layer, and the animation they add up to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stack {
    layers: Vec<Layer>,
    animation: Animation,
}

impl Graph {
    pub fn new(times: Times, nodes: Vec<Box<dyn Node>>) -> Self {
        Self { times, nodes }
    }

    /// The nodes, in the order they run.
    pub fn nodes(&self) -> &[Box<dyn Node>] {
        &self.nodes
    }

    /// The times the graph writes keys at, read from the animation it starts
    /// from.
    pub fn times(&self, base: &Animation) -> Result<Vec<f64>, GraphError> {
        self.times.resolve(base)
    }

    /// Run every node over `base`, at the times the graph's own configuration
    /// asks for.
    pub fn compose(&self, rig: &Rig, base: &Animation) -> Result<Stack, GraphError> {
        let times = self.times.resolve(base)?;
        self.compose_at(rig, base, &times)
    }

    /// Run every node over `base`, at `times`.
    ///
    /// A node reads the animation as the layers before it left it and the
    /// handles they handed on, so the last layer sees everything before it.
    /// It reads it twice over: as it is, and without the placements the layers
    /// made.
    pub fn compose_at(
        &self,
        rig: &Rig,
        base: &Animation,
        times: &[f64],
    ) -> Result<Stack, GraphError> {
        let mut animation = base.clone();
        let mut unplaced = base.clone();
        let mut controllers = Controllers::new();
        let mut layers = Vec::with_capacity(self.nodes.len());
        for (index, node) in self.nodes.iter().enumerate() {
            let output = node
                .apply(Input {
                    rig,
                    animation: &animation,
                    unplaced: &unplaced,
                    controllers: &controllers,
                    times,
                })
                .map_err(|error| error.at(index))?;
            animation.apply(&output.delta);
            unplaced.apply_edits(&output.delta);
            controllers.extend(&output.controllers);
            layers.push(Layer {
                delta: output.delta,
                controllers: output.controllers,
                residuals: output.residuals,
            });
        }
        Ok(Stack { layers, animation })
    }
}

impl Stack {
    /// The layers, in the order they were composed.
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    /// The animation the layers add up to.
    pub fn animation(&self) -> &Animation {
        &self.animation
    }

    /// Every handle the layers handed on; where two layers name the same
    /// handle, the later one is the one there.
    pub fn controllers(&self) -> Controllers {
        let mut controllers = Controllers::new();
        for layer in &self.layers {
            controllers.extend(&layer.controllers);
        }
        controllers
    }
}
