# Task

Make the server of the machine in MACHINE.md with the framework in repo/, and show on simulated devices that it does what
MACHINE.md asks. You are its first outside user: how well the framework lets you do this is what is being tested.

Deliver, in ~/.cache/usability-test/result/:
- the machine file, `machine.toml`, and code only where the framework needs it for this machine;
- `RUN.md`: the commands to check it and to run it, on simulated devices and on the real ring;
- `REPORT.md`: see below.

Rules
- Read and write only below ~/.cache/usability-test/. Everything else on this computer about this machine or this framework is
  off limits: it holds an existing solution. No web pages, no other sessions or agents.
- Change nothing in repo/ except by adding a crate for the machine, if you need one. A fault you find there: report it.
- Do not ask questions. Where MACHINE.md leaves something open, choose, and write down that you did.
- Keep notes while you work, not afterwards.

REPORT.md, for the framework's authors:
1. In time order: what you looked for, where you looked, where you found it.
2. Every place where you were stuck, guessed, or got something wrong first, with the message you saw and whether it led you to the answer.
3. For every key or value you used: found in documentation, in a comment, in an example, in a test, or only by reading the
   framework's implementation. The last group is the most interesting: name the file you had to read.
4. What of MACHINE.md you could not express, or are not sure is expressed right.
5. What you checked on simulated devices and how, with the result.
6. The three changes that would have helped you most.
Say plainly what you did not check.
