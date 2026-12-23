# Priorities: what the literature says, and what this repository does

`docs/animation-graph.md` ("Priorities") documents `priority` on an `ik_general` target or soft
bound. This file is the reading behind it: the papers the idea comes from, the small amount of
mathematics that decides how it is done, the interior-point formulation the cascade follows, and
what `crates/agent-animation-graph/src/nodes/ikgeneral.rs` actually implements and how it differs.

## The problem

A strict hierarchy — a lexicographic order — asks for the first objective's minimum, then among its
minimizers the second's, and so on:

```text
lexmin  ( ‖r₁(x)‖² , ‖r₂(x)‖² , … , ‖r_K(x)‖² )
```

A weight cannot say that. A weight says how two rows trade against each other, and weights are
squared in the loss while the errors are not in the same units (centimetres for a position row,
radians for a rotation), so two weights of different kinds are not comparable at all — the reason
`docs/animation-graph.md` "What a weight weighs" exists. And once a trade is allowed, no
sufficiently large weight is "exact": it just moves the crossing point.

A *soft* hierarchy keeps the trade and only decides how steep it is (priority as a learnt or chosen
weight). That is what weights already do; the literature on soft priorities ("Learning soft task
priorities for control of redundant robots", ICRA 2016) is about choosing the weights, not about
removing the trade.

## The literature

Two communities worked on the strict version, and they meet.

**Operations research — lexicographic optimization / preemptive goal programming.**
Charnes & Cooper (1961), *Management Models and Industrial Applications of Linear Programming*,
introduce goal programming and its preemptive (lexicographic) form: objectives ordered by
priority, each solved to its optimum before the next is considered. Sherali & Soyster (1983) is
where the hierarchical least-squares literature usually dates the linear-programming treatment
from. The terminology there is *lexicographic* (or *preemptive*) rather than *task priority*.

**Robotics and computer animation — task priority.**
- Nakamura, Hanafusa, Yoshikawa (1987), *Task-priority based redundancy control of robot
  manipulators*, IJRR 6(2), doi:10.1177/027836498700600201 — two levels: the lower task is solved
  in the null space of the higher one, by pseudoinverses.
- Siciliano & Slotine (1991), *A general framework for managing multiple tasks in highly redundant
  robotic systems*, ICAR — the recursive form for any number of levels.
- Chiaverini (1997), *Singularity-robust task-priority redundancy resolution for real-time
  kinematic control of robot manipulators*, IEEE TRA 13(3):398–410 — the algorithmic singularity:
  when the next level's rows become dependent on the ones above, `J_k P_{k−1}` loses rank and the
  pseudoinverse has to be damped or truncated (an SR-inverse).
- Baerlocher & Boulic (2004), *An inverse kinematics architecture enforcing an arbitrary number of
  strict priority levels*, The Visual Computer 20(6):402–417, doi:10.1007/s00371-004-0244-4 — the
  same idea in graphics: a postural IK solver with strict priorities and a recursive update.
- Kanoun, Lamiraux, Wieber (2009, 2011) — task priority extended to *inequality* tasks
  (ICRA 2009: *Prioritizing linear equality and inequality systems…*, doi:10.1109/ROBOT.2009.5152293;
  T‑RO 27(4):785–792, 2011, doi:10.1109/TRO.2011.2142450), which is what makes a hierarchy of
  *bounds* possible and not only of equalities.
- Escande, Mansard, Wieber (2014), *Hierarchical quadratic programming: fast online humanoid-robot
  motion generation*, IJRR 33(7), doi:10.1177/0278364914521306 (preprint hal-00751924) — **HQP**:
  a cascade of quadratic programs, one per level, each with the ones above held, equalities and
  inequalities at any level, solved online by an active-set method with warm start.
- Dimitrov, Sherikov, Wieber (2015), *Efficient resolution of potentially conflicting linear
  constraints in robotics* — **LexLS**, an open lexicographic least-squares solver built on a
  lexicographic QR (https://github.com/jrl-umi3218/lexls).
- Pfeiffer et al. (2021/2023), *N IPM-HLSP: an efficient interior-point method for hierarchical
  least-squares programs*, Optimization and Engineering (2023), arXiv:2106.13602,
  doi:10.1007/s11081-023-09823-x — the interior-point form of the same hierarchy, in detail below.
- Pfeiffer & Kheddar (2024), *Efficient lexicographic optimization for prioritized robot control
  and planning*, arXiv:2403.09160 — hierarchical Newton vs hierarchical Gauss–Newton for the
  nonlinear problem (NL‑HLSP), with a threshold that switches between them, and the role of
  regularization in keeping lower levels out of regularized local minima.
- Padois (2017), HDR thesis (hal-01398868), for a survey view of strict vs soft hierarchies in
  whole-body control and the regularization a hierarchy needs to be unique.

## The mathematics that decides the implementation

### What "freezing a level" means: `null(J)`, not `∇f = 0`

Write a level's objective as `f(x) = ½‖r(x)‖²` with Jacobian `J = ∂r/∂x`. Two different objects:

```
null(J)  = { δ : J δ = 0 }              a subspace of directions
∇f = 0   ⟺   Jᵀ r = 0                   a condition on the point x
```

`Jᵀr = 0` says the point is stationary: `r` is orthogonal to the row space of `J`, no first-order
direction lowers `f`. At such a point `∇f = 0`, so the *gradient* puts no restriction on a step
(`gᵀδ = 0` for every `δ`) — it is the wrong thing to project onto. `null(J)` is the right thing:
along `J δ = 0` every residual row is unchanged to first order, and in the linearized model the
objective's exact level set is that affine subspace:

```
f(x* + δ) = ½‖r*‖² + ½‖J δ‖²        (the cross term Jᵀ r* = 0 at the level's optimum)
           = f*          ⟺   J δ = 0
```

`null(J) ⊆ { δ : gᵀδ = 0 }` always, and the inclusion is strict in general: with `J = I` and
`r = (1,1)`, `null(J) = {0}` while `gᵀδ = δ₁ + δ₂ = 0` is a whole line along which the residual
vector changes (second order cost, first order free). Projecting on the gradient instead of on the
rows leaves exactly the curvature trade the weights make.

### The quadratic form

In the linearization above the quadratic is `Q(δ) = ½ δᵀ A δ` with `A = JᵀJ` (the Gauss–Newton
Hessian, symmetric positive semidefinite). For this `A` the kernel and the zero set agree:

```
ker A = ker(JᵀJ) = ker J ,        { δ : Q(δ) = 0 } = { δ : ½‖Jδ‖² = 0 } = ker J
```

because `Q` is a sum of squares — there is no isotropic cone, as there would be for an indefinite
form (`x₁² − x₂²` has zero set `x₁ = ±x₂` and kernel `{0}`). The exact Hessian of a nonlinear least
squares, `JᵀJ + Σ rᵢ ∇²rᵢ`, is not semidefinite in general, and there the two do differ.
`ik_general` builds the Gauss–Newton Hessian (`J_rᵀJ_r`, plus the barrier's and the augmented
Lagrangian's positive-semidefinite terms, plus damping), so "zero curvature directions" and
`ker(JᵀJ)` are the same thing there.

### With inequalities, and with regularization

An inequality at level `k` that is **active** at the level's optimum holds that optimum as much as
its equalities do, so the subspace for the levels below is

```
null( [ J_k ; A_active ] )  —  the same stack over every level above.
```

Two loose ends the hierarchy leaves:

- **the null space of all levels**: the levels leave a manifold of minimizers, and nothing in the
  cascade picks among them. A regularizer (and a temporal prior) does; how it is carried is a
  numerical question as much as a semantic one — a level's loss needs some curvature on every
  variable it may move, or its Gauss–Newton Hessian is singular — so in this repository it sits in
  every level's loss (see "What this repository implements").
- **rendering the optimum exact**: in floating point the higher levels' optimum has to be stored as
  a tolerance, not as a bit pattern; rows already within tolerance are dropped from the stack so
  they do not pin noise.

## The interior-point form (IPM-HLSP)

The active-set cascade (HQP) is fast when the active set moves little and can fluctuate when it
moves a lot. The interior-point form replaces the active-set search by a barrier, and gets the same
hierarchy through a null-space projection.

**The problem.** Each level is a set of constraints with slacks — an equality `A_E x − b_E = v_E`,
an inequality `A_I x − b_I ≥ v_I` (violation allowed, `v_I ≤ 0`) — and the level's objective is the
squared norm of its slacks:

```
lexmin ( ‖v_E1‖² + ‖v_I1‖² , … , ‖v_Ep‖² + ‖v_Ip‖² )
```

Level `l`'s problem is written with the levels above held: their active constraints frozen at the
violation they reached (`A_𝒜 x − b_𝒜 = v_𝒜*`, the equalities plus whichever inequalities ended
violated), and their remaining inequalities kept feasible (`A_ℐ x − b_ℐ ≥ 0`).

**Interior point.** Positive slacks `w` for the inequalities (both the current level's and the
previous levels' inactive ones) with a logarithmic barrier `−σμ Σ log w`:

```text
min  ½‖v_El‖² + ½‖v_Il‖² − σ_Il μ_Il Σ log w_Il − σ_ℐ μ_ℐ Σ log w_ℐ
s.t. A_El x − b_El = v_El
     A_Il x − b_Il − v_Il = w_Il ≥ 0
     A_𝒜 x − b_𝒜 = v_𝒜*
     A_ℐ x − b_ℐ = w_ℐ ≥ 0
```

KKT conditions with the usual complementarity `w ⊙ v + σμe = 0` and dual feasibility `λ_ℐ ≥ 0`,
`v_I ≤ 0`, `w ≥ 0`; Newton steps with Mehrotra's predictor–corrector and a line search that keeps
dual feasibility. There is no combinatorial active-set search inside the iterations; the iteration
count tracks μ down the central path and stays steady when the active set changes.

**The null-space projection (the hierarchy).** The held rows require `A_𝒜 Δx = 0` for every Newton
step. With `N` a basis of `null(A_𝒜)` (`Z = P[−R⁻¹T; I]` from a rank-revealing QR of `A_𝒜`, and
accumulated across levels as each level adds rows), the step is `Δx = N Δz` and the augmented
system collapses to

```
Nᵀ C_l N Δz = Nᵀ r_{l,1}
C_l = A_Eᵀ A_E + A_Iᵀ( I + (V−W)⁻¹ W )A_I + A_ℐᵀ diag(w_ℐ⁻¹ λ_ℐ) A_ℐ
```

which is a Gram matrix, so it can also be solved as a least-squares problem
(`min_Δz ‖[√(w⁻¹λ)Ã_ℐ ; √(I+(V−W)⁻¹W)Ã_I ; Ã_E] Δz − r‖²`, `Ã = A N`) without forming the
Lagrangian Hessian. One QR per Newton iteration — the null-space route rather than the Schur
complement, which needs two factorizations per iteration. With the multipliers of the held rows
eliminated, the projected KKT conditions `Nᵀ(…) = 0` are enough to test convergence.

**Handing the active set down.** A barrier does not say which inequalities are really at work: at
the end of a level, an inequality of a level above is promoted to a held equality if its barrier
slack is below a threshold *and* its multiplier is above one (`w_ℐ < ξ ∧ λ_ℐ > ξ`) — saturated, and
in real conflict with what the current level wants. Those go into a "virtual priority level" above
the current one, its null space is intersected with `N`, then the current level's own equalities
and unmet inequalities are added the same way. The thresholds are small (1e⁻⁸) because the Newton
iterations stop at a tolerance above machine precision anyway.

**Nonlinear.** NL‑HLSP: the outer loop linearizes the nonlinear residuals at the current point into
an HLSP and runs the hierarchy inside each Newton/Gauss–Newton step; Pfeiffer & Kheddar (2024)
discuss when the hierarchical Newton (which accounts for the second-order term of a nonzero
residual) is needed rather than the Gauss–Newton form, plus the regularization that keeps the lower
levels from being trapped in the regularizer's local minima.

**Cost.** A level is a smaller problem than the one above it (`n_r` shrinks as levels add rows); the
work is one QR plus one reduced factorization per Newton iteration, against K factorizations for a
naive cascade of QPs. (In the reported experiments on humanoid control instances, the whole
hierarchy resolves in milliseconds.)

## What this repository implements

`priority` on an `ik_general` target or soft swing-twist bound (`docs/animation-graph.md`,
"Priorities"). Semantics: a larger number is a higher priority, absent is `0`; rows at one priority
are one level and one weighted loss; the node then solves level by level from the highest down.

The implementation is the *cascade* form of the same hierarchy — one solve per level — with the
rows of the levels above held by a null-space projection of every step, on the coupled
interior-point solve the node already runs (`ikgeneral.rs`):

1. A node whose rows all share a priority is one level — one program, the code path exactly as
   before (verified: the trimmed backflip graph's `layers` output is byte-identical before and
   after the change).
2. Each level solves the node's program (variables, constraints, strict axis limits with the
   barrier, equality rows) with **only its own** targets and soft bounds, plus
   the rows of the levels above **held as equality rows**:
   - a position target holds its joint at the world position that level left it at (`Position`
     constraint);
   - an orientation target holds its joint's world linear map as that level left it;
   - a soft bound is *widened* by the violation that level left (`bound + v*`), so the level below
     may sit as far past it as the level above did and no further.
   Those rows are held by projecting the step, not by a penalty (`projected_step`): the step is the
   minimizer of `½·δᵀ·H·δ + gᵀ·δ` over `J·δ = −c`, in the metric `H`, by the Schur
   complement — `W = H⁻¹·Jᵀ` (one `H`-solve per row), `S = J·W`, `S·λ = c − J·H⁻¹·g`,
   `δ = −H⁻¹·g − W·λ`. Rows whose Jacobian is zero — a bone constraint on a joint no variable
   moves — are left out of `S` (195 of the rings graph's 201 held rows are such), and an `S` that
   is still rank-deficient is factorized with a small jitter. There is no penalty to escalate and
   no multiplier to accumulate, so a level keeps its own conditioning rather than the penalty's;
   the held rows are still met to `tolerance` or the solve fails, checked on the answer.
3. Each level starts from the pose the level above ended at; the temporal warm start of the next
   sampled time is the hierarchy's final pose.
4. Each level is solved as the node's one solve is: the regularizer (`regularization`) and the
   temporal prior (`warm_weight`) sit in its loss beside that level's own rows. They are also what
   keeps the level's Gauss–Newton Hessian well posed — a level may touch a dozen of the variables
   and leave the rest with no curvature at all — and they choose within what the level's rows
   leave. (Putting them in a level of their own, after all the others, was the first design; it
   left every level's Hessian rank-deficient and the solve diverged on the first real graph.)
5. `HELD_PENALTY` (1e4) is what the merit charges a held row that drifts off, and the merit carries
   the step's own multipliers (`λᵀ·c + ½·ρ·‖c‖²`): without them the step that fixes a
   constraint was refused for raising the loss. It is larger than `CONSTRAINT_PENALTY` (10), where
   a node's own constraints start, because a level's own targets can be far from met where it
   starts.
6. Residuals are computed for every target and bound against the pose the hierarchy ended at, so
   `layers` / `run` keep reporting what each row ended at.

**Differences from IPM-HLSP.** The hierarchy is a cascade of full solves with the held rows
projected out of each step, not one hierarchy inside a single Newton loop: each level still runs
its own barrier, merit and recenter sweeps from the pose the level above ended at, so the cost is
K+1 solves per sampled time rather than one. The projection is a Schur complement through the
level's own Cholesky factor rather than a QR of the held rows — zero rows are dropped first and a
rank-deficient `S` is factorized with a jitter — which keeps the existing Cholesky solve and needs
no new factorization code. Soft bounds are widened and re-penalised at 1e5 rather than becoming a
level's slack objective, so a level below can still drift a hair beyond the held bound (the amount
the weight allows) instead of being pinned exactly. Freezing an orientation target goes through the
existing `Orientation` constraint, which needs the chain to carry a uniform scale (a mirror is
fine) — the same requirement orientation constraints already had.

**Measured** (backflip example, trimmed to 118..132, fine layer with body orientation targets at
priority 2, swing-twist bounds at 1, limb targets at 0): the frame at 128 that previously ended
`orientation target Hips 1.1421 rad` now has the body's orientation targets at 0.0000 rad and the
bounds within 0.017 rad, and reports the limbs short instead — toe tip 9.40 cm, knee 7.30 cm, foot
5.28 cm (`LTip`, `LKnee`, `LFoot`).

**Measured** (`ik_general_rings`: a character hanging by both hands from two rings, swinging its
feet fore and aft; hands at priority 1 with the swing-twist bounds, the ankles at 0): the hands
stay on the rings to 0.011 cm over the whole clip and the constraints to 0.0000 cm; the ankles are
met straight down and fall short towards the ends of the `±50` cm swing — 9.9 cm at the forward
end, 12.0 cm at the backward end. Flattened to one priority (same targets and weights, all at 0)
the pull splits: at the forward end the hands come 4.98 / 4.40 cm off their rings and the feet are
only 6.70 / 6.65 cm short.

**Cost.** Measured in this repository (release build; the same answers, to the tolerance they are
read at):

- `ik_general_rings` over its 82 frames (two levels, 42 variables): **75.9 s → 29.0 s** — the
  projection against the augmented-Lagrangian cascade;
- the trimmed backflip priority graph (`118..132`, three levels in the fine node): **54.8 s → 1.7 s**;
- flattened to one level, for scale: `ik_general_rings` takes 3.7 s.

A sweep with no held rows behind it runs in about a millisecond, so most of what is left is sweeps
spent at the answer: the KKT test compares a gradient to `tolerance` in mixed units, and a
position target on a hundred-centimetre arm has curvature of order 1e4 per radian — a gradient of
1e-2 there is a step of a hundred-millionth of a radian. A scale-free test was tried and reverted:
gradient over the square root of its own curvature, the largest Newton step, and the change the
step would make in the loss's rows all took the rings sample from 29 s to 13 s, but moved the
answers by up to 1.7 cm of foot shortfall. The example's temporal prior (weight 100) outweighs its
targets (weight 10), so the solution is path-dependent: a looser stop lands on another stationary
point — the arm settles at exactly 180° from the animation, on the regularizer's cut locus.
Tightening the new test to 1e-6 returned the old answers at the old cost, so the test was left as
it is.

**Possible next steps**:

- the hierarchy inside a single Newton loop (IPM-HLSP's form): one Jacobian per sweep, the levels
  projected in turn, instead of K+1 solves;
- soft bounds as a level's slack objective (as IPM-HLSP writes them) instead of a widened penalty;
- a per-level `tolerance` and the promotion/demotion bookkeeping of active inequalities if bounds
  are to be held exactly across levels;
- a scale-free convergence test, once the weight a hierarchy puts on its temporal prior is not
  what decides which stationary point a stop lands on.
