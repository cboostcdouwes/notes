Copied into the project as `APPROACH.md`, *Stage 2: the decoder approach*, on 2026-11-29; that copy holds.

The decoder approach to the problem of `coverage-problem-statement.md`: notation as there (a world w = (S, A, X, T, q, ρ₀, Π), an agent π, histories D_t = (x₀, a₀, …, x_t)). Everything below is computed by the agent from D_t and the interface (A, X) alone.

**Choices and assumptions.**
- *From scratch, by choice.* The problem allows an agent built with the family of worlds and 𝒫, for example a code trained beforehand on other draws, and the regret is measured against agents that may do so. This approach uses none of it, by the owner's decision: what it learns, it learns in the world it is scored in. That is a handicap it accepts.
- *Data is the limit.* The score counts environment steps over K τ*_w, the coverage time of an agent that knows the world. Computation per step is free, so the approach spends it on learning and planning from few steps.
- *Parts follow the controllable state.* Parts that depend only on what the actions do not influence give the approach no pull; it assumes the parts of the worlds in 𝒫 do not.
- *Screens as vectors.* Its networks take screens and continuous controls as vectors (X ⊆ ℝ^D). A screen that is not a vector, or a re-encoding that destroys its layout, needs another encoder; the approach has none yet.

**Definition 1 (controllable grouping).** Let μ ∈ Δ(A) have full support, and let P^μ_w be the law of a world under the open-loop agent a_t ~ μ, i.i.d. and independent of everything else. An equivalence ~ on X, with classes [x], is *controllable* if for all t ≥ 0 and k ≥ 1, P^μ_w-almost surely,
- (Markov) P([X_{t+1}] | x_t, a_t) = P([X_{t+1}] | [x_t], a_t);
- (action-sufficient) P(a_{t:t+k−1} | x_t, x_{t+k}) = P(a_{t:t+k−1} | [x_t], [x_{t+k}]).

The approach aims at a maximal controllable ~. One need not be unique. What the actions do not influence and what reveals nothing about them (screen noise, a clock, decoration) can be left out of the classes; this is what the grouping is for.

**Definition 2 (code).** A code is a measurable φ_ψ : X → Z = ℝ^d with parameters ψ, approximating a controllable ~ by φ_ψ(x) ≈ φ_ψ(x′) ⇔ x ~ x′. It is trained on D_t by a multi-step inverse loss, the action-sufficient condition of Definition 1 made a loss: for pairs (x_t, x_{t+k}) from D_t with k drawn from 1..k_max, a head g_ψ predicts the first action a_t from (φ_ψ(x_t), φ_ψ(x_{t+k}), k),

  L(ψ) = E_{t,k} [ − log g_ψ( a_t | φ_ψ(x_t), φ_ψ(x_{t+k}), k ) ],

together with a forward head f_ψ : Z × A → Z trained to predict φ_ψ(x_{t+1}), which keeps the code Markov (Definition 1) and serves the map. Content the actions do not drive, predictable or not, does not help predict the actions and is not kept. Two gaps remain: D_t is the agent's own closed-loop play, not μ, so the actions depend on the past; and the inverse loss alone can merge states (the forward head is there against that, not a guarantee).

**Definition 3 (map).** A set of landmarks L_t = {ℓ_1, …, ℓ_n} ⊂ X, where an observation x becomes a landmark when min_j ‖φ_ψ(x) − φ_ψ(ℓ_j)‖ > r. Actions are grouped into finitely many *bins* (the controls themselves when they are discrete; for continuous controls, the nearest of a fixed set of directions). The map is the counts N_t(j, b, j′) of the transitions in D_t from landmark j by an action of bin b to landmark j′, each transition assigned to the landmarks nearest its two codes. When ψ changes, the stored transitions are reassigned, so the counts follow the current code.

**Definition 4 (curiosity: visit counts).** A pair (j, b) is *untried* while Σ_{j′} N_t(j, b, j′) = 0. The novelty of a landmark is the number of its untried bins. This matches the problem's "one visit counts": a part is seen once a transition of it has happened, and the counts say where that has not happened yet. Information gain about the dynamics (an ensemble's disagreement) is held back until a result shows it earns its cost beyond the counts.

**Definition 5 (agent).** The decoder agent π^dec, at each t:
1. updates ψ by gradient steps on L and the forward head, and the map by its landmarks and counts;
2. plans on the map: the next landmark-bin pairs are a shortest path, in the map's most frequent transitions, from the current landmark to the nearest landmark with an untried bin, an untried pair counted as reaching the frontier at once (optimism);
3. acts by the first bin of that path, through a control of the bin, or by the untried bin itself at the frontier.

The quasimetric of the map (the stochastic shortest-path solution) and a low-distortion embedding of it for display are derived views; they do not enter acting.

**Conjecture (link to the problem).** Let w be a world with τ*_w < ∞, so that every part stays reachable through the world's restart. If the code separates the states that the parts distinguish, and the map's most frequent transitions reach every landmark, the agent tries every pair (landmark, bin) and so sees every part whose transitions those pairs cover; then C_t → 1. How fast within K τ*_w steps, which is what V_W weighs, is the empirical question, and so is how much an L-re-encoding of the screen slows the code (its networks are not invariant to one).

**Checks during development** (the evaluator has C_t; these split the blame):
- *random play*: the floor;
- *counts on the true state*: the exploration rule without the code, the true state grouped into cells as landmarks, no planning;
- *the agent on an oracle code*: Definition 5 with φ the true state, so that only the exploration rule and the horizon limit it;
- *the agent on the learned code*: the gap to the oracle is the code's cost.

**Diagnostics the agent can compute** (signs of whether it is working, not its score; a code that merges unvisited states with visited ones can make all of them look healthy, which only the checks above expose):
- the inverse and forward losses on new transitions;
- the number of untried pairs and how it falls;
- the growth of L_t and of the map's transitions.
