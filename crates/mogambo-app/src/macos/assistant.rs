//! The assistant's key and its service, reached through the system
//! (record 0018).
//!
//! The key is kept by Keychain Services and asked for in a secure field
//! of AppKit's own; it is read here only to put it on a request, and never
//! given to the page. Requests go through `NSURLSession`, so encryption
//! and certificate checks are the system's. Replies arrive on the main
//! thread through a delegate, which hands them to the application.

use core::ffi::c_void;
use std::cell::RefCell;

use super::objc::{
    Id, NIL, Rect, Sel, class, define_class, new, ns_data, ns_string, rust_string, send0, send1,
    send2, send3,
};
use crate::assistant::{HEADERS, KEY_HEADER, URL};

/// What the keychain files the key under.
const SERVICE: &str = "io.github.mogambo-studio.mogambo";
const ACCOUNT: &str = "assistant-key";

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecClass: Id;
    static kSecClassGenericPassword: Id;
    static kSecAttrService: Id;
    static kSecAttrAccount: Id;
    static kSecValueData: Id;
    static kSecReturnData: Id;
    static kSecMatchLimit: Id;
    static kSecMatchLimitOne: Id;
    fn SecItemCopyMatching(query: Id, result: *mut Id) -> i32;
    fn SecItemAdd(attributes: Id, result: *mut Id) -> i32;
    fn SecItemDelete(query: Id) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: Id;
    fn CFRelease(object: Id);
}

/// A dictionary naming the key's item in the keychain.
///
/// # Safety
/// Main thread, inside an autorelease pool, as all of the shell is.
unsafe fn item() -> Id {
    unsafe {
        let d: Id = new("NSMutableDictionary");
        send2::<(), Id, Id>(d, "setObject:forKey:", kSecClassGenericPassword, kSecClass);
        send2::<(), Id, Id>(d, "setObject:forKey:", ns_string(SERVICE), kSecAttrService);
        send2::<(), Id, Id>(d, "setObject:forKey:", ns_string(ACCOUNT), kSecAttrAccount);
        send0::<Id>(d, "autorelease")
    }
}

/// The key the keychain holds, if any.
fn key() -> Option<String> {
    // SAFETY: Keychain Services' documented calls; the result is a CFData
    // this owns and releases.
    unsafe {
        let query = item();
        send2::<(), Id, Id>(query, "setObject:forKey:", kCFBooleanTrue, kSecReturnData);
        send2::<(), Id, Id>(
            query,
            "setObject:forKey:",
            kSecMatchLimitOne,
            kSecMatchLimit,
        );
        let mut found: Id = NIL;
        if SecItemCopyMatching(query, &mut found) != 0 || found.is_null() {
            return None;
        }
        let bytes: *const u8 = send0(found, "bytes");
        let len: usize = send0(found, "length");
        let key = String::from_utf8(std::slice::from_raw_parts(bytes, len).to_vec()).ok();
        CFRelease(found);
        key.filter(|k| !k.is_empty())
    }
}

/// Keeps `key` in the keychain, in place of any there; empty removes it.
fn keep(key: &str) -> bool {
    // SAFETY: Keychain Services' documented calls.
    unsafe {
        SecItemDelete(item());
        if key.is_empty() {
            return true;
        }
        let attributes = item();
        send2::<(), Id, Id>(
            attributes,
            "setObject:forKey:",
            ns_data(key.as_bytes()),
            kSecValueData,
        );
        SecItemAdd(attributes, core::ptr::null_mut()) == 0
    }
}

/// Asks the person for the key in a secure field and keeps it. Returns
/// what to tell them. Runs a modal panel: never call it with the shell's
/// state borrowed.
pub fn ask_for_key() -> String {
    // SAFETY: NSAlert and NSSecureTextField's documented methods.
    let (button, typed) = unsafe {
        let alert: Id = new("NSAlert");
        send1::<(), Id>(alert, "setMessageText:", ns_string("Assistant key"));
        send1::<(), Id>(
            alert,
            "setInformativeText:",
            ns_string(
                "Paste the API key of your account with the assistant's service. It is kept in \
                 your keychain and used only to send what you write in the assistant panel, with \
                 the document, to that service. Leave it empty to remove a key.",
            ),
        );
        send1::<Id, Id>(alert, "addButtonWithTitle:", ns_string("Save"));
        send1::<Id, Id>(alert, "addButtonWithTitle:", ns_string("Cancel"));
        let field: Id = send0(class("NSSecureTextField") as Id, "alloc");
        let field: Id = send1(
            field,
            "initWithFrame:",
            Rect {
                x: 0.0,
                y: 0.0,
                w: 320.0,
                h: 24.0,
            },
        );
        send1::<(), Id>(alert, "setAccessoryView:", field);
        let window: Id = send0(alert, "window");
        send1::<(), Id>(window, "setInitialFirstResponder:", field);
        // NSAlertFirstButtonReturn is 1000.
        let button: isize = send0(alert, "runModal");
        let typed = rust_string(send0(field, "stringValue"));
        (button, typed)
    };
    if button != 1000 {
        return String::from("The key was left as it was.");
    }
    let typed = typed.trim();
    match (keep(typed), typed.is_empty()) {
        (true, true) => String::from("The key was removed from your keychain."),
        (true, false) => String::from("The key is in your keychain."),
        (false, _) => String::from("The keychain would not keep the key."),
    }
}

/// What to do with a reply: its status and body, or why none came.
type Done = Box<dyn FnOnce(Result<(u16, String), String>)>;

thread_local! {
    /// The reply being received, and what to do with it when it ends: one
    /// request is under way at a time.
    static REPLY: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static DONE: RefCell<Option<Done>> =
        const { RefCell::new(None) };
    static DELEGATE: RefCell<Id> = const { RefCell::new(NIL) };
}

extern "C" fn did_receive_data(_: Id, _: Sel, _: Id, _: Id, data: Id) {
    // SAFETY: `data` is an NSData, valid for this call.
    let part = unsafe {
        let bytes: *const u8 = send0(data, "bytes");
        let len: usize = send0(data, "length");
        if bytes.is_null() || len == 0 {
            return;
        }
        std::slice::from_raw_parts(bytes, len).to_vec()
    };
    REPLY.with(|r| r.borrow_mut().extend_from_slice(&part));
}

extern "C" fn did_complete(_: Id, _: Sel, session: Id, task: Id, error: Id) {
    // SAFETY: `task` is an NSURLSessionTask and `error` an NSError or nil.
    let result = unsafe {
        send0::<()>(session, "finishTasksAndInvalidate");
        if error.is_null() {
            let response: Id = send0(task, "response");
            let status: isize = if response.is_null() {
                0
            } else {
                send0(response, "statusCode")
            };
            let body = REPLY.with(|r| std::mem::take(&mut *r.borrow_mut()));
            Ok((status as u16, String::from_utf8_lossy(&body).into_owned()))
        } else {
            REPLY.with(|r| r.borrow_mut().clear());
            Err(rust_string(send0(error, "localizedDescription")))
        }
    };
    if let Some(done) = DONE.with(|d| d.borrow_mut().take()) {
        done(result);
    }
}

/// Sends `body` to the assistant's service with the person's key and calls
/// `done` on the main thread with the status and reply, or why none came.
pub fn send(body: &str, done: impl FnOnce(Result<(u16, String), String>) + 'static) {
    let Some(key) = key() else {
        done(Err(String::from(
            "no key is set yet. Choose Key… above to set one",
        )));
        return;
    };
    REPLY.with(|r| r.borrow_mut().clear());
    DONE.with(|d| *d.borrow_mut() = Some(Box::new(done)));
    // SAFETY: Foundation's documented methods, on the main thread; the
    // session keeps its delegate until it is invalidated on completion.
    unsafe {
        let delegate = DELEGATE.with(|d| {
            let mut d = d.borrow_mut();
            if d.is_null() {
                let k = define_class(
                    "MogamboFetch",
                    &[
                        (
                            "URLSession:dataTask:didReceiveData:",
                            did_receive_data as *const c_void,
                            "v@:@@@",
                        ),
                        (
                            "URLSession:task:didCompleteWithError:",
                            did_complete as *const c_void,
                            "v@:@@@",
                        ),
                    ],
                    &["NSURLSessionDataDelegate"],
                );
                *d = send0(k as Id, "new");
            }
            *d
        });
        let url: Id = send1(class("NSURL") as Id, "URLWithString:", ns_string(URL));
        let request: Id = send1(class("NSMutableURLRequest") as Id, "requestWithURL:", url);
        send1::<(), Id>(request, "setHTTPMethod:", ns_string("POST"));
        // Replies to hard requests can take minutes.
        send1::<(), f64>(request, "setTimeoutInterval:", 900.0);
        for (name, value) in HEADERS {
            send2::<(), Id, Id>(
                request,
                "setValue:forHTTPHeaderField:",
                ns_string(value),
                ns_string(name),
            );
        }
        send2::<(), Id, Id>(
            request,
            "setValue:forHTTPHeaderField:",
            ns_string(&key),
            ns_string(KEY_HEADER),
        );
        send1::<(), Id>(request, "setHTTPBody:", ns_data(body.as_bytes()));
        // No cache, cookies or stored credentials of the session's own.
        let config: Id = send0(
            class("NSURLSessionConfiguration") as Id,
            "ephemeralSessionConfiguration",
        );
        let queue: Id = send0(class("NSOperationQueue") as Id, "mainQueue");
        let session: Id = send3(
            class("NSURLSession") as Id,
            "sessionWithConfiguration:delegate:delegateQueue:",
            config,
            delegate,
            queue,
        );
        let task: Id = send1(session, "dataTaskWithRequest:", request);
        send0::<()>(task, "resume");
    }
}
