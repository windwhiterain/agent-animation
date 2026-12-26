# Animation graph

`SPEC.md` asks for an animation graph: a node reads an animation, its own configuration and the
controllers the nodes before it handed on, and answers an animation delta and the controllers it
hands on; the nodes are a DAG with explicit inputs, and `import` and `merge` bring scenes into it.
This file records the shape `crates/agent-animation-graph` gives that, and why.
`docs/agent-editing.md` is the record of the ad-hoc tools it replaces.

## The model

A node is a pure step: `apply(Input) -> Output`, with nothing kept between times, so what it writes at
one time depends on that time alone.

- **Input**: the flow its `input` names — the rig, the animation as its input left it, the same
  animation with every placement left out, and the handles that input handed on — and the times
  the graph samples.
- **Output**: a `Delta` — the keys it writes, by joint and component, and nothing else — the
  handles it hands on, and its residuals: what it asked for and how far its answer ended from it.

The graph is a DAG. Every node has a unique `id`; an `import` node brings one asset's scene in
(its skeleton, the named prim path or the first animated skeleton, its clip and the axis rules
beside the asset) and has no input; a `merge` node takes two `inputs` and joins two flows into
one skeleton and one animation; a `mix` node takes any number of `inputs` and cuts their clips
together on one timeline (see "The timeline: `mix`"); every other node takes one `input` naming the
node it reads. A
missing id, a missing input or an input naming no node is an error. A merged flow keeps the
`Part`s its joints came from — import id, asset, skeleton path, joint range, folded world
transform and own channels — so a graph node can address any part's joint as
`<import id>:<joint>` (or `<import id>:<short name>`) even when two characters share joint names,
and `run --out` can write every character back into its own skeleton and clip.

What travels along an edge is a `Flow`: the scene and its skeleton index, the rig, the animation,
the same animation without placements, and the controllers. `Graph::compose` runs the nodes in
topological order, builds each step node against its input flow's rig, applies its delta to that
flow and records one `Layer` — its delta, its handles and its residuals. The `Stack` it answers
holds every layer, the final flow, and the times resolved from the final flow's animation; `bake`
writes that animation into the clip it came from. `Graph::compose_with` lets a caller supply an
in-memory scene for an `import` node by id instead of opening its asset file, and
`Graph::compose_until` composes one node and what it reads and answers that node's flow instead —
the final flow is the last node in topological order, so a graph that wants to look at a node in
the middle cuts the graph down to it.

The animation at a node's boundary is a whole clip, and every curve in it — a joint's
translation, rotation or scale, or a blend shape channel's weight — is its own curve with its own
`time -> parameter -> value` mapping: a `TimeCurve` from clip time into the parameter space of its
value keys, evaluated by `agent_usd::spline`. Two kinds of curves meet at a node boundary:

- **Authored curves** are for the agent to author by hand. Their value keys are sparse and
  non-uniform, each component has its own key times and time curve, and `Animation::apply` inserts
  or replaces parameter-space keys without forcing them onto a grid. Imported curves start authored
  with an identity time curve; `Animation::set_time_curve` and `set_channel_time_curve` set a
  curve's time remap.
- **Sampled curves** come out of an operation node. They are dense and uniform on the operation's
  sample grid, carry an identity time curve (`CurveOrigin::Sampled`), and are not hand-authored.

A node's `Delta` is sparse over the joints, components and channels it writes — `sparse` is about
which curves the layer touches, not about keeping sparse keys on a curve an operation solved.
`Graph` stacks a delta in value space on the operation's sample grid: for each curve the delta
touches, grid points the delta keys take the delta's value and other grid points (for example when a
`Window` thins the sample times) sample the previous curve, producing one uniform curve instead of
unioning the base curve's sparse key times with the delta's. Curves the delta does not name are left
exactly as they were — still sparse and non-uniform, with their own time curves. A later operation
samples that curve through `sample(time)` on its own grid, so different curves can sit on different
time densities and different layers on the same curve replace values without re-fitting a spline
through coarse and fine keys together. `Animation::apply` (and `apply_edits`) remains the manual
authoring path that writes keys straight into parameter space. `Animation::curve_summary` counts the
authored and sampled curves for a stack.

`crates/agent-animation-graph/examples/curve_layers.rs` runs through both halves in one go — a
hand-authored curve with a non-uniform `TimeCurve` edited by `apply`, then a `blendshape` and a `move`
whose `Track` knots sit off the integer grid running on `step = 1`, showing which curves became
uniform `Sampled` curves and which stayed sparse, and reading the result back on a separate `step = 4`
reporting grid:

```text
cargo run -p agent-animation-graph --example curve_layers
```

## Residuals

A layer that optimizes asks its joints for things: targets the loss draws them to, constraints the
solve must meet, soft limits it prefers to keep. Not every wish is paid for. A target is a
preference — a limb asked to reach a place it cannot reach stops where its bones and its limits leave
it — and the residual says how far short it ended, in the unit of what was asked: centimetres for a
position target and for a bone, radians for an orientation target or a limit the solve pushed a joint
past. A constraint has a residual too, but a solve does not answer with one over its tolerance: it
fails first. So a listed constraint residual is a constraint the solve met, and a target's is what
the layer could not do with the joints it was allowed to move.

A target's residual and a soft bound's carry the weight their term is held at, and `weight · error`
is the pull the term puts on the solve: what it is asking the joints for, in the loss's own
gradient. A residual says what a term ended at; the pull says whether the answer was made of it.
The two are not the same number and the whole of the next section is why.

A residual of a target or of a soft bound also carries the `priority` its term sits at — the level
of the hierarchy it was solved in — and a constraint carries none, being met at every level or
failing the solve. Grouping a layer's residuals by `priority` is how an author reads what each
level did: the targets a level met and the bounds pulling there against the rows the level below
was left short of.

That is the alternative to a feasibility check. Whether a program can be met is as hard a question
as solving it — every joint has its own limits, every chain its own reach — and the solve runs
anyway; what it could not get is a number it already has, and `layers` prints it. A layer whose
target is 17.9 cm short at the landing is a layer whose author decided its joints may not reach that
far, and the number is the first thing to look at when a motion comes out wrong.

`layers` reads the stack back: for every layer — its node's `id`, and the milliseconds its `apply`
took — the joints it wrote, how far it moved and turned the joint it changed most, the corner it
added to a joint's path, the worst of each kind of target it did not meet, and the bounds its
answer leans on. `--at T` lists instead every residual one sampled time has, worst first — what the
solve at that frame asked for, how far its answer ended from it, and what each term pulled with —
and runs the graph only through `T`: the times before it are what warm-starts the solve there, so
the answer is the clip's own without solving the times after it. `--from T`, `--to T` and `--step S`
cut the times a run covers, so a run over three frames costs three frames. `--layer N` narrows
either to one layer.

A bound is a penalty, not a wall, so an answer held by one sits a *hair* past it: the bound pushes
back with `weight · violation` and it balances there, at a violation of hundredths of a radian that
reads like nothing beside a target a hand's width short. It is the pull that says which happened.
So the layer's line prints the bounds the solve leaned on as their own list, ranked by pull, and
names every joint whose bound is at work rather than only the one that ended farthest past it:

```text
      unmet: position target RElbow 17.9326 cm at 145; orientation target Hips 1.1421 rad at 128
      held:  RKnee 0.0169 rad at 129, pulling 1689; LKnee 0.0166 rad at 129, pulling 1658; RFoot 0.0154 rad at 129, pulling 1541; LFoot 0.0100 rad at 129, pulling 1001; ...
```

Read together those two lines say what a motion that came out wrong is made of. At 129 the
knees', the feet's and the hip's own bounds pull between a thousand and seventeen hundred, against
targets that pull in the tens: the answer there is made of bounds. `layers --at 128` says the same
at one frame — the knee's hinge bound pressing 1088 and the foot's swing bound 639, against a toe
tip target pulling 54 and the hips' orientation target pulling 33. The body's 1.14 rad is the
symptom; the bounds are the cause.

## What a weight weighs

A weight is squared in the loss: a term contributes `weight · error²`, so its pull is
`weight · error`. That makes weights of different kinds incomparable in a way the numbers do not
show, because the errors are in different units: a position residual is in centimetres and an
orientation residual is in radians, so a position weight multiplies cm² and an orientation weight
multiplies rad². There is no factor hidden anywhere that makes a position weight of 1 equal an
orientation weight of 1 — a target 10 cm short at weight 1 costs 100 of the loss, and a target 0.5
rad off at weight 30 costs 7.5. Ten centimetres is a hand's width and half a radian is a bent arm;
the weight says which the author cared about, not the loss.

What that does to a graph is easy to miss. A fold pole — a knee or an elbow drawn to the place its
fold would carry it to — is a position target, so a pole the limb's own bounds keep 15 cm from
where it was asked to be costs 225 of the loss per one unit of weight, seven times what a 30-weight
orientation target 0.7 rad off costs. Written as "a weak preference that only chooses which way the
fold goes", at weight 1 it is nothing of the sort: on the backflip the elbow's pole bent the spine
42 degrees out of the authored pose, and the fix was the weight (0.05) or the bound that kept the
pole from being reachable, never the solver.

A soft bound is the other end of the same scale. Its penalty is zero inside the bound, so a bound
that is at work sits just past it — the pull it holds, divided by its weight — and a bound nothing
pushes against has no row at all. That is why a bound at weight 100000 reports a violation of
hundredths of a radian and still pulls hundreds: it is holding that much back.

## Priorities

A weight says how much two rows at one level trade against each other. It cannot say that one row
is not to be traded at all, and two rows of different kinds are not even in the same units — so a
graph that has to say "this one first" gives the row a `priority`: a whole number on a target or on
a soft bound, where a larger number is a higher priority and leaving it out is `0`.

```json
{ "joint": "Hips", "orientation": {"joint": "Hips"}, "weight": 30, "priority": 2 }
{ "joint": "LHand", "position": {"point": [0.0, 30.0, 50.0]}, "weight": 10, "priority": 1 }
{ "joint": "LElbow", "position": {"point": [4.0, 24.0, 44.0]}, "weight": 1, "priority": 0 }
```

Rows at one priority are one level and are solved together as one weighted loss, as before. A node
whose rows all share a priority — which is what leaving `priority` out gives — is one level and is
solved as one program, exactly as described above. A node that sets priorities has a hierarchy, and
`ik_general` solves it one level at a time, from the highest priority down:

- The highest level is solved as a program of its own — its targets and its soft bounds, with the
  node's constraints and strict limits — and ends at a pose.
- The level below is the same program with the rows above **held** at what they reached: a position
  target's joint where that level left it, an orientation target's linear map as it left it, each
  an equality row that every step of the level is projected into the null space of (so the row
  stays put to first order and the level takes what is left of the null space for its own rows);
  and a soft bound widened by the violation that level left, so the level below may sit as far past
  it but no further.
- Every level starts at the pose the level above ended at.

So a target is never paid for with a higher one. A row at a higher priority is met first and kept;
the levels below take what the joints they may move leave, and a thing they cannot do is a residual
on their own row — a limb short of its target rather than a spine bent out of the pose it was given.
The backflip's tuck is the case in point: with the body's orientation targets at priority 2, the
swing-twist bounds at 1 and the limb targets at 0, the frame at 128 that ended 1.14 rad off the
authored hips keeps the body's orientation targets to 0.0000 rad and the bounds within 0.017 rad,
and reports the limbs short instead — the toe tip 9.4 cm, the knee 7.3 cm, the foot 5.3 cm.

Each level is solved the way the one solve is: the regularizer and the temporal prior sit in it,
choosing within what that level's rows leave. The rows held from the levels above are held by
projection, not by a penalty (`projected_step`): the step each sweep takes is the Gauss–Newton
step with `J·δ = −c` met exactly, taken in the metric `H` by the Schur complement of the level's
own Cholesky solve, so the rows stay where their level left them to first order on every sweep
— and `HELD_PENALTY` is only what the line search's merit charges a row that drifts off. The held
rows are still met within `tolerance` or the solve fails.

`crates/agent-animation-graph/examples/ik_general_rings.rs` is the case where the levels are the
whole point: a character hanging by both hands from two rings, swinging its feet fore and aft. The
hands on the rings are the level above, the swing the level below. The swing is met straight down
and asks more than the body can reach towards its ends — a wrist on a ring, the arm, the torso,
the leg is a chain of fixed length — and there the feet fall short while the hands stay on the
rings: at the forward end the hands are 0.005 cm off their rings and the feet 9.9 cm short, the
backward end 12.0 cm. At one priority the same pull splits: the hands come 5 cm off the rings and
the feet are only 6.7 cm short.

Cost: a level is one solve, so a graph with K priorities is solved K+1 times at each sampled time.
With the rows above held by projection a level is not fighting a penalty that climbs: measured on
the two examples, `ik_general_rings` over its 82 frames went from 76 s to 29 s and the trimmed
backflip priority graph (118..132, three levels) from 55 s to 1.7 s, with the answers unchanged to
the tolerance they are read at. Two or three levels are what this is meant for.

`docs/task-priority.md` is the reading behind this section: the papers (lexicographic goal
programming, null-space task priority, cascaded QP, the interior-point form IPM-HLSP), the
mathematics of holding a level, and what of all that this repository implements and leaves out.

## Controllers

Controllers are `agent-editor`'s, unchanged: a handle is one joint's own R3 and SO3 after the node
that emitted it has done its work, each with the context its data is read in
(`docs/controller-frames.md`). A later node anchors on a handle's world position or its world basis;
an editor can put a point on it.

A handle is keyed at every time the node that emits it runs, and `Controllers::at` reads it at a
time: the sample keyed there, or the one it carried at the latest time before it.

## Placements and edits

A translation is keyed in one of two ways, and the difference is what keeps a limb's bones honest.

- An **edit** (`Delta::key_translation`, and `key_pose` for a whole local pose) says the joint's bone
  is this long, in its parent's frame, from now on.
- A **placement** (`Delta::place`) says a node asks the joint to be somewhere. The layers after it
  read the joint there, and the key is written to the animation like any other; what a placement
  does not do is change the joint's bone.

Every node therefore reads the animation twice over: as it is, and with the placements left out
(`Input::animation` and `Input::unplaced`). `ik_2bone` takes its two bone lengths from the second,
so a foot that `move`, `pivot` or `pin` put somewhere is a limb that reaches for it, not a leg with a
longer shin. The first version of this crate read the bones from the composed animation and grew a
shin 2 cm long; reading them from the graph's own base instead made the knees wobble, because the
source clip keys bone offsets that change from frame to frame. `ik_general` keeps the same rule for
the limb it solves.

## The nodes

| Node | What it does |
|---|---|
| `import` | Brings one asset's scene into the graph: its skeleton (the named prim path, or the first animated skeleton), its clip animation, and the axis rules beside the asset. The only node that names an asset path. |
| `bone` | A skeleton the graph authors itself — one joint or several, no asset file. One joint is `joint` with `at` (position) and `basis` (linear map, three columns); several are `joints`, each with an optional `parent` naming a joint before it in the list and its `at`/`basis` in that parent's frame (the world for a root). Each joint's `translation`, `rotation` (`[time, [w, x, y, z]]`) and `scale` carry optional `[time, value]` keys — the clip curves the joint moves on, in its own frame; with no keys a component holds its rest value. A source flow like `import`'s, merged into a rig and addressed as `<node id>:<joint>`; move it, turn it, pin to it, solve toward it, or name it as an `orientation`'s `{ "joint": … }` target bone. A one-joint part whose joint is called `Camera` is also what `graph_camera` shoots through: a camera bone without `camera_add`. |
| `merge` | Merges two scene flows into one: the first input's joints followed by the second's (the second skeleton's `to_world` folded into its roots), one animation holding both inputs' tracks and the union of their ranges, and the list of imported `Part`s the merged rig is made of. Every part's joints are addressable as `<import id>:<joint>`, which disambiguates two characters with the same joint names. |
| `mix` | The editor: cuts a stretch of each input clip, places the cuts on one output clock (optionally stretched) and blends them, in the order written, into one clip of its own — the stretch the cuts cover, which the flow carries as its `span` so a node after it reads only those times. The first input is what plays where no cut covers the time inside that stretch; a cut's `blend` window is how it eases in over what is under it. |
| `freeze` | Keys every joint, at every sampled time, with the pose the animation has at one time. What a motion is built on when it starts from a stand rather than from the clip's own movement. |
| `move` | Places a joint at a world position plus an offset over time. |
| `turn` | Turns a joint by an angle about an axis in the world or in the joint's own frame. Relative: from where the joint is. |
| `pivot` | Turns a joint's whole world transform about a point elsewhere — a heel about the ball of the foot. |
| `pin` | Holds a joint's world position, its world orientation, or both, whatever its parents do. |
| `aim` | Swings a joint's stick toward a world direction, keeping the twist its parent gives it. |
| `ik_2bone` | Solves a two-bone limb so its end sits at a target and its middle joint is pushed toward a pole. It turns the `root` and the `middle`; the end joint keeps the orientation the animation has on it, so a hand's facing is a `pin` (or `aim`) after the node — and the `middle`'s roll about its bone is chosen to match an `orientation` (a target bone's own world orientation is `{ "joint": "Target" }`). |
| `ik_general` | Optimizes configured joint-local translation, rotation and scale components against weighted world targets, subject to world constraints and joint limits, by an interior-point method. A parameter may be one joint or a chain of adjacent joints moved as one rigid unit. |
| `blendshape` | Keys blend shape channel weights. A name is a channel of the clip's `blendShapes` list (its full path, whose track is the weight written) or an alias of the asset's sidecar (`jawOpen`), which drives one channel or several, each at a `base` — where the channel sits when the alias is 0, its rest weight — plus the alias's `scale` times the track. Two names that share a channel add their weights on it. `from` names a file of more of the same tracks, for a list too long for the graph file. Every channel it does not name keeps the weight the clip's rest sample carries. |

A blend shape channel is not a joint: a node's delta carries a second map beside its joints, one
weight track per channel, and `bake` writes those into the clip's `blendShapeWeights` array (one
array per time, so a key at a time is the whole 536 values). A name neither the rig nor the alias
table has is an error that names the nearest — the way `UnknownJoint` does. `docs/facial-animation.md`
records the face: what the asset carries, the alias table, and what is still to build.

An anchor is a fixed world point, a world point over time, a place in a joint's own frame, a joint of
the animation the node reads, or a handle a previous node handed on. Every node but `import` and
`bone` writes its `input` — `inputs` for `merge` — and every node writes an `id`. A world point over time is
`path`, written like any other track: the bare point, or its `[time, point]` keys. A place in a
joint's frame is `frame` — the joint's world transform applied to an offset — so a target written in
the pelvis' axes turns with the body through a flip and stays put relative to it. A joint of the
animation the node reads is `{"joint": "LFoot"}`, and it is read again at every sampled time: what
the layers before wrote on that bone — a `pin`'s `path`, a `move`'s offset, a `turn`'s angle — is
the curve the anchor follows. A pole is a world direction or an anchor the middle joint is pushed
toward. An orientation is a handle's basis, a joint's own world orientation at each time
(`{"joint": "LToes"}`), the joint's own world orientation at the first sampled time, or a world
linear map — the last is what plants a foot: it does not depend on what the chain above the foot is
doing, and on a chain that mirrors a side it is a reflection, which is what that chain can carry.

A value that changes over time is a `Track`: a curve through its keys, held at the first before them and
at the last after them. The curve is drawn one component at a time, as the cubic Hermite segment between
two keys whose slopes come from the keys around them, so it keeps its velocity through every key — a
motion keyed at several times flows instead of stopping at each of them — and it stays between the values
it is keyed at, so a weight never leaves the range its keys give it. A track of two keys is the
smoothstep between them. In JSON a track is either the bare value or a list of `[time, value]` pairs
rising in time.

With `step` configured, the times an operation samples are strictly the uniform grid
`start + k * step` inside `start..end` (optionally narrowed by a `Window`): input curves are sampled
on that grid through their own `time -> parameter -> value` curves, and their own sparse or
non-uniform key times are **not** merged into the sampling times. The grid's resolution belongs to
the operation, so a dense layer never makes the next node's solve times denser. Without `step`, the
sample times are the input animation's key times inside the span (or all of them), for runs that
explicitly want key-driven non-uniform sampling.

## What the solver refuses

Everything in `solve.rs` goes through the matrices a chain really composes to and never through a
rotation read back out of one, so a chain that mirrors a side or scales uniformly is no special
case. A chain that is not uniformly scaled cannot turn a joint in the world at all — a pure local
rotation cannot produce a world rotation through a shear — and `turn`, `orient` and `pivot` answer
`GraphError::NotUniform` instead of writing a key that is not a rotation.

`ik_2bone` swings each bone onto its direction in the parent's frame, as the smallest arc that
carries it there, so a knee keeps the twist its parent gives it and stays a hinge. A target out of
reach leaves the limb straight, pointing at it. It writes the rotations of its `root` and its
`middle` and no others: the end joint is the point the solve aims at, not a joint it turns, so a
hand the limb carries still faces whatever the clip's own rotation gave it. Authoring that facing is
not IK — a `pin` with an `orientation` (or an `aim`) placed after the node sets it, and leaves the
wrist where the solve put it. The one roll the two bone directions leave the middle joint free is
the node's `orientation`: the joint's world basis turns about the bone that leads to the end, as
far as it takes to face that orientation, without moving the end off its mark. A target bone's own
orientation is `{ "joint": "Target" }`; `{ "world": [...] }` names a basis, `"reference"` the clip's
first sampled facing, and a controller its handle's basis. A limb whose roll is inherited leaves
`orientation` out.

`ik_general` is a constraint solver. What it minimizes is the loss: the sum of weighted squared
residuals. A position target contributes three world-space differences, an orientation target
contributes the nine entries of the difference between world linear maps, and `regularization`
contributes the configured parameters' difference from the input animation. What it *must* satisfy
are the constraints — a joint's origin exactly at an anchor, a joint's world basis exactly a given
linear map — and the limits, inclusive bounds on the three axes of a configured component (a
translation in scene units, a scale in factors, or a rotation in radians from the joint's rest pose,
as the rotation vector of the change; a knee that bends about its local X reads as a bound on X, with
Y and Z near zero to keep it a hinge). A constraint has no weight: it is met within `tolerance`, or
the node fails and says which joint is how far off. That is the difference that matters — a foot
pinned by a weight-1 target comes off its mark when a competing target is out of reach; a foot
*constrained* does not, and no `pin` after it is needed to put it back.

A limit is of one of two kinds, and they are kept differently. The axis bounds above are strict:
they are entered as a barrier and the solve fails if one of them cannot be met. The swing-twist
bound is soft: it says how far a joint may turn off its axis and how far it may roll about it, the
solve draws the joint back inside it, and a contact that needs the room pushes through it and the
node says which joint it pushed and how far. A swing-twist bound is measured on the joint's own
rotation from its rest pose, in the joint's own frame, on the swing-twist split the editor's SO3
gizmo draws: the cone the swing may open to, and the range the twist may take. The axis is the
joint's own by default — the stick, the direction its bone follows — and may be named, which is how
a knee and an elbow are held to their hinge: their twist is the fold, and their swing is the room
the fold has to keep the hinge a hinge.

When a limb is exactly straight, its position Jacobian loses the along-bone
direction: a target or position constraint collinear with the limb leaves
`Jᵀ·r = 0`, so the weighted loss and its Gauss–Newton step see no pull to bend.
`bend_guides` adds a **temporary** barrier for this, not a minimum bend limit:

```json
"bend_guides": [
  { "chain": ["LLeg", "LKnee", "LFoot"], "pole": { "direction": [0.0, 0.0, 1.0] }, "margin": 0.05 }
]
```

Each guide names three adjacent joints (`root`, `middle`, `end`); `middle` must
have a configured rotation parameter, and `pole` is the same `direction` or
`toward` pole `ik_2bone` uses, naming which side the limb bends toward. The
guide has its own barrier parameter `guide_mu`, separate from strict limits'
`μ`, and adds one logarithmic-barrier row for the signed bend sine (positive
with the middle joint on the pole side) kept above `-sin(margin)` (`margin`
defaults to `0.05` rad). Since the boundary sits past straight on the opposite
side, a straight limb has slack `sin(margin) > 0` and a non-zero pull toward
the pole even when every position gradient vanishes. `guide_mu` anneals
quadratically to exact `0` over the first third of `iterations` (at most eight
sweeps; guides are off for fewer than three). Once `guide_mu` is `0` the guide
contributes nothing to the gradient, Hessian, merit or step cap, and early
convergence stopping is only checked after release. The remaining sweeps
therefore solve the original weighted loss and constraints unchanged — a limb
whose target is out of reach returns to exact straight rather than holding the
guide's bend, while a reachable collinear target is reached on the pole's
branch. Strict limits still bound every step while the guide is active.

Every configured component of a parameter unit's root is a variable, wherever it sits in the chain:
whether a bone is an ancestor of a target, a descendant of one, or in another branch entirely is
not asked. A chain parameter's root is its top joint; the joints below it are not variables and
stay at the local poses the animation gives them. What decides how far a unit moves is its own
step — a unit whose variables cannot move a constraint has no column in it, sees no gradient from
it, and stays where the animation has it.

A constraint is in the program at every sampled time the node is given, and a constraint has no
weight: the solve meets it or fails and says which joint is off and by how far. A foot that is
planted on the ground, in the air and planted again is not one node whose constraints come and go:
it is a stretch cut out with a `mix` (see "The timeline: `mix`"), solved on a clock of its own
where the constraint holds, and cut back into the timeline by a second `mix`. A `mix` cuts a clip
to the stretch its cuts cover and a node after it reads only the times in that stretch, so the
constraint never has to be dropped in the air.

Every sampled time is its own program. With the default `"warm_start": true`, each one starts from
the previous time's solution *delta*: the previous solution relative to the animation it was solved
from, applied to the animation this time is solved from. A clip is solved as the motion it is, and
a frame that is almost the frame before it starts almost solved, while the current frame's own
motion is still the base the delta lands on. The warm start is a shortcut, not a requirement — a
time whose warm-started solve cannot meet its constraints is solved again from the animation's own
pose, and it is the second answer that is reported when that fails too. What a time answers
therefore depends on the times sampled before it.

Turning the warm start off with `"warm_start": false` starts every sampled time from the animation
the node is handed at that time. A later layer that refines an earlier layer's motion can leave the
warm start on now: the previous time's delta is applied to the current time's refined animation, so
the coarse motion at each time stays the base and the fine solve does not carry the previous
frame's pose over it.

The warm start alone is only the initial point of a local solve; it does not choose between
equally valid corrections once the constraints are met. `"warm_weight"` adds a temporal prior to
the loss: a weighted residual between this time's solved delta and the previous time's delta (for
rotation, the shortest rotation between the two rotation deltas). At `0` the solver only starts
from the warm delta; a larger value holds the correction near the previous time's, which keeps a
redundant chain's nullspace from jumping between branches while hard constraints still decide the
contacts. It is in force only while `warm_start` is true and a previous time's delta exists.

The method is one coupled system. Every variable of every parameter unit is in the same program,
and each sweep builds the global Gauss–Newton Hessian of the loss, the barrier over the limits and
the soft limits, together with the constraints' Jacobian:

```text
H = J_rᵀ·J_r + ρ·J_cᵀ·J_c      g = J_rᵀ·r + J_cᵀ·(λ + ρ·c)      step = −H⁻¹·g
```

That is MuJoCo's Newton Hessian `M̂ + Jᵀ·D·J` with the constraint weight `D = ρ`: symmetric positive
definite, and Cholesky-factorized with no pivoting. The constraints therefore couple across every
bone they touch — a contact on an ankle is moved by the hip, the leg and the ankle's own
translation in one step — and a bone whose variables cannot move the contact has no column in
`J_c` and stays where the animation has it. A chain unit moves as one bone: only the root's
variables are in the system, and the locked joints below it follow the root. The rows' Jacobians
are closed-form in `f64` and stored sparse by row (checked against central differences in tests).

The strict limits are kept satisfied and are entered as a logarithmic barrier, so at a barrier
parameter `μ` the program is

```text
minimize  loss(x) − μ Σ log(slack of its limits)
          +  v Σ (past its soft limits)²
          +  Σₖ (λₖ·cₖ(x)  +  ½·ρ·cₖ(x)²)
```

where the last term holds the equality constraints as an augmented Lagrangian — the multipliers `λ`
beside a penalty `ρ`. The weight a limit carries is `μ / slack²`: it grows by itself as the joint
nears the bound and vanishes away from it. A step is taken as far as fraction-to-boundary keeps
every slack positive, then backtracked until the merit falls, and the multipliers update on the
point the step landed on, `λ += ρ·c`: the method of multipliers, so a contact is pressed home by
its multiplier rather than by a penalty climbing to infinity. `ρ` starts at 10 and rises a decade
only while a violation has not fallen to a quarter of what it was. `μ` is lowered a decade every
third sweep — and again when three sweeps stop paying — towards `tolerance / 10m`, where `m` is
how many limit rows there are (`m·μ` bounds how far the answer can be from the constrained
optimum). With no strict limit rows there is no barrier at all: `μ` is zero from the first sweep,
and the sweeps that stop paying go on to the penalty and then to the stop instead of decaying a
`μ` whose floor is zero. `iterations` bounds the number of sweeps, `barrier` is where `μ` starts,
`tolerance` is how far a constraint may be from met (and the soft loss's residual when there is no
constraint),
and `damping` regularizes the normal matrix, raised tenfold when a step is refused and lowered
after a full one. The solve stops when the KKT residual — the gradient with `J_cᵀ·λ` in it, the
constraint rows, the limit violation and `m·μ` — is within `tolerance` on two sweeps running, when
the iterations run out, or when nothing moves; and it fails, naming what is off, when a constraint
is not met. Whether the local optimum it reaches is the one wanted is decided by the targets'
weights and by targets a joint can actually reach.

The soft swing-twist bounds are in the same program, as a penalty on what is past them rather than
as a barrier over them: `v` is the weight the bound carries, the same for every row of it
(`DEFAULT_SOFT_LIMIT_WEIGHT` when the configuration does not say). The penalty is zero while the
joint is inside the bound, so a limit costs nothing to keep and everything to break, and the
weight it is held at decides how hard a contact has to push to get through it. A soft bound is not
part of the convergence test — the solve stops when the constraints are met, and a bound that was
broken on the way there is reported with the joint and how far past it the solve went, not as a
failure.

That order is the point of the bound, and it holds because the two are held differently: a
constraint is an equality, its multiplier accumulates on every accepted step and its penalty rises
while the violation stops falling, so the pull of a contact that cannot be met otherwise grows
without bound — where a soft bound is a penalty at a fixed weight, and its pull is bounded by that
weight. A contact that needs the room therefore pushes the joint through the bound, and the bound
is reported; a target that does not need it is answered by the bound. A bound held far above the
targets' weights — a hundred thousand is the default — is one the motion's ordinary targets will
not break, and a bound held near them is one the pose gives up as soon as it wants to.

The cut locus is the one place the parameterization itself is in the way. A rotation variable is a
rotation vector in the joint's parent frame, and its left Jacobian degenerates at a half turn;
`"recenter"` (default true) keeps it away from there. A rotation variable whose turn has passed
0.8π while the solve is stalling — damping above one, which is a singularity rather than a
transient overshoot — has its turn absorbed into the base the variable multiplies and the variable
reset to zero, so the rotation vector never has to cross the singularity. The pose is unchanged,
the multipliers, penalty and barrier carry over, and the regularizer and the temporal prior still
measure from the fixed animation.

The limb keeps the bones the animation gave it. From each position target or constraint up to the
topmost configured joint below it, a joint's offset is read — and written back — with every
placement a layer before made left out, as `ik_2bone` reads its two bones. A `move` or `pin` on the
end of a limb then says where the limb is to reach, not how long its bones are. Solved against the
placed offset instead, the limb reaches the target with a bone bent away from the one the mesh is
skinned to, and the joint comes apart: that was the first version of the example below, with the
ankle 20 cm off the shin's axis. Where the topmost configured joint was placed is where it is; the
limb starts from there. The offsets go back at every sampled time, including a time at which no
target and no constraint is active and there is nothing to solve: a limb a `pin` placed stays the
length the animation gave it while nothing asks anything of it.

Only configured components that changed are keyed.
Translations are animation edits, not placements, so a general solve may change a bone length when
translation was explicitly configured. Target weights are tracks, and a target whose weight is zero
at a sampled time is absent from that time's loss.

## Writing a graph as JSON

`GraphConfig` is the whole graph as data: the times to sample and a list of nodes, each tagged by
`type`. Every node has a unique `id`; an `import` node has an `asset` (and optionally a `skeleton`
prim path) and no input; a `merge` node has `inputs`; every other node has `input`, naming the
node whose flow it reads. `Graph::from_json` reads one without a rig in hand: a joint a node
names is looked up when that node is built, against its input flow's rig. The same document can
be built in Python instead of written by hand — see *Building a graph in Python* under "The
Python API" below.

```json
{
  "times": { "start": 101.0, "end": 173.0, "step": 1.0 },
  "nodes": [
    { "id": "char", "type": "import", "asset": "examples/HumanFemale.walk.usdc" },
    { "id": "hold", "type": "freeze", "input": "char", "at": 0.0 },
    { "id": "hips", "type": "move", "input": "hold", "joint": "Hips", "to": [0.0, 8.0, 73.0], "emit": "hips" },
    { "id": "leg", "type": "ik_2bone", "input": "hips", "root": "LLeg", "middle": "LKnee", "end": "LFoot",
      "target": { "point": [6.5, 0.4, 10.5] },
      "pole": { "direction": [-0.7, -0.7, 0.0] } }
  ]
}
```

### More than one character

Two `import` nodes and a `merge` put two characters in one graph rig. The merged rig concatenates
the first input's joints and then the second's, folding the second skeleton's world transform into
its roots, so a `move`, `turn`, `pin` or `ik_general` node sees one world for both characters.
A joint of the merged rig is named the way it always was (`Hips`), or as
`<import id>:<joint>` (`b:Hips`, `b:Root/Hips`) when the import id matters — which it does for two
copies of the same asset, or whenever a joint name is shared. An unqualified shared name resolves
to the first part, as it did before merges were multi-character.

```json
{
  "times": { "start": 1, "end": 48, "step": 1 },
  "nodes": [
    { "id": "a", "type": "import", "asset": "assets/khronos/CesiumMan/CesiumMan.usdc" },
    { "id": "b", "type": "import", "asset": "assets/khronos/RiggedFigure/RiggedFigure.usdc" },
    { "id": "pair", "type": "merge", "inputs": ["a", "b"] },
    { "id": "hold", "type": "freeze", "input": "pair", "at": 1 },
    { "id": "place_b", "type": "move", "input": "hold",
      "joint": "b:torso_joint_1", "to": [1.8, 0.0, 0.7] }
  ]
}
```

`run --out` bakes the merged animation back into **one skeleton prim per character**, not into one
merged skeleton prim. The first imported character's asset (or the one `--skeleton` names) is the
base of the output copy, exactly as a single-character run did; every further character's asset is
flattened and its prims are copied into the output root layer under a new top-level `Xform` named
after its `import` id — `/b/Z_UP/Armature/Armature` — with every internal relationship, binding and
blend-shape target re-rooted beneath the prefix. Each character's slice of the final animation is
un-folded into that character's own frame (undoing the merge fold on its roots) and baked into its
own clip, and the stage's time range is set to the union of the graph's range. The output is thus a
`CharacterScene` with two skeletons, two clips and both characters' meshes, which `describe` lists
in full, `measure(skeleton=...)` reads one skeleton at a time, `render_clip` frames and renders
together, and `SkinRenderer` gives a uniform per skeleton.

The trade-off is deliberate. Writing the merged single skeleton would mean re-binding the second
character's meshes, `geomBindTransform`s, joint subsets, blend shapes and materials into a new
joint list, and could exceed the renderer's 256-joint uniform per skeleton; writing each asset's
own skeleton keeps every asset's USD structure intact, keeps each character inside its own
256-joint uniform, and leaves single-character graphs byte-for-byte on their old path. What the
merged graph still cannot do is separate two parts' bindings: a blend shape channel both assets
speak is one channel in the merged rig and keeps the first input's weights, and a graph node
solves both characters' joints in one merged rig (so a coupled interaction is written against
`a:`/`b:` names as above). Only the base asset's sidecar (`name.axes.json`: axis rules, face
aliases and time curves) is copied beside the output; the extra characters' own sidecars are not
merged. Assets are placed in one stage without unit conversion, so use assets whose stage units
and up axis agree (or scale/place them with the graph).

A general solve names its adjustable parameters and any number of targets. A string parameter
means translation and rotation; the object form selects components explicitly. A parameter is one
rigid unit: `joint` names a single joint, and `chain` names adjacent joints from the chain's root
down, each the child of the one before it:

```json
{
  "times": { "start": 101.0, "end": 129.0, "step": 1.0 },
  "nodes": [
    { "id": "char", "type": "import", "asset": "examples/HumanFemale.walk.usdc" },
    {
    "id": "solve",
    "input": "char",
    "type": "ik_general",
    "parameters": [
      "Hips",
      { "joint": "LLeg", "components": ["rotation"] },
      { "joint": "LKnee", "components": ["rotation"] },
      { "joint": "LFoot", "components": ["rotation"] }
    ],
    "targets": [
      { "joint": "LFoot", "position": { "controller": "foot.L" }, "weight": 1.0 },
      { "joint": "LFoot", "orientation": { "controller": "foot.L" }, "weight": 0.25 },
      { "joint": "LKnee", "position": { "point": [-8.2, -10.4, 32.4] }, "weight": 0.25 }
    ],
    "constraints": [
      { "joint": "LFoot", "position": { "controller": "foot.L" } },
      { "joint": "LFoot", "orientation": { "controller": "foot.L" } }
    ],
    "limits": [
      { "joint": "LKnee", "component": "rotation",
        "min": [-0.05, -0.15, -0.15], "max": [2.62, 0.15, 0.15] },
      { "joint": "LKnee", "swing": 0.25, "twist": [0.0, 2.7], "weight": 100000.0 }
    ],
    "iterations": 512,
    "tolerance": 0.001,
    "barrier": 0.1,
    "damping": 0.001,
    "regularization": 1.0,
    "warm_start": true,
    "warm_weight": 0.0,
    "recenter": true,
    "emit": "solved.foot"
  }]
}
```

`emit` hands on the first parameter unit's root controllers under the given name. `warm_start`
defaults to true and carries the previous time's solution delta onto the current time's
animation; false starts every time from that animation alone. `warm_weight` defaults to 0 (no
temporal prior); a positive value includes the residual to the previous time's delta in the loss.
`recenter` defaults to true and keeps a rotation variable out of the half-turn cut locus, where the
rotation vector's left Jacobian degenerates: a turn past 0.8π that the solve is stalling on is
absorbed into the base the variable multiplies and the variable reset to zero; the pose, the
regularizer and the prior are unchanged by it, and false turns it off. Position anchors
and orientation sources are the same `AnchorConfig` and `OrientationConfig` used by the other
nodes, including previous controllers and `reference` orientation. A limit is of one of two kinds.
A limit that names a `component` gives each axis a `min`, a `max`, or neither, and is kept
strictly: the solve fails if it cannot be met. A limit that names a `joint` and a `swing` and/or a
`twist` is the soft one: `swing` is the cone the swing may open to, `twist` the range the twist
may take, `axis` the axis the split is taken about (the joint's own stick when it is not named),
and `weight` how hard the bound is held. A target and a soft bound may carry `"priority"`: a whole
number, a larger one a higher priority, `0` when left out — rows at one priority are one level of
the hierarchy described above, and each level holds what the ones above it reached. A target or a constraint may name a
`path` instead of a `point` — a world position over time — so a knee can be asked to follow the
circle its two bone lengths leave it on rather than a single spot it cannot reach. A constraint
holds at every sampled time its node is given: a contact that is in force only for part of the clip
is a stretch cut out with a `mix` and solved on its own (see "The timeline: `mix`"). An anchor
may be `{"frame": {"joint": "Hips", "offset": [0.0, 17.8, 19.6]}}`, a place in a joint's own frame.

### The timeline: `mix`

An animation is a clip: curves of value against parameter, with no time of their own and no
opacity. Where a clip plays, how fast, and what it fades over is `mix`'s work — the editor of the
graph. It reads any number of input clips of **one rig** (merge characters first; two rigs are
refused), and its `clips` list is the edit, applied in order:

```json
{
  "id": "shot", "type": "mix",
  "inputs": ["base", "reach"],
  "clips": [
    { "input": "reach", "from": 140, "to": 168, "at": 132, "stretch": 1.25,
      "blend": [132, 140] }
  ]
}
```

- `input` names one of the mix's `inputs`; `from`/`to` cut that stretch of the clip out (the whole
  clip when left out); `at` places the cut on the **output** clock (the previous cut's end, and the
  first sampled time for the first cut, when left out).
- `stretch` is output time per input time — 2 plays the cut at half speed — and `duration` is the
  same thing said as the output length; `input_time = from + (t - at) / stretch`.
- `blend` is a window `[start, end]` in output time across which the cut rises from weight 0 to 1
  over what is under it; `{"from": …, "to": …, "ease": "smooth" | "linear"}` names the easing
  (smoothstep when left out). Any window may be given — one that starts before the cut, or runs
  past it. A cut with no `blend` is a hard replacement over its span.
- The cuts are laid over one another in the order written: pose is blended per joint — positions
  and scales lerp, rotations slerp the short way — and every blend shape channel is lerped with
  them. The **first input is what plays** wherever no cut covers the time — inside the stretch the
  cuts cover.

The output is a clip of its own, and **the clip is the stretch its cuts cover**: from the earliest
cut's start to the latest one's end, every joint and channel keyed at every sampled time inside it,
the range set to that stretch, no controllers. The flow carries that stretch as its `span`, and a
node after the mix reads only the times in it — so a stretch of a clip can be **cut out with one
mix, solved and keyed on a clock of its own, and cut back into the timeline by another**:

```json
[
  { "id": "cut", "type": "mix", "inputs": ["clip"],
    "clips": [ { "input": "clip", "from": 120, "to": 140, "at": 0 } ] },
  { "id": "solve", "type": "ik_general", "input": "cut", "parameters": [ … ], "targets": [ … ] },
  { "id": "back", "type": "mix", "inputs": ["clip", "solve"],
    "clips": [ { "input": "clip", "from": 101, "to": 182, "at": 101 },
               { "input": "solve", "from": 0, "to": 20, "at": 120, "blend": [114, 126] } ] }
]
```

That is what a constraint which is only in force for part of the clip needs: the solve node works
on the cut stretch alone, where its constraints hold, and the second mix lays the result back over
the whole timeline with a `blend` window on each seam. A cut that places a clip playing straight
(from == at, stretch 1) returns the first input to the clock; a later cut of it with a `blend`
window is how a transition out of an authored stretch is written.

A step node carries no weight of its own: `ik_2bone`, `aim` and the rest fill their delta at every
sampled time they are given, and a limb that comes and goes in time is a branch of the graph cut in
by a `mix` — the same graph with the node in it, and without it, on either side of a cut whose
`blend` window is the fade. `ik_general`'s weights are the loss's, not the clip's: they say what a
target pulls with against the other terms of the solve. Its constraints are in force whenever its
node runs, which is why a contact that is only in force for part of a clip is a stretch cut out to
be solved and cut back in — as the backflip's fine layer does below.

### Coarse to fine: chains as rigid units

A chain parameter moves its joints as one unit. Only the chain's root — its first joint — has
variables, and only the components named on that parameter are variables; every joint below the
root keeps the local pose the input animation gives it. The chain therefore has three variables
per configured component, however many joints it holds, instead of three per joint. A chain must
be a contiguous parent-to-child path, and no joint may belong to more than one parameter of the
same node.

A coarse chain of `k` bones from an original chain of `n` joints is a partition of the joints into
`k` contiguous, non-overlapping chains, each written as its own parameter. The `k` roots are the
coarse bones; each root carries the coarse rotation, and every other joint in its chain is locked
to the pose the input animation gives it. For a six-joint chain `A-B-C-D-E-F`, a three-bone coarse
chain is:

```json
"parameters": [
  { "chain": ["A", "B"], "components": ["rotation"] },
  { "chain": ["C", "D"], "components": ["rotation"] },
  { "chain": ["E", "F"], "components": ["rotation"] }
]
```

The roots `A`, `C` and `E` are the three coarse joints; `B`, `D` and `F` follow rigidly. A finer
pass splits one group — for example, listing `C` and `D` as two single-joint parameters — to add
that joint's freedom.

That is the coarse half of layered authoring. A first `ik_general` names long chains, so it solves
the main joints with few degrees of freedom and leaves the joints inside each chain rigid. A later
`ik_general` in the same graph reads the keys the first one wrote and names shorter chains or the
joints on their own, unlocking one more joint's rotation for the fine pass. The later node repeats
only what it needs to control; its input is already the coarse result.

Which joints the first layer may move is the other half. A coarse layer that can move the body is a
layer that will, when a limb target is out of its reach: the body's only hold on its pose is then the
regularizer, and a target weighted 10 against a regularizer weighted 0.1 is met by the spine. What
the coarse layer is allowed to move is a decision the graph makes, not one the solver can make for
it; the backflip below keeps the body out of the coarse layer for that reason.

```json
{
  "times": { "start": 0.0, "end": 24.0, "step": 1.0 },
  "nodes": [
    { "id": "char", "type": "import", "asset": "examples/HumanFemale.walk.usdc" },
    {
      "id": "coarse",
      "input": "char",
      "type": "ik_general",
      "parameters": [
        { "chain": ["RArm", "RElbow", "RHand"], "components": ["rotation"] }
      ],
      "targets": [
        { "joint": "RHand", "position": { "point": [0.0, 30.0, 50.0] }, "weight": 1.0 }
      ],
      "regularization": 0.02
    },
    {
      "id": "fine",
      "input": "coarse",
      "type": "ik_general",
      "parameters": [
        { "joint": "RArm", "components": ["rotation"] },
        { "joint": "RElbow", "components": ["rotation"] },
        { "joint": "RHand", "components": ["rotation"] }
      ],
      "targets": [
        { "joint": "RHand", "position": { "point": [0.0, 30.0, 50.0] }, "weight": 1.0 }
      ],
      "regularization": 0.02
    }
  ]
}
```

The first node has only the shoulder's three rotation variables for the whole arm; the second
frees the elbow and wrist, so they can bend while the shoulder still carries the reach. Each node
defaults every unmentioned joint to the animation it reads, so the second node's result is a
refinement of the first's pose, not a fresh independent solve.

## The Python API

`crates/agent-animation-daemon` is the entry point an agent uses instead of a scratch example;
`python/agent_animation.py` is its flat Python client and starts the daemon on demand:

```python
import agent_animation

client = agent_animation.connect()
client.describe(asset="examples/HumanFemale.walk.usdc")
client.measure(asset="examples/HumanFemale.squat_pick.usdc", height=["Hips:0"], angle=["LLeg:LKnee:LFoot"])
client.run_graph(graph="squat.json", out="copy.usdc")
client.run_graph(graph="squat.json", node="leg", out="leg.usdc")
client.paths(graph="squat.json", layer=14, joint=["LFoot"], out="paths.png")
client.layers(graph="squat.json", at=131)
```

`describe` returns what a graph has to be written against: joints and their parents, where they sit
at rest and in the bind pose, which way they face at rest (`rest_basis`, the joint's rest world
linear map as three columns — the form an `orientation` target's `world` takes, and what a hand's
world orientation is built from), how long their bones are, the axis rules' stick for each, the
clip's keys and the stretch that plays, and the stage's rate. `measure` prints numbers over a stretch of a
clip: a joint's height above a ground level, its distance from a point, the distance between two
joints, the angle at a joint between two others. `run` composes a graph and, with `--out`, bakes it
into a copy of the asset the graph's own `import` brought in — the source is never written to. A
merged graph writes every character the final flow contains into that one stage, one skeleton and
clip each, the extra characters under top-level prims named after their `import` ids (see "More
than one character"); a single-character graph writes the same copy it always did. It prints a line
per layer the way `layers` does: the keys it wrote, the joints, how far it moved and turned them,
the corner it added, and what its solve asked for and did not get — so a graph says what it moved
and what it missed before it is kept. `--skeleton <path>` names a skeleton prim path among the
imported scenes: for `run --out` with one character it picks the skeletal prim to key there (the
camera bone beside a character, say); with several characters it picks which character's asset is
the base copy, and every character's own skeleton is keyed. `layers`, `run` and `paths` take no
`<asset>` — the graph imports its own. Each command takes `--json`.

`run`, `layers` and `paths` also take `--node <id>`: the graph is read only as far as that node.
`Graph::compose_until` composes the node and what it reads and skips every other node, and the
answer is the flow that node holds — the one the whole graph gives it, bit for bit, since a node
reads only what its inputs hand it. With `--out`, that node's clip is what is baked; `layers`
lists the layers it reads and their residuals, and `paths` traces that clip rather than the
graph's last one. That is how one node is looked at on its own — a limb solve, a `mix` cut, the
animation before a merge: an unfinished branch after the node does not have to compose at all, and
what comes out is a clip of its own.

### One time on its own

`layers --at T` does not compose the whole clock: it asks the graph for one time
(`Graph::compose_at`) and composes only what answering that time needs, pulled back through the
graph along what each node reads (`NodeConfig::time_reads`):

- a node that reads its input at the times it is given is applied at the one time asked for — a
  pointwise graph of forty nodes costs forty solves, not forty times the clock;
- a node whose answer at one sampled time follows from the sampled time before it —
  `ik_general` with `warm_start` — is applied at every sampled time up to the asked one, in
  order, and every one of those times pulls its own inputs along: the chain runs in space and
  time exactly as the solve depends on it. That is what the warm start means. Asking time 131 of
  the squat example solves its three `ik_general` layers at 101..131 (31 times) and every other
  layer at 131 alone: 2.3 s instead of 4.0 s over the whole clip, with the same residuals;
- a `freeze` pulls the one time it holds its input at; an orientation `reference` pulls the clip's
  first sampled time — `Input::first`, which is how a pin still holds the pose the whole
  composition holds it at rather than the pose at the asked time; a `mix` pulls the input time
  each of its cuts reads at the asked output time;
- a read at a time the input is not sampled at is a spline read, and a Catmull-Rom curve reads
  one time out of four keys: the two it falls between and one more on each side. So a `freeze` at
  a time between samples, or a cut whose stretch lands between samples, composes the input at
  those keys and at nothing else. The value read at the time is the one a composition of the
  whole clock gives, because those four keys are the keys that composition would have read;
- a time the graph's clock does not sample is asked for the same way: the target is composed at
  the keys around it and the answer is read out of them. A time before the first key or after the
  last is held at it, so its one key is the whole answer.

The demand needs a `step` on the graph's `times` — without one the sampled times are the clip's
own keys, and a single time is answered by the whole composition as it always was. Each layer of
the `--at` answer carries `solved`: how many sampled times it was solved at, which is one for a
pointwise node and the length of the chain for a warm-started one. `Stack::layer_times` is the
same record for a caller of the library.

### The node cache

An author edits a graph and runs it again and again, usually changing the last few nodes. The
daemon therefore keeps a **node cache**: a node's answer, keyed by exactly what it was worked
out from, so a composition reuses every node the edit did not touch (`Graph::Cache`,
`compose_window_cached`, `compose_until_cached`, `compose_at_cached`).

A node is a pure step — its answer is a function of its configuration, the flows its inputs hand
it and the times it is applied at — so it is keyed by a hash over those:

```text
key(node)   = H( kind, the node's configuration without its id,
                 the keys of its inputs, the times it is applied at,
                 its clip's first sampled time, the graph's step )
key(import) = H( its id, the asset path, the skeleton, the asset file's size and mtime,
                 the sidecar's size and mtime )
```

- a step's key does not carry its id, so a node renamed is still a hit; an `import`'s does,
  because the id is the name of the part it brings in;
- a node's key carries its inputs' keys, so changing one node invalidates that node and
  everything after it, and its siblings stay hits;
- a rewritten asset, sidecar or `blendshape` `from` file is a new input (size and mtime are in
  the key), so an asset produced by `units`, `camera_add` or a fetch composes again;
- the times a node is applied at are in its key: a different `--from`/`--to`/`--step` window, or
  a different time asked of `compose_at`, is composed again. Two runs over the same clock — a
  whole `layers`, then a `render_still` at one time of it — share the `import` nodes and every
  node the two give the same times;
- the cache lives in the daemon's memory, is bounded by entries (64 by default; each entry holds
  a whole animation, so it is counted in entries rather than bytes), and
  `AGENT_ANIMATION_GRAPH_CACHE` sets the count (`0` turns it off).

The answer a cached composition gives is the answer of a fresh one: `Stack::layer_cached(index)`
says which layer was answered from an entry instead of applied, `Stack::cache_hits()` and
`Stack::cache_misses()` count the nodes, and `layers`, `run_graph`, `paths`, `render_still` and
`render_clip` report them (`cached` per layer, `cache: {hits, misses}` at the top). Each takes
`cache: false` to compose from scratch.

### Rendering a graph

`render_still` and `render_clip` take a `graph` (and a `node`, `time` for a still) instead of an
`asset`, and render the graph's composed animation directly: **USD is only what an `import` node
reads**. `Animation::evaluation` lifts a composed animation into the same `Evaluation` a
`Character` evaluates its clip into — each joint's world transform and `world * inverse(bind)`,
and the blend-shape weights — and the renderer uploads that; `Stack::scene` supplies the meshes,
materials, textures and skin bindings the renderer syncs once.

- a still asked for `time = T` composes on demand (`compose_at`), so only what T needs is
  solved, warm chain included; the frame is the one a whole composition gives (measured on the
  squat example: the still rendered from the graph and the still rendered from a baked copy of it
  are the same PNG, byte for byte; a camera-bone graph differs from its bake in 13 channel samples
  of 230,400, the USD round-trip's f32 rounding);
- a clip composes the graph's clock once and evaluates every frame at its time — the frames a
  bake would have played, without writing the bake;
- a rig that carries a camera part (`camera_add`'s one-joint `Camera` skeleton, imported and
  merged in) shoots through it;
- the `curves` overlay is drawn from an asset's clip editor, so it stays an asset option for now;
  `skeleton` works for both.

`run_graph --out` still bakes a graph into a copy of its asset's USD when a file is wanted (an
example, something to import elsewhere); the renderer and the benchmark do not need it — the
source's `graph.json` is what is rendered.

`paths` traces where something is at every sampled time: a joint (`--joint`), or a handle a node
emitted (`--controller`). It reads a graph's final flow (`--graph`), or — with `--layer N` — the
animation and the handles as the layers before step layer `N` (in topological order) left them,
which is what that layer's anchors read. It prints the largest step between two consecutive samples and the
times it is between, so a jump names itself, and with `--out` it draws every trajectory into one
picture: a dot per sample, joined by lines, in a view (`--view side|front|top|xy|xz|yz`) whose
horizontal and vertical directions are taken from the character's root joint.

`layers` prints what each layer of a graph did: the keys it wrote, the joints it wrote them on,
the joint it moved farthest from where it found it and the one it turned most (in centimetres and
degrees, with the time), the corner it added to a joint's path — the same measure `jumps` reports —
the worst of each kind of target it did not meet, and the soft bounds its answer leans on with the
pull each puts on the solve. With `--at T` it lists every residual of that one sampled time, worst
first: each target, constraint and bound at work with its joint, its error, the weight it is held
at and the pull that weight gives it. `--layer N` restricts either to one layer, and `--json`
prints the numbers as data: each layer's line as fields, and its `residuals` — every residual the
layer has at every sampled time, each with its joint, kind, unit, error, `weight`, `pull`, `time`
and `priority`. The JSON is the whole record; what an author wants out of it — one time, one level,
one joint — a script takes from it, rather than a flag that leaves parts of it out. The line
carries the node's `id` and the milliseconds its `apply` took; `--at`, `--from`, `--to` and `--step`
decide which sampled times the graph runs over (as above); and an error from a node names it —
`error: node solve: …`. `run` takes the same time flags and the same per-node `id` and `ms`.

The daemon's `render_clip` command is still how a motion is looked at: it renders a clip to an
H.264 file, through the asset's camera bone when it has one and through a fixed camera framed on
the whole motion otherwise; `render_still` renders one PNG through the same warm renderer.

### Reading one frame

`frame` answers the evaluated pose a picture is drawn from, without drawing one. For an `asset`'s
clip or a `graph` at one `time` (composed on demand, as a still is) it gives every joint's
`local` pose — translation, rotation as `(w, x, y, z)`, scale — and its `world` transform:
translation, rotation, scale and `basis`, the world linear map as its three columns, the form an
`orientation` target's `world` takes. It also carries every blend shape weight of the clip, the
clip's `range`, and the node cache counters. `joint` narrows the answer to the joints named — a
path, a short name, or `<import id>:<short>` for a merged graph — and `channel` to those blend
shape channels; `skinning: true` adds the `world * inverse(bind)` matrices the renderer uploads.
`python/agent_animation_frame.py` reads the answer by name: `position`, `basis`, `axis`, `local`,
`weight`, `distance`, `direction`.

### Building a graph in Python

Hand-writing the JSON is fine for a graph of three nodes and painful for one of forty.
`python/agent_animation_graph.py` does not put a class around the document: in Python a graph *is*
the document — `{"times": {...}, "nodes": [...]}`, a plain `dict` — and nodes are added, patched,
generated in a loop and cut down with Python's own list and dict operations. What the module holds
is the vocabulary the fields are written in, and a few functions over the document itself.

```python
import agent_animation_graph as ag

graph = ag.graph(start=101, end=173, step=1)        # {"times": {...}, "nodes": []}
graph["nodes"] += [
    {"id": "char", "type": "import", "asset": "examples/HumanFemale.walk.usdc"},
    {"id": "hold", "type": "freeze", "input": "char", "at": 101},
    {"id": "foot", "type": "move", "input": "hold", "joint": "LFoot",
     "to": [6.5, 0.4, 10.5], "emit": "foot.L"},
    {"id": "planted", "type": "pin", "input": "foot", "joint": "LFoot",
     "orientation": ag.reference(), "emit": "foot.L"},
    {"id": "hips", "type": "move", "input": "planted", "joint": "Hips",
     "by": ag.track((101, [0, 0, 0]), (173, [0, 0, -12])), "emit": "hips"},
    {"id": "leg", "type": "ik_2bone", "input": "hips",
     "root": "LLeg", "middle": "LKnee", "end": "LFoot",
     "target": ag.controller("foot.L"), "pole": ag.direction([-0.7, -0.7, 0.0])},
]
ag.check(graph)                 # ids, reads and cycles — the graph's own relations
ag.save(graph, "squat.json")
client.run_graph(graph=graph, out="baked.usdc")
```

A node's fields are the JSON ones above — an `import` names its `asset`, a `bone` names its `joint`
or `joints` (and their `at`/`basis` and keys), a `merge` and a `mix` name their `inputs`, every
other node takes one `input` — and the daemon validates them, naming the node it refused. What the
module adds instead is the vocabulary a field's *value* is written in, so that a value is built
once and cannot be misspelled: `bone` and `bone_joint` for the node's own fields (a source node
the graph authors a skeleton with: no asset, merged in and addressed as `<id>:<joint>` — a target
bone, or a camera bone for a graph that shoots through it; `bone_joint` is one of its joints, with
its `parent` and its keyed `translation`/`rotation`/`scale`); `point`, `path`, `joint`, `frame`,
`controller`,
`reference`, `world`, `local`, `direction`, `toward` and `track` for anchors, axes, poles and
values over time; `clip` for one cut of a `mix`; `parameter` and `chain` for `ik_general`
parameters, `position_target`/`orientation_target` for its targets,
`position_constraint`/`orientation_constraint`/`bone_constraint` for its constraints, and
`axes_limit`/`swing_twist_limit` for its limits. Each returns the JSON value its field takes:
`ag.point(1, 2, 3)` is `{"point": [1.0, 2.0, 3.0]}`, `ag.track((0, 0.0), (24, 1.0))` is
`[[0.0, 0.0], [24.0, 1.0]]`.

Over the document: `ag.check(graph)` refuses what the graph itself has to hold — an id used twice,
a read naming no node, a cycle, a `mix` cut that is not one of the mix's inputs, an `import` with
no asset, a `bone` with no joint (or both `joint` and `joints`), a `times` that is not a span. `ag.node(graph, id)` is that node's dict as the graph
holds it, `ag.ancestors(graph, id)` every id it reads, and `ag.until(graph, id)` the graph cut
down to them — the same part `run_graph(..., node=id)` composes. `ag.to_json`, `ag.save` and
`ag.load` are the file form, so what a script builds and what it writes to `graph.json` are the
same object. The `animation` skill carries `animation.graph(start, end, step)` for that empty
document, and `animation.run_graph`/`layers`/`paths` take the dict where they take a path.

Because the graph is the document, nothing converts it and nothing hides it: a list index in a
traceback is that node in the file, `graph["nodes"][-1]` is the node written last, and a graph
loaded from disk can be patched and run without going through an API that has to know every node
kind. A vocabulary that mirrors the node kinds instead (a method per kind) is a second schema to
keep in step with `NodeConfig`; what this module repeats of the daemon is deliberately only what
the relations are, and the daemon stays the one place a field is defined.

## The squat and pick example

`crates/agent-animation-graph/examples/squat_pick.rs` writes the clip the ad-hoc example used to
write, as a graph of an import node, 36 step nodes and one `mix`: the feet are planted and turned
out, the hips descend and pitch, the spine and head lean, each leg is solved to its planted foot,
the right arm reaches a point on the ground and the fingers close — that arm and its fingers are a
branch of the graph, cut into the timeline over the reach with a `blend` window and cut out again
as the hand comes home. What it reads from the asset is the stance — which way the character
faces, where the ground is, how long the legs are, the world orientation a flat foot lies in — and
everything else is nodes and tracks.

The order matters, and it is the one rule worth remembering: **the feet are planted before the body
moves.** `turn` and `pivot` work from where a joint is, so a foot's handle carries the world
orientation the foot is to keep only while nothing above it has moved yet; the leg is solved to that
handle once the hips have gone down, and `pin` puts the foot back with the orientation the handle
carries. Planted after the hips move, the same graph gives a foot that leans with the shin.

Measured against the file the ad-hoc example wrote, the graph reproduces the motion: at the bottom
of the squat the hips are 29.5 cm above the ground (was 29.5), the knees are bent 139.6° and 139.3°
(were 139.6° and 139.3°), the ankles have lifted 0.52 cm with the heels (was 0.52), the balls of the
feet are within 0.04 cm of where they were planted, and the fingertip is 1.27 cm above the ground
(was 1.21).

The bake writes every key the composed animation holds. A key is a point the curve is made to pass
through, not only a value: the clip's curve is read back through the same spline, so a key whose
value the curve already has is written too, or a still stretch would be left to interpolate from the
moving keys on either side of it. (`CharacterScene::set_key`, which an editor's edit goes through,
writes only the components an edit changes; `bake` names the components it wants keyed.) The
clip plays 101..173, the stage's range with it.

## An `ik_general` character action

`crates/agent-animation-graph/examples/ik_general_squat.json` is a complete action built on the
HumanFemale walk asset. It freezes the stand, plants both feet at the asset-adapted 21 cm stance,
lowers the hips by 44 cm, solves both legs with `ik_general` — the feet as constraints, the knees
inside hinge limits — reaches the right hand forward and curls the fingers. The foot handles are
emitted before the hips move, so what the legs must reach does not follow the body down.

The feet are `constraints`: the solve must leave the ankle on its planted handle and the foot in the
orientation the handle carries, at every sampled time, and it does — the two `pin` nodes the earlier
version needed after each leg are gone, and with them the last place a foot could have been put back
by stretching the shin.

The knees carry `limits`: the configured rotation stays inside X ∈ [−0.05 rad, 2.62 rad] — hyperextension
barred, 150° of flexion — with Y and Z inside ±0.15 rad, which is a hinge to within a knee's own
sideways play. A limit is not a target: the solve presses against it from inside (the barrier), and
reports it when it is what keeps a constraint from being met.

The knee `targets` are what picks the knee out of the circle a leg with two fixed bone lengths leaves
it on; without one, a redundant leg can keep the ankle while twisting the knee sideways. They are a
`path` each: at every sampled time, the point of that circle nearest to the direction the toes point,
found from where the hips' `move` puts the hip joint, the planted ankle and the two bone lengths. A
target the limb can reach exactly costs the ankle nothing, so the knee's weight is 0.25 throughout.
The first version asked for two fixed points, up and forward of the feet, weighted at 3 — points no
knee can reach from a hip 16 cm above its ankle; the solve compromised, the ankle 3.4 cm short, and
the `pin` after it stretched the shin to make up the distance.

```python
import agent_animation
client = agent_animation.connect()
client.run_graph(graph="crates/agent-animation-graph/examples/ik_general_squat.json",
                 out=".dev/HumanFemale.ik_general_squat.usdc")
client.render_clip(asset=".dev/HumanFemale.ik_general_squat.usdc",
                   out=".dev/HumanFemale.ik_general_squat.mp4")
```

The baked clip plays 101..173, with every joint keyed at all 73 times. At time 131 the hips are
29.05 cm above the ground instead of 73.05 cm, and the left and right knee angles are 32.29° and
32.38° — a bend of 147.7°, inside the 150° the limits allow. The ankles are on their planted
targets over the whole action, to the graph's `tolerance` of 0.001 scene units (10 μm — the rows and their
closed-form Jacobians are evaluated in `f64`). The shins stay exactly the bones the clip gave them, 26.35 cm and 26.12 cm, at every
sample: with the feet constrained there is nothing left for a `pin` to stretch. The knees follow
their targets to within half a centimetre — the limit and the segment lengths do not quite let them
reach the last of it at the bottom. The right hand is drawn to its target by the arm's own solve,
which meets it within the graph's tolerance; the layers after it — the turns that lean the chest over
the squat — then carry the hand wherever the action puts it, 0.8 cm from that target at the bottom
and on it again as the body comes up. A side view can be rendered with `--yaw 1.5707963 --pitch 0.12`
to inspect the knee direction. These are local results: a constraint a joint cannot satisfy is
reported as such, not silently paid for by another joint.

## A backflip into a three-point landing

`crates/agent-animation-graph/examples/ik_general_backflip.rs` writes a whole-body action into a copy
of the walk asset: the body crouches, drives off its toes, turns a full backflip in the air with the
knees tucked, lands on both feet, sinks into a deep squat with the right fist on the ground and the
left arm thrown back, and stands up again. The copy plays 101..182.

What it needs beyond the squat's graph is the body taking part in the solve. The hips follow the jump
on a `move` — down into the crouch, up off the toes, a parabola in the air, down into the squat — and
the pelvis and the spine turn about the axis the body flips around on a `turn`, the spine's turn
shared between its three joints. The foot rolls onto its toe tip about the heel's axis on a `turn`
of its own, the same axis its toe tip's place is turned about, so that the two agree and the solve
is not asked to put the foot back where the roll left it. All of that is the pose the two layers
of `ik_general` are handed, and the pose the fine one is held to.

The trend is the pose the nodes wrote, and the coarse layer is not allowed to change it. Its
parameters are limb chains only: each leg is the hip joint plus a chain of the knee and foot, each
arm the shoulder plus a chain of the elbow and hand, so only each chain's root rotates and the
foot and hand below it stay at the local poses the pose nodes gave them. No body joint is a
parameter of the coarse layer. It follows the limb ends and fold poles with only the bones
constrained, and a target it cannot meet — the landing's fist is 17.9 cm beyond the arm's reach
from the authored shoulder — is a target it misses, not one the spine leans to. It carries the
same temporal prior as the fine layer (`warm_weight` 100), which keeps the folds it finds
continuous from one frame to the next. The fine layer opens every joint again — feet, hands and
the spine included — adds the exact contacts and the toe tip curves, and re-solves the targets
with those joints free. It keeps the warm start on — the previous time's fine solution delta is
applied to the coarse pose at the current time and is also a temporal prior (`warm_weight` 100) —
and holds the hips, torso, chest, upper chest, neck and head to the world orientation the nodes
wrote with weight 30. The orientation targets keep the fine layer from inventing a new body trend
to meet a contact, and the temporal prior keeps the remaining redundant corrections from jumping
between branches from one frame to the next.

Which joints a layer may move is the decision the layering stands on. When the coarse layer also
carried the spine as three chains, a soft target it could not meet was met by the spine, and
because every frame is its own program, adjacent frames could pay with different joints: at the
landing the chest was pulled 6 cm and then 12 cm out of the authored pose over two frames and
back within the next one, an 11.7 cm step that the fine layer — held to the coarse orientation,
and continuous only in its own correction — kept to within a centimetre. With the body out of the
coarse layer's reach, the worst corner in the body's own landing is 2.7 cm, against 1.6 cm in the
authored curve and 4.5 cm with the spine in the coarse layer.

Before the graph is composed, the example checks each contact against the reach of the limb that
has to meet it, from the pose the nodes write, and says what is out of reach:

```text
the contacts against the reach of the limbs from the pose the nodes write:
  LFoot is within reach of LLeg: 55.0 cm of 57.5 at time 101
  RFoot is within reach of RLeg: 55.1 cm of 57.0 at time 101
  RHand is 17.9 cm beyond what the limb reaches from RArm at time 145 (55.5 cm of 37.6): the solve meets it by moving the body
```

A contact out of reach is one the solve can only meet by moving the body, and that lean is the
solve's rather than the motion's. It is printed rather than refused, because the solve does meet
it, smoothly, and the number says how much of the landing is the solver's invention: here the
body gives the shoulder the last 17.9 cm over four frames, 2 to 3 cm a frame at the chest.

What touches is a constraint — each ankle where its foot stands, in the stretches it is planted in,
and the right wrist where the fist is on the ground — and every bone is a constraint too, so that a
limb cannot be stretched to reach. A constraint holds at every time its node is given, so the fine
layer is solved a stretch at a time: the stretches the contacts divide the clip into (`101..121`
standing, `122..136` in the air, `137..144` standing, `145..158` standing and fist, `159..182`
standing) are each cut out of the coarse solve with a `mix`, solved with the contacts that are in
force there, and laid back over one clip by a last `mix`. The temporal prior is what the cuts cost:
the warm start carries across the frames of one stretch and not across a seam. What the motion asks for is a target: where each wrist and each
ankle is to go, where each knee and elbow folds to carry it there, and where each toe tip is, which
is what keeps the foot flat where it stands. A contact a limb cannot reach alone is met by the body
giving, not by the hand stopping short.

Every joint that program moves is held to a limit on its swing-twist split. A knee and an elbow are
held to their hinge — the joint's own X — so that their twist is the fold and their swing is the
room the fold has to keep the hinge a hinge; every other joint is held to its own stick, the
direction its bone follows, so that its twist is the roll about that bone. The numbers are the
joint's own: how far a knee folds, how far a shoulder swings, how far a spine twists. The clip's own
range is measured and checked against them, so a bound the rig does not agree with — a knee that
bends the other way round, a shoulder that rolls where it should swing — is said out loud before
the solve is asked to keep it.

Every joint the solve moves is bounded, the waist included: the hips may swing 2.4 rad off their
own axis and roll 3.2 rad about it, the spine's three joints 1.9, 1.0 and 0.7 rad of swing and
0.5, 0.6 and 0.4 rad of roll, a hip 2.6 rad of swing and 1.0 rad of roll, a knee 0.35 rad off its
hinge and 2.9 rad of fold, an elbow the same, a shoulder 3.2 rad of swing and 2.6 rad of roll. The
hips' roll is the one bound that has to be loose: the hips turn a whole turn about the axis the
body flips around, and a good part of that turn is roll on their own axis. Every other number is
the joint's own room, and the bounds are ordered the way the body is: the spine is held tighter
than the hips, and the hips tighter than the shoulders.

The bounds are soft, and that is what makes them worth having. Without them the solver spends a
joint's freedom on whatever it is holding, and it spends it on the knee: left alone, the knee's
swing reaches 2.9 rad — it is not a hinge at all — and the render shows a leg that bends the wrong
way. Held to a limit, the same motion leaves the knee under 0.5 rad of swing, and the report
names the bounds the answer leans on with the pull each puts on it, and those the solve could not
keep with the joint and how far past them the solve went.

Why one curve rather than a target per phase: a weight is squared in the loss, so a wrist handed from
one target to another moves in the frames where the weight crosses the regularization, not along the
line between the two places. Two wrist targets 90 cm apart with a three-frame handover moved the hand
33.9 cm in one frame; the same handover between a target in the air and a constraint on the ground
moved the ankle 51.2 cm, and the landing 70.8 cm. The wrist target used to be switched off for the
flight and on again at the landing, and that switch moved the hand 32 to 38 cm in the frame it came
back. The wrist follows one curve through the air now, and its largest step through the landing is
17.9 cm, the reach itself.

Two things pull the flip out of the solve, and neither shows up in a picture until the body is
measured against itself. The wrist target is where the hand should be once the chest has turned with
the flip, and the arm cannot get there from where the flip leaves it; a target the body cannot meet is
a target the body bends to meet, and the body bends by undoing the flip. The target used to be dropped
while the body was in the air, where the hand went with the body instead. It is not dropped now: with
the body out of the coarse layer's reach, the wrist follows one curve through the whole motion and
the arm bends to it, and the test is the same as before — the head's height against the hips' — and
the head is 34.5 cm below the hips at the bottom of the flip, against 35.2 cm in the authored pose.
And the waist's twist bound has to be above what the flip needs: the hips turn a whole turn about the
axis the body flips around, and a good part of that turn is twist on the hips' own axis, so a bound at
2.2 rad fights the very motion it is meant to hold and the solve hands the turn back. That test is the
head's height against the hips', and a contact sheet is not.

The waist's swing bound is the other half of that. What carries the head around the pelvis is the
spine's own fold: while the body turns, the chest stays folded onto the pelvis and the head travels
with it, and a spine that opens in the middle of the turn sends the head back up while the hips carry
on turning. So the fold is written into the motion rather than left to the solve — the spine's pitch
is 95 to 100 degrees through the turn, and the tuck folds the thigh 120 degrees instead of the 145
the first version asked for, so that the fold is shared between the spine and the hip the way a body
shares it. With the bounds in place the torso reaches 1.41 rad of swing at the fold and the hips
1.83, and the head stays below the hips from time 128 to time 135.

What the first version of that one curve still got wrong is worth keeping, because none of it shows up
in the size of a step. A step size says how far a joint moved between two frames; it cannot tell a
curve from a polyline, and it was a polyline. `paths(out=...)` draws a trajectory as
a line through its samples with a dot at each, and the picture of the first version was a chain of
straight pieces with corners at every key. Three things made it so, and all three are now curves:

- A track used to be smoothstep between its keys, which is a full stop at every key: a motion keyed at
  seven times stopped seven times. The tables of angles were read with a linear interpolation, so the
  flip, the pelvis, the spine and the head were polylines, and everything hung on the body — the hands
  most of all — turned with them.
- A limb's middle joint can turn about the line from the root to the end of the limb without moving the
  end at all, and nothing but a target says which way it turns. A target that is not the fold which
  carries the end target is a second, contradictory wish: the solver splits the difference, and the
  hand ends up short of where it was asked to go. The elbow's target is now worked out from the wrist's
  path and the two bone lengths, and the knee's from the ankle's.
- The arm hangs off the chest, not off the pelvis, and the spine turns. Reading the shoulder's place in
  the pelvis' frame put it 20 to 30 cm from where the chest had really carried it, so the wrist and the
  elbow were both aiming at a place that was not there; the hand ended 15.9 cm from its target. The
  shoulder's place is now the chain the spine turns, each link turned by the angle its joint has by
  then, and the hand ends 0.31 cm from its target.

The stance is read from the asset, because the first key is not one: the feet are a stride apart and
one of them is in the air. The pose a foot lies flat in is taken from the moment of the clip at which
the left ankle is lowest, the hips are placed where the shorter leg is 99.5% extended, and the crouch
depth is derived from the flight — the push is a constant acceleration that has to end at the speed
the parabola starts with, so the deeper the crouch the faster the takeoff for the same flight time.

A few things the solve taught, which are the difference between a graph that runs and a graph that
looks right. In the air a hard ankle constraint is not enough: the solver is free to fold the leg the
wrong way round, and it does — the knee's twist runs to its limit and the ankle ends 1.6 mm short,
which the node reports. A target drawing the knee towards where the leg folded to reach the ankle puts
it back. A tuck written as two targets (knee to the chest, heel to the seat) fails the same way, while
the heel alone leaves the knee exactly as folded as the two bone lengths make it. The fold itself is
made in the pelvis' own frame, from the pose the leg left the ground in to the tuck: a direction taken
from the hip joint at the time to a place left behind on the ground swings round the pelvis as the
body turns, and the leg whips with it. A `pin` holds its mark at every sampled time, so in the air the
leg would be stretched to the landing mark; what keeps the limb the length the animation gave it is
that the bone offsets go back even at the times no target and no constraint is active. A constraint
anchored to a bone is anchored to the bones the animation has, and the asset's first key holds its left
foot on tiptoe — so the place the ankle rolls up to as the heel lifts is worked out from the bones the
planted foot has, and the toe tip stays where they put it. And a target the limb cannot reach is a
hand that stops dead where the arm runs out: the fist's target is the place on the ground itself, the
same place its constraint holds it at, and the body gives the 17.9 cm the arm is short.

```powershell
cargo run --release -p agent-animation-graph --example ik_general_backflip
```

```python
import agent_animation
client = agent_animation.connect()
client.render_clip(asset=".dev/HumanFemale.ik_general_backflip.usdc",
                   out=".dev/backflip.mp4", yaw=-0.704, pitch=0.12)
```

Measured back from the baked file: the hips peak 123.8 cm above the ground at time 129; the toes clear
the ground by 15.4 cm at least in the air; the planted ankle slips 0.0000 cm at most before the jump
and 0.0000 cm after it. The turn is in the file and not only in the graph: from time 128 to time 135
the head is below the hips — 19.5 cm below them at time 129 and 34.5 cm at time 131 — and above
them again at time 136 — the body goes over backwards and comes back. At the bottom of the landing,
at time 145, the hips are 39.3 cm above the ground, the knees bent 123° and 123°, and the right wrist
on the ground, the fist on it. The example prints that table — height, both knees, the slip of the
planted foot, the toes' clearance and the wrist's height — at every frame it authors, and beside it the
table of the limits: what each joint's swing and twist reached against the bound it is held to, and the
bounds the solve could not keep. A run is read against the numbers it prints rather than against
these.

Four bounds the solve cannot keep are named in that table, all small and all at time 129, in the
tuck: the left and right knees' hinge swing reach 0.362 and 0.364 rad, 0.012 and 0.014 rad past the
0.35 they are held to; the left foot's swing 1.760 and the right foot's 1.761, 0.010 and 0.011 rad
past their 1.75.
The bound is reported rather than raised, because a knee that bends off its hinge is
worth seeing.

## Not in it

The face is imported, keyed by a `blendshape` node — by channel path or by the 52 ARKit aliases the
sidecar table defines — baked and drawn: `agent-animation-render` sums the shapes into the vertices
on the CPU, because its bindings are uniform buffers and the targets are 6 MB. `docs/facial-animation.md`
records that and what of the face is still to come (the `inbetweens:IBT_0` correctives, the missing
`normalOffsets`, the `Auto*` channels). No drivers: nothing here captures a face or infers one from
audio. Props — the thing the hand closes around — are not drawn either, which is what
`docs/agent-editing.md` still lists as open.
