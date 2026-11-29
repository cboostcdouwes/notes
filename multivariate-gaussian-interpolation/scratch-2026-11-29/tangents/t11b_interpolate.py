"""Card T11b, offline: the cell time of finding 503 interpolated between cell centres (finding 507's remedy).

V(c) for a cell c is the cell time from its centre (`graph.cell_time` at the centre). T(s, g) is V bilinearly
interpolated over the four cell centres around s, each weighed by the usual bilinear weight, the walked ones only, the
weights renormalised over them, plus nothing else; a corner counts only where walking confirms it from the nearest
walked corner (its walked path within `graph.CONFIRMED` full steps of the learned time between the centres), so the
interpolation does not reach across a wall. Where no corner counts, the plain cell time. Rescored with
`checks.rescore` by patching `graph.cell_time`.

    systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 uv run python <this file> RUN [RUN ...]
"""
import sys

import gcrl  # noqa: F401

import jax
import jax.numpy as jnp

from gcrl import checks, graph, runs

plain_cell_time = graph.cell_time


def interpolated(embed, between, found, radius, size, moved, softness=0.0, untrusted_weight=graph.UNTRUSTED):
    celled = plain_cell_time(embed, between, found, radius, size, moved, softness=softness,
                             untrusted_weight=untrusted_weight)
    step = radius / graph.RADIUS

    def cell_of(key):
        index = jnp.clip(jnp.searchsorted(found.keys, key), 0, found.keys.shape[0] - 1)
        return index, found.keys[index] == key

    def through(state, goal):
        hashed = state if moved is None else state[:moved]
        low = jnp.floor(hashed / size - 0.5)            # the corner cell below and left of the state
        fraction = hashed / size - 0.5 - low
        corners = jnp.asarray([[0, 0], [1, 0], [0, 1], [1, 1]], jnp.float32)
        weights = jnp.prod(jnp.where(corners == 1, fraction, 1 - fraction), axis=-1)
        cells = (low + corners) * size + size / 2       # the corner cells' centres, on the hashed coordinates
        keys = jax.vmap(lambda point: graph.cell_keys(point, size, None))(cells)
        index, walked = jax.vmap(cell_of)(keys)
        nearest = index[jnp.argmax(jnp.where(walked, weights, -1.0))]
        marks = jax.vmap(embed)(found.centres[index])
        learned = jax.vmap(lambda mark: between(embed(found.centres[nearest]), mark))(marks)
        counts = walked & (found.paths[nearest, index] <= learned + graph.CONFIRMED * step)
        values = jax.vmap(lambda centre: celled(centre, goal))(found.centres[index])
        weights = jnp.where(counts, weights, 0.0)
        total = jnp.sum(weights)
        return jnp.where(total > 0, jnp.sum(weights * values) / jnp.maximum(total, 1e-9), celled(state, goal))

    return through


graph.cell_time = interpolated
root = runs.repository(runs.working_tree())
for run in sys.argv[1:]:
    found = checks.rescore(root, run, {"cells, interpolated": {"graph_cells": 0.5}})
    for step, by_variant in found.items():
        for name, rows in by_variant.items():
            row = rows[0]
            print(f"{run} at {step}: {name:22s} J {row['J']:.3f} J^record {row['J^record']:.3f} cycling "
                  f"{row.get('cycling')}", flush=True)
