"""How many search candidates cover the directions of n dimensions: for a best direction drawn uniformly on the sphere
(the case where the straight-at-the-goal action is not the best, e.g. round a wall), the angle to the nearest candidate.
Sets: evenly spread in the plane (2-D only), +-e_i plus K random unit vectors, K random unit vectors."""
import numpy as np
rng = np.random.default_rng(0)


def unit(x):
    return x / np.linalg.norm(x, axis=-1, keepdims=True)


def nearest_angle(cands, targets):
    return np.degrees(np.arccos(np.clip((targets @ cands.T).max(1), -1, 1)))


for n in (2, 3, 4, 6):
    targets = unit(rng.normal(size=(20000, n)))
    rows = []
    for K in (0, 4, 8, 16, 32, 64, 128, 256, 1024):
        basis = np.concatenate([np.eye(n), -np.eye(n)])
        cands = np.concatenate([basis, unit(rng.normal(size=(K, n)))]) if K else basis
        a = nearest_angle(cands, targets)
        rows.append(f"2n+{K}={len(cands)}: median {np.median(a):.1f} deg, within 10 deg {np.mean(a <= 10):.2f}")
    if n == 2:
        for m in (8, 16, 36):
            ang = np.arange(m) * 2 * np.pi / m
            a = nearest_angle(np.stack([np.cos(ang), np.sin(ang)], -1), targets)
            rows.append(f"plane {m}: median {np.median(a):.1f}, within 10 deg {np.mean(a <= 10):.2f}")
    print(f"n={n}: " + " | ".join(rows))

print("refinement: round 1 the +-e_i and K random; each further round K candidates drawn around the best so far at a "
      "shrinking angle (half the last round's spread), the best kept")
for n in (2, 3, 4, 6):
    targets = unit(rng.normal(size=(5000, n)))
    for rounds, K in ((1, 16), (2, 16), (3, 16), (4, 16), (3, 32)):
        best = None
        spread = 0.6
        for r in range(rounds):
            if r == 0:
                cands = np.concatenate([np.eye(n), -np.eye(n), unit(rng.normal(size=(K, n)))])[None].repeat(len(targets), 0)
            else:
                cands = unit(best[:, None, :] + spread * rng.normal(size=(len(targets), K, n)))
                cands = np.concatenate([best[:, None, :], cands], axis=1)
                spread /= 2
            scores = np.einsum("tkn,tn->tk", cands, targets)
            best = cands[np.arange(len(targets)), scores.argmax(1)]
        a = np.degrees(np.arccos(np.clip((best * targets).sum(1), -1, 1)))
        evaluated = 2 * n + K + (rounds - 1) * K
        print(f"  n={n} rounds {rounds} K {K} ({evaluated} evaluations): median {np.median(a):.1f} deg, within 10 deg {np.mean(a <= 10):.2f}")
