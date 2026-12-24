# 0016. The application shell and viewport

Status: Accepted

## Context

Stage 2 puts a person in front of Mogambo: a window, a 3D viewport, a
sketcher, a feature tree, panels and dialogs. That needs a window on each
operating system, a way to reach the GPU, a way to draw text and controls,
and everything that makes a desktop program usable: keyboard shortcuts,
input methods for every language, high-density displays, screen readers,
menus, copy and paste, files.

The forces:

- **No avoidable dependencies** (record 0015). The product may use the
  Rust toolchain and the operating systems' interfaces, nothing else.
- **Time to a usable product.** Stage 2 ends when a person can comfortably
  model a real part. Every month spent on a widget toolkit is a month not
  spent on the sketcher, fillets and STEP import.
- **Control.** CAD is judged by its viewport: picking, edges that stay
  crisp, smooth orbiting of large models. That must be ours to tune.
- **One interface for every client** (record 0003). The application is one
  more client of the command API, like the CLI, Python and MCP, and must
  not grow a private path into the engine.
- **The browser.** The same application should later run in a browser with
  the engine compiled to WebAssembly, without a second user interface.
- **Determinism and tests** (records 0004, 0012). What can be tested
  headlessly should be; the part that cannot should be thin.

The hardest parts of a desktop interface are not drawing rectangles. They
are text (shaping for scripts such as Devanagari and Arabic, fallback
fonts, sub-pixel layout), input methods, and accessibility, each different
on every operating system. Each is years of work done well, and none of it
is CAD.

## Options considered

**1. Fully native, all written here.** Our own windowing on AppKit, Win32
and Wayland/X11; our own GPU layer over Metal, Direct3D and Vulkan; our
own widget toolkit, text shaping, input-method support and accessibility
bridges for three systems. The most control, and the most code that is not
CAD. A usable application would be years away, and its text and
accessibility would lag every mature toolkit for longer. Rejected now; its
GPU part stays the upgrade path for the viewport (below).

**2. Native, with third-party Rust crates** (winit, wgpu, a UI crate). Fast
to start, but it breaks record 0015 with a large dependency tree in the
most visible part of the product, and the available toolkits are weakest
exactly where it is hardest: input methods and accessibility. Rejected.

**3. Electron or Tauri.** A bundled browser (Electron, about 150 MB and a
Chromium update treadmill) or a framework of many crates (Tauri). Both are
dependencies we would not control. What Tauri does that we need, opening a
window with the system's web view and passing messages, is small enough to
write. Rejected.

**4. Browser only.** No installer, but no proper file access, no native
menus, a hard memory ceiling and weaker performance for large models.
Rejected as the only form; it comes later from the same code.

**5. The operating system's web view, with our own interface and
renderer in it.** Each system ships a web engine as part of its interface:
WKWebView on macOS, WebView2 on Windows, WebKitGTK on Linux desktops. A
small native shell opens a window holding one, and everything inside it is
ours: the interface in HTML, CSS and JavaScript we write, and the viewport
drawn by our own renderer on the GPU through WebGL 2. Text, input methods,
high-density displays and accessibility come from the system. Chosen.

## Decision

### The shell

One crate, `mogambo-app`, is the desktop application. It:

- opens a window with the system's web view in it: AppKit and WKWebView
  on macOS, reached through the Objective-C runtime; Win32 and WebView2 on
  Windows, using the runtime that Windows ships; GTK and WebKitGTK on
  Linux, which every desktop distribution provides;
- provides native menus, file dialogs and the clipboard where the system
  expects them to be native;
- runs the engine in-process, on its own thread, and passes it the same
  JSON requests as every other client;
- serves the interface's files and binary data, such as meshes, through a
  private URL scheme, so large arrays never pass through JSON.

It is the only crate allowed `unsafe` code, because calling the operating
systems requires it. Each system's code sits in its own module, kept as
small as the platform allows, and the workspace still forbids `unsafe`
everywhere else.

Where Linux has no single system interface, the libraries every desktop
distribution provides for it (GTK, WebKitGTK) count as the system's, as
the audited system libraries do for security (record 0015). They are
loaded at run time, so the engine, CLI and Python package never need them.

### The interface

The interface is written in plain JavaScript modules, HTML and CSS: no
framework, no packages, no bundler. It runs as written in any web view or
browser. Types are written as JSDoc comments and checked by the TypeScript
compiler in continuous integration, as a tool that is never shipped, so we
keep the safety of types without a build step or a compiler in the
product. This replaces the plan of writing the interface in TypeScript.

The interface talks to the engine only through the command API. Every
action a person takes is a command an agent could have sent, which keeps
the application honest and makes every session replayable.

### The viewport

Our own renderer, in the same JavaScript, draws on WebGL 2:

- shaded faces from the engine's meshes, sent as binary arrays;
- edges and silhouettes as screen-space lines of a fixed pixel width, so
  they stay crisp at every zoom;
- picking through an identifier buffer, mapped back to persistent names
  (record 0007), with exact picks refined by the engine when needed;
- section planes, transparency and highlighting.

Dimension labels and other text in the viewport are web view elements
placed over the canvas, so they get the system's text for free.

WebGL 2 is chosen over WebGPU because it works in all three web views
today and will keep working for decades; a CAD viewport needs nothing it
lacks. The renderer's interface is small (upload a mesh, draw a frame,
pick a pixel), so a WebGPU path can be added behind it when it is
available everywhere and a measured need, such as compute for very large
assemblies, appears.

### How it should feel: a standing requirement

The interface is to be modern, quick and pleasant to use, and to move
where movement helps. This holds for everything added to it, and is what
the full pass on the interface, which comes after the functionality, is
held to.

- **Motion with a purpose.** The camera travels to a face or a view that
  is chosen instead of jumping; what a rebuild changed fades in; panels
  slide; what is under the pointer and what is selected are lit; and a
  feature being edited is shown as it will be, live.
- **Short.** About 150 to 250 milliseconds, eased, never holding up what
  the person does next, and not at all for someone who has asked their
  system for less motion.
- **Fast to use.** A palette of every command, reached from the keyboard;
  a key for everything; menus on what is selected; as few clicks as the
  job can take.
- **One look.** A single system of spacing, type, colour and icons, in
  light and dark.

Small things that are cheap go in as they come up: the amber caution for
a part healed on import is one. Two more are in. The camera travels to a
named view, or to fit the model, in 240 milliseconds: one turn the short
way between the two views, found as the single rotation that carries one
onto the other so that it cannot tumble, fast away and gently in, the
model drawing in or out as it goes; a hand on the mouse or the wheel ends
it where it is. And what is under the pointer and what is chosen light
up and dim over about a tenth of a second instead of switching: each
face has two levels the shader mixes its colour by, moved towards what
is so on every frame. Neither moves for someone who has asked their
system for less motion, and a picture taken of the viewport is of
everything come to rest, so pictures are what they were: the same bytes
as before for a view flown to, with and without a face chosen. The order
of the other work does not change for it.

### What would change this

The web view is a component we do not control. If the viewport meets a
limit our renderer cannot overcome, for example frame times on a target
assembly that stay above 16 ms, the viewport moves to a native GPU
surface drawn by our own Rust renderer under a transparent web view, and
the interface stays where it is. The renderer's small interface is meant
to make that move a replacement, not a rewrite. If one platform's web view
proves unworkable, that platform alone gets a native shell decision in a
new record.

## Consequences

- A usable application is months closer than with option 1, and the work
  goes into CAD: the sketcher, the feature tree, the viewport.
- Text in every script, input methods, screen readers and high-density
  displays work from the first window, on all three systems.
- The desktop and browser versions share one interface; only the shell
  and where the engine runs differ.
- Three web engines (WebKit on macOS and Linux, Chromium on Windows) must
  behave alike for our code, so the interface sticks to well-supported
  standards and is tested on all three in continuous integration.
- A web view costs memory, on the order of 100 MB, and a JavaScript
  renderer is slower than the best native one. Both are acceptable for
  parts and modest assemblies; the upgrade path above covers the rest.
- One crate contains `unsafe` code. It is kept small, reviewed as a unit
  and touched only to talk to the operating system.

## Progress

The macOS shell exists (`crates/mogambo-app`):

- AppKit and WKWebView are reached through the Objective-C runtime alone,
  in about 800 lines: a window, native menus with the standard shortcuts,
  open and save panels, the unsaved-changes alert, and documents opened
  from the Finder.
- The interface's files and the viewport's meshes come through the
  `mogambo:` scheme; meshes travel in a binary view format that the engine
  writes with a new command, `export.view`, so the application uses only
  the command API.
- The viewport draws shaded faces with normals from the exact surfaces,
  edges as screen-space lines, and picks faces through an identifier
  buffer, naming the face under the cursor.
- `--snapshot` renders the first frame to a file and quits; continuous
  integration builds the app and its disk image on macOS and checks the
  picture.

Deliberately simple for now: the engine runs on the main thread, not its
own, because documents build in milliseconds; it moves to a thread when a
measured build makes the interface stutter. The app is signed ad hoc, so
it runs where it was built and elsewhere only once the person allows it;
signing for distribution needs a Developer ID and Apple's notarisation.
