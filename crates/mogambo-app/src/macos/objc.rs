//! The Objective-C runtime, reached directly: just enough to send
//! messages, make strings and define the few classes the shell needs.
//!
//! Every message is sent through `objc_msgSend` cast to the exact
//! signature of the method called, as the arm64 calling convention
//! requires. The helpers below are generic over argument and return
//! types for that reason; each call site names the types it expects.

use core::ffi::{c_char, c_void};
use std::ffi::{CStr, CString};

/// An Objective-C object pointer.
pub type Id = *mut c_void;
/// A selector.
pub type Sel = *const c_void;
/// A class.
pub type Class = *mut c_void;
/// `nil`.
pub const NIL: Id = core::ptr::null_mut();
/// `YES` and `NO`, as Objective-C's `BOOL` on Apple platforms.
pub const YES: bool = true;
pub const NO: bool = false;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Class;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    fn objc_allocateClassPair(superclass: Class, name: *const c_char, extra: usize) -> Class;
    fn objc_registerClassPair(class: Class);
    fn class_addMethod(class: Class, sel: Sel, imp: *const c_void, types: *const c_char) -> bool;
    fn class_addProtocol(class: Class, protocol: *const c_void) -> bool;
    fn objc_getProtocol(name: *const c_char) -> *const c_void;
}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {}
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}
#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

/// A rectangle, as AppKit's `NSRect` (`CGRect`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The class called `name`.
pub fn class(name: &str) -> Class {
    let c = CString::new(name).expect("no NUL in a class name");
    // SAFETY: a valid C string; the runtime returns null for unknown names.
    let k = unsafe { objc_getClass(c.as_ptr()) };
    assert!(!k.is_null(), "no Objective-C class {name}");
    k
}

/// The selector called `name`.
pub fn sel(name: &str) -> Sel {
    let c = CString::new(name).expect("no NUL in a selector");
    // SAFETY: a valid C string; selectors are registered for the process.
    unsafe { sel_registerName(c.as_ptr()) }
}

macro_rules! sender {
    ($name:ident $(, $arg:ident : $ty:ident)*) => {
        /// Sends a message with this many arguments, cast to the exact
        /// signature.
        ///
        /// # Safety
        /// `obj` must accept `selector` with exactly these argument and
        /// return types.
        #[allow(clippy::too_many_arguments, dead_code)]
        pub unsafe fn $name<R, $($ty),*>(obj: Id, selector: &str $(, $arg: $ty)*) -> R {
            let f: unsafe extern "C" fn(Id, Sel $(, $ty)*) -> R =
                unsafe { core::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
            unsafe { f(obj, sel(selector) $(, $arg)*) }
        }
    };
}

sender!(send0);
sender!(send1, a: A);
sender!(send2, a: A, b: B);
sender!(send3, a: A, b: B, c: C);
sender!(send4, a: A, b: B, c: C, d: D);

/// `[[name alloc] init]`-free shorthand: `[name new]`.
pub fn new(name: &str) -> Id {
    // SAFETY: `new` takes no arguments and returns an object.
    unsafe { send0(class(name) as Id, "new") }
}

/// An `NSString` holding `s`.
pub fn ns_string(s: &str) -> Id {
    // SAFETY: the bytes and length describe a valid UTF-8 buffer, which
    // NSString copies.
    unsafe {
        let alloc: Id = send0(class("NSString") as Id, "alloc");
        let string: Id = send3(
            alloc,
            "initWithBytes:length:encoding:",
            s.as_ptr() as *const c_void,
            s.len(),
            4usize, // NSUTF8StringEncoding
        );
        send0(string, "autorelease")
    }
}

/// The text of an `NSString`, or empty for `nil`.
pub fn rust_string(s: Id) -> String {
    if s.is_null() {
        return String::new();
    }
    // SAFETY: `UTF8String` returns a NUL-terminated buffer owned by `s`,
    // copied here before `s` can go away.
    unsafe {
        let p: *const c_char = send0(s, "UTF8String");
        if p.is_null() {
            return String::new();
        }
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

/// An `NSData` holding a copy of `bytes`.
pub fn ns_data(bytes: &[u8]) -> Id {
    // SAFETY: NSData copies the buffer.
    unsafe {
        send2(
            class("NSData") as Id,
            "dataWithBytes:length:",
            bytes.as_ptr() as *const c_void,
            bytes.len(),
        )
    }
}

/// Defines a subclass of `NSObject` called `name` with the given methods,
/// each `(selector, implementation, type encoding)`, adopting `protocols`
/// where the runtime knows them.
pub fn define_class(
    name: &str,
    methods: &[(&str, *const c_void, &str)],
    protocols: &[&str],
) -> Class {
    let c = CString::new(name).expect("no NUL in a class name");
    // SAFETY: a new class pair is made once, given methods with matching
    // encodings, then registered before any instance exists.
    unsafe {
        let k = objc_allocateClassPair(class("NSObject"), c.as_ptr(), 0);
        assert!(!k.is_null(), "class {name} already exists");
        for &(selector, imp, types) in methods {
            let t = CString::new(types).expect("no NUL in a type encoding");
            class_addMethod(k, sel(selector), imp, t.as_ptr());
        }
        for p in protocols {
            let pn = CString::new(*p).expect("no NUL in a protocol name");
            let proto = objc_getProtocol(pn.as_ptr());
            if !proto.is_null() {
                class_addProtocol(k, proto);
            }
        }
        objc_registerClassPair(k);
        k
    }
}
