//! A DAG of nodes: flows travel along `input` edges, and each step's delta is
//! applied to the flow that node reads.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};

use agent_animation::{FaceAliases, MainAxes};
use agent_usd::{CharacterScene, Stage};

use crate::animation::{Animation, TIME_EPSILON};
use crate::config::{NodeConfig, Times};
use crate::controllers::Controllers;
use crate::delta::Delta;
use crate::merge;
use crate::node::{GraphError, Input};
use crate::part::Part;
use crate::residual::Residual;
use crate::rig::{Rig, animated_skeleton};

/// Which of a graph's sampled times a run keeps: the ones inside
/// `from..to`, and with `step` every `step`-th of those counting from the
/// first kept. An empty window keeps every time the graph asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub step: Option<f64>,
}

impl Window {
    /// The window that keeps every time the graph samples.
    pub fn all() -> Self {
        Self::default()
    }

    /// Whether the window keeps everything.
    pub fn is_open(&self) -> bool {
        self.from.is_none() && self.to.is_none() && self.step.is_none()
    }

    /// The `times` that fall inside the window, in order. A window that keeps
    /// none of them is an error: a run over no time would answer nothing.
    pub fn keep(&self, times: Vec<f64>) -> Result<Vec<f64>, GraphError> {
        let mut kept: Vec<f64> = times
            .into_iter()
            .filter(|time| self.from.is_none_or(|from| *time >= from - TIME_EPSILON))
            .filter(|time| self.to.is_none_or(|to| *time <= to + TIME_EPSILON))
            .collect();
        if let Some(step) = self.step {
            if !(step.is_finite() && step > 0.0) {
                return Err(GraphError::Config(
                    "a step is a positive number of time codes".to_owned(),
                ));
            }
            if let Some(first) = kept.first().copied() {
                kept.retain(|time| {
                    let index = ((*time - first) / step).round();
                    ((*time - first) - index * step).abs() <= TIME_EPSILON
                });
            }
        }
        if kept.is_empty() {
            let said = match (self.from, self.to) {
                (Some(from), Some(to)) if (from - to).abs() <= TIME_EPSILON => {
                    format!("the graph samples no time at {from}")
                }
                (from, to) => format!(
                    "the graph samples no time in {}..{}",
                    from.map_or("-inf".to_owned(), |value| value.to_string()),
                    to.map_or("+inf".to_owned(), |value| value.to_string()),
                ),
            };
            return Err(GraphError::Config(said));
        }
        Ok(kept)
    }
}

/// A graph of nodes connected by explicit inputs, and the times they write
/// keys at.
pub struct Graph {
    times: Times,
    nodes: Vec<NodeConfig>,
    /// Indices into `nodes`, in an order where every node follows all of its
    /// inputs.
    order: Vec<usize>,
}

/// The value that travels along an edge of the graph: one scene and one of
/// its skeletons, with the animation composed for it so far, that animation
/// without placements, and the handles handed on so far.
#[derive(Clone, Debug)]
pub struct Flow {
    pub scene: Rc<CharacterScene>,
    pub skeleton: usize,
    pub rig: Rig,
    pub animation: Animation,
    pub unplaced: Animation,
    pub controllers: Controllers,
    /// The imported characters this flow's skeleton concatenates.
    pub parts: Vec<Part>,
    /// The stretch of the output clock the clip on this flow covers, when a
    /// node cut it — `mix` sets it to the hull of its cuts. A step node reads
    /// only times inside it, so a clip cut out to be solved is solved on its
    /// own span and nothing else.
    pub span: Option<(f64, f64)>,
}

/// One layer of a composed graph: what a step node changed, what it handed
/// on, and how far its answer ended from what it asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layer {
    pub delta: Delta,
    pub controllers: Controllers,
    /// What the node asked for and did not get, at the sampled times: the
    /// residual of every target, constraint and pushed soft limit it had.
    pub residuals: Vec<Residual>,
}

/// A composed graph: every step node's layer (in topological order), and the
/// final flow the last node produced.
#[derive(Clone, Debug)]
pub struct Stack {
    layers: Vec<Layer>,
    flow: Flow,
    times: Vec<f64>,
    /// Parallel to `layers`: the node's kind, id, rig, animation before the
    /// layer, and handles before the layer. A layer's input flow may come
    /// from any earlier node of the DAG, so each layer keeps its own context.
    kinds: Vec<&'static str>,
    ids: Vec<String>,
    /// How long each step node took to apply, parallel to `layers`.
    durations: Vec<Duration>,
    layer_rigs: Vec<Rig>,
    befores: Vec<Animation>,
    before_controllers: Vec<Controllers>,
    /// `(node id, asset, flow)` for every `import` node, in configuration
    /// order.
    imports: Vec<(String, String, Flow)>,
}

impl Graph {
    pub fn new(times: Times, nodes: Vec<NodeConfig>) -> Result<Self, GraphError> {
        let order = topological_order(&nodes)?;
        Ok(Self { times, nodes, order })
    }

    /// The node configurations, in the order they are written in.
    pub fn nodes(&self) -> &[NodeConfig] {
        &self.nodes
    }

    /// The times resolved against `animation` (pass the final flow's
    /// animation, as `Stack::times` holds).
    pub fn times(&self, animation: &Animation) -> Result<Vec<f64>, GraphError> {
        self.times.resolve(animation)
    }

    /// Run every node in topological order, opening its `import` nodes from
    /// their asset files.
    pub fn compose(&self) -> Result<Stack, GraphError> {
        self.compose_window(&Window::all())
    }

    /// Run every node in topological order over the times `window` keeps: a
    /// stretch, a step through it, or one time. The nodes see only those
    /// times, so a run over one time costs one solve.
    pub fn compose_window(&self, window: &Window) -> Result<Stack, GraphError> {
        self.compose_window_with(window, HashMap::new())
    }

    /// [`Graph::compose_window`] over scenes the caller holds in memory.
    pub fn compose_window_with(
        &self,
        window: &Window,
        sources: HashMap<String, CharacterScene>,
    ) -> Result<Stack, GraphError> {
        self.compose_window_impl(window, sources)
    }

    /// The times a node reading `flow` samples: the graph's own, kept by the
    /// window and cut down to the span the flow's clip covers where a `mix`
    /// cut it — a clip cut out to be solved is solved on its own span only.
    fn sample_times(&self, flow: &Flow, window: &Window) -> Result<Vec<f64>, GraphError> {
        let times = window.keep(self.times.resolve(&flow.animation)?)?;
        let Some((start, end)) = flow.span else {
            return Ok(times);
        };
        let kept: Vec<f64> = times
            .into_iter()
            .filter(|time| *time >= start - TIME_EPSILON && *time <= end + TIME_EPSILON)
            .collect();
        if kept.is_empty() {
            return Err(GraphError::Config(format!(
                "the graph samples no time in the span {start}..{end} a clip was cut to"
            )));
        }
        Ok(kept)
    }

    /// Run every node in topological order, using an in-memory scene from
    /// `sources` for an `import` node of the same id instead of opening its
    /// asset file. This is how tests and examples run a graph over scenes they
    /// already hold in memory.
    pub fn compose_with(
        &self,
        sources: HashMap<String, CharacterScene>,
    ) -> Result<Stack, GraphError> {
        self.compose_window_with(&Window::all(), sources)
    }

    fn compose_window_impl(
        &self,
        window: &Window,
        mut sources: HashMap<String, CharacterScene>,
    ) -> Result<Stack, GraphError> {
        let mut flows: HashMap<String, Flow> = HashMap::with_capacity(self.nodes.len());
        let mut layers = Vec::new();
        let mut kinds = Vec::new();
        let mut ids = Vec::new();
        let mut durations = Vec::new();
        let mut layer_rigs = Vec::new();
        let mut befores = Vec::new();
        let mut before_controllers = Vec::new();

        for &index in &self.order {
            let node = self.nodes.get(index).ok_or_else(|| {
                GraphError::Config("topological order names a missing node".to_owned())
            })?;
            match node {
                NodeConfig::Import {
                    id,
                    asset,
                    skeleton,
                } => {
                    let flow = import_flow(id, asset, skeleton.as_deref(), &mut sources)?;
                    flows.insert(id.clone(), flow);
                }
                NodeConfig::Merge { id, inputs } => {
                    let first_id = inputs.first().ok_or_else(|| {
                        GraphError::Config(format!("merge node {id} needs two inputs"))
                    })?;
                    let second_id = inputs.get(1).ok_or_else(|| {
                        GraphError::Config(format!("merge node {id} needs two inputs"))
                    })?;
                    let first = flows.get(first_id).ok_or_else(|| {
                        GraphError::Config(format!("merge input {first_id} has no flow"))
                    })?;
                    let second = flows.get(second_id).ok_or_else(|| {
                        GraphError::Config(format!("merge input {second_id} has no flow"))
                    })?;
                    flows.insert(id.clone(), merge::merge(first, second));
                }
                NodeConfig::Mix { id, inputs, clips } => {
                    let mut sources = Vec::with_capacity(inputs.len());
                    for input_id in inputs {
                        let flow = flows.get(input_id).ok_or_else(|| {
                            GraphError::Config(format!("mix input {input_id} has no flow"))
                        })?;
                        sources.push(flow);
                    }
                    let base = match sources.first() {
                        Some(flow) => (*flow).clone(),
                        None => {
                            return Err(GraphError::Config(format!(
                                "mix node {id} has no inputs"
                            )));
                        }
                    };
                    // A mix lays its cuts on the whole graph clock, whatever
                    // span its first input happens to cover: the cuts carry
                    // their own stretches.
                    let times = window.keep(self.times.resolve(&base.animation)?)?;
                    let mixed = crate::mix::mix(&base, inputs, clips, &sources, &times)
                        .map_err(|error| error.at(id))?;
                    flows.insert(id.clone(), mixed);
                }
                _ => {
                    let input_id = node.input().ok_or_else(|| {
                        GraphError::Config(format!("node {} is missing input", node.id()))
                    })?;
                    let input_flow = flows.get(input_id).cloned().ok_or_else(|| {
                        GraphError::Config(format!("input {input_id} has no flow"))
                    })?;
                    // Invariant: a step is built and run against its input
                    // flow's rig and animation, so joint indices mean the
                    // flow's own joints even after a merge.
                    let built = node
                        .build(&input_flow.rig)
                        .map_err(|error| error.at(node.id()))?;
                    let times = self.sample_times(&input_flow, window)?;
                    let started = Instant::now();
                    let output = built
                        .apply(Input {
                            rig: &input_flow.rig,
                            animation: &input_flow.animation,
                            unplaced: &input_flow.unplaced,
                            controllers: &input_flow.controllers,
                            times: &times,
                        })
                        .map_err(|error| error.at(node.id()))?;
                    durations.push(started.elapsed());

                    let mut animation = input_flow.animation.clone();
                    animation.apply_operation(&output.delta, &times, self.times.step, true);
                    let mut unplaced = input_flow.unplaced.clone();
                    unplaced.apply_operation(&output.delta, &times, self.times.step, false);
                    let mut controllers = input_flow.controllers.clone();
                    controllers.extend(&output.controllers);

                    kinds.push(node.kind());
                    ids.push(node.id().to_owned());
                    layer_rigs.push(input_flow.rig.clone());
                    befores.push(input_flow.animation);
                    before_controllers.push(input_flow.controllers);
                    layers.push(Layer {
                        delta: output.delta,
                        controllers: output.controllers,
                        residuals: output.residuals,
                    });
                    flows.insert(
                        node.id().to_owned(),
                        Flow {
                            scene: input_flow.scene,
                            skeleton: input_flow.skeleton,
                            rig: input_flow.rig,
                            animation,
                            unplaced,
                            controllers,
                            parts: input_flow.parts,
                            span: input_flow.span,
                        },
                    );
                }
            }
        }

        let last_id = self
            .order
            .last()
            .and_then(|index| self.nodes.get(*index))
            .map(NodeConfig::id)
            .ok_or_else(|| GraphError::Config("the graph has no nodes".to_owned()))?;
        let flow = flows
            .get(last_id)
            .cloned()
            .ok_or_else(|| GraphError::Config(format!("final node {last_id} has no flow")))?;
        // The graph's times are the times of the animation the whole DAG
        // delivers: the final flow's animation.
        let times = self.sample_times(&flow, window)?;

        let mut imports = Vec::new();
        for node in &self.nodes {
            if let NodeConfig::Import { id, asset, .. } = node {
                if let Some(flow) = flows.get(id).cloned() {
                    imports.push((id.clone(), asset.clone(), flow));
                }
            }
        }

        Ok(Stack {
            layers,
            flow,
            times,
            kinds,
            ids,
            durations,
            layer_rigs,
            befores,
            before_controllers,
            imports,
        })
    }
}

impl Stack {
    /// The step layers, in topological execution order. `import` and `merge`
    /// nodes change which flow a step reads and record no delta layer.
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    /// The animation of the final flow.
    pub fn animation(&self) -> &Animation {
        &self.flow.animation
    }

    /// Every handle the final flow carries.
    pub fn controllers(&self) -> Controllers {
        self.flow.controllers.clone()
    }

    /// The final flow itself.
    pub fn flow(&self) -> &Flow {
        &self.flow
    }

    /// The rig of the final flow.
    pub fn rig(&self) -> &Rig {
        &self.flow.rig
    }

    /// The scene of the final flow.
    pub fn scene(&self) -> &CharacterScene {
        &self.flow.scene
    }

    /// The skeleton index within `scene` of the final flow.
    pub fn skeleton(&self) -> usize {
        self.flow.skeleton
    }

    /// The times the graph writes keys at, resolved from the final flow's
    /// animation.
    pub fn times(&self) -> &[f64] {
        &self.times
    }

    /// The kinds of the step layers, parallel to `layers()`.
    pub fn kinds(&self) -> &[&'static str] {
        &self.kinds
    }

    /// The node ids of the step layers, parallel to `layers()`.
    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    /// How long each step node took to apply, parallel to `layers()`.
    pub fn layer_durations(&self) -> &[Duration] {
        &self.durations
    }

    /// The rig step layer `index` read and wrote on.
    pub fn layer_rig(&self, index: usize) -> &Rig {
        &self.layer_rigs[index]
    }

    /// The animation as step layer `index` found it on its input flow.
    pub fn layer_before(&self, index: usize) -> &Animation {
        &self.befores[index]
    }

    /// The handles step layer `index` read from its input flow.
    pub fn layer_controllers_before(&self, index: usize) -> &Controllers {
        &self.before_controllers[index]
    }

    /// Every `import` node as `(id, asset, flow)`, in configuration order.
    pub fn imports(&self) -> &[(String, String, Flow)] {
        &self.imports
    }
}

/// Build a flow from an imported (or in-memory overridden) scene.
fn import_flow(
    id: &str,
    asset: &str,
    skeleton: Option<&str>,
    sources: &mut HashMap<String, CharacterScene>,
) -> Result<Flow, GraphError> {
    let scene = match sources.remove(id) {
        Some(scene) => scene,
        None => {
            let stage = Stage::open(asset)?;
            CharacterScene::import(&stage)?
        }
    };
    let skeleton_index = match skeleton {
        Some(path) => scene
            .skeletons
            .iter()
            .position(|definition| definition.path == path)
            .ok_or_else(|| {
                GraphError::Config(format!(
                    "import node {id} names skeleton {path}, which {asset} does not have"
                ))
            })?,
        None => animated_skeleton(&scene)
            .or_else(|| (!scene.skeletons.is_empty()).then_some(0))
            .ok_or_else(|| {
                GraphError::Config(format!("import node {id} found no skeleton in {asset}"))
            })?,
    };
    let definition = scene
        .skeletons
        .get(skeleton_index)
        .cloned()
        .ok_or_else(|| GraphError::Config(format!("import node {id} has no skeleton")))?;
    // The sidecar beside the asset: the axis rules, and the face aliases.
    let sidecar = MainAxes::beside(asset);
    let axes = match &sidecar {
        Some(sidecar) => MainAxes::load(sidecar).map_err(GraphError::Config)?,
        None => MainAxes::default(),
    };
    let face = match &sidecar {
        Some(sidecar) => FaceAliases::load(sidecar).map_err(GraphError::Config)?,
        None => FaceAliases::default(),
    };
    let channels = scene
        .clip_maps
        .get(skeleton_index)
        .and_then(|map| map.as_ref())
        .and_then(|map| scene.clips.get(map.clip))
        .map(|clip| clip.channels.clone())
        .unwrap_or_default();
    let animation = Animation::of(&scene, skeleton_index);
    let parts = vec![Part {
        id: id.to_owned(),
        asset: asset.to_owned(),
        skeleton: definition.path.clone(),
        joint_offset: 0,
        joint_count: definition.joints.len(),
        fold: glam::Mat4::IDENTITY,
        channels: channels.clone(),
    }];
    let rig = Rig::new(definition, axes)
        .with_channels(channels)
        .with_face(face)
        .with_parts(&parts);
    Ok(Flow {
        scene: Rc::new(scene),
        skeleton: skeleton_index,
        rig,
        unplaced: animation.clone(),
        animation,
        controllers: Controllers::new(),
        span: None,
        parts,
    })
}

/// Check ids and inputs of a DAG and return its topological order. Ties are
/// broken by configuration order so composition is deterministic.
///
/// Invariants checked here:
/// - every node has a non-empty, unique `id`;
/// - every step has one `input`, `merge` has two `inputs`, `import` has none;
/// - every named input id exists in the graph and there is no cycle.
pub(crate) fn topological_order(nodes: &[NodeConfig]) -> Result<Vec<usize>, GraphError> {
    let mut by_id: HashMap<&str, usize> = HashMap::with_capacity(nodes.len());
    for (index, node) in nodes.iter().enumerate() {
        let id = node.id();
        if id.trim().is_empty() {
            return Err(GraphError::Config("a node id must not be empty".to_owned()));
        }
        if by_id.insert(id, index).is_some() {
            return Err(GraphError::Config(format!("duplicate node id {id}")));
        }
    }

    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    let mut indegree = vec![0usize; nodes.len()];
    let mut connect = |input_id: &str, consumer: usize| -> Result<(), GraphError> {
        let &source = by_id.get(input_id).ok_or_else(|| {
            GraphError::Config(format!(
                "node {} names unknown input {input_id}",
                nodes[consumer].id()
            ))
        })?;
        outgoing[source].push(consumer);
        indegree[consumer] += 1;
        Ok(())
    };

    for (index, node) in nodes.iter().enumerate() {
        match node {
            NodeConfig::Import { .. } => {}
            NodeConfig::Merge { inputs, .. } => {
                if inputs.len() != 2 {
                    return Err(GraphError::Config(format!(
                        "merge node {} needs exactly two inputs in `inputs`, got {}",
                        node.id(),
                        inputs.len()
                    )));
                }
                for input_id in inputs {
                    connect(input_id, index)?;
                }
            }
            NodeConfig::Mix { inputs, clips, .. } => {
                if inputs.is_empty() {
                    return Err(GraphError::Config(format!(
                        "mix node {} needs one input at least in `inputs`",
                        node.id()
                    )));
                }
                for input_id in inputs {
                    connect(input_id, index)?;
                }
                for clip in clips {
                    if !inputs.contains(&clip.input) {
                        return Err(GraphError::Config(format!(
                            "mix node {} cuts {} which is not one of its inputs",
                            node.id(),
                            clip.input
                        )));
                    }
                }
            }
            _ => {
                let input_id = node.input().ok_or_else(|| {
                    GraphError::Config(format!("node {} is missing input", node.id()))
                })?;
                connect(input_id, index)?;
            }
        }
    }

    let mut ready: BTreeSet<usize> = indegree
        .iter()
        .enumerate()
        .filter(|(_, degree)| **degree == 0)
        .map(|(index, _)| index)
        .collect();
    let mut order = Vec::with_capacity(nodes.len());
    while let Some(index) = ready.iter().next().copied() {
        ready.remove(&index);
        order.push(index);
        if let Some(consumers) = outgoing.get(index) {
            for &consumer in consumers {
                if let Some(degree) = indegree.get_mut(consumer) {
                    *degree = degree.saturating_sub(1);
                    if *degree == 0 {
                        ready.insert(consumer);
                    }
                }
            }
        }
    }
    if order.len() != nodes.len() {
        return Err(GraphError::Config(
            "the graph's node inputs form a cycle".to_owned(),
        ));
    }
    Ok(order)
}
