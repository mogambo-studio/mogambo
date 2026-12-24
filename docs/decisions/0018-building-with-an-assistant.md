# 0018. Building with an assistant

Status: Accepted

## Context

People increasingly describe a part and have an assistant build it. Mogambo
is headless first (record 0001), so an assistant can already drive it: the
connector (`mogambo mcp`) offers the commands, the document format and
builds with expectations checked. Two things were missing. The assistant
could not see what it had built, only numbers; and a person in the
application could not ask for a part there, without setting up a separate
assistant.

The forces:

- The document's text is the model (record 0016). Whatever an assistant
  does must end as text a person can read, edit and undo.
- No avoidable dependencies (record 0015), and no security code of our
  own: encryption, certificates and the keeping of secrets come from the
  operating system.
- A person's key for an assistant's service is a credential. It must never
  be written into a document, a log or a file of ours.
- Assistants differ and change quickly. Nothing in the engine or the format
  may depend on one of them.

## Decision

### The connector shows what was built

Every build and every batch of commands that leaves a body answers with a
picture of the model beside the numbers, drawn by the engine in software
(`export.picture`), the same on every platform. An assistant in any client
that speaks the Model Context Protocol, and the person watching it, see the
part without opening anything. This is the first and main way to build
with an assistant: it needs no key of ours to keep and works with any
assistant.

### A chat in the application, with the person's own key

The application gains a panel where a person describes what they want. The
panel sends the conversation and the document to the assistant's service
and gives it one tool: replace the document's text and build it, which
answers with the build's report and the picture. So the assistant works
exactly as a person at the editor does, every change is one undoable edit
of the text, and a failed build tells it why.

- **The shell calls the service, not the page.** The page hands the shell
  the conversation and the document and gets the reply back; the shell
  makes the HTTPS request with the operating system's own networking
  (URLSession on macOS, WinHTTP on Windows, libsoup beside WebKitGTK on
  Linux), so the encryption and certificate checks are the system's, not
  ours, and no client library is added. The request format is the
  service's published one, kept in one small module for each service.
- **The key never reaches the page.** It is kept by the operating system's
  keychain (Keychain Services on macOS, Credential Manager on Windows, the
  Secret Service on Linux), read by the shell only to make a request, and
  held in native memory alone: a script that went wrong in the web view,
  through a crafted document or a fault in drawing one, would find no key
  to read. It is never written to the document, the log or disk by us.
- **Key handling is run before it ships.** `mogambo-app
  --assistant-self-test <address>` keeps a key that is no secret in the
  system's real keeper under a name of the test's own, reads it back, sends
  it as a request would to a stand-in for the service on the same machine
  (`tools/assistant_test_server.py`, over HTTPS with a certificate the
  machine is made to trust), and forgets it. Continuous integration runs it
  on Windows and Linux; it never reads or sends the person's key, and sends
  nowhere but the machine it runs on.
- **One service at first**, called with the person's own key; the module
  boundary lets others follow. The model is the person's choice, with the
  service's current recommended one as the default.
- **Nothing is sent until the person sends a message**, and the panel says
  plainly what is sent: the conversation and the document's text.

### What stays out

The engine and the document format know nothing of assistants. No key, no
conversation and no service address is stored in a document.

## Consequences

The connector's picture costs a software renderer and a PNG writer, both
small and ours. The chat panel costs a keychain binding and a networking
binding per operating system, in the one crate allowed to talk to the
system, and a request module per service that must follow that service's
changes. Calling from the shell also means the service need not allow
requests from a page at all. A person with
no key loses nothing: the application is whole without the panel.
