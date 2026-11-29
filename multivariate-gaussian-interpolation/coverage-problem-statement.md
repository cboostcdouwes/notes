Copied into the project as `PROBLEM_STATEMENT.md`, goal 2, on 2026-11-29; that copy holds.

**World.** A world is w = (S, A, X, T, q, ρ₀, Π): a standard Borel state space S; Polish metric spaces A (the controls, discrete ones included) and X (the screen); a Markov kernel T : S × A → Δ(S), including the world's own restart where it has one; a measurable one-to-one q : S → X, the screen x_t = q(s_t); an initial law ρ₀ ∈ Δ(S); and n ≥ 1 measurable parts P_1, …, P_n ⊆ S × A × S, which may overlap. There is no reward.

**Re-encoding.** For L ≥ 1, {w}^L is the set of worlds (S, A′, X′, T′, h ∘ q, ρ₀, Π′) with T′(· | s, a) = T(· | s, g(a)) and P′_i = {(s, a, s′) : (s, g(a), s′) ∈ P_i}, for bijections h : X → X′ and g : A′ → A onto Polish metric spaces that change distances by at most a factor L in both directions: the same world with its screen and controls relabelled smoothly. Two worlds are *the same world* if one turns into the other by a re-encoding, for some L, and a renaming of its states by a measurable bijection from S onto the other world's state space that carries T, q, ρ₀ and the parts along.

**Agent.** An agent assigns to every controls A and screen X a family of kernels π_t : (X × A)^t × X → Δ(A), a_t ~ π_t(· | x₀, a₀, …, x_t), run afresh from t = 0 in each run, with no input but its observations and its own actions. With w it induces a law P^π_w over (s_t, a_t)_{t≥0}.

**Coverage.** C_t = (1/n) |{ i : (s_τ, a_τ, s_{τ+1}) ∈ P_i for some τ < t }| is the share of parts seen before t. The coverage time is τ*_w = inf_π E^π_w[ inf{ t : C_t = 1 } ]. For K > 0, with N_w = ⌈K τ*_w⌉,

  A^K_w(π) = (1/N_w) Σ_{t=1}^{N_w} E^π_w[ C_t ] ∈ [0, 1],

the area under the coverage curve over K times the coverage time.

**Problem.** Given constants K > 0 and L ≥ 1, a measurable family of worlds (w_θ)_{θ ∈ Θ} over a standard Borel space Θ, and a family 𝒫 of laws on Θ, each with outer measure W*{ θ : w_θ is the same world as w } = 0 for every world w, and τ*_{w_θ} < ∞ for W-almost every θ. The value of an agent π under W ∈ 𝒫 is

  V_W(π) = E_{θ ~ W} [ inf_{w′ ∈ {w_θ}^L} A^K_{w′}(π) ],

with the infimum read as an outer expectation where it is not measurable: the area under the coverage curve in a world drawn from W, presented through its worst re-encoding.

Find agents π with small worst-case regret

  **sup_{W ∈ 𝒫} [ sup_{π′} V_W(π′) − V_W(π) ]**.

The agent is not told W or θ. By the zero-mass condition, any countable set of worlds built into it is almost surely missed, under any relabelling; it may still be built with the family and 𝒫. How different the drawn worlds are, and how much the worst case separates agents (a single law can be built into an agent), are properties of the chosen 𝒫.
