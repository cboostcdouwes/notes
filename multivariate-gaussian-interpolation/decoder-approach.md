The decoder approach to the problem of `coverage-problem-statement.md`: notation as there (a world w = (S, A, X, T, q, ρ₀, Π), an agent π, histories D_t = (x₀, a₀, …, x_t)). Everything below is computed by the agent from D_t and the interface (A, X) alone. The approach uses nothing of the family of worlds or of 𝒫, although the problem would allow it. For its networks, screens are vectors (X ⊆ ℝ^D) and so are continuous controls.

**Definition 1 (controllable grouping).** Let μ ∈ Δ(A) have full support, and let P^μ_w be the law of a world under the open-loop agent a_t ~ μ, i.i.d. and independent of everything else. An equivalence ~ on X, with classes [x], is *controllable* if for all t ≥ 0 and k ≥ 1, P^μ_w-almost surely,
- (Markov) P([X_{t+1}] | x_t, a_t) = P([X_{t+1}] | [x_t], a_t);
- (action-sufficient) P(a_{t:t+k−1} | x_t, x_{t+k}) = P(a_{t:t+k−1} | [x_t], [x_{t+k}]).

The approach aims at a maximal controllable ~. One need not be unique. What the actions do not influence and what reveals nothing about them (screen noise, decoration) can be left out of the classes; this is what the grouping is for.

**Definition 2 (code).** A code is a measurable φ_ψ : X → Z = ℝ^d with parameters ψ, approximating a controllable ~ by φ_ψ(x) ≈ φ_ψ(x′) ⇔ x ~ x′. It is trained on D_t together with a forward model f_ψ : Z × A → Z by the contrastive loss over batches B of the agent's transitions (x, a, x′):

  L(ψ) = − E_B [ log ( exp(−‖φ_ψ(x′) − φ_ψ(x) − f_ψ(φ_ψ(x), a)‖² / τ) / Σ_{(·,·,x″) ∈ B} exp(−‖φ_ψ(x″) − φ_ψ(x) − f_ψ(φ_ψ(x), a)‖² / τ) ) ],

which keeps what predicts the next observation given the action and drops what does not.

**Definition 3 (belief over dynamics).** A belief p_t(θ) over kernels P_θ : Z × A → Δ(Z) on the code, approximated by an ensemble {θ_1, …, θ_E} trained on D_t, each P_{θ_e} a parametric density on Z. Its predictive kernel is P̄_t(z′ | z, a) = (1/E) Σ_e P_{θ_e}(z′ | z, a).

**Definition 4 (curiosity).** The intrinsic reward of a in z is the expected information gain about θ,

  r_t(z, a) = I(θ; Z′ | z, a, D_t) = H[ P̄_t(· | z, a) ] − (1/E) Σ_e H[ P_{θ_e}(· | z, a) ],

total uncertainty less its aleatoric part. Change on the screen that the actions do not drive does not enter it, since Z does not keep it (Definition 1). The random outcomes of actions enter only as long as their distribution is unknown.

**Definition 5 (map).** A set of landmarks L_t = {ℓ_1, …, ℓ_n} ⊂ X, where an observation x becomes a landmark when min_j ‖φ_ψ(x) − φ_ψ(ℓ_j)‖ > r. Together with the empirical kernel P̂_t(j′ | j, a) between landmarks, from the transitions in D_t assigned to their nearest landmarks, it is a controlled Markov chain M_t = (L_t, A, P̂_t). Derived views of M_t, each for its use:
- the reachability quasimetric d_t(j, j′), the stochastic shortest-path solution of d(j, j′) = min_a [ 1 + Σ_{j″} P̂_t(j″ | j, a) d(j″, j′) ], for navigation;
- an embedding g_t : L_t → (M, d_M) of least distortion against d_t, into a space M chosen from the data (Euclidean, hyperbolic, …), for display;
- the frontier: landmarks where Σ_a r_t is largest.

**Definition 6 (agent).** The decoder agent π^dec, at each t:
1. updates ψ by gradient steps on L, the ensemble by gradient steps on its likelihood, and M_t by its landmarks and counts;
2. acts by a_t ∈ argmax_a Q_t(φ_ψ(x_t), a), where Q_t estimates E[ Σ_{τ≥t} γ^{τ−t} r_τ(z_τ, a_τ) ], learned by any value method on D_t, or planned on M_t towards the frontier. The discount γ is the agent's own mechanism, not part of the problem.

**Conjecture (link to the problem).** Let w be a world with τ*_w < ∞, so that every part stays reachable through the world's restart. Assume the belief stays uncertain where the agent has no data: r_t(z, a) ≥ ε > 0 for every pair (z, a) from which a part of Π not yet seen can be hit, until it is seen. Then an agent that maximises the discounted information gain, and plans with a map that keeps the reachability of the unseen parts, sees every part with probability 1, so C_t → 1. The reason: information can only be gained where it has not been, and once a part is learned its gain falls to zero. Neither assumption is guaranteed by Definitions 2–5: a code that merges an unvisited state with a visited one hides the gain still to be had there. How fast C_t rises within K τ*_w steps, which is what V_W weighs, and how much an L-re-encoding of the screen slows the code (its networks are not invariant to one), are the empirical questions.

**Diagnostics the agent can compute.** These are signs of whether the approach is working, not its score:
- the contrastive loss on new transitions;
- the mean of r_t over recent steps (it should fall where the agent has been);
- the growth of L_t and of the edges of M_t;
- the ensemble's held-out likelihood.
