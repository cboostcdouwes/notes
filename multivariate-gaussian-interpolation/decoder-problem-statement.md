**Definition 1 (world).** A world is a tuple w = (S, Ξ, A, X, T, T_ξ, q, ρ₀, Π^S, Π^M) where
- S, Ξ, A, X are standard Borel spaces: the controllable states, the exogenous states, the actions and the observations;
- T : S × A → Δ(S) and T_ξ : Ξ → Δ(Ξ) are Markov kernels: s_{t+1} ~ T(· | s_t, a_t) and ξ_{t+1} ~ T_ξ(· | ξ_t);
- q : S × Ξ → X is measurable and injective, and x_t = q(s_t, ξ_t);
- ρ₀ ∈ Δ(S × Ξ) is the initial law of (s₀, ξ₀);
- Π^S is a finite measurable partition of R_w, and Π^M a finite measurable partition of R_w × A,

where R_w = ∪_π supp( Σ_{t≥0} P^π_w(s_t ∈ ·) ) ⊆ S is the set of controllable states reachable from ρ₀ under some agent π (Definition 2), with supports taken in a Polish topology of S. There is no reward.

**Definition 2 (agent).** An agent is a family π = (π_t)_{t≥0} of kernels π_t : (X × A)^t × X → Δ(A), a_t ~ π_t(· | x₀, a₀, …, x_t). It sees observations and its own actions only; it may depend on a world's action and observation spaces (A, X), but not on any other component of the world. With a world w it induces a law P^π_w over (s_t, ξ_t, x_t, a_t)_{t≥0}.

**Definition 3 (coverage).** For t ≥ 0,
- C^S_t = |{ P ∈ Π^S : s_τ ∈ P for some τ ≤ t }| / |Π^S|, the share of state parts visited;
- C^M_t = |{ P ∈ Π^M : (s_τ, a_τ) ∈ P for some τ < t }| / |Π^M|, the share of mechanic parts used;
- C_t = (C^S_t + C^M_t) / 2.

**Problem.** Given a law W over worlds and a discount γ ∈ (0, 1), find

  **π* ∈ argmin_π J(π),  J(π) = E_{w ~ W} E^π_w [ Σ_{t≥0} γ^t (1 − C_t) ]**,

the discounted area above the coverage curve, averaged over worlds and over the agent's stream. J is computed by an evaluator that knows w; the agent knows only (A, X) and its own stream.
