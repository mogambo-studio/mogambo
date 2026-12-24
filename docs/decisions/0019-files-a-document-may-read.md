# 0019. Files a document may read

Status: Accepted

## Context

A document is text, and opening one never runs code (record 0010). People
moving to Mogambo start from parts they already have, so a document must
be able to bring in a STEP file. That makes a document name a file, and
documents come from other people and from assistants: a name in one must
not be able to reach a file its reader never meant to offer. A part
called `../../.ssh/id_rsa`, or a link beside the document that points
there, must get nothing.

## Decision

- **One folder.** `import <name> from "<file>"` reads only inside the
  folder the document is kept in; the connector reads only inside the
  directory it was started with. A document with no folder, unsaved or
  read from standard input, imports nothing.
- **Names are plain paths down from that folder**, written with `/`. A
  name that is absolute, starts with `~`, has `..` in it, or holds a `\`
  or a `:` is refused before the disk is touched.
- **Links are followed before the place is judged.** The folder and the
  file are both resolved to where they really are, and the file must
  still lie inside the folder. A link that leads out is refused whatever
  it is called; one that stays inside is read.
- **Only what is imported is read**: files ending `.step` or `.stp`, that
  are files, of at most 256 MiB.
- **A refusal says why and reads nothing.** It is an error of the build,
  with the code `file`, on the import's line.
- The reader is one small type, `mogambo_document::Files`, which every
  caller that builds a document must be given: there is no way to build
  with imports that does not go through it, and building without one
  reads no files.

## Consequences

A project is a folder: a document and the parts beside it travel
together, and nothing outside it is in reach. A part kept elsewhere must
be copied or linked into a subfolder that itself lies inside; a link to a
shared library outside the folder is refused, which will sometimes be
inconvenient and is the price of the rule being simple enough to trust.

Faces of an imported solid are named by their order in the file,
`face(<name>, <number>)`. That is exact for one file and breaks when
another system writes the part out again in another order. Beside it, a
face of any body can be named by a point that lies on it,
`at(<body>, <x>, <y>, <z>)`, which holds however a file orders its faces
and so long as a face is still there.

A known limit: where a file really lies is judged, and then the file is
read, as two steps. A link put in its place between the two could turn the
read elsewhere. That needs someone able to write in the folder at that
instant, who has more direct ways to do harm, so it is accepted for now;
it is to be closed by opening the file first and judging the opened file,
which is written differently for each system.

The application's sketch tools that work from a built sketch are given
the document's folder as every other build is.
