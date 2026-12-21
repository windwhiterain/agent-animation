# Animation graph

`SPEC.md` asks for an animation graph: a node reads an animation, its own configuration and the
controllers the nodes before it handed on, and answers an animation delta and the controllers it
hands on; a compose stack layers those deltas. This file records the shape `crates/agent-animation-graph`
gives that, and why. `docs/agent-editing.md` is the record of the ad-hoc tools it replaces.

## The model

A node is a pure step: `apply(Input) -> Output`, with nothing kept between times, so what it writes at
one time depends on that time alone.

- **Input**: the rig, the animation as the layers before it left it, the same animation with every
  placement left out, the handles the layers before it handed on, and the times the graph samples.
- **Output**: a `Delta` — the keys it writes, by joint and component, and nothing else — and the
  handles it hands on.

`Graph::compose` runs the nodes in order at the times the configuration asks for, applying each
layer's delta before the next node reads the animation, so the last layer sees everything before it.
The `Stack` it answers holds every layer and the animation they add up to; `bake` writes that
animation into the clip it came from.

The animation at a node's boundary is a whole clip: every joint's three components, each keyed on
its own times and joined by `agent_usd::spline`. A node that needs a pose evaluates one; a node that
writes keys writes them at the times the graph samples. A joint the clip does not animate stays at
its rest pose.

## Controllers

Controllers are `agent-editor`'s, unchanged: a handle is one joint's own R3 and SO3 after the node
that emitted it has done its work, each with the context its data is read in
(`docs/controller-frames.md`). A later node anchors on a handle's world position or its world basis;
an editor can put a point on it.

A handle is keyed at every time the node that emits it runs, and `Controllers::at` reads it at a
time: the sample keyed there, or the one it carried at the latest time before it. A handle a node
emits only while its weight is above zero has no sample before that, and a node that asks for one
there is told so.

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
| `freeze` | Keys every joint, at every sampled time, with the pose the animation has at one time. What a motion is built on when it starts from a stand rather than from the clip's own movement. |
| `move` | Places a joint at a world position plus an offset over time. |
| `turn` | Turns a joint by an angle about an axis in the world or in the joint's own frame. Relative: from where the joint is. |
| `pivot` | Turns a joint's whole world transform about a point elsewhere — a heel about the ball of the foot. |
| `pin` | Holds a joint's world position, its world orientation, or both, whatever its parents do. |
| `aim` | Swings a joint's stick toward a world direction, keeping the twist its parent gives it. |
| `ik_2bone` | Solves a two-bone limb so its end sits at a target and its middle joint is pushed toward a pole. |
| `ik_general` | Optimizes configured joint-local translation, rotation and scale components against weighted world targets, subject to world constraints and joint limits, by an interior-point method. A parameter may be one joint or a chain of adjacent joints moved as one rigid unit. |

An anchor is a fixed world point, a world point over time, a place in a joint's own frame, a joint of
the animation the node reads, or a handle a previous node handed on. A world point over time is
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

The times a graph samples are the clip's own key times inside the configured span, plus the uniform
grid of the configured step. A graph that has to replace a clip's movement samples on the grid.

## What the solver refuses

Everything in `solve.rs` goes through the matrices a chain really composes to and never through a
rotation read back out of one, so a chain that mirrors a side or scales uniformly is no special
case. A chain that is not uniformly scaled cannot turn a joint in the world at all — a pure local
rotation cannot produce a world rotation through a shear — and `turn`, `orient` and `pivot` answer
`GraphError::NotUniform` instead of writing a key that is not a rotation.

`ik_2bone` swings each bone onto its direction in the parent's frame, as the smallest arc that
carries it there, so a knee keeps the twist its parent gives it and stays a hinge. A target out of
reach leaves the limb straight, pointing at it.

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

Every configured component of a parameter unit's root is a variable, wherever it sits in the chain:
whether a bone is an ancestor of a target, a descendant of one, or in another branch entirely is
not asked. A chain parameter's root is its top joint; the joints below it are not variables and
stay at the local poses the animation gives them. What decides how far a unit moves is its own
step — a unit whose variables cannot move a constraint has no column in it, sees no gradient from
it, and stays where the animation has it.

A constraint is in the program only in the times its `active` spans cover, and outside them it is
not in the program at all — not a hard row, and not a soft one either. A foot that is planted on the
ground, in the air and planted again is then one node whose constraints come and go, rather than one
node per phase. Spans are closed intervals written as `[[start, end], ...]`; a constraint without
`active` is in the program at every sampled time.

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

The method is the interior-point one, worked through one independent block per parameter unit.
Every unit is a block of its own, holding its root's variables and nothing else: its own columns
of the rows, its own limits, its own constraint weight, and its own merit. The units take turns,
carrying their results over, until the constraints are met. No step couples one unit's variables
to another's; the chain enters only in evaluating where a unit is, never in deciding what a unit
solves. A position constraint on an ankle is moved by the hip, the leg and the ankle's own
translation, each in its own turn, and a bone that cannot move it is not asked to. A chain unit
moves as one bone: its block has only the root's variables, and the locked joints below it follow
the root.

The limits are kept strictly satisfied and are entered as a logarithmic barrier, so at a barrier
parameter `μ` the program each block solves is

```text
minimize  loss(x) − μ Σ log(slack of its limits)  +  w Σ (its constraints)²
```

by a damped Gauss–Newton step — the loss's Hessian is its Gauss–Newton one. The weight a limit
carries is `μ / slack²`: it grows by itself as the joint nears the bound and vanishes away from it,
which is what "the limit's weight adjusts dynamically" means. The weight a constraint carries is the
block's own `w`, and it rises tenfold each time the violation that bone can see stops falling: the
constraint's weight adjusts itself per unit, by what that unit can do about it. The line search
follows fraction-to-boundary — the iterate never crosses a limit, and a limit already broken is
never broken further — and backtracks until the block's own merit (its loss, its barrier and its
constraints) goes down. When the sweeps stop paying, `μ` is lowered a decade at a time towards
`tolerance / 10m`, where `m` is how many limit rows there are (`m·μ` bounds how far the answer can
be from the constrained optimum). `iterations` bounds the number of sweeps over the bones,
`barrier` is where `μ` starts, `tolerance` is how far a constraint may be from met (and the soft
loss's residual when there is no constraint), and `damping` regularizes each block's normal matrix.
Because the blocks are solved one at a time, a solve needs more sweeps than one coupled step does
for the same accuracy; the answer is the same local optimum, reached from the pose the animation has
at that time. Whether it is the one wanted is decided by the targets' weights and by targets a joint
can actually reach.

The soft swing-twist bounds are in the same program, as a penalty on what is past them rather than
as a barrier over them:

```text
minimize  loss(x) − μ Σ log(slack of its limits)  +  w Σ (its constraints)²  +  v Σ (past its soft limits)²
```

where `v` is the weight the bound carries, the same for every row of it. The penalty is zero while
the joint is inside the bound, so a limit costs nothing to keep and everything to break, and the
weight it is held at decides how hard a contact has to push to get through it: a bound held at a
thousandth of the weight a contact ends at is pushed through by a contact that needs the room and
is not pushed through by a target that does not. A soft bound is not part of the convergence test —
the solve stops when the constraints are met, and a bound that was broken on the way there is
reported with the joint and how far past it the solve went, not as a failure.

That order is the point of the bound, and it has to hold in the solve as well as in the report: a
contact is pressed at a weight that rises while its violation stops falling, and the weight it
rises to has to pass the weight the bound is held at — and go on passing it, because a bound is
broken by however much the joint is over it while a contact is broken by a hair. The weight is
raised before the step and not only after it: a bound's penalty can hold the merit still, the step
that would press the contact is refused for raising it, and a block whose weight never rises never
presses the contact at all — the contact is then lost to a bound that is only a preference, and
the solve fails on a foot that is a hair off its mark instead of reporting the bound it pushed
through. A contact that cannot be met otherwise pushes through a bound, and the bound is reported.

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
`type`. `Graph::from_json` reads one against a rig, and every joint it names is looked up when the
graph is built rather than while it runs.

```json
{
  "times": { "start": 101.0, "end": 173.0, "step": 1.0 },
  "nodes": [
    { "type": "freeze", "at": 0.0 },
    { "type": "move", "joint": "Hips", "to": [0.0, 8.0, 73.0], "emit": "hips" },
    { "type": "ik_2bone", "root": "LLeg", "middle": "LKnee", "end": "LFoot",
      "target": { "point": [6.5, 0.4, 10.5] },
      "pole": { "direction": [-0.7, -0.7, 0.0] } }
  ]
}
```

A general solve names its adjustable parameters and any number of targets. A string parameter
means translation and rotation; the object form selects components explicitly. A parameter is one
rigid unit: `joint` names a single joint, and `chain` names adjacent joints from the chain's root
down, each the child of the one before it:

```json
{
  "times": { "start": 101.0, "end": 129.0, "step": 1.0 },
  "nodes": [{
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
    "emit": "solved.foot"
  }]
}
```

`emit` hands on the first parameter unit's root controllers under the given name. `warm_start`
defaults to true and carries the previous time's solution delta onto the current time's
animation; false starts every time from that animation alone. `warm_weight` defaults to 0 (no
temporal prior); a positive value includes the residual to the previous time's delta in the loss.
Position anchors
and orientation sources are the same `AnchorConfig` and `OrientationConfig` used by the other
nodes, including previous controllers and `reference` orientation. A limit is of one of two kinds.
A limit that names a `component` gives each axis a `min`, a `max`, or neither, and is kept
strictly: the solve fails if it cannot be met. A limit that names a `joint` and a `swing` and/or a
`twist` is the soft one: `swing` is the cone the swing may open to, `twist` the range the twist
may take, `axis` the axis the split is taken about (the joint's own stick when it is not named),
and `weight` how hard the bound is held. A target or a constraint may name a
`path` instead of a `point` — a world position over time — so a knee can be asked to follow the
circle its two bone lengths leave it on rather than a single spot it cannot reach. A constraint may
also carry `"active": [[101.0, 120.0], [137.0, 182.0]]`, the times it is in the program; an anchor
may be `{"frame": {"joint": "Hips", "offset": [0.0, 17.8, 19.6]}}`, a place in a joint's own frame.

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

```json
{
  "times": { "start": 0.0, "end": 24.0, "step": 1.0 },
  "nodes": [
    {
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

## The command line

`crates/agent-animation-tool` is the entry point an agent uses instead of a scratch example:

```powershell
cargo run -p agent-animation-tool -- describe examples/HumanFemale.walk.usdc
cargo run -p agent-animation-tool -- measure examples/HumanFemale.squat_pick.usdc --height Hips:0 --angle LLeg:LKnee:LFoot
cargo run -p agent-animation-tool -- run examples/HumanFemale.walk.usdc --graph squat.json --out copy.usdc
cargo run -p agent-animation-tool -- paths examples/HumanFemale.walk.usdc --graph squat.json --layer 14 --joint LFoot --out paths.png
```

`describe` prints what a graph has to be written against: joints and their parents, where they sit
at rest and in the bind pose, how long their bones are, the axis rules' stick for each, the clip's
keys and the stretch that plays, and the stage's rate. `measure` prints numbers over a stretch of a
clip: a joint's height above a ground level, its distance from a point, the distance between two
joints, the angle at a joint between two others. `run` composes a graph and, with `--out`, bakes it
into a copy of the asset — the source is never written to. Each command takes `--json`.

`paths` traces where something is at every sampled time: a joint (`--joint`), or a handle a node
emitted (`--controller`). It reads the asset's own clip, a graph's whole stack (`--graph`), or —
with `--layer N` — the animation and the handles as the layers before node `N` left them, which is
what that node's anchors read. It prints the largest step between two consecutive samples and the
times it is between, so a jump names itself, and with `--out` it draws every trajectory into one
picture: a dot per sample, joined by lines, in a view (`--view side|front|top|xy|xz|yz`) whose
horizontal and vertical directions are taken from the character's root joint.

`clip_video` in `agent-animation-host` is still how a motion is looked at: it renders a clip to an
H.264 file through a camera fixed on the whole motion.

## The squat and pick example

`crates/agent-animation-graph/examples/squat_pick.rs` writes the clip the ad-hoc example used to
write, as a graph of 36 nodes: the feet are planted and turned out, the hips descend and pitch, the
spine and head lean, each leg is solved to its planted foot, the right arm reaches a point on the
ground and the fingers close. What it reads from the asset is the stance — which way the character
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

```powershell
cargo run -p agent-animation-tool -- run examples/HumanFemale.walk.usdc `
  --graph crates/agent-animation-graph/examples/ik_general_squat.json `
  --out .dev/HumanFemale.ik_general_squat.usdc

cargo run -p agent-animation-host --example clip_video -- `
  .dev/HumanFemale.ik_general_squat.usdc --out .dev/HumanFemale.ik_general_squat.mp4
```

The baked clip plays 101..173, with every joint keyed at all 73 times. At time 131 the hips are
29.05 cm above the ground instead of 73.05 cm, and the left and right knee angles are 32.29° and
32.38° — a bend of 147.7°, inside the 150° the limits allow. The ankles are on their planted
targets over the whole action, to the graph's `tolerance` of 0.001 scene units (10 μm; the rows are
measured in f32 geometry with finite-difference Jacobians, so a tighter tolerance asks the solver to
refine noise). The shins stay exactly the bones the clip gave them, 26.35 cm and 26.12 cm, at every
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
is not asked to put the foot back where the roll left it. All of that is the pose the solve is
handed to two layers of `ik_general`.

The coarse layer solves the motion's trend with fewer degrees of freedom. Its parameters are
chains: each leg is the hip joint plus a chain of the knee and foot, each arm the shoulder plus a
chain of the elbow and hand, and the six spine joints are three chains — hips with torso, chest
with upper chest, neck with head. Only each chain's root rotates; the foot, hand and spine joints
below them stay at the local poses the pose nodes gave them. The coarse layer follows the limb
ends and fold poles with only the bones constrained, so it sets the trend without contorting the
body to meet exact contacts with too few joints. The fine layer opens every joint again — feet,
hands and the rest of the spine included — adds the exact contacts and the toe tip curves, and
re-solves the targets with those joints free. It keeps the warm start on — the previous time's
fine solution delta is applied to the coarse pose at the current time and is also a temporal
prior (`warm_weight` 100) — and holds the hips, torso, chest, upper chest, neck and head to the
coarse world orientation with weight 30. The orientation targets keep the fine layer from
inventing a new body trend to meet a contact, and the temporal prior keeps the remaining
redundant corrections from jumping between branches from one frame to the next.

What touches is a constraint — each ankle where its foot stands, in the spans it is planted in, and
the right wrist where the fist is on the ground — and every bone is a constraint too, so that a
limb cannot be stretched to reach. What the motion asks for is a target: where each wrist and each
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
way. Held to a limit, the same motion leaves the knee under 0.5 rad of swing, and the only bounds
the solve could not keep are named in the report with the joint and how far past it the solve
went.

Why one curve rather than a target per phase: a weight is squared in the loss, so a wrist handed from
one target to another moves in the frames where the weight crosses the regularization, not along the
line between the two places. Two wrist targets 90 cm apart with a three-frame handover moved the hand
33.9 cm in one frame; the same handover between a target in the air and a constraint on the ground
moved the ankle 51.2 cm, and the landing 70.8 cm.

Two things pull the flip out of the solve, and neither shows up in a picture until the body is
measured against itself. The wrist target is where the hand should be once the chest has turned with
the flip, and the arm cannot get there from where the flip leaves it; a target the body cannot meet is
a target the body bends to meet, and the body bends by undoing the flip. The target is dropped while
the body is in the air, where the hand goes with the body instead. And the waist's twist bound has to
be above what the flip needs: the hips turn a whole turn about the axis the body flips around, and a
good part of that turn is twist on the hips' own axis, so a bound at 2.2 rad fights the very motion it
is meant to hold and the solve hands the turn back. The test is the head's height against the hips' —
at the bottom of the flip the head is thirty-two centimetres below the hips — and a contact sheet is
not.

The waist's swing bound is the other half of that. What carries the head around the pelvis is the
spine's own fold: while the body turns, the chest stays folded onto the pelvis and the head travels
with it, and a spine that opens in the middle of the turn sends the head back up while the hips carry
on turning. So the fold is written into the motion rather than left to the solve — the spine's pitch
is 95 to 100 degrees through the turn, and the tuck folds the thigh 120 degrees instead of the 145
the first version asked for, so that the fold is shared between the spine and the hip the way a body
shares it. With the bounds in place the torso reaches 1.57 rad of swing at the fold and the hips
1.81, and the head stays below the hips from time 129 to time 135.

What the first version of that one curve still got wrong is worth keeping, because none of it shows up
in the size of a step. A step size says how far a joint moved between two frames; it cannot tell a
curve from a polyline, and it was a polyline. `agent-animation-tool paths --out` draws a trajectory as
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
hand that stops dead where the arm runs out, so the fist's place on the ground is taken as far towards
it as the arm is long.

```powershell
cargo run --release -p agent-animation-graph --example ik_general_backflip
cargo run --release -p agent-animation-host --example clip_video -- `
  .dev/HumanFemale.ik_general_backflip.usdc --out .dev/backflip.mp4 --yaw -0.704 --pitch 0.12
```

Measured back from the baked file: the hips peak 123.8 cm above the ground at time 129; the toes clear
the ground by 15.3 cm at least in the air; the planted ankle slips 0.0001 cm at most before the jump
and 0.0005 cm after it. The turn is in the file and not only in the graph: from time 129 to time 135
the head is below the hips — 11.3 cm below them at time 129 and 32.4 cm at time 132 — and above
them again at time 136 — the body goes over backwards and comes back. At the bottom of the landing,
at time 145, the hips are 39.3 cm above the ground, the knees bent 118° and 126°, and the right wrist
on the ground, the fist on it. The example prints that table — height, both knees, the slip of the
planted foot, the toes' clearance and the wrist's height — at every frame it authors, and beside it the
table of the limits: what each joint's swing and twist reached against the bound it is held to, and the
bounds the solve could not keep. A run is read against the numbers it prints rather than against
these.

Three bounds the solve cannot keep are named in that table, all small: the left knee's hinge swing
reaches 0.362 rad, 0.012 rad past the 0.35 it is held to, at time 129; the right knee 0.368 at
time 129; and the right foot's swing 1.771, 0.021 rad past its 1.75, at time 129. The knee's
hinge is the joint's own X and the fold is not about it there — the stance is a stride wide, so the
line from the hip to the ankle is not in the hinge's plane, and the knee has to bend off the hinge to
reach the mark. The bound is reported rather than raised, because a knee that bends off its hinge is
worth seeing.

## Not in it

`SPEC.md` names a Blendshape node; there is none yet. `agent-usd` still only reports blend shapes as
a diagnostic. Props — the thing the hand closes around — are not drawn either, which is what
`docs/agent-editing.md` still lists as open.
