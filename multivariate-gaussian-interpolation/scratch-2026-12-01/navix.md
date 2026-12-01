# NAVIX on the coverage problem (work/navix), 2026-12-01

## Predictions, written before running
- Install: navix 4.0.0 (PyPI) leaves jax at 0.12 and the CUDA plugin in place. [checked before the runs: yes, jax 0.12.0.1, CudaDevice(0)]
- Counts on the true state beat random play clearly on FourRooms (far parts: random stays in its start room).
- On DoorKey the door and the room behind it separate the oracle planner from counts: counts reaches the second
  room late or never, the planner within the horizon.
- The rendered screen is large (thousands of values: DoorKey-5x5 at navix's 8-pixel tiles is 40x40x3 = 4800,
  FourRooms 19x19 is 152x152x3 = 69312), so the learned code is slow per step.
- The state explorer sees all parts in about 1.2-2x the number of parts on these deterministic grids (each step reveals
  at least one mechanic until few are left; the last ones need walks).
