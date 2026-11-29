**Definition 1 (world).** A world is a tuple w = (S, Ξ, A, X, T, T_ξ, q, ρ₀, Π) where
- S and Ξ are standard Borel spaces: the controllable states and the exogenous states;
- A and X are standard Borel spaces: the game's own controls (discrete ones included) and its screen, together its *interface*;
- T : S × A → Δ(S) and T_ξ : Ξ → Δ(Ξ) are Markov kernels: s_{t+1} ~ T(· | s_t, a_t) and ξ_{t+1} ~ T_ξ(· | ξ_t);
- q : S × Ξ → X is measurable and x_t = q(s_t, ξ_t);
- ρ₀ ∈ Δ(S × Ξ) is the initial law of (s₀, ξ₀);
- Π = {P_1, …, P_n}, n ≥ 1, is a finite family of measurable subsets of S × A × S, the game's *parts*, counted from its own state; parts may overlap. A part of the form {(s, a, s′) : s ∈ B} is a place (a level, a room); a part that constrains a and s′ is a mechanic (an action with an outcome).

There is no reward. That q is one-to-one, so that no state is hidden from the screen, is an assumption on the worlds considered for now, not part of the definition.

**Definition 2 (agent).** An agent is a learning algorithm: for each interface (A, X), a family π^{A,X} = (π_t)_{t≥0} of kernels π_t : (X × A)^t × X → Δ(A), a_t ~ π_t(· | x₀, a₀, …, x_t). In each world it is run afresh, from t = 0, with no memory of other worlds and no input but its observations and its own actions. With a world w it induces a law P^π_w over (s_t, ξ_t, x_t, a_t)_{t≥0}.

**Definition 3 (re-encoding).** For a world w and measurable bijections h : X → X and g : A → A with measurable inverses, the re-encoded world w^{h,g} has the same interface and q′ = h ∘ q, T′(· | s, a) = T(· | s, g(a)), and parts P′_i = {(s, a, s′) : (s, g(a), s′) ∈ P_i}; the rest is as in w. It is the same game with its screen and controls relabelled.

**Definition 4 (coverage).** For t ≥ 0, the share of parts seen before t is

  C_t = (1/n) |{ i : (s_τ, a_τ, s_{τ+1}) ∈ P_i for some τ < t }|.

The *coverage time* of w is τ*_w = inf_π E^π_w[ inf{ t : C_t = 1 } ], the least expected number of steps in which any agent sees every part. For K > 0, with N_w = ⌈K τ*_w⌉, the area under the coverage curve of agent π in w is

  A^K_w(π) = (1/N_w) Σ_{t=1}^{N_w} E^π_w [ C_t ] ∈ [0, 1],

and its share of the best possible area is

  R^K_w(π) = A^K_w(π) / sup_{π′} A^K_w(π′),

with R^K_w(π) = 1 where the supremum is 0.

**Problem.** Given a class 𝒲 of worlds, closed under re-encoding and with 0 < τ*_w < ∞ for every w ∈ 𝒲, and a constant K > 0, find agents π with

  **R^K(π) = inf_{w ∈ 𝒲} R^K_w(π)**

close to sup_π R^K(π): the share of the best possible area under the coverage curve, in the world where that share is smallest, over K times the steps the best agent needs to see that world in full. R^K is computed by an evaluator that knows the worlds.
