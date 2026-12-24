//! The assistant's key and its service on Linux, reached through what the
//! desktop provides (record 0018).
//!
//! The key is kept by the Secret Service, the desktop's keyring, through
//! libsecret; it is read here only to put it on a request, and never given
//! to the page. Requests go through libsoup, the library WebKitGTK itself
//! uses, so encryption and certificate checks are the system's. Both are
//! loaded when first needed, as the shell's libraries are.

use core::ffi::{c_char, c_int, c_uint, c_void};
use std::ffi::{CStr, CString};
use std::sync::OnceLock;

use super::{NULL, P, RTLD_GLOBAL, RTLD_NOW, cs, dlopen, dlsym};
use crate::assistant::{ACCOUNT, HEADERS, KEY_HEADER, System};

/// What a Linux desktop gives the assistant.
pub const SYSTEM: System = System {
    key,
    keep,
    forget,
    request,
};

/// `GError`.
#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *const c_char,
}

/// `SecretSchemaAttribute`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Attribute {
    name: *const c_char,
    kind: c_int,
}

/// `SecretSchema`, as `secret-schema.h` lays it out.
#[repr(C)]
struct Schema {
    name: *const c_char,
    flags: c_int,
    attributes: [Attribute; 32],
    reserved: c_int,
    reserved_pointers: [P; 7],
}

type Store = unsafe extern "C" fn(
    *const Schema,
    *const c_char,
    *const c_char,
    *const c_char,
    P,
    *mut *mut GError,
    ...
) -> c_int;
type Lookup = unsafe extern "C" fn(*const Schema, P, *mut *mut GError, ...) -> *mut c_char;
type Clear = unsafe extern "C" fn(*const Schema, P, *mut *mut GError, ...) -> c_int;

/// The functions used, found in the loaded libraries.
struct Lib {
    g_error_free: unsafe extern "C" fn(*mut GError),
    g_bytes_new: unsafe extern "C" fn(*const c_void, usize) -> P,
    g_bytes_get_data: unsafe extern "C" fn(P, *mut usize) -> *const u8,
    g_bytes_unref: unsafe extern "C" fn(P),
    g_object_unref: unsafe extern "C" fn(P),
    g_main_context_new: unsafe extern "C" fn() -> P,
    g_main_context_push_thread_default: unsafe extern "C" fn(P),
    g_main_context_pop_thread_default: unsafe extern "C" fn(P),
    g_main_context_unref: unsafe extern "C" fn(P),
    secret_password_store_sync: Store,
    secret_password_lookup_sync: Lookup,
    secret_password_clear_sync: Clear,
    secret_password_free: unsafe extern "C" fn(*mut c_char),
    soup_session_new: unsafe extern "C" fn() -> P,
    soup_session_set_timeout: unsafe extern "C" fn(P, c_uint),
    soup_message_new: unsafe extern "C" fn(*const c_char, *const c_char) -> P,
    soup_message_get_request_headers: unsafe extern "C" fn(P) -> P,
    soup_message_headers_append: unsafe extern "C" fn(P, *const c_char, *const c_char),
    soup_message_set_request_body_from_bytes: unsafe extern "C" fn(P, *const c_char, P),
    soup_session_send_and_read: unsafe extern "C" fn(P, P, P, *mut *mut GError) -> P,
    soup_message_get_status: unsafe extern "C" fn(P) -> c_uint,
}

/// The libraries, by the names their packages install.
const LIBRARIES: &[(&str, &str)] = &[
    ("libglib-2.0.so.0", "GLib"),
    ("libgobject-2.0.so.0", "GLib"),
    (
        "libsoup-3.0.so.0",
        "libsoup 3 (on Debian and Ubuntu, the package libsoup-3.0-0)",
    ),
    (
        "libsecret-1.so.0",
        "libsecret (on Debian and Ubuntu, the package libsecret-1-0)",
    ),
];

static LIB: OnceLock<Result<Lib, String>> = OnceLock::new();

fn lib() -> Result<&'static Lib, String> {
    LIB.get_or_init(load).as_ref().map_err(Clone::clone)
}

fn load() -> Result<Lib, String> {
    let mut handles = Vec::new();
    for (file, package) in LIBRARIES {
        let c = cs(file);
        // SAFETY: dlopen with a valid C string; a null result is handled.
        let h = unsafe { dlopen(c.as_ptr(), RTLD_NOW | RTLD_GLOBAL) };
        if h.is_null() {
            return Err(format!("{file} is missing: install {package}"));
        }
        handles.push(h);
    }
    /// The function called `name`, as a pointer of type `T`.
    ///
    /// # Safety
    /// `T` must be the function pointer type of that C function.
    unsafe fn find<T: Copy>(handles: &[P], name: &str) -> Result<T, String> {
        assert_eq!(core::mem::size_of::<T>(), core::mem::size_of::<P>());
        let c = cs(name);
        for &h in handles {
            // SAFETY: a handle from dlopen and a valid C string.
            let p = unsafe { dlsym(h, c.as_ptr()) };
            if !p.is_null() {
                // SAFETY: a function's address, read as its pointer type,
                // which is the same size.
                return Ok(unsafe { core::mem::transmute_copy::<P, T>(&p) });
            }
        }
        Err(format!("`{name}` was not found in the system's libraries"))
    }
    macro_rules! lib {
        ($($name:ident),* $(,)?) => {
            // SAFETY: each field's type is its C function's signature.
            unsafe { Lib { $($name: find(&handles, stringify!($name))?,)* } }
        };
    }
    Ok(lib!(
        g_error_free,
        g_bytes_new,
        g_bytes_get_data,
        g_bytes_unref,
        g_object_unref,
        g_main_context_new,
        g_main_context_push_thread_default,
        g_main_context_pop_thread_default,
        g_main_context_unref,
        secret_password_store_sync,
        secret_password_lookup_sync,
        secret_password_clear_sync,
        secret_password_free,
        soup_session_new,
        soup_session_set_timeout,
        soup_message_new,
        soup_message_get_request_headers,
        soup_message_headers_append,
        soup_message_set_request_body_from_bytes,
        soup_session_send_and_read,
        soup_message_get_status,
    ))
}

/// Takes an error's message and frees it.
///
/// # Safety
/// `error` must be a `GError` this owns.
unsafe fn taken(lib: &Lib, error: *mut GError) -> String {
    // SAFETY: the caller's.
    unsafe {
        let message = if (*error).message.is_null() {
            String::from("no reason was given")
        } else {
            CStr::from_ptr((*error).message)
                .to_string_lossy()
                .into_owned()
        };
        (lib.g_error_free)(error);
        message
    }
}

// ---- The key ---------------------------------------------------------------

/// The schema keys are kept under: one text attribute, the name. The
/// strings it points to are returned with it and must outlive it.
fn schema() -> (Schema, [CString; 2]) {
    let names = [cs("io.github.mogambo_studio.mogambo"), cs("account")];
    let none = Attribute {
        name: core::ptr::null(),
        kind: 0,
    };
    let mut attributes = [none; 32];
    // SECRET_SCHEMA_ATTRIBUTE_STRING is 0.
    attributes[0] = Attribute {
        name: names[1].as_ptr(),
        kind: 0,
    };
    let schema = Schema {
        name: names[0].as_ptr(),
        flags: 0,
        attributes,
        reserved: 0,
        reserved_pointers: [NULL; 7],
    };
    (schema, names)
}

const END: *const c_char = core::ptr::null();

fn key(name: &str) -> Result<Option<String>, String> {
    let lib = lib()?;
    let (schema, names) = schema();
    let value = cs(name);
    // SAFETY: libsecret's documented call: attribute names and values in
    // pairs, ended by a null; the text it returns is copied and freed.
    unsafe {
        let mut error: *mut GError = core::ptr::null_mut();
        let found = (lib.secret_password_lookup_sync)(
            &schema,
            NULL,
            &mut error,
            names[1].as_ptr(),
            value.as_ptr(),
            END,
        );
        if !error.is_null() {
            return Err(format!(
                "the keyring would not read it: {}",
                taken(lib, error)
            ));
        }
        if found.is_null() {
            return Ok(None);
        }
        let text = CStr::from_ptr(found).to_string_lossy().into_owned();
        (lib.secret_password_free)(found);
        Ok(Some(text))
    }
}

fn keep(name: &str, key: &str) -> Result<(), String> {
    let lib = lib()?;
    let (schema, names) = schema();
    let value = cs(name);
    let label = cs("Mogambo assistant key");
    let collection = cs("default");
    let key = CString::new(key).map_err(|_| String::from("a key has no NUL in it"))?;
    // SAFETY: libsecret's documented call, as in `key`.
    unsafe {
        let mut error: *mut GError = core::ptr::null_mut();
        let kept = (lib.secret_password_store_sync)(
            &schema,
            collection.as_ptr(),
            label.as_ptr(),
            key.as_ptr(),
            NULL,
            &mut error,
            names[1].as_ptr(),
            value.as_ptr(),
            END,
        );
        if !error.is_null() {
            return Err(format!(
                "the keyring would not keep it: {}",
                taken(lib, error)
            ));
        }
        if kept == 0 {
            return Err(String::from("the keyring would not keep it"));
        }
    }
    Ok(())
}

fn forget(name: &str) -> Result<(), String> {
    let lib = lib()?;
    let (schema, names) = schema();
    let value = cs(name);
    // SAFETY: libsecret's documented call, as in `key`. It answers false
    // when nothing was kept, which is no error.
    unsafe {
        let mut error: *mut GError = core::ptr::null_mut();
        (lib.secret_password_clear_sync)(
            &schema,
            NULL,
            &mut error,
            names[1].as_ptr(),
            value.as_ptr(),
            END,
        );
        if !error.is_null() {
            return Err(format!(
                "the keyring would not forget it: {}",
                taken(lib, error)
            ));
        }
    }
    Ok(())
}

/// The person's key, if one is kept.
pub fn person_key() -> Result<Option<String>, String> {
    key(ACCOUNT)
}

/// Keeps the person's key, or forgets it if `key` is empty.
pub fn set_person_key(key: &str) -> Result<(), String> {
    if key.is_empty() {
        forget(ACCOUNT)
    } else {
        keep(ACCOUNT, key)
    }
}

// ---- The service ---------------------------------------------------------

/// Sends `body` to `url` with `key` and waits for the status and the
/// reply. Blocks: call it off the main thread.
pub fn request(url: &str, key: &str, body: &str) -> Result<(u16, String), String> {
    let lib = lib()?;
    // SAFETY: GLib's documented calls. The session works in a main context
    // of this thread's own, so nothing of it runs on the window's.
    unsafe {
        let context = (lib.g_main_context_new)();
        (lib.g_main_context_push_thread_default)(context);
        let reply = exchange(lib, url, key, body);
        (lib.g_main_context_pop_thread_default)(context);
        (lib.g_main_context_unref)(context);
        reply
    }
}

/// # Safety
/// The thread's default main context must be one of its own.
unsafe fn exchange(lib: &Lib, url: &str, key: &str, body: &str) -> Result<(u16, String), String> {
    let method = cs("POST");
    let address = CString::new(url).map_err(|_| String::from("the address has a NUL in it"))?;
    let key = CString::new(key).map_err(|_| String::from("the key has a NUL in it"))?;
    // SAFETY: libsoup 3's documented calls; the message and the session
    // are released on every path, and the reply's bytes copied first.
    unsafe {
        let message = (lib.soup_message_new)(method.as_ptr(), address.as_ptr());
        if message.is_null() {
            return Err(String::from("the address is not one"));
        }
        let session = (lib.soup_session_new)();
        // Replies to hard requests can take minutes.
        (lib.soup_session_set_timeout)(session, 900);
        let headers = (lib.soup_message_get_request_headers)(message);
        for (name, value) in HEADERS {
            let (name, value) = (cs(name), cs(value));
            (lib.soup_message_headers_append)(headers, name.as_ptr(), value.as_ptr());
        }
        let name = cs(KEY_HEADER);
        (lib.soup_message_headers_append)(headers, name.as_ptr(), key.as_ptr());
        let bytes = (lib.g_bytes_new)(body.as_ptr().cast(), body.len());
        // The content type is among the headers already.
        (lib.soup_message_set_request_body_from_bytes)(message, core::ptr::null(), bytes);
        (lib.g_bytes_unref)(bytes);
        let mut error: *mut GError = core::ptr::null_mut();
        let reply = (lib.soup_session_send_and_read)(session, message, NULL, &mut error);
        let out = if reply.is_null() {
            Err(if error.is_null() {
                String::from("the service could not be reached")
            } else {
                format!("the service could not be reached: {}", taken(lib, error))
            })
        } else {
            let mut length = 0usize;
            let data = (lib.g_bytes_get_data)(reply, &mut length);
            let text = if data.is_null() {
                String::new()
            } else {
                String::from_utf8_lossy(core::slice::from_raw_parts(data, length)).into_owned()
            };
            (lib.g_bytes_unref)(reply);
            Ok(((lib.soup_message_get_status)(message) as u16, text))
        };
        (lib.g_object_unref)(message);
        (lib.g_object_unref)(session);
        out
    }
}
