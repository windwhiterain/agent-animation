//! A DAG of nodes: flows travel along `input` edges, and each step's delta is
//! applied to the flow that node reads.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::hash::Hasher;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use agent_animation::{FaceAliases, MainAxes};
use agent_usd::{CharacterScene, Stage};

use crate::animation::{Animation, TIME_EPSILON};
use crate::cache::{Cache, Entry};
use crate::config::{BoneJointConfig, NodeConfig, Times};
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

/// The clock a full composition runs on, worked out without solving anything:
/// the window kept grid, and per node the sampled times it is applied at, the
/// span of its clip and the range that clip plays over. What a composition
/// that answers a few times on their own rests on.
struct Clock {
    grid: Vec<f64>,
    grids: HashMap<String, Vec<f64>>,
    spans: HashMap<String, Option<(f64, f64)>>,
    ranges: HashMap<String, Option<(f64, f64)>>,
}

impl Clock {
    fn grid_of(&self, id: &str) -> &[f64] {
        self.grids.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    fn range_of(&self, id: &str) -> Result<Option<(f64, f64)>, GraphError> {
        self.ranges
            .get(id)
            .copied()
            .ok_or_else(|| GraphError::Config(format!("{id} is not a node of the graph")))
    }
}

/// The times a demand composition answers each node at.
struct Plan {
    /// node id -> the sampled times it is applied at, ascending. A node the
    /// answer does not read has none and is not composed.
    times: HashMap<String, Vec<f64>>,
    /// node id -> the first time its clip is sampled at in a full composition:
    /// what an orientation `reference` reads.
    first: HashMap<String, f64>,
    /// The times the composition was asked for: what `Stack::times` holds.
    requested: Vec<f64>,
}

impl Plan {
    fn times(&self, id: &str) -> &[f64] {
        self.times.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    fn first(&self, id: &str) -> f64 {
        self.first.get(id).copied().unwrap_or(0.0)
    }
}

/// The sampled times a read at `time` needs from a curve keyed on `grid`.
///
/// A curve is read by Catmull-Rom: the segment a time falls in takes its two
/// bracketing keys and the derivative at each of those is the slope to the key
/// beyond it, so four keys answer a time between two samples — the two around
/// it and one more on each side. A time on a sample is that sample alone, and
/// a time before the first key or after the last is held at it.
fn spline_window(grid: &[f64], time: f64) -> Vec<f64> {
    if grid.is_empty() {
        return Vec::new();
    }
    if let Some(sample) = grid
        .iter()
        .copied()
        .find(|sample| (*sample - time).abs() <= TIME_EPSILON)
    {
        return vec![sample];
    }
    let upper = grid.partition_point(|sample| *sample <= time);
    if upper == 0 {
        return vec![grid[0]];
    }
    if upper == grid.len() {
        return vec![grid[grid.len() - 1]];
    }
    let lower = upper - 1;
    let first = lower.saturating_sub(1);
    let last = (upper + 1).min(grid.len() - 1);
    grid[first..=last].to_vec()
}

/// Add to what `input` must answer the times `asks` at which a consumer reads
/// it: the sampled time itself when the input is sampled there, and the keys
/// around it when a read lands between samples — a curve reads one time out of
/// the keys around it (`spline_window`), never out of the whole clip.
fn demand(
    clock: &Clock,
    needed: &mut HashMap<String, Vec<f64>>,
    input: &str,
    asks: &[f64],
) -> Result<(), GraphError> {
    let grid = clock.grid_of(input);
    let mut add: Vec<f64> = Vec::new();
    for &time in asks {
        add.extend(spline_window(grid, time));
    }
    if add.is_empty() {
        return Ok(());
    }
    let entry = needed.entry(input.to_owned()).or_default();
    entry.extend(add);
    entry.sort_by(f64::total_cmp);
    entry.dedup_by(|left, right| (*left - *right).abs() <= TIME_EPSILON);
    Ok(())
}

/// The wider of two ranges, when either holds one.
fn widen(range: Option<(f64, f64)>, extra: Option<(f64, f64)>) -> Option<(f64, f64)> {
    match (range, extra) {
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
        (Some(range), None) | (None, Some(range)) => Some(range),
        (None, None) => None,
    }
}

/// The stretch of a clip a `mix` cut takes when it names no `from`/`to`: the
/// clip's range, or — where the planning does not know the clip's keys — the
/// times its grid runs over.
fn clip_range_planned(
    name: &str,
    ranges: &HashMap<String, Option<(f64, f64)>>,
    grids: &HashMap<String, Vec<f64>>,
) -> Result<(f64, f64), GraphError> {
    if let Some(range) = ranges.get(name).copied().flatten() {
        return Ok(range);
    }
    let grid = grids.get(name).map(Vec::as_slice).unwrap_or(&[]);
    match (grid.first(), grid.last()) {
        (Some(first), Some(last)) if *last > *first + TIME_EPSILON => Ok((*first, *last)),
        _ => Err(GraphError::Config(format!(
            "a mix cut of {name} names no from/to and that clip has no stretch to cut"
        ))),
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
    /// Per node, the hash of its configuration as written: what a node cache
    /// keys the node by, together with the keys of its inputs.
    config_keys: Vec<u64>,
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
    /// The sampled times each step node answered, parallel to `layers`: the
    /// whole clock in a composition of it, the demanded times in one that
    /// answered a few times on their own.
    layer_times: Vec<Vec<f64>>,
    layer_rigs: Vec<Rig>,
    befores: Vec<Animation>,
    before_controllers: Vec<Controllers>,
    /// `(node id, asset, flow)` for every `import` node, in configuration
    /// order.
    imports: Vec<(String, String, Flow)>,
    /// Parallel to `layers`: whether the layer was answered from the node
    /// cache instead of applied. All `false` in a composition run without a
    /// cache.
    layer_cached: Vec<bool>,
    /// How many nodes the node cache answered from an entry, and how many it
    /// had to compose.
    cache_hits: usize,
    cache_misses: usize,
}

impl Graph {
    pub fn new(times: Times, nodes: Vec<NodeConfig>) -> Result<Self, GraphError> {
        let order = topological_order(&nodes)?;
        let config_keys = nodes.iter().map(config_key).collect();
        Ok(Self {
            times,
            nodes,
            order,
            config_keys,
        })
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
        self.compose_window_impl(window, sources, None, None, &HashMap::new(), None, (0, 0))
    }

    /// [`Graph::compose_window`] over a node cache: every node whose
    /// configuration, inputs and sampled times are the ones a cached answer
    /// was worked out from is answered from the cache instead of applied, and
    /// only the rest is composed. The stack is the one a composition with no
    /// cache gives, and `Stack::layer_cached` / `Stack::cache_hits` say what
    /// was reused.
    pub fn compose_window_cached(
        &self,
        window: &Window,
        cache: &mut Cache,
    ) -> Result<Stack, GraphError> {
        let base = (cache.hits(), cache.misses());
        self.compose_window_impl(
            window,
            HashMap::new(),
            None,
            None,
            &HashMap::new(),
            Some(cache),
            base,
        )
    }

    /// Run the nodes `node` reads and answer the flow that node holds: every
    /// other node is skipped, so a node ahead of the rest of the graph can be
    /// solved and baked on its own, and an unfinished branch does not have to
    /// compose at all.
    ///
    /// The flow is the one the whole graph gives that node, bit for bit: a
    /// node reads only what its inputs hand it. The stack's layers, ids and
    /// imports are those of the subgraph, in topological order, and its times
    /// are the node's own.
    pub fn compose_until(&self, window: &Window, node: &str) -> Result<Stack, GraphError> {
        self.compose_until_with(window, node, HashMap::new())
    }

    /// [`Graph::compose_until`] over scenes the caller holds in memory.
    pub fn compose_until_with(
        &self,
        window: &Window,
        node: &str,
        sources: HashMap<String, CharacterScene>,
    ) -> Result<Stack, GraphError> {
        self.compose_window_impl(
            window,
            sources,
            Some(node),
            None,
            &HashMap::new(),
            None,
            (0, 0),
        )
    }

    /// [`Graph::compose_until`] over a node cache.
    pub fn compose_until_cached(
        &self,
        window: &Window,
        node: &str,
        cache: &mut Cache,
    ) -> Result<Stack, GraphError> {
        let base = (cache.hits(), cache.misses());
        self.compose_window_impl(
            window,
            HashMap::new(),
            Some(node),
            None,
            &HashMap::new(),
            Some(cache),
            base,
        )
    }

    /// The times the graph's clock samples at under `window`: the window kept
    /// grid of its `times`. Needs a `step` — without one the sampled times are
    /// the clip's own keys, which a demand composition does not plan.
    pub fn clock_times(&self, window: &Window) -> Result<Vec<f64>, GraphError> {
        if self.times.step.is_none() {
            return Err(GraphError::Config(
                "the graph's times carry no step: its sampled times are the clip's own keys"
                    .to_owned(),
            ));
        }
        window.keep(self.times.resolve(&Animation::default())?)
    }

    /// Answer `times` at `node` (the graph's last node when `None`) on their
    /// own: only the nodes and sampled times that answering them needs are
    /// composed, and each demand is pulled back through the graph along what a
    /// node reads (`NodeConfig::time_reads`).
    ///
    /// - A node that reads its input only at the times it is asked for is
    ///   applied at exactly those times.
    /// - A node whose answer at one sampled time follows from the sampled time
    ///   before it — `ik_general` with `warm_start` — is applied at every
    ///   sampled time up to the latest one asked for, in order, and every one
    ///   of those times pulls its own inputs along: the chain runs in space
    ///   and time exactly as the solve depends on it.
    /// - A `freeze` pulls the one time it holds its input at; an orientation
    ///   `reference` pulls the clip's first sampled time (which `Input::first`
    ///   keeps, so a reference means the same pose it means in a composition
    ///   of the whole clock); a `mix` pulls the input time each of its cuts
    ///   reads at each demanded output time.
    /// - A read at a time the input is not sampled at is a spline read: a
    ///   curve reads one time out of the keys around it (the two it falls
    ///   between and one more on each side), so the input is composed at
    ///   those keys and at nothing else. The answer at the time is still the
    ///   one a composition of the whole clock gives, because those keys are
    ///   the keys that composition would have read.
    ///
    /// A time the graph's clock does not sample is answered the same way: the
    /// target is composed at the keys around it and the answer is read out of
    /// them.
    ///
    /// The stack's `times` are the requested times, and `Stack::layer_times`
    /// says which sampled times each layer was applied at.
    pub fn compose_at(
        &self,
        window: &Window,
        node: Option<&str>,
        times: &[f64],
    ) -> Result<Stack, GraphError> {
        self.compose_at_with(window, node, times, HashMap::new())
    }

    /// [`Graph::compose_at`] over scenes the caller holds in memory.
    pub fn compose_at_with(
        &self,
        window: &Window,
        node: Option<&str>,
        times: &[f64],
        sources: HashMap<String, CharacterScene>,
    ) -> Result<Stack, GraphError> {
        self.compose_at_impl(window, node, times, sources, None)
    }

    /// [`Graph::compose_at`] over a node cache: the nodes and sampled times
    /// the demanded times read are cached one by one, so asking for one more
    /// time of the same graph, or a time of a graph whose tail changed, opens
    /// and solves only what is new.
    pub fn compose_at_cached(
        &self,
        window: &Window,
        node: Option<&str>,
        times: &[f64],
        cache: &mut Cache,
    ) -> Result<Stack, GraphError> {
        self.compose_at_impl(window, node, times, HashMap::new(), Some(cache))
    }

    fn compose_at_impl(
        &self,
        window: &Window,
        node: Option<&str>,
        times: &[f64],
        mut sources: HashMap<String, CharacterScene>,
        mut cache: Option<&mut Cache>,
    ) -> Result<Stack, GraphError> {
        // The imports the answer reads are opened once: the clock reads their
        // clip ranges, and the composition uses the same flows. Opening them
        // is cached too, so the count starts here, before the preopening.
        let base = match &cache {
            Some(cache) => (cache.hits(), cache.misses()),
            None => (0, 0),
        };
        let wanted = match node {
            Some(target) => Some(self.ancestors(target)?),
            None => None,
        };
        let mut preopened: HashMap<String, Flow> = HashMap::new();
        for entry in &self.nodes {
            if let NodeConfig::Import { id, asset, skeleton } = entry {
                if wanted.as_ref().is_some_and(|needed| !needed.contains(id)) {
                    continue;
                }
                let key = import_key(id, asset, skeleton.as_deref());
                if let Some(hit) = cache.as_mut().and_then(|cache| cache.get(key)) {
                    preopened.insert(id.clone(), hit.flow.clone());
                    continue;
                }
                let flow = import_flow(id, asset, skeleton.as_deref(), &mut sources)?;
                if let Some(cache) = cache.as_mut() {
                    cache.put(key, Entry::new(flow.clone(), None));
                }
                preopened.insert(id.clone(), flow);
            }
        }
        let plan = self.plan(window, node, times, &preopened)?;
        self.compose_window_impl(window, sources, node, Some(&plan), &preopened, cache, base)
    }

    /// What a full composition of the clock would do with time, worked out
    /// without solving anything: the times each node is applied at, the span
    /// each node's clip covers and the range it plays over.
    fn clock(&self, window: &Window, imports: &HashMap<String, Flow>) -> Result<Clock, GraphError> {
        if self.times.step.is_none() {
            return Err(GraphError::Config(
                "answering a time on its own needs the graph's times to carry a step: without \
                 one the sampled times are the clip's own keys"
                    .to_owned(),
            ));
        }
        let grid = window.keep(self.times.resolve(&Animation::default())?)?;
        let clock_first = grid.first().copied().unwrap_or(0.0);
        let mut clock = Clock {
            grid,
            grids: HashMap::new(),
            spans: HashMap::new(),
            ranges: HashMap::new(),
        };
        for &index in &self.order {
            let node = self.nodes.get(index).ok_or_else(|| {
                GraphError::Config("topological order names a missing node".to_owned())
            })?;
            let id = node.id();
            match node {
                NodeConfig::Import { .. } => {
                    let flow = imports
                        .get(id)
                        .ok_or_else(|| GraphError::Config(format!("import {id} has no flow")))?;
                    clock.grids.insert(id.to_owned(), clock.grid.clone());
                    clock.spans.insert(id.to_owned(), None);
                    clock.ranges.insert(id.to_owned(), flow.animation.range());
                }
                NodeConfig::Bone { .. } => {
                    clock.grids.insert(id.to_owned(), clock.grid.clone());
                    clock.spans.insert(id.to_owned(), None);
                    clock.ranges.insert(id.to_owned(), None);
                }
                NodeConfig::Merge { inputs, .. } => {
                    let mut range: Option<(f64, f64)> = None;
                    for input in inputs {
                        range = widen(range, clock.range_of(input)?);
                    }
                    clock.grids.insert(id.to_owned(), clock.grid.clone());
                    clock.spans.insert(id.to_owned(), None);
                    clock.ranges.insert(id.to_owned(), range);
                }
                NodeConfig::Mix { inputs, clips, .. } => {
                    let span = {
                        let mut range_of =
                            |name: &str| clip_range_planned(name, &clock.ranges, &clock.grids);
                        crate::mix::mix_span(inputs, clips, &mut range_of, clock_first)?
                    };
                    clock.grids.insert(id.to_owned(), clock.grid.clone());
                    clock.spans.insert(id.to_owned(), span);
                    clock.ranges.insert(id.to_owned(), span);
                }
                _ => {
                    let input = node.input().ok_or_else(|| {
                        GraphError::Config(format!("node {id} is missing input"))
                    })?;
                    let span = clock.spans.get(input).copied().flatten();
                    let mut times = clock.grid.clone();
                    if let Some((start, end)) = span {
                        times.retain(|time| {
                            *time >= start - TIME_EPSILON && *time <= end + TIME_EPSILON
                        });
                    }
                    // The clip's range is the input's, widened by the times
                    // this node writes at.
                    let written = match (times.first(), times.last()) {
                        (Some(first), Some(last)) => Some((*first, *last)),
                        _ => None,
                    };
                    let range = widen(clock.range_of(input)?, written);
                    clock.grids.insert(id.to_owned(), times);
                    clock.spans.insert(id.to_owned(), span);
                    clock.ranges.insert(id.to_owned(), range);
                }
            }
        }
        Ok(clock)
    }

    /// Which sampled times of each node answering `requested` at `until` needs:
    /// the demanded times pulled back through the graph along the reads
    /// (`NodeConfig::time_reads`) and the cuts each `mix` makes; a time between
    /// samples is pulled back as the keys around it (`spline_window`).
    fn plan(
        &self,
        window: &Window,
        until: Option<&str>,
        requested: &[f64],
        imports: &HashMap<String, Flow>,
    ) -> Result<Plan, GraphError> {
        let clock = self.clock(window, imports)?;
        let target = match until {
            Some(id) => {
                self.ancestors(id)?;
                id.to_owned()
            }
            None => self
                .order
                .last()
                .and_then(|index| self.nodes.get(*index))
                .map(NodeConfig::id)
                .ok_or_else(|| GraphError::Config("the graph has no nodes".to_owned()))?
                .to_owned(),
        };
        if requested.is_empty() {
            return Err(GraphError::Config(
                "answering times on their own wants at least one time".to_owned(),
            ));
        }
        let grid = clock.grid_of(&target);
        let mut wanted: Vec<f64> = requested.to_vec();
        wanted.sort_by(f64::total_cmp);
        wanted.dedup_by(|left, right| (*left - *right).abs() <= TIME_EPSILON);
        // The target is answered at the samples around each asked time: the
        // time itself when it is one, and the keys the curve reads it out of
        // when it falls between two.
        let mut samples: Vec<f64> = Vec::with_capacity(wanted.len());
        for &time in &wanted {
            samples.extend(spline_window(grid, time));
        }
        samples.sort_by(f64::total_cmp);
        samples.dedup_by(|left, right| (*left - *right).abs() <= TIME_EPSILON);

        let mut needed: HashMap<String, Vec<f64>> = HashMap::new();
        let mut first: HashMap<String, f64> = HashMap::new();
        needed.insert(target.clone(), samples);
        // Consumers first: every node is asked for its times before the nodes
        // it reads are, so a node's demand is whole when its own reads are
        // pulled back.
        for &index in self.order.iter().rev() {
            let node = self.nodes.get(index).ok_or_else(|| {
                GraphError::Config("topological order names a missing node".to_owned())
            })?;
            let id = node.id();
            let Some(ask) = needed.get(id).cloned() else {
                continue;
            };
            if ask.is_empty() {
                continue;
            }
            let reads = node.time_reads();
            let mut times = ask;
            if reads.chain {
                let last = times.last().copied().unwrap_or(f64::NEG_INFINITY);
                times = clock
                    .grid_of(id)
                    .iter()
                    .copied()
                    .filter(|time| *time <= last + TIME_EPSILON)
                    .collect();
                needed.insert(id.to_owned(), times.clone());
            }
            match node {
                NodeConfig::Import { .. } | NodeConfig::Bone { .. } => {}
                NodeConfig::Merge { inputs, .. } => {
                    for input in inputs {
                        demand(&clock, &mut needed, input, &times)?;
                    }
                }
                NodeConfig::Mix { inputs, clips, .. } => {
                    let base = inputs.first().ok_or_else(|| {
                        GraphError::Config(format!("mix node {id} has no inputs"))
                    })?;
                    // The base plays wherever no cut covers the time.
                    demand(&clock, &mut needed, base, &times)?;
                    let clock_first = clock.grid.first().copied().unwrap_or(0.0);
                    let cuts = {
                        let mut range_of =
                            |name: &str| clip_range_planned(name, &clock.ranges, &clock.grids);
                        crate::mix::cut_times(inputs, clips, &mut range_of, clock_first)?
                    };
                    for cut in &cuts {
                        for &time in &times {
                            if cut.weight(time) <= 0.0 {
                                continue;
                            }
                            demand(&clock, &mut needed, &cut.input, &[cut.source_time(time)])?;
                        }
                    }
                }
                _ => {
                    let input = node.input().ok_or_else(|| {
                        GraphError::Config(format!("node {id} is missing input"))
                    })?;
                    let mut asks: Vec<f64> = Vec::new();
                    match reads.fixed {
                        Some(at) => asks.push(at),
                        None => {
                            asks.extend(times.iter().copied());
                            if reads.first {
                                if let Some(first_time) = clock.grid_of(id).first() {
                                    asks.push(*first_time);
                                }
                            }
                        }
                    }
                    demand(&clock, &mut needed, input, &asks)?;
                }
            }
            if let Some(first_time) = clock.grid_of(id).first().copied() {
                first.insert(id.to_owned(), first_time);
            }
        }
        needed.retain(|_, times| !times.is_empty());
        Ok(Plan {
            times: needed,
            first,
            requested: wanted,
        })
    }

    /// The node ids `target` reads, its own id included, or an error naming the
    /// ids the graph does have.
    fn ancestors(&self, target: &str) -> Result<BTreeSet<String>, GraphError> {
        let mut needed = BTreeSet::new();
        let mut pending = vec![target.to_owned()];
        while let Some(id) = pending.pop() {
            if !needed.insert(id.clone()) {
                continue;
            }
            let node = self
                .nodes
                .iter()
                .find(|node| node.id() == id)
                .ok_or_else(|| {
                    let known = self
                        .nodes
                        .iter()
                        .map(NodeConfig::id)
                        .collect::<Vec<_>>()
                        .join(", ");
                    GraphError::Config(format!(
                        "the graph has no node {id}; its nodes are {known}"
                    ))
                })?;
            pending.extend(node.inputs().into_iter().map(str::to_owned));
        }
        Ok(needed)
    }

    /// The content key of a node's configuration: its JSON as written without
    /// its `id`, and for a `blendshape` that reads channel tracks from a file,
    /// that file too.
    fn config_key(&self, index: usize) -> u64 {
        let base = self.config_keys.get(index).copied().unwrap_or(0);
        match self.nodes.get(index) {
            Some(NodeConfig::Blendshape {
                from: Some(path), ..
            }) => stamp(Key::new("from").node(base), Path::new(path)).finish(),
            _ => base,
        }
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

    /// Run the nodes in topological order. `until` stops at one node (only
    /// what it reads is composed, and its flow is the answer); `plan`, when
    /// given, is a demand composition, where each node is applied only at the
    /// times the plan gives it, and `preopened` holds the import flows the
    /// clock already opened.
    fn compose_window_impl(
        &self,
        window: &Window,
        mut sources: HashMap<String, CharacterScene>,
        until: Option<&str>,
        plan: Option<&Plan>,
        preopened: &HashMap<String, Flow>,
        mut cache: Option<&mut Cache>,
        // The cache counters when the command began, before any import it
        // opened ahead of the loop.
        base: (usize, usize),
    ) -> Result<Stack, GraphError> {
        let mut flows: HashMap<String, Flow> = HashMap::with_capacity(self.nodes.len());
        let mut layers = Vec::new();
        let mut kinds = Vec::new();
        let mut ids = Vec::new();
        let mut durations = Vec::new();
        let mut layer_times: Vec<Vec<f64>> = Vec::new();
        let mut layer_rigs = Vec::new();
        let mut befores = Vec::new();
        let mut before_controllers = Vec::new();
        // Every node's content key, as the loop walks the graph: a node's key
        // is over its own configuration and the keys of the flows it reads.
        let mut keys: HashMap<String, u64> = HashMap::with_capacity(self.nodes.len());
        let mut layer_cached: Vec<bool> = Vec::new();
        let (hits_before, misses_before) = base;
        // A composition asked to stop at one node reads only what that node
        // reads: every other node is left out, and the flow it answers is the
        // one it would have had in the whole graph. In a demand composition
        // the plan says the same by giving a node no times at all.
        let needed = match (until, plan) {
            (Some(target), _) => Some(self.ancestors(target)?),
            (None, _) => None,
        };

        for &index in &self.order {
            let node = self.nodes.get(index).ok_or_else(|| {
                GraphError::Config("topological order names a missing node".to_owned())
            })?;
            if let Some(needed) = &needed {
                if !needed.contains(node.id()) {
                    continue;
                }
            }
            if let Some(plan) = plan {
                if plan.times(node.id()).is_empty() {
                    continue;
                }
            }
            match node {
                NodeConfig::Import {
                    id,
                    asset,
                    skeleton,
                } => {
                    let key = import_key(id, asset, skeleton.as_deref());
                    keys.insert(id.clone(), key);
                    let flow = match preopened.get(id) {
                        Some(flow) => flow.clone(),
                        None => match cache.as_mut().and_then(|cache| cache.get(key)) {
                            Some(hit) => hit.flow.clone(),
                            None => {
                                let flow =
                                    import_flow(id, asset, skeleton.as_deref(), &mut sources)?;
                                if let Some(cache) = cache.as_mut() {
                                    cache.put(key, Entry::new(flow.clone(), None));
                                }
                                flow
                            }
                        },
                    };
                    flows.insert(id.clone(), flow);
                }
                NodeConfig::Bone { id, .. } => {
                    let key = Key::new("bone")
                        .text(id)
                        .node(self.config_key(index))
                        .finish();
                    keys.insert(id.clone(), key);
                    let flow = match cache.as_mut().and_then(|cache| cache.get(key)) {
                        Some(hit) => hit.flow.clone(),
                        None => {
                            let joints = node.bone_joints().map_err(|error| error.at(id))?;
                            let flow = bone_flow(id, &joints).map_err(|error| error.at(id))?;
                            if let Some(cache) = cache.as_mut() {
                                cache.put(key, Entry::new(flow.clone(), None));
                            }
                            flow
                        }
                    };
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
                    let key = Key::new("merge")
                        .node(self.config_key(index))
                        .node(keys.get(first_id).copied().unwrap_or(0))
                        .node(keys.get(second_id).copied().unwrap_or(0))
                        .finish();
                    keys.insert(id.clone(), key);
                    let merged = match cache.as_mut().and_then(|cache| cache.get(key)) {
                        Some(hit) => hit.flow.clone(),
                        None => {
                            let flow = merge::merge(first, second);
                            if let Some(cache) = cache.as_mut() {
                                cache.put(key, Entry::new(flow.clone(), None));
                            }
                            flow
                        }
                    };
                    flows.insert(id.clone(), merged);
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
                    // their own stretches. A demand composition samples it
                    // only at the times its consumers asked of it.
                    let clock = window.keep(self.times.resolve(&base.animation)?)?;
                    let wanted: Vec<f64> = match plan {
                        Some(plan) => plan.times(id).to_vec(),
                        None => clock.clone(),
                    };
                    let mut key = Key::new("mix").node(self.config_key(index));
                    for input_id in inputs {
                        key = key.node(keys.get(input_id).copied().unwrap_or(0));
                    }
                    let key = key.numbers(&clock).numbers(&wanted).finish();
                    keys.insert(id.clone(), key);
                    let mixed = match cache.as_mut().and_then(|cache| cache.get(key)) {
                        Some(hit) => hit.flow.clone(),
                        None => {
                            let mixed =
                                crate::mix::mix(&base, inputs, clips, &sources, &clock, &wanted)
                                    .map_err(|error| error.at(id))?;
                            if let Some(cache) = cache.as_mut() {
                                cache.put(key, Entry::new(mixed.clone(), None));
                            }
                            mixed
                        }
                    };
                    flows.insert(id.clone(), mixed);
                }
                _ => {
                    let input_id = node.input().ok_or_else(|| {
                        GraphError::Config(format!("node {} is missing input", node.id()))
                    })?;
                    let input_flow = flows.get(input_id).cloned().ok_or_else(|| {
                        GraphError::Config(format!("input {input_id} has no flow"))
                    })?;
                    let times = match plan {
                        Some(plan) => plan.times(node.id()).to_vec(),
                        None => self.sample_times(&input_flow, window)?,
                    };
                    // The clip's first sampled time: the first of `times` in a
                    // composition of the whole clock, and still the clip's own
                    // first when only a few times of it are answered.
                    let first = match plan {
                        Some(plan) => plan.first(node.id()),
                        None => times.first().copied().unwrap_or(0.0),
                    };
                    let key = Key::new("step")
                        .text(node.kind())
                        .node(self.config_key(index))
                        .node(keys.get(input_id).copied().unwrap_or(0))
                        .numbers(&times)
                        .number(first)
                        .number(self.times.step.unwrap_or(0.0))
                        .finish();
                    keys.insert(node.id().to_owned(), key);
                    let hit = cache.as_mut().and_then(|cache| cache.get(key));
                    let cached = hit.is_some();
                    let (layer, duration, flow) = match hit {
                        Some(entry) => {
                            let (layer, duration) = match &entry.layer {
                                Some((layer, duration)) => (layer.clone(), *duration),
                                None => (Layer::default(), Duration::ZERO),
                            };
                            (layer, duration, entry.flow.clone())
                        }
                        None => {
                            // Invariant: a step is built and run against its
                            // input flow's rig and animation, so joint indices
                            // mean the flow's own joints even after a merge.
                            let built = node
                                .build(&input_flow.rig)
                                .map_err(|error| error.at(node.id()))?;
                            let started = Instant::now();
                            let output = built
                                .apply(Input {
                                    rig: &input_flow.rig,
                                    animation: &input_flow.animation,
                                    unplaced: &input_flow.unplaced,
                                    controllers: &input_flow.controllers,
                                    times: &times,
                                    first,
                                })
                                .map_err(|error| error.at(node.id()))?;
                            let duration = started.elapsed();
                            let mut animation = input_flow.animation.clone();
                            animation.apply_operation(
                                &output.delta,
                                &times,
                                self.times.step,
                                true,
                            );
                            let mut unplaced = input_flow.unplaced.clone();
                            unplaced.apply_operation(
                                &output.delta,
                                &times,
                                self.times.step,
                                false,
                            );
                            let mut controllers = input_flow.controllers.clone();
                            controllers.extend(&output.controllers);
                            let layer = Layer {
                                delta: output.delta,
                                controllers: output.controllers,
                                residuals: output.residuals,
                            };
                            let flow = Flow {
                                scene: input_flow.scene.clone(),
                                skeleton: input_flow.skeleton,
                                rig: input_flow.rig.clone(),
                                animation,
                                unplaced,
                                controllers,
                                parts: input_flow.parts.clone(),
                                span: input_flow.span,
                            };
                            if let Some(cache) = cache.as_mut() {
                                cache.put(
                                    key,
                                    Entry::new(flow.clone(), Some((layer.clone(), duration))),
                                );
                            }
                            (layer, duration, flow)
                        }
                    };
                    durations.push(duration);
                    layer_times.push(times.clone());
                    layer_cached.push(cached);

                    kinds.push(node.kind());
                    ids.push(node.id().to_owned());
                    layer_rigs.push(input_flow.rig.clone());
                    befores.push(input_flow.animation.clone());
                    before_controllers.push(input_flow.controllers.clone());
                    layers.push(layer);
                    flows.insert(node.id().to_owned(), flow);
                }
            }
        }

        let final_id = match until {
            Some(target) => target.to_owned(),
            None => self
                .order
                .last()
                .and_then(|index| self.nodes.get(*index))
                .map(NodeConfig::id)
                .ok_or_else(|| GraphError::Config("the graph has no nodes".to_owned()))?
                .to_owned(),
        };
        let flow = flows
            .get(&final_id)
            .cloned()
            .ok_or_else(|| GraphError::Config(format!("final node {final_id} has no flow")))?;
        // The graph's times are the times of the animation the whole DAG
        // delivers: the final flow's animation. A demand composition's times
        // are the times it was asked for.
        let times = match plan {
            Some(plan) => plan.requested.clone(),
            None => self.sample_times(&flow, window)?,
        };

        let mut imports = Vec::new();
        for node in &self.nodes {
            if let NodeConfig::Import { id, asset, .. } = node {
                if let Some(flow) = flows.get(id).cloned() {
                    imports.push((id.clone(), asset.clone(), flow));
                }
            }
        }

        let (cache_hits, cache_misses) = match &cache {
            Some(cache) => (
                cache.hits() - hits_before,
                cache.misses() - misses_before,
            ),
            None => (0, 0),
        };
        Ok(Stack {
            layers,
            flow,
            times,
            kinds,
            ids,
            durations,
            layer_times,
            layer_rigs,
            befores,
            before_controllers,
            imports,
            layer_cached,
            cache_hits,
            cache_misses,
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

    /// The sampled times step layer `index` was applied at: its whole sampled
    /// grid in a composition of the clock, and in one that answered a few
    /// times on their own (`Graph::compose_at`) only the times it had to
    /// answer — the requested one and whatever a time dependency pulled along.
    pub fn layer_times(&self, index: usize) -> &[f64] {
        self.layer_times
            .get(index)
            .map(Vec::as_slice)
            .unwrap_or_default()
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

    /// Whether step layer `index` was answered from the node cache instead of
    /// applied. Always `false` for a composition run without a cache.
    pub fn layer_cached(&self, index: usize) -> bool {
        self.layer_cached.get(index).copied().unwrap_or(false)
    }

    /// How many nodes this composition answered from the node cache.
    pub fn cache_hits(&self) -> usize {
        self.cache_hits
    }

    /// How many nodes this composition had to compose.
    pub fn cache_misses(&self) -> usize {
        self.cache_misses
    }
}

/// A content key being built: what a node's answer is a function of. Written
/// by hand rather than through `Hash` so the shape of the key is in one place.
struct Key(DefaultHasher);

impl Key {
    fn new(tag: &str) -> Self {
        Self(DefaultHasher::new()).text(tag)
    }

    /// A string, closed by a byte no UTF-8 string holds, so `"ab" + "c"` and
    /// `"a" + "bc"` never share a key.
    fn text(mut self, value: &str) -> Self {
        self.0.write(value.as_bytes());
        self.0.write_u8(0xff);
        self
    }

    fn number(mut self, value: f64) -> Self {
        self.0.write_u64(value.to_bits());
        self
    }

    /// A list of times (or any numbers): its length, then each value, so two
    /// different lists never share a key.
    fn numbers(mut self, values: &[f64]) -> Self {
        self.0.write_u64(values.len() as u64);
        for &value in values {
            self.0.write_u64(value.to_bits());
        }
        self
    }

    fn node(mut self, key: u64) -> Self {
        self.0.write_u64(key);
        self
    }

    fn finish(self) -> u64 {
        self.0.finish()
    }
}

/// The hash of a node's configuration: its JSON without the `id` — a step's
/// answer does not depend on what it is called. An `import` does (its id names
/// the part it brings in) and is keyed by [`import_key`] instead.
fn config_key(node: &NodeConfig) -> u64 {
    let mut value = serde_json::to_value(node).unwrap_or(serde_json::Value::Null);
    if !matches!(node, NodeConfig::Import { .. }) {
        if let serde_json::Value::Object(map) = &mut value {
            map.remove("id");
        }
    }
    Key::new("config")
        .text(&serde_json::to_string(&value).unwrap_or_default())
        .finish()
}

/// Add a file's own identity to a key: its path, size and modification time.
/// A rewritten asset, sidecar or channel file is a different input, so every
/// node that read it is composed again.
fn stamp(key: Key, path: &Path) -> Key {
    let key = key.text(&path.to_string_lossy());
    match std::fs::metadata(path) {
        Ok(meta) => {
            let modified = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0.0, |duration| duration.as_secs_f64());
            key.number(meta.len() as f64).number(modified)
        }
        Err(_) => key.number(-1.0).number(-1.0),
    }
}

/// The key of an `import` node: its id (which names the part), the asset and
/// skeleton it names, and the files it opens.
fn import_key(id: &str, asset: &str, skeleton: Option<&str>) -> u64 {
    let key = Key::new("import")
        .text(id)
        .text(asset)
        .text(skeleton.unwrap_or(""));
    let key = stamp(key, Path::new(asset));
    let key = match MainAxes::beside(asset) {
        Some(sidecar) => stamp(key, &sidecar),
        None => key,
    };
    key.finish()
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

/// Build the flow of a `bone` node: a skeleton the graph authors itself —
/// every joint's rest transform and the keys its components move on, no file.
/// A joint hangs off an earlier one of the same list when it names a
/// `parent`; `at`/`basis` are in that parent's frame, or in the flow's own
/// frame (the world — its `to_world` is the identity) for a root.
fn bone_flow(id: &str, joints: &[BoneJointConfig]) -> Result<Flow, GraphError> {
    if joints.is_empty() {
        return Err(GraphError::Config(format!("bone node {id} has no joints")));
    }
    let skeleton = format!("/Bones/{id}");
    let clip_path = format!("/Bones/{id}/Anim");
    let mut names: Vec<String> = Vec::with_capacity(joints.len());
    let mut index: HashMap<&str, usize> = HashMap::with_capacity(joints.len());
    let mut parents: Vec<i32> = Vec::with_capacity(joints.len());
    let mut rest_local: Vec<glam::Mat4> = Vec::with_capacity(joints.len());
    let mut bind: Vec<glam::Mat4> = Vec::with_capacity(joints.len());
    let mut tracks: Vec<agent_usd::JointTrack> = Vec::with_capacity(joints.len());
    for (position, entry) in joints.iter().enumerate() {
        let joint = entry.joint.trim();
        if joint.is_empty() {
            return Err(GraphError::Config(format!(
                "bone node {id}: a joint has no name"
            )));
        }
        if index.contains_key(joint) {
            return Err(GraphError::Config(format!(
                "bone node {id}: joint {joint} is named twice"
            )));
        }
        let parent = match &entry.parent {
            Some(name) => Some(*index.get(name.as_str()).ok_or_else(|| {
                GraphError::Config(format!(
                    "bone node {id}: joint {joint} names parent {name}, which is not a \
                     joint before it in this node"
                ))
            })?),
            None => None,
        };
        let columns = entry
            .basis
            .unwrap_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
        let local = glam::Mat4::from_cols(
            glam::Vec3::from_array(columns[0]).extend(0.0),
            glam::Vec3::from_array(columns[1]).extend(0.0),
            glam::Vec3::from_array(columns[2]).extend(0.0),
            glam::Vec3::from_array(entry.at.unwrap_or([0.0, 0.0, 0.0])).extend(1.0),
        );
        let world = match parent {
            Some(parent) => bind[parent] * local,
            None => local,
        };
        let rest = agent_usd::JointPose::from_matrix(local);
        tracks.push(agent_usd::JointTrack {
            translations: bone_keys3(
                entry.translation.as_deref(),
                rest.translation,
                id,
                joint,
                "translation",
            )?,
            rotations: bone_keys4(entry.rotation.as_deref(), rest.rotation, id, joint)?,
            scales: bone_keys3(entry.scale.as_deref(), rest.scale, id, joint, "scale")?,
        });
        index.insert(joint, position);
        names.push(joint.to_owned());
        parents.push(parent.map_or(-1, |parent| parent as i32));
        rest_local.push(local);
        bind.push(world);
    }
    let count = names.len();
    let definition = agent_usd::SkeletonDef {
        path: skeleton.clone(),
        joints: names.clone(),
        parents,
        bind,
        rest_local,
        to_world: glam::Mat4::IDENTITY,
        clip: Some(clip_path.clone()),
    };
    let clip = agent_usd::ClipDef {
        path: clip_path,
        joints: names,
        tracks,
        channels: Vec::new(),
        channel_weights: Vec::new(),
        stage_range: None,
    };
    let scene = CharacterScene {
        skeletons: vec![definition.clone()],
        clips: vec![clip],
        meshes: Vec::new(),
        diagnostics: Vec::new(),
        clip_maps: vec![Some(agent_usd::ClipJointMap {
            clip: 0,
            joints: (0..count).map(Some).collect(),
        })],
        authored_layers: Default::default(),
    };
    let animation = Animation::of(&scene, 0);
    let parts = vec![Part {
        id: id.to_owned(),
        asset: String::new(),
        skeleton,
        joint_offset: 0,
        joint_count: count,
        fold: glam::Mat4::IDENTITY,
        channels: Vec::new(),
    }];
    let rig = Rig::new(definition, MainAxes::default()).with_parts(&parts);
    Ok(Flow {
        scene: Rc::new(scene),
        skeleton: 0,
        rig,
        animation: animation.clone(),
        unplaced: animation,
        controllers: Controllers::new(),
        span: None,
        parts,
    })
}

/// One component's keys on a `bone` joint: the `[time, value]` keys written,
/// or the component's rest value when none were given.
fn bone_keys3(
    keys: Option<&[(f64, [f32; 3])]>,
    rest: [f64; 3],
    id: &str,
    joint: &str,
    what: &str,
) -> Result<agent_usd::Keys<[f64; 3]>, GraphError> {
    let Some(keys) = keys.filter(|keys| !keys.is_empty()) else {
        return Ok(agent_usd::Keys::constant(rest));
    };
    rising(id, joint, what, keys.iter().map(|(time, _)| *time))?;
    Ok(agent_usd::Keys {
        times: keys.iter().map(|(time, _)| *time).collect(),
        values: keys
            .iter()
            .map(|(_, value)| [value[0] as f64, value[1] as f64, value[2] as f64])
            .collect(),
    })
}

fn bone_keys4(
    keys: Option<&[(f64, [f32; 4])]>,
    rest: [f64; 4],
    id: &str,
    joint: &str,
) -> Result<agent_usd::Keys<[f64; 4]>, GraphError> {
    let Some(keys) = keys.filter(|keys| !keys.is_empty()) else {
        return Ok(agent_usd::Keys::constant(rest));
    };
    rising(id, joint, "rotation", keys.iter().map(|(time, _)| *time))?;
    Ok(agent_usd::Keys {
        times: keys.iter().map(|(time, _)| *time).collect(),
        values: keys
            .iter()
            .map(|(_, value)| {
                [
                    value[0] as f64,
                    value[1] as f64,
                    value[2] as f64,
                    value[3] as f64,
                ]
            })
            .collect(),
    })
}

/// A joint's keyed component times have to rise: a curve keys one value at a
/// time.
fn rising(
    id: &str,
    joint: &str,
    what: &str,
    times: impl Iterator<Item = f64>,
) -> Result<(), GraphError> {
    let mut last = f64::NEG_INFINITY;
    for time in times {
        if !time.is_finite() {
            return Err(GraphError::Config(format!(
                "bone node {id}: joint {joint}'s {what} is keyed at {time}"
            )));
        }
        if time <= last {
            return Err(GraphError::Config(format!(
                "bone node {id}: joint {joint}'s {what} keys must rise in time"
            )));
        }
        last = time;
    }
    Ok(())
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
            NodeConfig::Import { .. } | NodeConfig::Bone { .. } => {}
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
