# 0001. Decision records

Status: Accepted

## Context

A CAD system is shaped by a small number of early choices: the tolerance
model, how topology is named, the file format, the shape of the API. Systems
that got these wrong paid for it for decades. The reasoning behind such choices
is as valuable as the code, and it is lost unless it is written down when the
choice is made.

## Decision

Every structural decision gets a short record in `docs/decisions`, written
before the code that depends on it. A decision is structural if reversing it
later would mean rewriting more than one module, or would change files that
users have saved.

Each record has:

- **Context**: the problem and the forces on it.
- **Options**: what was considered, including how existing systems solved it
  and where they regret it.
- **Decision**: what was chosen, stated so that code can be checked against it.
- **Consequences**: what this costs and what it rules out.

The question each record answers is which design is best for the whole system
over the long term, not which is quickest to build.

Accepted records are not rewritten. A changed decision gets a new record that
supersedes the old one.

## Consequences

Structural work starts with writing, which is slower at first. In return the
project can be understood, and its decisions challenged, by anyone who reads
the records.
