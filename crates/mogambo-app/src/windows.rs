//! The Windows shell: a Win32 window holding a WebView2 (record 0016).
//!
//! WebView2 is the web view Windows ships, reached through COM. Its
//! runtime is found where Windows installs it and started directly, as
//! Microsoft's small loader library does, so nothing beyond the system is
//! shipped with Mogambo. A `WebView2Loader.dll` placed beside the program
//! is used instead when present.
//!
//! The interface's files and the viewport's meshes are served for the
//! host `mogambo.local`, which never leaves the machine: requests for it
//! are answered here. The page sends requests with WebView2's
//! `chrome.webview.postMessage`, and replies come back as script.
//!
//! COM interfaces are called through their vtables by index, as laid out
//! in Microsoft's `WebView2.idl`; the handlers WebView2 calls back are
//! small COM objects defined here.

use core::ffi::c_void;
use std::cell::RefCell;
use std::path::PathBuf;

use mogambo_json::Value;

use crate::app::{Action, App};

pub(crate) mod assistant;

type P = *mut c_void;
type Hwnd = P;
type HResult = i32;
const NULL: P = core::ptr::null_mut();
const S_OK: HResult = 0;
const E_NOINTERFACE: HResult = 0x8000_4002_u32 as i32;
const E_FAIL: HResult = 0x8000_4005_u32 as i32;

const HOST: &str = "https://mogambo.local/";

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: [i32; 2],
    private: u32,
}

#[repr(C)]
struct WndClassExW {
    size: u32,
    style: u32,
    proc: unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: P,
    icon: P,
    cursor: P,
    background: P,
    menu_name: *const u16,
    class_name: *const u16,
    icon_small: P,
}

#[repr(C)]
struct OpenFileNameW {
    size: u32,
    owner: Hwnd,
    instance: P,
    filter: *const u16,
    custom_filter: *mut u16,
    max_custom_filter: u32,
    filter_index: u32,
    file: *mut u16,
    max_file: u32,
    file_title: *mut u16,
    max_file_title: u32,
    initial_dir: *const u16,
    title: *const u16,
    flags: u32,
    file_offset: u16,
    file_extension: u16,
    default_ext: *const u16,
    cust_data: isize,
    hook: P,
    template_name: *const u16,
    reserved_ptr: P,
    reserved: u32,
    flags_ex: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(class: *const WndClassExW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Hwnd,
        menu: P,
        instance: P,
        param: P,
    ) -> Hwnd;
    fn DefWindowProcW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn PostMessageW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> i32;
    fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
    fn UpdateWindow(hwnd: Hwnd) -> i32;
    fn DestroyWindow(hwnd: Hwnd) -> i32;
    fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    fn SetWindowTextW(hwnd: Hwnd, text: *const u16) -> i32;
    fn CreateMenu() -> P;
    fn CreatePopupMenu() -> P;
    fn AppendMenuW(menu: P, flags: u32, id: usize, text: *const u16) -> i32;
    fn SetMenu(hwnd: Hwnd, menu: P) -> i32;
    fn MessageBoxW(hwnd: Hwnd, text: *const u16, caption: *const u16, kind: u32) -> i32;
    fn LoadCursorW(instance: P, name: *const u16) -> P;
    fn SetProcessDpiAwarenessContext(context: isize) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> P;
    fn LoadLibraryW(name: *const u16) -> P;
    fn GetProcAddress(module: P, name: *const u8) -> P;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: P, flags: u32) -> HResult;
    fn CoTaskMemFree(p: P);
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
    fn GetSaveFileNameW(ofn: *mut OpenFileNameW) -> i32;
}

#[link(name = "shlwapi")]
unsafe extern "system" {
    fn SHCreateMemStream(data: *const u8, len: u32) -> P;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: isize,
        subkey: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: P,
        len: *mut u32,
    ) -> i32;
}

const WM_DESTROY: u32 = 0x0002;
const WM_SIZE: u32 = 0x0005;
const WM_CLOSE: u32 = 0x0010;
const WM_COMMAND: u32 = 0x0111;
const WM_APP_QUIT: u32 = 0x8000 + 1;
/// The assistant's service has answered: the reply is boxed in the
/// message's second parameter.
const WM_APP_ASSISTANT: u32 = 0x8000 + 2;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(core::iter::once(0)).collect()
}

/// The text of a null-terminated UTF-16 string.
unsafe fn from_wide(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    // SAFETY: the caller passes a null-terminated string.
    unsafe {
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(core::slice::from_raw_parts(p, n))
    }
}

// ---- COM ---------------------------------------------------------------

/// Calls method `index` of a COM object's vtable with this signature.
macro_rules! com {
    ($obj:expr, $index:expr, fn($($ty:ty),*) $(, $arg:expr)*) => {{
        let obj: P = $obj;
        let vtable = *(obj as *const *const usize);
        let f: unsafe extern "system" fn(P $(, $ty)*) -> HResult =
            core::mem::transmute(*vtable.add($index));
        f(obj $(, $arg)*)
    }};
}

unsafe fn add_ref(obj: P) {
    // SAFETY: IUnknown::AddRef is method 1 of every COM object.
    unsafe {
        let vtable = *(obj as *const *const usize);
        let f: unsafe extern "system" fn(P) -> u32 = core::mem::transmute(*vtable.add(1));
        f(obj);
    }
}

unsafe fn release(obj: P) {
    // SAFETY: IUnknown::Release is method 2 of every COM object.
    unsafe {
        let vtable = *(obj as *const *const usize);
        let f: unsafe extern "system" fn(P) -> u32 = core::mem::transmute(*vtable.add(2));
        f(obj);
    }
}

/// A COM object of ours with one method beyond IUnknown, `Invoke`, taking
/// two pointers: the shape of every WebView2 completion and event handler.
#[repr(C)]
struct Handler {
    vtable: *const HandlerVtable,
    invoke: fn(P, P) -> HResult,
}

#[repr(C)]
struct HandlerVtable {
    query_interface: unsafe extern "system" fn(P, *const [u8; 16], *mut P) -> HResult,
    add_ref: unsafe extern "system" fn(P) -> u32,
    release: unsafe extern "system" fn(P) -> u32,
    invoke: unsafe extern "system" fn(P, P, P) -> HResult,
}

unsafe extern "system" fn handler_query(this: P, iid: *const [u8; 16], out: *mut P) -> HResult {
    // Answers for any interface but the system's own marshalling ones
    // (those of the form 000000xx-0000-0000-C000-000000000046 other than
    // IUnknown): a handler is nothing but IUnknown and Invoke.
    // SAFETY: COM passes a valid IID and out pointer.
    unsafe {
        let id = *iid;
        let system =
            id[1..4] == [0, 0, 0] && id[4..8] == [0, 0, 0, 0] && id[8] == 0xC0 && id[15] == 0x46;
        if system && id[0] != 0 {
            *out = NULL;
            return E_NOINTERFACE;
        }
        *out = this;
    }
    S_OK
}

unsafe extern "system" fn handler_add_ref(_: P) -> u32 {
    // Handlers live as long as the program.
    1
}

unsafe extern "system" fn handler_release(_: P) -> u32 {
    1
}

unsafe extern "system" fn handler_invoke(this: P, a: P, b: P) -> HResult {
    // SAFETY: `this` is one of our handlers.
    let h = unsafe { &*(this as *const Handler) };
    (h.invoke)(a, b)
}

static HANDLER_VTABLE: HandlerVtable = HandlerVtable {
    query_interface: handler_query,
    add_ref: handler_add_ref,
    release: handler_release,
    invoke: handler_invoke,
};

/// A handler calling `invoke`, kept for the life of the program.
fn handler(invoke: fn(P, P) -> HResult) -> P {
    Box::into_raw(Box::new(Handler {
        vtable: &HANDLER_VTABLE,
        invoke,
    })) as P
}

// Method indices in WebView2.idl.
const ENV_CREATE_CONTROLLER: usize = 3;
const ENV_CREATE_RESPONSE: usize = 4;
const CONTROLLER_PUT_BOUNDS: usize = 6;
const CONTROLLER_CORE: usize = 25;
const WEBVIEW_NAVIGATE: usize = 5;
const WEBVIEW_EXECUTE_SCRIPT: usize = 29;
const WEBVIEW_ADD_MESSAGE: usize = 34;
const WEBVIEW_ADD_RESOURCE: usize = 55;
const WEBVIEW_ADD_FILTER: usize = 57;
const ARGS_GET_REQUEST: usize = 3;
const ARGS_PUT_RESPONSE: usize = 5;
const REQUEST_GET_URI: usize = 3;
const MESSAGE_TRY_STRING: usize = 5;

// ---- State ---------------------------------------------------------------

struct Shell {
    app: App,
    window: Hwnd,
    env: P,
    controller: P,
    webview: P,
}

thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Shell) -> R) -> R {
    SHELL.with(|s| f(s.borrow_mut().as_mut().expect("the shell is running")))
}

/// Menu commands, by identifier.
const MENU: &[(&str, &str)] = &[
    ("new", "&New\tCtrl+N"),
    ("open", "&Open…\tCtrl+O"),
    ("save", "&Save\tCtrl+S"),
    ("saveas", "Save &As…\tCtrl+Shift+S"),
    ("export", "&Export…\tCtrl+E"),
    ("quit", "E&xit"),
    ("build", "&Build\tCtrl+B"),
    ("fit", "&Fit All\tCtrl+0"),
    ("front", "&Front\tCtrl+1"),
    ("top", "&Top\tCtrl+2"),
    ("right", "&Right\tCtrl+3"),
    ("iso", "&Isometric\tCtrl+4"),
    ("edges", "Show &Edges"),
];

fn menu_id(name: &str) -> usize {
    100 + MENU
        .iter()
        .position(|(n, _)| *n == name)
        .expect("a known menu command")
}

/// Runs the application until it quits.
pub fn run(app: App) -> Result<(), String> {
    // SAFETY: Win32 and COM functions with their documented signatures,
    // on the one UI thread.
    unsafe {
        SetProcessDpiAwarenessContext(-4);
        CoInitializeEx(NULL, 2);
        let instance = GetModuleHandleW(core::ptr::null());
        let class_name = wide("MogamboWindow");
        let class = WndClassExW {
            size: core::mem::size_of::<WndClassExW>() as u32,
            style: 3,
            proc: window_proc,
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon: NULL,
            cursor: LoadCursorW(NULL, 32512 as *const u16),
            background: NULL,
            menu_name: core::ptr::null(),
            class_name: class_name.as_ptr(),
            icon_small: NULL,
        };
        if RegisterClassExW(&class) == 0 {
            return Err(String::from("the window class could not be registered"));
        }
        let title = wide(&app.title());
        // WS_OVERLAPPEDWINDOW, at the default position.
        let window = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            0x00CF_0000,
            i32::MIN,
            i32::MIN,
            1280,
            800,
            NULL,
            NULL,
            instance,
            NULL,
        );
        if window.is_null() {
            return Err(String::from("the window could not be made"));
        }
        SetMenu(window, menus());
        SHELL.with(|s| {
            *s.borrow_mut() = Some(Shell {
                app,
                window,
                env: NULL,
                controller: NULL,
                webview: NULL,
            })
        });
        start_webview()?;
        ShowWindow(window, 1);
        UpdateWindow(window);
        let mut msg: Msg = core::mem::zeroed();
        while GetMessageW(&mut msg, NULL, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

unsafe fn menus() -> P {
    // SAFETY: plain menu construction.
    unsafe {
        let bar = CreateMenu();
        let groups: &[(&str, &[&str])] = &[
            (
                "&File",
                &["new", "open", "", "save", "saveas", "export", "", "quit"],
            ),
            ("&Model", &["build"]),
            (
                "&View",
                &["fit", "", "front", "top", "right", "iso", "", "edges"],
            ),
        ];
        for (title, items) in groups {
            let menu = CreatePopupMenu();
            for &name in *items {
                if name.is_empty() {
                    AppendMenuW(menu, 0x800, 0, core::ptr::null());
                } else {
                    let label = MENU
                        .iter()
                        .find(|(n, _)| *n == name)
                        .map_or(name, |(_, l)| l);
                    let w = wide(label);
                    AppendMenuW(menu, 0, menu_id(name), w.as_ptr());
                }
            }
            let t = wide(title);
            AppendMenuW(bar, 0x10, menu as usize, t.as_ptr());
        }
        bar
    }
}

/// Finds the WebView2 runtime and asks it for an environment.
fn start_webview() -> Result<(), String> {
    let data = std::env::var("LOCALAPPDATA")
        .map(|d| format!("{d}\\Mogambo\\WebView2"))
        .unwrap_or_else(|_| String::from("Mogambo-WebView2"));
    let _ = std::fs::create_dir_all(&data);
    let data = wide(&data);
    let done = handler(environment_created);
    // SAFETY: the functions are WebView2's documented loader entry point
    // and the runtime's own, called with their known signatures.
    unsafe {
        // A loader beside the program, if someone put one there.
        let loader = LoadLibraryW(wide("WebView2Loader.dll").as_ptr());
        if !loader.is_null() {
            let f = GetProcAddress(
                loader,
                c"CreateCoreWebView2EnvironmentWithOptions".as_ptr() as *const u8,
            );
            if !f.is_null() {
                let create: unsafe extern "system" fn(*const u16, *const u16, P, P) -> HResult =
                    core::mem::transmute(f);
                let hr = create(core::ptr::null(), data.as_ptr(), NULL, done);
                return if hr == S_OK {
                    Ok(())
                } else {
                    Err(format!("WebView2 could not start ({hr:#x})"))
                };
            }
        }
        let dll = runtime_dll().ok_or(
            "the Microsoft Edge WebView2 Runtime is not installed: it comes with Windows 11, and from Microsoft for Windows 10",
        )?;
        let module = LoadLibraryW(wide(&dll).as_ptr());
        if module.is_null() {
            return Err(format!("{dll} could not be loaded"));
        }
        let f = GetProcAddress(
            module,
            c"CreateWebViewEnvironmentWithOptionsInternal".as_ptr() as *const u8,
        );
        if f.is_null() {
            return Err(String::from(
                "this WebView2 runtime cannot be started directly",
            ));
        }
        let create: unsafe extern "system" fn(i32, i32, *const u16, P, P) -> HResult =
            core::mem::transmute(f);
        // Check for a running instance; the installed (evergreen) runtime.
        let hr = create(1, 0, data.as_ptr(), NULL, done);
        if hr == S_OK {
            Ok(())
        } else {
            Err(format!("WebView2 could not start ({hr:#x})"))
        }
    }
}

/// The runtime's library, from where the Edge updater records the
/// installed WebView2 runtime, for this machine or this user.
fn runtime_dll() -> Option<String> {
    const CLIENT: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };
    let keys: [(isize, String); 3] = [
        (
            0x8000_0002_u32 as i32 as isize,
            format!("SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{CLIENT}"),
        ),
        (
            0x8000_0002_u32 as i32 as isize,
            format!("SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\{CLIENT}"),
        ),
        (
            0x8000_0001_u32 as i32 as isize,
            format!("Software\\Microsoft\\EdgeUpdate\\Clients\\{CLIENT}"),
        ),
    ];
    for (root, key) in keys {
        let (Some(location), Some(version)) = (
            read_string(root, &key, "location"),
            read_string(root, &key, "pv"),
        ) else {
            continue;
        };
        let dll = format!("{location}\\{version}\\EBWebView\\{arch}\\EmbeddedBrowserWebView.dll");
        if std::path::Path::new(&dll).exists() {
            return Some(dll);
        }
    }
    None
}

fn read_string(root: isize, key: &str, value: &str) -> Option<String> {
    let (k, v) = (wide(key), wide(value));
    let mut buf = vec![0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    // SAFETY: RegGetValueW with RRF_RT_REG_SZ writes at most `len` bytes.
    let r = unsafe {
        RegGetValueW(
            root,
            k.as_ptr(),
            v.as_ptr(),
            2,
            core::ptr::null_mut(),
            buf.as_mut_ptr() as P,
            &mut len,
        )
    };
    // SAFETY: on success the buffer holds a null-terminated string.
    (r == 0).then(|| unsafe { from_wide(buf.as_ptr()) })
}

fn environment_created(result: P, env: P) -> HResult {
    if result as isize as i32 != S_OK || env.is_null() {
        fatal("WebView2 could not start.");
        return S_OK;
    }
    // SAFETY: `env` is an ICoreWebView2Environment, kept with a reference.
    unsafe {
        add_ref(env);
        let window = with(|s| {
            s.env = env;
            s.window
        });
        com!(
            env,
            ENV_CREATE_CONTROLLER,
            fn(Hwnd, P),
            window,
            handler(controller_created)
        );
    }
    S_OK
}

fn controller_created(result: P, controller: P) -> HResult {
    if result as isize as i32 != S_OK || controller.is_null() {
        fatal("WebView2 could not make its view.");
        return S_OK;
    }
    // SAFETY: `controller` is an ICoreWebView2Controller; the web view and
    // its settings come from it with the documented methods.
    unsafe {
        add_ref(controller);
        let mut webview: P = NULL;
        com!(controller, CONTROLLER_CORE, fn(*mut P), &mut webview);
        let mut token = 0i64;
        com!(
            webview,
            WEBVIEW_ADD_MESSAGE,
            fn(P, *mut i64),
            handler(message_received),
            &mut token
        );
        com!(
            webview,
            WEBVIEW_ADD_RESOURCE,
            fn(P, *mut i64),
            handler(resource_requested),
            &mut token
        );
        let filter = wide(&format!("{HOST}*"));
        // COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL.
        com!(
            webview,
            WEBVIEW_ADD_FILTER,
            fn(*const u16, i32),
            filter.as_ptr(),
            0
        );
        let window = with(|s| {
            s.controller = controller;
            s.webview = webview;
            s.window
        });
        fit(window);
        let start = wide(&format!("{HOST}index.html"));
        com!(webview, WEBVIEW_NAVIGATE, fn(*const u16), start.as_ptr());
    }
    S_OK
}

/// Sizes the web view to the window.
fn fit(window: Hwnd) {
    let controller = with(|s| s.controller);
    if controller.is_null() {
        return;
    }
    let mut r = Rect::default();
    // SAFETY: GetClientRect fills the rectangle; put_Bounds takes it by value.
    unsafe {
        GetClientRect(window, &mut r);
        com!(controller, CONTROLLER_PUT_BOUNDS, fn(Rect), r);
    }
}

fn resource_requested(_: P, args: P) -> HResult {
    // SAFETY: `args` is an ICoreWebView2WebResourceRequestedEventArgs; the
    // URI string is freed with CoTaskMemFree as WebView2 requires.
    unsafe {
        let mut request: P = NULL;
        com!(args, ARGS_GET_REQUEST, fn(*mut P), &mut request);
        if request.is_null() {
            return E_FAIL;
        }
        let mut uri: *mut u16 = core::ptr::null_mut();
        com!(request, REQUEST_GET_URI, fn(*mut *mut u16), &mut uri);
        release(request);
        let url = from_wide(uri);
        CoTaskMemFree(uri as P);
        let path = url.strip_prefix(HOST).unwrap_or("");
        let path = path.split(['?', '#']).next().unwrap_or("");
        let (env, found) = with(|s| (s.env, s.app.serve(path)));
        let (status, reason, mime, bytes) = match found {
            Some((mime, bytes)) => (200, "OK", mime, bytes),
            None => (404, "Not Found", "text/plain", b"not found".to_vec()),
        };
        let stream = SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32);
        let reason = wide(reason);
        let headers = wide(&format!("Content-Type: {mime}"));
        let mut response: P = NULL;
        com!(
            env,
            ENV_CREATE_RESPONSE,
            fn(P, i32, *const u16, *const u16, *mut P),
            stream,
            status,
            reason.as_ptr(),
            headers.as_ptr(),
            &mut response
        );
        if !stream.is_null() {
            release(stream);
        }
        if response.is_null() {
            return E_FAIL;
        }
        com!(args, ARGS_PUT_RESPONSE, fn(P), response);
        release(response);
    }
    S_OK
}

fn message_received(_: P, args: P) -> HResult {
    // SAFETY: `args` is an ICoreWebView2WebMessageReceivedEventArgs; the
    // string is freed with CoTaskMemFree.
    let text = unsafe {
        let mut s: *mut u16 = core::ptr::null_mut();
        if com!(args, MESSAGE_TRY_STRING, fn(*mut *mut u16), &mut s) != S_OK || s.is_null() {
            return S_OK;
        }
        let t = from_wide(s);
        CoTaskMemFree(s as P);
        t
    };
    let (actions, window) = with(|s| {
        let (reply, actions) = s.app.handle(&text);
        post(s.webview, &reply);
        if actions.contains(&Action::Retitle) {
            retitle(s);
        }
        (actions, s.window)
    });
    let mut rest = Vec::new();
    for action in actions {
        match action {
            Action::Quit => {
                // SAFETY: closes the window from the message loop.
                unsafe { crate::windows::post_quit(window) };
            }
            Action::Menu(item) => command(&item),
            Action::Retitle => {}
            other => rest.push(other),
        }
    }
    assist(rest);
    S_OK
}

/// What the assistant's service answered: a status and a body, or why
/// none came.
type Reply = Result<(u16, String), String>;

/// Carries out what a request or a reply asked of the assistant: asks for
/// the key, or sends a request from another thread, whose reply comes back
/// to the window as a message.
fn assist(actions: Vec<Action>) {
    for action in actions {
        match action {
            Action::AssistantKey => {
                // A modal dialog: the shell's state is not borrowed here.
                let window = with(|s| s.window);
                let told = assistant::ask_for_key(window);
                let event = Value::object([
                    ("event", Value::from("assistant")),
                    ("note", Value::from(told)),
                ]);
                with(|s| post(s.webview, &event.to_compact()));
            }
            Action::AssistantRequest(body) => match assistant::person_key() {
                Ok(Some(key)) => {
                    // A window handle may be posted to from any thread.
                    let window = with(|s| s.window) as usize;
                    std::thread::spawn(move || {
                        let reply: Reply = assistant::request(crate::assistant::URL, &key, &body);
                        let boxed = Box::into_raw(Box::new(reply));
                        // SAFETY: the window takes the box back in its
                        // procedure; if it is gone, it is freed here.
                        unsafe {
                            if PostMessageW(window as Hwnd, WM_APP_ASSISTANT, 0, boxed as isize)
                                == 0
                            {
                                drop(Box::from_raw(boxed));
                            }
                        }
                    });
                }
                Ok(None) => assistant_replied(Err(String::from(
                    "no key is set yet. Choose Key… above to set one",
                ))),
                Err(why) => assistant_replied(Err(why)),
            },
            _ => {}
        }
    }
}

/// Gives the application the service's reply, and does what it asks next.
fn assistant_replied(reply: Reply) {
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

unsafe fn post_quit(window: Hwnd) {
    // SAFETY: a plain window message.
    unsafe {
        DestroyWindow(window);
    }
}

// ---- Talking to the page -------------------------------------------------

fn post(webview: P, value: &str) {
    if webview.is_null() {
        return;
    }
    let js = wide(&format!(
        "window.mogambo && window.mogambo.receive({value});"
    ));
    // SAFETY: ExecuteScript with no completion handler.
    unsafe {
        com!(
            webview,
            WEBVIEW_EXECUTE_SCRIPT,
            fn(*const u16, P),
            js.as_ptr(),
            NULL
        );
    }
}

fn retitle(s: &Shell) {
    let mark = if s.app.is_edited() { "• " } else { "" };
    let t = wide(&format!("{mark}{}", s.app.title()));
    // SAFETY: a plain setter on the window.
    unsafe { SetWindowTextW(s.window, t.as_ptr()) };
}

fn show_document(state: Value) {
    with(|s| {
        retitle(s);
        post(s.webview, &state.to_compact());
    });
}

// ---- Dialogs ---------------------------------------------------------------

fn message_box(text: &str, kind: u32) -> i32 {
    let window = with(|s| s.window);
    let (t, c) = (wide(text), wide("Mogambo"));
    // SAFETY: a modal message box; no state is borrowed while it runs.
    unsafe { MessageBoxW(window, t.as_ptr(), c.as_ptr(), kind) }
}

fn alert(message: &str, detail: &str) {
    message_box(&format!("{message}\n\n{detail}"), 0x30);
}

fn fatal(message: &str) {
    // SAFETY: a message box with no owner, then the end of the loop.
    unsafe {
        let (t, c) = (wide(message), wide("Mogambo"));
        MessageBoxW(NULL, t.as_ptr(), c.as_ptr(), 0x10);
        PostQuitMessage(1);
    }
}

/// A file dialog; `filter` is pairs of description and pattern.
fn choose(save: bool, name: &str, filter: &[(&str, &str)], ext: &str) -> Option<PathBuf> {
    let window = with(|s| s.window);
    let mut spec = String::new();
    for (d, p) in filter {
        spec.push_str(d);
        spec.push('\0');
        spec.push_str(p);
        spec.push('\0');
    }
    let filter_w = wide(&spec);
    let ext_w = wide(ext);
    let mut file = vec![0u16; 4096];
    for (i, c) in name.encode_utf16().take(4000).enumerate() {
        file[i] = c;
    }
    // SAFETY: the structure is zeroed, then given buffers that outlive the
    // call; the dialog runs its own loop, with no state borrowed.
    unsafe {
        let mut ofn: OpenFileNameW = core::mem::zeroed();
        ofn.size = core::mem::size_of::<OpenFileNameW>() as u32;
        ofn.owner = window;
        ofn.filter = filter_w.as_ptr();
        ofn.filter_index = 1;
        ofn.file = file.as_mut_ptr();
        ofn.max_file = file.len() as u32;
        ofn.default_ext = ext_w.as_ptr();
        // OFN_EXPLORER | OFN_PATHMUSTEXIST, plus FILEMUSTEXIST to open or
        // OVERWRITEPROMPT to save.
        ofn.flags = 0x0008_0000 | 0x0800 | if save { 0x2 } else { 0x1000 };
        let ok = if save {
            GetSaveFileNameW(&mut ofn)
        } else {
            GetOpenFileNameW(&mut ofn)
        };
        (ok != 0).then(|| PathBuf::from(from_wide(file.as_ptr())))
    }
}

fn settle_changes() -> bool {
    if with(|s| !s.app.is_edited() || s.app.is_snapshot()) {
        return true;
    }
    // MB_YESNOCANCEL | MB_ICONWARNING: Yes saves, No discards.
    match message_box(
        "Save changes to this document?\n\nYour changes are lost if you don't save them.",
        0x3 | 0x30,
    ) {
        6 => save(false),
        7 => {
            with(|s| s.app.discard());
            true
        }
        _ => false,
    }
}

fn save(ask: bool) -> bool {
    let path = if ask || with(|s| s.app.path().is_none()) {
        match choose(
            true,
            "Untitled.mogprt",
            &[("Mogambo parts", "*.mogprt")],
            "mogprt",
        ) {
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

/// Runs a menu command by name.
fn command(name: &str) {
    match name {
        "new" => {
            if settle_changes() {
                let state = with(|s| s.app.new_document());
                show_document(state);
            }
        }
        "open" => {
            if !settle_changes() {
                return;
            }
            if let Some(path) = choose(false, "", &[("Mogambo parts", "*.mogprt")], "mogprt") {
                match with(|s| s.app.open(path)) {
                    Ok(state) => show_document(state),
                    Err(e) => alert("The document could not be opened.", &e),
                }
            }
        }
        "save" => {
            save(false);
        }
        "saveas" => {
            save(true);
        }
        "export" => {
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
                "step",
            );
            if let Some(path) = chosen
                && let Err(e) = with(|s| s.app.export(&path))
            {
                alert("The model could not be exported.", &e);
            }
        }
        "quit" => {
            if settle_changes() {
                let window = with(|s| s.window);
                // SAFETY: ends the window, and with it the loop.
                unsafe { DestroyWindow(window) };
            }
        }
        "build" => with(|s| post(s.webview, r#"{"event": "build"}"#)),
        view => with(|s| {
            post(
                s.webview,
                &format!(r#"{{"event": "view", "command": "{view}"}}"#),
            )
        }),
    }
}

unsafe extern "system" fn window_proc(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_SIZE => {
            if SHELL.with(|s| s.try_borrow().map(|s| s.is_some()).unwrap_or(false)) {
                fit(hwnd);
            }
            0
        }
        WM_COMMAND => {
            let id = w & 0xFFFF;
            if let Some((name, _)) = id.checked_sub(100).and_then(|i| MENU.get(i)) {
                command(name);
            }
            0
        }
        WM_CLOSE => {
            if settle_changes() {
                // SAFETY: the window is ours.
                unsafe { DestroyWindow(hwnd) };
            }
            0
        }
        WM_APP_ASSISTANT => {
            // SAFETY: the box `assist` posted, taken back once.
            let reply = unsafe { Box::from_raw(l as *mut Reply) };
            assistant_replied(*reply);
            0
        }
        WM_DESTROY | WM_APP_QUIT => {
            // SAFETY: ends the message loop.
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: the default handling for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}
