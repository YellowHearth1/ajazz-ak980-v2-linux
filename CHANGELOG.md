# Changelog

## 0.0.1 — 2026-11-05

> **Written entirely by artificial intelligence.** All of the code and documentation were written by
> Claude, a large language model made by Anthropic, at the request of the repository owner. Use it at
> your own risk and expect mistakes.

The first release of the app as it is now: the screen's clock and animations, the keyboard's own
lighting effects and per-key colours, lighting effects computed on the PC, both key layers, macros,
launcher keys, profiles that switch with the program you run, reminders, battery measurements, and a
background agent that runs with any init system. The README describes all of it.

The earlier builds, numbered 0.0.1 to 0.0.5 (the first of them in Python), are withdrawn and their
releases removed. If you installed one, install this one over it: the package's epoch makes pacman
take it as an update, and your settings stay as they are.

Fixed since those builds:

- Security: without `XDG_RUNTIME_DIR` the agent's locks went to `/tmp/ak980-<uid>` as it found it.
  Another user of the computer could make that folder first, with a link in it, and starting the
  agent then cut one of your files short. The folder is now used only when it is yours and closed to
  others, and a lock is never opened through a link.
- The screen's history kept a copy of an animation even when the upload could not start (over
  2.4 GHz, say), and a reminder could later put that animation back instead of yours.
- `key:Num+` and a `combo:` ending with Num+ were refused ("Unknown key: Num").
- The battery estimate broke when the level dipped a point while charging or the clock was set back.
- A `config.json` that cannot be read as text is kept aside instead of being replaced; files that
  several programs write are replaced whole even when they write at the same moment; a device that
  describes absurd report sizes no longer overflows the count.
- `ak980 launch F13` without a command is refused instead of saving an empty one, and `rm` with a
  number that is not there says where to look.
