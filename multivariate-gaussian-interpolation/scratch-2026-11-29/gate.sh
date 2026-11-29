#!/bin/bash
# The stage-1 gate's measurement (PLAN.md, stage 1): the present agent in stage 1's condition (one environment, no
# resets, no random opening), seeds 0-2 batched, full evaluation; usage: gate.sh PLACE LABEL STEPS [extra args...]
where=$1; label=$2; steps=$3; shift 3
exec uv run gcrl train quasimetric-model $where --seeds 0 1 2 --environments 1 --max-steps 0 --random-steps 0 \
  --commanded-goals untried --random-action-probability 0 --act-by-search 16 --graph-landmarks 256 --graph-every 100 \
  --no-policy-training --graph-time smooth --lrta --graph-softness 0.5 --early-tries --excursions --learn-start 250 \
  --gradient-every 5 --model-consistency 4 --steps $steps --evaluations 30 --eval-runs 100 --question stage-1-gate \
  --label $label "$@"
