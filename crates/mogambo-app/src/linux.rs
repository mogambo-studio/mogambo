//! The Linux shell: a GTK 3 window holding a WebKitGTK web view
//! (record 0016).
//!
//! GTK and WebKitGTK are what every Linux desktop provides for this, so
//! they count as the system's interface. They are loaded when the
//! application starts, with `dlopen`, so building Mogambo needs neither,
//! and the engine, CLI and Python package never touch them.
//!
//! The page talks to the shell exactly as on macOS: WebKitGTK offers the
//! same `window.webkit.messageHandlers` channel, and the interface's
//! files and meshes come through the `mogambo:` scheme.

use core::ffi::{c_char, c_int, c_void};
use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::path::PathBuf;
use std::sync::OnceLock;

use mogambo_json::Value;

use crate::app::{Action, App};

pub(crate) mod assistant;

type P = *mut c_void;
const NULL: P = core::ptr::null_mut();

unsafe extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> P;
    fn dlsym(handle: P, name: *const c_char) -> P;
}

const RTLD_NOW: c_int = 2;
const RTLD_GLOBAL: c_int = 0x100;

/// The libraries, by the names their packages install, in load order.
const LIBRARIES: &[&str] = &[
    "libglib-2.0.so.0",
    "libgobject-2.0.so.0",
    "libgio-2.0.so.0",
    "libgtk-3.so.0",
    "libjavascriptcoregtk-4.1.so.0",
    "libwebkit2gtk-4.1.so.0",
];

macro_rules! api {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        /// Every function the shell calls, found in the loaded libraries.
        #[allow(non_snake_case)]
        struct Api {
            $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }

        impl Api {
            fn load(handles: &[P]) -> Result<Self, String> {
                Ok(Self {
                    $($name: {
                        let p = find(handles, stringify!($name))?;
                        // SAFETY: the symbol is the C function of that
                        // name, whose signature is declared here.
                        unsafe {
                            core::mem::transmute::<P, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(p)
                        }
                    },)*
                })
            }
        }
    };
}

api! {
    g_free: fn(P);
    g_malloc: fn(usize) -> P;
    g_quark_from_string: fn(*const c_char) -> u32;
    g_error_new_literal: fn(u32, c_int, *const c_char) -> P;
    g_error_free: fn(P);
    g_signal_connect_data: fn(P, *const c_char, P, P, P, c_int) -> u64;
    g_memory_input_stream_new_from_data: fn(P, isize, P) -> P;
    g_object_unref: fn(P);
    gtk_init_check: fn(*mut c_int, *mut *mut *mut c_char) -> c_int;
    gtk_main: fn();
    gtk_main_quit: fn();
    gtk_window_new: fn(c_int) -> P;
    gtk_window_set_title: fn(P, *const c_char);
    gtk_window_set_default_size: fn(P, c_int, c_int);
    gtk_window_set_transient_for: fn(P, P);
    gtk_window_set_modal: fn(P, c_int);
    gtk_window_add_accel_group: fn(P, P);
    gtk_box_new: fn(c_int, c_int) -> P;
    gtk_box_pack_start: fn(P, P, c_int, c_int, u32);
    gtk_container_add: fn(P, P);
    gtk_container_set_border_width: fn(P, u32);
    gtk_widget_show_all: fn(P);
    gtk_widget_destroy: fn(P);
    gtk_widget_add_accelerator: fn(P, *const c_char, P, u32, u32, u32);
    gtk_accel_group_new: fn() -> P;
    gtk_menu_bar_new: fn() -> P;
    gtk_menu_new: fn() -> P;
    gtk_menu_item_new_with_mnemonic: fn(*const c_char) -> P;
    gtk_separator_menu_item_new: fn() -> P;
    gtk_menu_shell_append: fn(P, P);
    gtk_menu_item_set_submenu: fn(P, P);
    gtk_label_new: fn(*const c_char) -> P;
    gtk_label_set_line_wrap: fn(P, c_int);
    gtk_dialog_new: fn() -> P;
    gtk_dialog_add_button: fn(P, *const c_char, c_int) -> P;
    gtk_dialog_get_content_area: fn(P) -> P;
    gtk_dialog_run: fn(P) -> c_int;
    gtk_dialog_set_default_response: fn(P, c_int);
    gtk_entry_new: fn() -> P;
    gtk_entry_set_visibility: fn(P, c_int);
    gtk_entry_set_width_chars: fn(P, c_int);
    gtk_entry_set_activates_default: fn(P, c_int);
    gtk_entry_get_text: fn(P) -> *const c_char;
    g_idle_add: fn(P, P) -> u32;
    gtk_file_chooser_native_new: fn(*const c_char, P, c_int, *const c_char, *const c_char) -> P;
    gtk_native_dialog_run: fn(P) -> c_int;
    gtk_file_chooser_get_filename: fn(P) -> *mut c_char;
    gtk_file_chooser_set_current_name: fn(P, *const c_char);
    gtk_file_chooser_set_do_overwrite_confirmation: fn(P, c_int);
    gtk_file_chooser_add_filter: fn(P, P);
    gtk_file_filter_new: fn() -> P;
    gtk_file_filter_add_pattern: fn(P, *const c_char);
    gtk_file_filter_set_name: fn(P, *const c_char);
    jsc_value_to_string: fn(P) -> *mut c_char;
    webkit_web_context_get_default: fn() -> P;
    webkit_web_context_register_uri_scheme: fn(P, *const c_char, P, P, P);
    webkit_web_context_get_security_manager: fn(P) -> P;
    webkit_security_manager_register_uri_scheme_as_secure: fn(P, *const c_char);
    webkit_security_manager_register_uri_scheme_as_cors_enabled: fn(P, *const c_char);
    webkit_user_content_manager_new: fn() -> P;
    webkit_user_content_manager_register_script_message_handler: fn(P, *const c_char) -> c_int;
    webkit_web_view_new_with_user_content_manager: fn(P) -> P;
    webkit_web_view_get_settings: fn(P) -> P;
    webkit_settings_set_enable_webgl: fn(P, c_int);
    webkit_settings_set_enable_developer_extras: fn(P, c_int);
    webkit_web_view_load_uri: fn(P, *const c_char);
    webkit_web_view_run_javascript: fn(P, *const c_char, P, P, P);
    webkit_web_view_execute_editing_command: fn(P, *const c_char);
    webkit_uri_scheme_request_get_path: fn(P) -> *const c_char;
    webkit_uri_scheme_request_finish: fn(P, P, i64, *const c_char);
    webkit_uri_scheme_request_finish_error: fn(P, P);
    webkit_javascript_result_get_js_value: fn(P) -> P;
}

fn find(handles: &[P], name: &str) -> Result<P, String> {
    let c = CString::new(name).expect("no NUL in a symbol name");
    for &h in handles {
        // SAFETY: a handle from dlopen and a valid C string.
        let p = unsafe { dlsym(h, c.as_ptr()) };
        if !p.is_null() {
            return Ok(p);
        }
    }
    Err(format!("`{name}` was not found in GTK or WebKitGTK"))
}

static API: OnceLock<Api> = OnceLock::new();

fn api() -> &'static Api {
    API.get().expect("loaded before use")
}

fn load() -> Result<(), String> {
    let mut handles = Vec::new();
    for lib in LIBRARIES {
        let c = CString::new(*lib).expect("no NUL in a library name");
        // SAFETY: dlopen with a valid C string; a null result is handled.
        let h = unsafe { dlopen(c.as_ptr(), RTLD_NOW | RTLD_GLOBAL) };
        if h.is_null() {
            return Err(format!(
                "{lib} is missing: install GTK 3 and WebKitGTK 4.1 (on Debian and Ubuntu, the package libwebkit2gtk-4.1-0)"
            ));
        }
        handles.push(h);
    }
    let loaded = Api::load(&handles)?;
    let _ = API.set(loaded);
    Ok(())
}

fn cs(s: &str) -> CString {
    CString::new(s.replace('\0', "")).expect("NULs removed")
}

// ---- State ---------------------------------------------------------------

struct Shell {
    app: App,
    window: P,
    webview: P,
}

thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
}

/// Runs `f` on the shell's state. Never run a dialog from inside `f`: it
/// spins the main loop, which may call back here.
fn with<R>(f: impl FnOnce(&mut Shell) -> R) -> R {
    SHELL.with(|s| f(s.borrow_mut().as_mut().expect("the shell is running")))
}

/// What a menu item does.
#[derive(Clone, Copy)]
enum Menu {
    New,
    Open,
    Save,
    SaveAs,
    Export,
    Quit,
    Edit(&'static str),
    Build,
    View(&'static str),
}

/// Runs the application until it quits; an error if GTK or WebKitGTK
/// cannot be loaded.
pub fn run(app: App) -> Result<(), String> {
    load()?;
    let a = api();
    // SAFETY: GTK and WebKitGTK functions called with their documented
    // signatures, on the main thread.
    unsafe {
        if (a.gtk_init_check)(core::ptr::null_mut(), core::ptr::null_mut()) == 0 {
            return Err(String::from("GTK could not start: is there a display?"));
        }
        let context = (a.webkit_web_context_get_default)();
        let scheme = cs("mogambo");
        (a.webkit_web_context_register_uri_scheme)(
            context,
            scheme.as_ptr(),
            scheme_request as P,
            NULL,
            NULL,
        );
        let security = (a.webkit_web_context_get_security_manager)(context);
        (a.webkit_security_manager_register_uri_scheme_as_secure)(security, scheme.as_ptr());
        (a.webkit_security_manager_register_uri_scheme_as_cors_enabled)(security, scheme.as_ptr());

        let content = (a.webkit_user_content_manager_new)();
        let channel = cs("mogambo");
        (a.webkit_user_content_manager_register_script_message_handler)(content, channel.as_ptr());
        connect(
            content,
            "script-message-received::mogambo",
            script_message as P,
            NULL,
        );
        let webview = (a.webkit_web_view_new_with_user_content_manager)(content);
        let settings = (a.webkit_web_view_get_settings)(webview);
        (a.webkit_settings_set_enable_webgl)(settings, 1);
        (a.webkit_settings_set_enable_developer_extras)(settings, 1);

        let window = (a.gtk_window_new)(0);
        (a.gtk_window_set_default_size)(window, 1280, 800);
        let title = cs(&app.title());
        (a.gtk_window_set_title)(window, title.as_ptr());
        connect(window, "delete-event", delete_event as P, NULL);
        connect(window, "destroy", destroyed as P, NULL);

        let layout = (a.gtk_box_new)(1, 0);
        let menus = menu_bar(window, webview);
        (a.gtk_box_pack_start)(layout, menus, 0, 0, 0);
        (a.gtk_box_pack_start)(layout, webview, 1, 1, 0);
        (a.gtk_container_add)(window, layout);

        SHELL.with(|s| {
            *s.borrow_mut() = Some(Shell {
                app,
                window,
                webview,
            })
        });
        let start = cs("mogambo://app/index.html");
        (a.webkit_web_view_load_uri)(webview, start.as_ptr());
        (a.gtk_widget_show_all)(window);
        (a.gtk_main)();
    }
    Ok(())
}

/// Connects `handler` to `signal` on `instance`.
unsafe fn connect(instance: P, signal: &str, handler: P, data: P) {
    let s = cs(signal);
    // SAFETY: the handler's signature matches the signal's.
    unsafe { (api().g_signal_connect_data)(instance, s.as_ptr(), handler, data, NULL, 0) };
}

/// A menu item: its label, what it does (none for a separator), its key
/// and the modifiers held with it.
type Item = (&'static str, Option<Menu>, u32, u32);

// GDK key values and modifiers.
const CONTROL: u32 = 1 << 2;
const SHIFT: u32 = 1;

unsafe fn menu_bar(window: P, _webview: P) -> P {
    let a = api();
    // SAFETY: as in `run`. Each menu item's action is leaked on purpose:
    // the menus live as long as the program.
    unsafe {
        let accel = (a.gtk_accel_group_new)();
        (a.gtk_window_add_accel_group)(window, accel);
        let bar = (a.gtk_menu_bar_new)();
        let groups: &[(&str, &[Item])] = &[
            (
                "_File",
                &[
                    ("_New", Some(Menu::New), 'n' as u32, CONTROL),
                    ("_Open…", Some(Menu::Open), 'o' as u32, CONTROL),
                    ("", None, 0, 0),
                    ("_Save", Some(Menu::Save), 's' as u32, CONTROL),
                    ("Save _As…", Some(Menu::SaveAs), 's' as u32, CONTROL | SHIFT),
                    ("_Export…", Some(Menu::Export), 'e' as u32, CONTROL),
                    ("", None, 0, 0),
                    ("_Quit", Some(Menu::Quit), 'q' as u32, CONTROL),
                ],
            ),
            (
                "_Edit",
                &[
                    ("_Undo", Some(Menu::Edit("Undo")), 'z' as u32, CONTROL),
                    (
                        "_Redo",
                        Some(Menu::Edit("Redo")),
                        'z' as u32,
                        CONTROL | SHIFT,
                    ),
                    ("", None, 0, 0),
                    ("Cu_t", Some(Menu::Edit("Cut")), 'x' as u32, CONTROL),
                    ("_Copy", Some(Menu::Edit("Copy")), 'c' as u32, CONTROL),
                    ("_Paste", Some(Menu::Edit("Paste")), 'v' as u32, CONTROL),
                    (
                        "Select _All",
                        Some(Menu::Edit("SelectAll")),
                        'a' as u32,
                        CONTROL,
                    ),
                ],
            ),
            (
                "_Model",
                &[("_Build", Some(Menu::Build), 'b' as u32, CONTROL)],
            ),
            (
                "_View",
                &[
                    ("_Fit All", Some(Menu::View("fit")), '0' as u32, CONTROL),
                    ("", None, 0, 0),
                    ("_Front", Some(Menu::View("front")), '1' as u32, CONTROL),
                    ("_Top", Some(Menu::View("top")), '2' as u32, CONTROL),
                    ("_Right", Some(Menu::View("right")), '3' as u32, CONTROL),
                    ("_Isometric", Some(Menu::View("iso")), '4' as u32, CONTROL),
                    ("", None, 0, 0),
                    ("Show _Edges", Some(Menu::View("edges")), 0, 0),
                ],
            ),
        ];
        let activate = cs("activate");
        for (title, items) in groups {
            let menu = (a.gtk_menu_new)();
            for &(label, action, key, mods) in *items {
                let item = match action {
                    None => (a.gtk_separator_menu_item_new)(),
                    Some(action) => {
                        let l = cs(label);
                        let item = (a.gtk_menu_item_new_with_mnemonic)(l.as_ptr());
                        let data = Box::into_raw(Box::new(action)) as P;
                        connect(item, "activate", menu_activated as P, data);
                        if key != 0 {
                            (a.gtk_widget_add_accelerator)(
                                item,
                                activate.as_ptr(),
                                accel,
                                key,
                                mods,
                                1,
                            );
                        }
                        item
                    }
                };
                (a.gtk_menu_shell_append)(menu, item);
            }
            let t = cs(title);
            let top = (a.gtk_menu_item_new_with_mnemonic)(t.as_ptr());
            (a.gtk_menu_item_set_submenu)(top, menu);
            (a.gtk_menu_shell_append)(bar, top);
        }
        bar
    }
}

// ---- Talking to the page -------------------------------------------------

fn post(webview: P, value: &str) {
    let js = cs(&format!(
        "window.mogambo && window.mogambo.receive({value});"
    ));
    // SAFETY: run_javascript accepts null cancellable and callback.
    unsafe { (api().webkit_web_view_run_javascript)(webview, js.as_ptr(), NULL, NULL, NULL) };
}

fn retitle(s: &Shell) {
    let mark = if s.app.is_edited() { "• " } else { "" };
    let t = cs(&format!("{mark}{}", s.app.title()));
    // SAFETY: a plain setter on the window.
    unsafe { (api().gtk_window_set_title)(s.window, t.as_ptr()) };
}

fn quit() {
    // SAFETY: ends gtk_main.
    unsafe { (api().gtk_main_quit)() };
}

// ---- Dialogs ---------------------------------------------------------------

/// A file chooser: open if `save` is false. Returns the chosen path.
fn choose(save: bool, name: &str, patterns: &[(&str, &str)]) -> Option<PathBuf> {
    let a = api();
    let window = with(|s| s.window);
    // SAFETY: GtkFileChooserNative's documented functions; the dialog runs
    // its own loop, so no state is borrowed here.
    unsafe {
        let title = cs(if save { "Save" } else { "Open" });
        let accept = cs(if save { "_Save" } else { "_Open" });
        let cancel = cs("_Cancel");
        let dialog = (a.gtk_file_chooser_native_new)(
            title.as_ptr(),
            window,
            if save { 1 } else { 0 },
            accept.as_ptr(),
            cancel.as_ptr(),
        );
        for (label, pattern) in patterns {
            let filter = (a.gtk_file_filter_new)();
            let l = cs(label);
            let p = cs(pattern);
            (a.gtk_file_filter_set_name)(filter, l.as_ptr());
            (a.gtk_file_filter_add_pattern)(filter, p.as_ptr());
            (a.gtk_file_chooser_add_filter)(dialog, filter);
        }
        if save {
            let n = cs(name);
            (a.gtk_file_chooser_set_current_name)(dialog, n.as_ptr());
            (a.gtk_file_chooser_set_do_overwrite_confirmation)(dialog, 1);
        }
        // GTK_RESPONSE_ACCEPT.
        let chosen = if (a.gtk_native_dialog_run)(dialog) == -3 {
            let f = (a.gtk_file_chooser_get_filename)(dialog);
            if f.is_null() {
                None
            } else {
                let path = PathBuf::from(CStr::from_ptr(f).to_string_lossy().into_owned());
                (a.g_free)(f as P);
                Some(path)
            }
        } else {
            None
        };
        (a.g_object_unref)(dialog);
        chosen
    }
}

/// A modal dialog with `message` and `buttons`, each `(label, response)`;
/// the response chosen.
fn ask(message: &str, buttons: &[(&str, c_int)]) -> c_int {
    let a = api();
    let window = with(|s| s.window);
    // SAFETY: GtkDialog's documented functions; it runs its own loop.
    unsafe {
        let dialog = (a.gtk_dialog_new)();
        (a.gtk_window_set_transient_for)(dialog, window);
        (a.gtk_window_set_modal)(dialog, 1);
        let t = cs("Mogambo");
        (a.gtk_window_set_title)(dialog, t.as_ptr());
        let m = cs(message);
        let label = (a.gtk_label_new)(m.as_ptr());
        (a.gtk_label_set_line_wrap)(label, 1);
        let area = (a.gtk_dialog_get_content_area)(dialog);
        (a.gtk_container_set_border_width)(area, 16);
        (a.gtk_container_add)(area, label);
        for (text, response) in buttons {
            let b = cs(text);
            (a.gtk_dialog_add_button)(dialog, b.as_ptr(), *response);
        }
        (a.gtk_widget_show_all)(dialog);
        let r = (a.gtk_dialog_run)(dialog);
        (a.gtk_widget_destroy)(dialog);
        r
    }
}

fn alert(message: &str, detail: &str) {
    ask(&format!("{message}\n\n{detail}"), &[("_OK", 0)]);
}

/// Asks whether to save unsaved changes; true to go on.
fn settle_changes() -> bool {
    if with(|s| !s.app.is_edited() || s.app.is_snapshot()) {
        return true;
    }
    match ask(
        "Save changes to this document?\n\nYour changes are lost if you don't save them.",
        &[("_Cancel", 0), ("_Don't Save", 1), ("_Save", 2)],
    ) {
        2 => save(false),
        1 => {
            with(|s| s.app.discard());
            true
        }
        _ => false,
    }
}

fn save(ask_where: bool) -> bool {
    let path = if ask_where || with(|s| s.app.path().is_none()) {
        match choose(true, "Untitled.mogprt", &[("Mogambo parts", "*.mogprt")]) {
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

fn show_document(state: Value) {
    with(|s| {
        retitle(s);
        post(s.webview, &state.to_compact());
    });
}

// ---- Callbacks from GTK and WebKitGTK -----------------------------------

extern "C" fn menu_activated(_: P, data: P) {
    // SAFETY: `data` is the Menu boxed for this item, never freed.
    let action = unsafe { *(data as *const Menu) };
    match action {
        Menu::New => {
            if settle_changes() {
                let state = with(|s| s.app.new_document());
                show_document(state);
            }
        }
        Menu::Open => {
            if !settle_changes() {
                return;
            }
            if let Some(path) = choose(false, "", &[("Mogambo parts", "*.mogprt")]) {
                match with(|s| s.app.open(path)) {
                    Ok(state) => show_document(state),
                    Err(e) => alert("The document could not be opened.", &e),
                }
            }
        }
        Menu::Save => {
            save(false);
        }
        Menu::SaveAs => {
            save(true);
        }
        Menu::Export => {
            let stem = with(|s| {
                s.app.path().and_then(|p| p.file_stem()).map_or_else(
                    || String::from("Untitled"),
                    |n| n.to_string_lossy().into_owned(),
                )
            });
            let chosen = choose(
                true,
                &format!("{stem}.step"),
                &[("STEP", "*.step"), ("STL", "*.stl"), ("3MF", "*.3mf")],
            );
            if let Some(path) = chosen
                && let Err(e) = with(|s| s.app.export(&path))
            {
                alert("The model could not be exported.", &e);
            }
        }
        Menu::Quit => {
            if settle_changes() {
                quit();
            }
        }
        Menu::Edit(command) => {
            let c = cs(command);
            let webview = with(|s| s.webview);
            // SAFETY: a WebKit editing command by name.
            unsafe { (api().webkit_web_view_execute_editing_command)(webview, c.as_ptr()) };
        }
        Menu::Build => with(|s| post(s.webview, r#"{"event": "build"}"#)),
        Menu::View(command) => with(|s| {
            post(
                s.webview,
                &format!(r#"{{"event": "view", "command": "{command}"}}"#),
            );
        }),
    }
}

extern "C" fn delete_event(_: P, _: P, _: P) -> c_int {
    // True keeps the window open.
    c_int::from(!settle_changes())
}

extern "C" fn destroyed(_: P, _: P) {
    quit();
}

extern "C" fn scheme_request(request: P, _: P) {
    let a = api();
    // SAFETY: the request is a WebKitURISchemeRequest, answered before
    // returning; the data handed to the stream is g_malloc'd and freed by
    // the stream with g_free.
    unsafe {
        let p = (a.webkit_uri_scheme_request_get_path)(request);
        let path = if p.is_null() {
            String::new()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        };
        match with(|s| s.app.serve(&path)) {
            Some((mime, bytes)) => {
                let data = (a.g_malloc)(bytes.len().max(1));
                core::ptr::copy_nonoverlapping(bytes.as_ptr(), data as *mut u8, bytes.len());
                let stream = (a.g_memory_input_stream_new_from_data)(
                    data,
                    bytes.len() as isize,
                    a.g_free as P,
                );
                let m = cs(mime);
                (a.webkit_uri_scheme_request_finish)(
                    request,
                    stream,
                    bytes.len() as i64,
                    m.as_ptr(),
                );
                (a.g_object_unref)(stream);
            }
            None => {
                let domain = cs("mogambo");
                let message = cs("not found");
                let error = (a.g_error_new_literal)(
                    (a.g_quark_from_string)(domain.as_ptr()),
                    404,
                    message.as_ptr(),
                );
                (a.webkit_uri_scheme_request_finish_error)(request, error);
                (a.g_error_free)(error);
            }
        }
    }
}

extern "C" fn script_message(_: P, result: P, _: P) {
    let a = api();
    // SAFETY: WebKitGTK 4.1 passes a WebKitJavascriptResult holding the
    // string the page posted.
    let text = unsafe {
        let value = (a.webkit_javascript_result_get_js_value)(result);
        let s = (a.jsc_value_to_string)(value);
        if s.is_null() {
            return;
        }
        let t = CStr::from_ptr(s).to_string_lossy().into_owned();
        (a.g_free)(s as P);
        t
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

/// What the assistant's service answered: a status and a body, or why
/// none came.
type Reply = Result<(u16, String), String>;

/// Asks the person for the key in a field that hides it, and keeps it in
/// the desktop's keyring. Returns what to tell them. Runs a dialog: never
/// call it with the shell's state borrowed.
fn ask_for_key() -> String {
    // GTK_RESPONSE_OK and GTK_RESPONSE_CANCEL.
    const SAVE: c_int = -5;
    const CANCEL: c_int = -6;
    let a = api();
    let window = with(|s| s.window);
    // SAFETY: GtkDialog's and GtkEntry's documented functions; the entry's
    // text is copied before the dialog, which owns it, is destroyed.
    let (response, typed) = unsafe {
        let dialog = (a.gtk_dialog_new)();
        (a.gtk_window_set_transient_for)(dialog, window);
        (a.gtk_window_set_modal)(dialog, 1);
        let t = cs("Assistant key");
        (a.gtk_window_set_title)(dialog, t.as_ptr());
        let m = cs(
            "Paste the API key of your account with the assistant's service. It is kept in \
             your keyring and used only to send what you write in the assistant panel, with \
             the document, to that service. Leave it empty to remove a key.",
        );
        let label = (a.gtk_label_new)(m.as_ptr());
        (a.gtk_label_set_line_wrap)(label, 1);
        let entry = (a.gtk_entry_new)();
        (a.gtk_entry_set_visibility)(entry, 0);
        (a.gtk_entry_set_width_chars)(entry, 40);
        (a.gtk_entry_set_activates_default)(entry, 1);
        let area = (a.gtk_dialog_get_content_area)(dialog);
        (a.gtk_container_set_border_width)(area, 16);
        (a.gtk_container_add)(area, label);
        (a.gtk_container_add)(area, entry);
        for (text, response) in [("_Cancel", CANCEL), ("_Save", SAVE)] {
            let b = cs(text);
            (a.gtk_dialog_add_button)(dialog, b.as_ptr(), response);
        }
        (a.gtk_dialog_set_default_response)(dialog, SAVE);
        (a.gtk_widget_show_all)(dialog);
        let r = (a.gtk_dialog_run)(dialog);
        let text = (a.gtk_entry_get_text)(entry);
        let typed = if text.is_null() {
            String::new()
        } else {
            CStr::from_ptr(text).to_string_lossy().into_owned()
        };
        (a.gtk_widget_destroy)(dialog);
        (r, typed)
    };
    if response != SAVE {
        return String::from("The key was left as it was.");
    }
    let typed = typed.trim();
    match (assistant::set_person_key(typed), typed.is_empty()) {
        (Ok(()), true) => String::from("The key was removed from your keyring."),
        (Ok(()), false) => String::from("The key is in your keyring."),
        (Err(why), _) => format!("The key was not changed: {why}."),
    }
}

/// Carries out what a request or a reply asked of the assistant: asks for
/// the key, or sends a request from another thread, whose reply comes back
/// to the main loop.
fn assist(actions: Vec<Action>) {
    for action in actions {
        match action {
            Action::AssistantKey => {
                let told = ask_for_key();
                let event = Value::object([
                    ("event", Value::from("assistant")),
                    ("note", Value::from(told)),
                ]);
                with(|s| post(s.webview, &event.to_compact()));
            }
            Action::AssistantRequest(body) => match assistant::person_key() {
                Ok(Some(key)) => {
                    let idle = api().g_idle_add;
                    std::thread::spawn(move || {
                        let reply: Reply = assistant::request(crate::assistant::URL, &key, &body);
                        let boxed = Box::into_raw(Box::new(reply));
                        // SAFETY: g_idle_add may be called from any
                        // thread; the main loop takes the box back, once.
                        unsafe {
                            idle(assistant_replied as *const () as P, boxed as P);
                        }
                    });
                }
                Ok(None) => replied(Err(String::from(
                    "no key is set yet. Choose Key… above to set one",
                ))),
                Err(why) => replied(Err(why)),
            },
            _ => {}
        }
    }
}

/// Called by the main loop with the reply a request's thread boxed.
/// Answers false, so it runs once.
extern "C" fn assistant_replied(data: P) -> c_int {
    // SAFETY: the box `assist` passed to g_idle_add, taken back once.
    let reply = unsafe { Box::from_raw(data as *mut Reply) };
    replied(*reply);
    0
}

/// Gives the application the service's reply, and does what it asks next.
fn replied(reply: Reply) {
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
}
