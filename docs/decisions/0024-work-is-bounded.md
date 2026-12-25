# 0024. Work is bounded

Status: Accepted

## Context

A measure of a body did not end. The length of an edge was summed by
halving a stretch until it settled, forty deep at most; a stretch that
would not settle was halved forty deep on every side, which is a million
million halvings. Continuous integration found it, by a fuzz that gives
each script a minute.

The rule against panics (`tools/check_panics.py`, and the hard problems
in `docs/parity.md`) says a modeller must refuse what it cannot do and
never panic. An operation that never returns is the same fault in
another form, and harder to see: a panic says where it was. The check
against panics could not have found it.

## Decision

Every operation ends, with an answer or a refusal, whatever model a
person or a file gives it.

Each place that can go on without end has a bound that can be said in a
line: what it counts down, what shrinks each time round, or what it is
given to spend. There are two kinds of such place, a `loop` or `while`,
and a function that calls itself. `tools/work-bounded.txt` lists every
one in every crate a model reaches, 109 of them, each with its bound,
and `tools/check_work.py` fails continuous integration on one that is
not listed or is listed and gone. Each was read where it stands.

A depth alone is not a bound for a function that calls itself twice:
forty deep on both sides is no bound at all. Such a function has a count
to spend, or goes on only on one side.

When a bound is reached the operation refuses or gives what it has and
says how far out that may be. It does not go on.

Tests that generate what they try give each case a time to come back
in, on a thread of its own, and a case that does not is a failure and
not a wait (`mogambo_testkit::in_time`): the fuzz of scripts, of bodies,
of direct edits and of STEP files.

## What the audit found

Besides the length of an edge, which began it:

- **Lists in a STEP file had no limit to how deep they nest.** A file of
  a hundred thousand brackets was followed down until the stack gave
  out, which ends the program without a word. Refused past 64 deep.
- **A curve in a STEP file that names another curve was followed until
  it reached one.** A file can name them in a ring. Followed 8 times and
  refused.
- **Adding or taking a turn until a number is in range**, in eight
  places in the booleans, the blends, the measure, the mesher and the
  engine: a number that is not finite is never in range, and one far
  off takes as long as it is far. Each is worked out now, by one
  function, `scalar::raised_to`, which gives such a number back as it
  came.
- **The pieces of a traced curve** were gone round once for each turn
  of a closed curve in a range, which is no number of times for a curve
  of no length. Counted first, and capped.
- **Splitting an edge into stretches for a measure** halved 24 deep on
  both sides while a turn was more than allowed, and a turn that is not
  a number is never not more. It has a count of pieces, and a turn that
  is not a number ends it.
- **Which side of a curve a point is on** halves only the half the point
  is beside, so it was bounded, but by a sag that might not be a number:
  that ends it now.

None of these was met by a test before. The two in the STEP reader are
held by tests that give it the file, and the tests were seen to fail
before they were trusted to pass: run against the reader as it stood
one commit before, from a clean copy of that commit, the file of nested
lists ends the program (`thread has overflowed its stack; fatal runtime
error: stack overflow, aborting`), and the curve that names itself
never comes back (`nothing came back within 60 s`), where a stack
giving out had been expected there too.

The fuzz of damaged STEP files, which did not exist, was run against
that reader as well, and found neither: three thousand files, all read
or refused. Its damage was too light, forty brackets and references
moved about. Brackets by the fifty thousand and a curve made its own
name were added to what it does, after which it fails on the old
reader within three thousand files and passes on the new. A fuzz that
has not been seen to find the fault it is there for has not been shown
to find anything. It gives the reader 200,000 files in continuous
integration.

## What it does not do

The checker finds a function that calls itself by name, not two that
call one another: the readers of documents, of JSON and of names do,
and each counts its depth and refuses past a limit, which was checked
by reading and is held by their fuzzes. It cannot tell whether a bound
written down is true. And a `for` over a collection is as long as the
collection: a file that makes a million faces is slow, and is not
refused for it.
