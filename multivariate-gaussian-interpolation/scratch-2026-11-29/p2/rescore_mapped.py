"""`gcrl rescore` with the evaluation runs scored in batches (jax.lax.map) rather than all at once, so variants
whose acting needs more memory (search_rounds) fit under offline.sh's 6 GB cap. As trained and every variant use
the same path, so their comparison holds. usage: rescore_mapped.py RUN SETTING=VALUE[,...] ..."""
import inspect
import sys
import textwrap

import numpy as np

from gcrl import checks, evaluation, runs
from gcrl.cli import variants_of

source = textwrap.dedent(inspect.getsource(evaluation.make_scoring)).replace("elif config.graph_landmarks:", "elif True:")
evaluation.SCORED_AT_ONCE = 5  # runs rolled out side by side
exec(compile(source, evaluation.__file__, "exec"), evaluation.__dict__)
found = checks.rescore(runs.repository(runs.working_tree()), sys.argv[1], variants_of(sys.argv[2:]))
for step, by_variant in found.items():
    for name, rows in by_variant.items():
        print(step, name, {key: np.round([row[key] for row in rows], 3).tolist() for key in rows[0]})
