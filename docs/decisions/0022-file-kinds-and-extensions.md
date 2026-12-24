# 0022. File kinds and their extensions

Status: Accepted

## Context

Until now Mogambo had one kind of file, the document that is the source
of a part, ending `.mog`. The suite is planned to hold more: assemblies,
drawings, studies and their meshes and results, machining jobs and the
libraries they draw on (records 0014, 0020, and the parity list). People
find, sort, open and exchange files by their endings, and an operating
system decides which application opens a file by them. Endings chosen
one at a time as each kind arrives would not hang together, and changing
one later breaks every file already saved.

There is no public body of users yet, so the one existing ending can be
changed cleanly now and never again.

## Decision

Every file of Mogambo's own ends in six letters: `mog`, then three for
its kind.

| Kind | Extension | Form |
|---|---|---|
| Part | `.mogprt` | text, written by people and programs |
| Assembly | `.mogasm` | text |
| Drawing | `.mogdrw` | text |
| Library feature | `.mogfet` | text |
| Study | `.mogsim` | text |
| Mesh | `.mogmsh` | binary, made again from its part and study |
| Results | `.mogres` | binary, made again from its study and mesh |
| Machining job | `.mogcam` | text |
| Tool library | `.mogtol` | text |
| Machine and post-processor | `.mogpst` | text |
| Material library | `.mogmat` | text |
| Standard parts and tables | `.moglib` | text |
| Package | `.mogpkg` | several of the above together |
| Script | `.mogscr` | text |

The rules that go with the table:

- **What a person writes is text they can read**: parts, assemblies,
  drawings, studies and machining jobs, as the part document already is
  (record 0010). They diff, merge and review as text does.
- **Meshes and results are binary and can be made again.** They are
  large, and nothing is lost by deleting one: it is rebuilt from the text
  it came from. They are a cache with a name, not a source.
- **A template has the ending of the kind it is a template of**, and says
  inside that it is one. There are no separate endings for templates.
- **What has a standard keeps it.** G-code is `.nc`, and exchange formats
  are `.step`, `.stl`, `.3mf` and the rest. Mogambo does not wrap or
  rename them.

Only the part exists today. The others are reserved here so that each is
settled before its first file is written; a kind is not built by being
listed.

## The change made with this record

`.mog` became `.mogprt`: the example documents, the application's open
and save panels, its declared file type on macOS, the command line's help,
the connector's bundled example, the tests and the documentation. The
command line builds a file whatever it is called, so a part still named
`.mog` builds if its name is given; the application's panels offer
`.mogprt` only. Nothing reads the old ending specially, and nothing
writes it.

## Consequences

- A person can tell what a file is, and that it is Mogambo's, from its
  name alone, and the kinds sort together.
- Six letters is longer than most endings. It is the price of one rule
  with no exceptions and no clash with the three- and four-letter endings
  other systems already use.
- Windows and Linux have no file association registered yet, only the
  panels' filters; when an installer is written it registers these
  endings, the part first.
