# Task

Make the server of the machine in MACHINE.md with the framework in repo/, and show on simulated devices that it does what
MACHINE.md asks. You are its first outside user: how well the framework lets you do this is what is being tested.

Deliver, in ~/.cache/usability-test-2/result/:
- the machine file, `machine.toml`, and code only where the framework needs it for this machine;
- the drawing of the machine for the debug panel, `machine.svg`;
- `RUN.md`: the commands to check it and to run it, on simulated devices and on the real ring;
- `REPORT.md`: see below.

Rules
- Read and write only below ~/.cache/usability-test-2/. Everything else on this computer about this machine or this framework is
  off limits: it holds an existing solution. No web pages, no other sessions or agents.
- Change nothing in repo/ except by adding a crate for the machine, if you need one. A fault you find there: report it.
- Do not ask questions. Where MACHINE.md leaves something open, choose, and write down that you did.
- Keep notes while you work, not afterwards.
- For cargo: `export CARGO_TARGET_DIR=$HOME/.cache/usability-test-2/target CARGO_BUILD_BUILD_DIR=$HOME/.cache/usability-test-2/target
  CARGO_BUILD_JOBS=8 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0`, always with `--offline`; that folder
  already has a build of the framework. A new crate goes in `repo/crates/`.
- `venv/bin/python` has the Python client installed. Serve only on 127.0.0.1, on ports from 23000 to 23099, and end every program
  you start, by its process id. Use no network interface: there is no real ring here.

REPORT.md, for the framework's authors:
1. In time order: what you looked for, where you looked, where you found it.
2. Every place where you were stuck, guessed, or got something wrong first, with the message you saw and whether it led you to the answer.
3. For every key or value you used: found in documentation, in a comment, in an example, in a test, or only by reading the
   framework's implementation. The last group is the most interesting: name the file you had to read.
4. What of MACHINE.md you could not express, or are not sure is expressed right. For everything you wrote code for: why the
   file was not enough, how you found out how to write it, and how much code it took.
5. What you checked on simulated devices and how, with the result.
6. The three changes that would have helped you most.
Say plainly what you did not check.
