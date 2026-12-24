//! The macOS shell: an AppKit window holding a WKWebView (record 0016).
//!
//! The interface's files and the viewport's meshes come through the
//! private `mogambo:` URL scheme; requests from the interface arrive as
//! script messages and are answered by calling back into the page. The
//! menus, file panels and alerts are AppKit's own.
//!
//! Everything runs on the main thread, where AppKit calls back. The
//! state lives in a thread-local cell that is never borrowed across a
//! call that can run the event loop, such as a modal panel.

mod assistant;
mod objc;

use core::ffi::c_void;
use std::cell::RefCell;
use std::path::PathBuf;

use mogambo_json::Value;

use crate::app::{Action, App};
use objc::{
    Id, NIL, NO, Rect, Sel, YES, class, define_class, new, ns_data, ns_string, rust_string, send0,
    send1, send2, send3, send4,
};

struct Shell {
    app: App,
    window: Id,
    webview: Id,
}

thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
}

/// Runs `f` on the shell's state. Never call AppKit methods that run the
/// event loop from inside `f`.
fn with<R>(f: impl FnOnce(&mut Shell) -> R) -> R {
    SHELL.with(|s| f(s.borrow_mut().as_mut().expect("the shell is running")))
}

/// Runs the application until it quits.
pub fn run(app: App) {
    // SAFETY: every message below is sent to an AppKit or WebKit object
    // with its documented signature, on the main thread.
    unsafe {
        let _pool = new("NSAutoreleasePool");
        let ns_app: Id = send0(class("NSApplication") as Id, "sharedApplication");
        // NSApplicationActivationPolicyRegular: a normal app with a Dock icon.
        send1::<bool, isize>(ns_app, "setActivationPolicy:", 0);

        let controller_class = define_class(
            "MogamboController",
            &[
                (
                    "applicationShouldTerminateAfterLastWindowClosed:",
                    last_window_closed as *const c_void,
                    "B@:@",
                ),
                (
                    "applicationShouldTerminate:",
                    should_terminate as *const c_void,
                    "Q@:@",
                ),
                ("application:openFile:", open_file as *const c_void, "B@:@@"),
                (
                    "windowShouldClose:",
                    window_should_close as *const c_void,
                    "B@:@",
                ),
                ("newDocument:", on_new as *const c_void, "v@:@"),
                ("openDocument:", on_open as *const c_void, "v@:@"),
                ("saveDocument:", on_save as *const c_void, "v@:@"),
                ("saveDocumentAs:", on_save_as as *const c_void, "v@:@"),
                ("exportDocument:", on_export as *const c_void, "v@:@"),
                ("buildDocument:", on_build as *const c_void, "v@:@"),
                ("viewCommand:", on_view_command as *const c_void, "v@:@"),
                (
                    "webView:startURLSchemeTask:",
                    start_task as *const c_void,
                    "v@:@@",
                ),
                (
                    "webView:stopURLSchemeTask:",
                    stop_task as *const c_void,
                    "v@:@@",
                ),
                (
                    "userContentController:didReceiveScriptMessage:",
                    did_receive as *const c_void,
                    "v@:@@",
                ),
            ],
            &[
                "NSApplicationDelegate",
                "NSWindowDelegate",
                "WKURLSchemeHandler",
                "WKScriptMessageHandler",
            ],
        );
        let controller: Id = send0(controller_class as Id, "new");
        send1::<(), Id>(ns_app, "setDelegate:", controller);
        send1::<(), Id>(ns_app, "setMainMenu:", main_menu(controller));

        // The web view, with our scheme and a channel for messages.
        let config: Id = new("WKWebViewConfiguration");
        send2::<(), Id, Id>(
            config,
            "setURLSchemeHandler:forURLScheme:",
            controller,
            ns_string("mogambo"),
        );
        let content: Id = send0(config, "userContentController");
        send2::<(), Id, Id>(
            content,
            "addScriptMessageHandler:name:",
            controller,
            ns_string("mogambo"),
        );

        let frame = Rect {
            x: 0.0,
            y: 0.0,
            w: 1280.0,
            h: 800.0,
        };
        let webview: Id = send0(class("WKWebView") as Id, "alloc");
        let webview: Id = send2(webview, "initWithFrame:configuration:", frame, config);
        if send1::<bool, Sel>(webview, "respondsToSelector:", objc::sel("setInspectable:")) {
            send1::<(), bool>(webview, "setInspectable:", YES);
        }

        // Titled, closable, miniaturizable, resizable.
        let window: Id = send0(class("NSWindow") as Id, "alloc");
        let window: Id = send4(
            window,
            "initWithContentRect:styleMask:backing:defer:",
            frame,
            15usize,
            2usize, // NSBackingStoreBuffered
            NO,
        );
        send1::<(), Id>(window, "setContentView:", webview);
        send1::<(), Id>(window, "setDelegate:", controller);
        send1::<(), Id>(window, "setTitle:", ns_string(&app.title()));
        send1::<(), Rect>(
            window,
            "setContentMinSize:",
            Rect {
                x: 640.0,
                y: 400.0,
                w: 0.0,
                h: 0.0,
            },
        );
        send0::<()>(window, "center");
        send1::<bool, Id>(window, "setFrameAutosaveName:", ns_string("Mogambo"));
        send1::<(), bool>(window, "setReleasedWhenClosed:", NO);

        SHELL.with(|s| {
            *s.borrow_mut() = Some(Shell {
                app,
                window,
                webview,
            })
        });

        let url: Id = send1(
            class("NSURL") as Id,
            "URLWithString:",
            ns_string("mogambo://app/index.html"),
        );
        let request: Id = send1(class("NSURLRequest") as Id, "requestWithURL:", url);
        send1::<Id, Id>(webview, "loadRequest:", request);

        send1::<(), Id>(window, "makeKeyAndOrderFront:", NIL);
        send1::<(), bool>(ns_app, "activateIgnoringOtherApps:", YES);
        send0::<()>(ns_app, "run");
    }
}

// ---- Menus ---------------------------------------------------------------

const COMMAND: usize = 1 << 20;
const SHIFT: usize = 1 << 17;

/// A menu item. With `target` nil the action goes up the responder
/// chain, as the Edit menu's must to reach the web view.
unsafe fn item(
    title: &str,
    action: &str,
    key: &str,
    modifiers: usize,
    target: Id,
    tag: isize,
) -> Id {
    unsafe {
        let it: Id = send0(class("NSMenuItem") as Id, "alloc");
        let it: Id = send3(
            it,
            "initWithTitle:action:keyEquivalent:",
            ns_string(title),
            objc::sel(action),
            ns_string(key),
        );
        if !key.is_empty() {
            send1::<(), usize>(it, "setKeyEquivalentModifierMask:", modifiers);
        }
        send1::<(), Id>(it, "setTarget:", target);
        send1::<(), isize>(it, "setTag:", tag);
        it
    }
}

unsafe fn separator() -> Id {
    unsafe { send0(class("NSMenuItem") as Id, "separatorItem") }
}

/// A menu called `title` holding `items`, as an item of the menu bar.
unsafe fn submenu(bar: Id, title: &str, items: &[Id]) -> Id {
    unsafe {
        let menu: Id = send0(class("NSMenu") as Id, "alloc");
        let menu: Id = send1(menu, "initWithTitle:", ns_string(title));
        for &i in items {
            send1::<(), Id>(menu, "addItem:", i);
        }
        let holder = item(title, "", "", 0, NIL, 0);
        send1::<(), Id>(holder, "setSubmenu:", menu);
        send1::<(), Id>(bar, "addItem:", holder);
        menu
    }
}

/// The interface commands the View menu sends, by tag.
const VIEW_COMMANDS: &[&str] = &["fit", "front", "top", "right", "iso", "edges"];

unsafe fn main_menu(c: Id) -> Id {
    unsafe {
        let bar: Id = new("NSMenu");
        submenu(
            bar,
            "Mogambo",
            &[
                item(
                    "About Mogambo",
                    "orderFrontStandardAboutPanel:",
                    "",
                    0,
                    NIL,
                    0,
                ),
                separator(),
                item("Hide Mogambo", "hide:", "h", COMMAND, NIL, 0),
                item(
                    "Hide Others",
                    "hideOtherApplications:",
                    "h",
                    COMMAND | (1 << 19),
                    NIL,
                    0,
                ),
                item("Show All", "unhideAllApplications:", "", 0, NIL, 0),
                separator(),
                item("Quit Mogambo", "terminate:", "q", COMMAND, NIL, 0),
            ],
        );
        submenu(
            bar,
            "File",
            &[
                item("New", "newDocument:", "n", COMMAND, c, 0),
                item("Open…", "openDocument:", "o", COMMAND, c, 0),
                separator(),
                item("Save", "saveDocument:", "s", COMMAND, c, 0),
                item("Save As…", "saveDocumentAs:", "s", COMMAND | SHIFT, c, 0),
                item("Export…", "exportDocument:", "e", COMMAND, c, 0),
                separator(),
                item("Close Window", "performClose:", "w", COMMAND, NIL, 0),
            ],
        );
        submenu(
            bar,
            "Edit",
            &[
                item("Undo", "undo:", "z", COMMAND, NIL, 0),
                item("Redo", "redo:", "z", COMMAND | SHIFT, NIL, 0),
                separator(),
                item("Cut", "cut:", "x", COMMAND, NIL, 0),
                item("Copy", "copy:", "c", COMMAND, NIL, 0),
                item("Paste", "paste:", "v", COMMAND, NIL, 0),
                item("Select All", "selectAll:", "a", COMMAND, NIL, 0),
            ],
        );
        submenu(
            bar,
            "Model",
            &[item("Build", "buildDocument:", "b", COMMAND, c, 0)],
        );
        submenu(
            bar,
            "View",
            &[
                item("Fit All", "viewCommand:", "0", COMMAND, c, 0),
                separator(),
                item("Front", "viewCommand:", "1", COMMAND, c, 1),
                item("Top", "viewCommand:", "2", COMMAND, c, 2),
                item("Right", "viewCommand:", "3", COMMAND, c, 3),
                item("Isometric", "viewCommand:", "4", COMMAND, c, 4),
                separator(),
                item("Show Edges", "viewCommand:", "", 0, c, 5),
            ],
        );
        let window = submenu(
            bar,
            "Window",
            &[
                item("Minimize", "performMiniaturize:", "m", COMMAND, NIL, 0),
                item("Zoom", "performZoom:", "", 0, NIL, 0),
            ],
        );
        let ns_app: Id = send0(class("NSApplication") as Id, "sharedApplication");
        send1::<(), Id>(ns_app, "setWindowsMenu:", window);
        bar
    }
}

// ---- Talking to the page -----------------------------------------------

/// Calls `mogambo.receive(value)` in the page.
fn post(webview: Id, value: &str) {
    let js = format!("window.mogambo && window.mogambo.receive({value});");
    // SAFETY: evaluateJavaScript:completionHandler: accepts a nil handler.
    unsafe {
        send2::<(), Id, Id>(
            webview,
            "evaluateJavaScript:completionHandler:",
            ns_string(&js),
            NIL,
        )
    }
}

fn retitle(s: &Shell) {
    // SAFETY: plain property setters on the window.
    unsafe {
        send1::<(), Id>(s.window, "setTitle:", ns_string(&s.app.title()));
        send1::<(), bool>(s.window, "setDocumentEdited:", s.app.is_edited());
        if let Some(p) = s.app.path() {
            send1::<(), Id>(
                s.window,
                "setRepresentedFilename:",
                ns_string(&p.display().to_string()),
            );
        }
    }
}

fn quit() {
    // SAFETY: terminate: on the shared application.
    unsafe {
        let ns_app: Id = send0(class("NSApplication") as Id, "sharedApplication");
        send1::<(), Id>(ns_app, "terminate:", NIL);
    }
}

// ---- Panels and alerts ---------------------------------------------------

/// Runs an open panel for documents; the chosen path, if any.
fn choose_open() -> Option<PathBuf> {
    // SAFETY: NSOpenPanel's documented methods; runModal runs the event
    // loop, so no state is borrowed here.
    unsafe {
        let panel: Id = send0(class("NSOpenPanel") as Id, "openPanel");
        send1::<(), bool>(panel, "setAllowsMultipleSelection:", NO);
        send1::<(), bool>(panel, "setCanChooseDirectories:", NO);
        let types: Id = send1(
            class("NSArray") as Id,
            "arrayWithObject:",
            ns_string("mogprt"),
        );
        send1::<(), Id>(panel, "setAllowedFileTypes:", types);
        if send0::<isize>(panel, "runModal") != 1 {
            return None;
        }
        let url: Id = send0(panel, "URL");
        Some(PathBuf::from(rust_string(send0(url, "path"))))
    }
}

/// Runs a save panel suggesting `name`, limited to `types`.
fn choose_save(name: &str, types: &[&str]) -> Option<PathBuf> {
    // SAFETY: as for the open panel.
    unsafe {
        let panel: Id = send0(class("NSSavePanel") as Id, "savePanel");
        send1::<(), Id>(panel, "setNameFieldStringValue:", ns_string(name));
        let list: Id = new("NSMutableArray");
        for t in types {
            send1::<(), Id>(list, "addObject:", ns_string(t));
        }
        send1::<(), Id>(panel, "setAllowedFileTypes:", list);
        send1::<(), bool>(panel, "setAllowsOtherFileTypes:", NO);
        if send0::<isize>(panel, "runModal") != 1 {
            return None;
        }
        let url: Id = send0(panel, "URL");
        Some(PathBuf::from(rust_string(send0(url, "path"))))
    }
}

/// Shows a warning with one button.
fn alert(message: &str, detail: &str) {
    // SAFETY: NSAlert's documented methods.
    unsafe {
        let a: Id = new("NSAlert");
        send1::<(), Id>(a, "setMessageText:", ns_string(message));
        send1::<(), Id>(a, "setInformativeText:", ns_string(detail));
        send0::<isize>(a, "runModal");
    }
}

/// Asks whether to save unsaved changes. True to go on (saved or
/// discarded), false to cancel.
fn settle_changes() -> bool {
    if with(|s| !s.app.is_edited() || s.app.is_snapshot()) {
        return true;
    }
    // SAFETY: NSAlert's documented methods.
    let choice = unsafe {
        let a: Id = new("NSAlert");
        send1::<(), Id>(
            a,
            "setMessageText:",
            ns_string("Save changes to this document?"),
        );
        send1::<(), Id>(
            a,
            "setInformativeText:",
            ns_string("Your changes are lost if you don't save them."),
        );
        send1::<Id, Id>(a, "addButtonWithTitle:", ns_string("Save"));
        send1::<Id, Id>(a, "addButtonWithTitle:", ns_string("Don't Save"));
        send1::<Id, Id>(a, "addButtonWithTitle:", ns_string("Cancel"));
        send0::<isize>(a, "runModal")
    };
    match choice {
        1000 => save(false),
        1001 => {
            with(|s| s.app.discard());
            true
        }
        _ => false,
    }
}

/// Saves, asking where if the document has no file or `ask`. True if
/// saved.
fn save(ask: bool) -> bool {
    let path = if ask || with(|s| s.app.path().is_none()) {
        match choose_save("Untitled.mogprt", &["mogprt"]) {
            Some(p) => Some(p),
            None => return false,
        }
    } else {
        None
    };
    match with(|s| {
        let r = s.app.save(path);
        retitle(s);
        r
    }) {
        Ok(()) => true,
        Err(e) => {
            alert("The document could not be saved.", &e);
            false
        }
    }
}

/// Tells the page a new document is open.
fn show_document(state: Value) {
    with(|s| {
        retitle(s);
        post(s.webview, &state.to_compact());
    });
}

// ---- Callbacks from AppKit and WebKit -----------------------------------

extern "C" fn last_window_closed(_: Id, _: Sel, _: Id) -> bool {
    true
}

extern "C" fn should_terminate(_: Id, _: Sel, _: Id) -> usize {
    // NSTerminateCancel = 0, NSTerminateNow = 1.
    usize::from(settle_changes())
}

extern "C" fn window_should_close(_: Id, _: Sel, _: Id) -> bool {
    settle_changes()
}

extern "C" fn on_new(_: Id, _: Sel, _: Id) {
    if settle_changes() {
        let state = with(|s| s.app.new_document());
        show_document(state);
    }
}

extern "C" fn on_open(_: Id, _: Sel, _: Id) {
    if !settle_changes() {
        return;
    }
    let Some(path) = choose_open() else { return };
    match with(|s| s.app.open(path)) {
        Ok(state) => show_document(state),
        Err(e) => alert("The document could not be opened.", &e),
    }
}

/// A document opened from the Finder or dropped on the Dock icon.
extern "C" fn open_file(_: Id, _: Sel, _: Id, name: Id) -> bool {
    if !settle_changes() {
        return false;
    }
    match with(|s| s.app.open(PathBuf::from(rust_string(name)))) {
        Ok(state) => {
            show_document(state);
            true
        }
        Err(e) => {
            alert("The document could not be opened.", &e);
            false
        }
    }
}

extern "C" fn on_save(_: Id, _: Sel, _: Id) {
    save(false);
}

extern "C" fn on_save_as(_: Id, _: Sel, _: Id) {
    save(true);
}

extern "C" fn on_export(_: Id, _: Sel, _: Id) {
    let stem = with(|s| {
        s.app.path().and_then(|p| p.file_stem()).map_or_else(
            || String::from("Untitled"),
            |n| n.to_string_lossy().into_owned(),
        )
    });
    let Some(path) = choose_save(&format!("{stem}.step"), &["step", "stl", "3mf"]) else {
        return;
    };
    if let Err(e) = with(|s| s.app.export(&path)) {
        alert("The model could not be exported.", &e);
    }
}

extern "C" fn on_build(_: Id, _: Sel, _: Id) {
    with(|s| post(s.webview, r#"{"event": "build"}"#));
}

extern "C" fn on_view_command(_: Id, _: Sel, sender: Id) {
    // SAFETY: the sender is the menu item, which has a tag.
    let tag: isize = unsafe { send0(sender, "tag") };
    if let Some(cmd) = usize::try_from(tag).ok().and_then(|t| VIEW_COMMANDS.get(t)) {
        with(|s| {
            post(
                s.webview,
                &format!(r#"{{"event": "view", "command": "{cmd}"}}"#),
            )
        });
    }
}

extern "C" fn start_task(_: Id, _: Sel, _: Id, task: Id) {
    // SAFETY: the task is a WKURLSchemeTask; its request, URL and the
    // response objects are used with their documented signatures, and the
    // task is answered before returning.
    unsafe {
        let request: Id = send0(task, "request");
        let url: Id = send0(request, "URL");
        let path = rust_string(send0(url, "path"));
        let found = with(|s| s.app.serve(&path));
        let (status, mime, bytes) = match found {
            Some((mime, bytes)) => (200isize, mime, bytes),
            None => (404, "text/plain", b"not found".to_vec()),
        };
        let headers: Id = send2(
            class("NSDictionary") as Id,
            "dictionaryWithObject:forKey:",
            ns_string(mime),
            ns_string("Content-Type"),
        );
        let response: Id = send0(class("NSHTTPURLResponse") as Id, "alloc");
        let response: Id = send4(
            response,
            "initWithURL:statusCode:HTTPVersion:headerFields:",
            url,
            status,
            ns_string("HTTP/1.1"),
            headers,
        );
        send1::<(), Id>(task, "didReceiveResponse:", response);
        send1::<(), Id>(task, "didReceiveData:", ns_data(&bytes));
        send0::<()>(task, "didFinish");
        send0::<()>(response, "release");
    }
}

extern "C" fn stop_task(_: Id, _: Sel, _: Id, _: Id) {
    // Every task is answered at once, so there is nothing to stop.
}

extern "C" fn did_receive(_: Id, _: Sel, _: Id, message: Id) {
    // SAFETY: the message is a WKScriptMessage whose body the page sends
    // as a string.
    let text = unsafe {
        let body: Id = send0(message, "body");
        let is_string: bool = send1(body, "isKindOfClass:", class("NSString") as Id);
        if !is_string {
            return;
        }
        rust_string(body)
    };
    let actions = with(|s| {
        let (reply, actions) = s.app.handle(&text);
        post(s.webview, &reply);
        if actions.contains(&Action::Retitle) {
            retitle(s);
        }
        actions
    });
    if actions.contains(&Action::Quit) {
        quit();
    }
    assist(actions);
}

/// Carries out what a request or a reply asked of the assistant: asks for
/// the key, or sends a request and brings its reply back to the
/// application, which may ask for another.
fn assist(actions: Vec<Action>) {
    for action in actions {
        match action {
            Action::AssistantKey => {
                // A modal panel: the shell's state is not borrowed here.
                let told = assistant::ask_for_key();
                let event = Value::object([
                    ("event", Value::from("assistant")),
                    ("note", Value::from(told)),
                ]);
                with(|s| post(s.webview, &event.to_compact()));
            }
            Action::AssistantRequest(body) => assistant::send(&body, |reply| {
                let reply = match &reply {
                    Ok((status, body)) => Ok((*status, body.as_str())),
                    Err(why) => Err(why.as_str()),
                };
                let actions = with(|s| {
                    let (event, actions) = s.app.assistant_reply(reply);
                    post(s.webview, &event.to_compact());
                    if actions.contains(&Action::Retitle) {
                        retitle(s);
                    }
                    actions
                });
                assist(actions);
            }),
            _ => {}
        }
    }
}
