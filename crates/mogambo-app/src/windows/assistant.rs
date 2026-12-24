//! The assistant's key and its service on Windows, reached through the
//! system (record 0018).
//!
//! The key is kept by Credential Manager and asked for in the system's own
//! credential prompt; it is read here only to put it on a request, and
//! never given to the page. Requests go through WinHTTP, so encryption and
//! certificate checks are the system's.

use core::ffi::c_void;

use crate::assistant::{ACCOUNT, HEADERS, KEY_HEADER, System};

type P = *mut c_void;
const NULL: P = core::ptr::null_mut();

/// What Windows gives the assistant.
pub const SYSTEM: System = System {
    key,
    keep,
    forget,
    request,
};

// ---- The key ---------------------------------------------------------------

#[repr(C)]
struct FileTime {
    low: u32,
    high: u32,
}

/// `CREDENTIALW`, as `wincred.h` lays it out.
#[repr(C)]
struct Credential {
    flags: u32,
    kind: u32,
    target: *const u16,
    comment: *const u16,
    last_written: FileTime,
    blob_size: u32,
    blob: *const u8,
    persist: u32,
    attribute_count: u32,
    attributes: P,
    target_alias: *const u16,
    user_name: *const u16,
}

/// `CREDUI_INFOW`.
#[repr(C)]
struct PromptInfo {
    size: u32,
    parent: P,
    message: *const u16,
    caption: *const u16,
    banner: P,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn CredWriteW(credential: *const Credential, flags: u32) -> i32;
    fn CredReadW(
        target: *const u16,
        kind: u32,
        flags: u32,
        credential: *mut *mut Credential,
    ) -> i32;
    fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
    fn CredFree(buffer: P);
}

#[link(name = "credui")]
unsafe extern "system" {
    fn CredUIPromptForCredentialsW(
        info: *const PromptInfo,
        target: *const u16,
        reserved: P,
        auth_error: u32,
        user: *mut u16,
        user_len: u32,
        password: *mut u16,
        password_len: u32,
        save: *mut i32,
        flags: u32,
    ) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLastError() -> u32;
}

const CRED_TYPE_GENERIC: u32 = 1;
const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;
const ERROR_NOT_FOUND: u32 = 1168;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(core::iter::once(0)).collect()
}

/// The name Credential Manager files a key under.
fn target(name: &str) -> Vec<u16> {
    wide(&format!("io.github.mogambo-studio.mogambo/{name}"))
}

fn key(name: &str) -> Result<Option<String>, String> {
    let target = target(name);
    // SAFETY: CredReadW's documented use; the credential it returns is
    // read while it lives and freed with CredFree.
    unsafe {
        let mut found: *mut Credential = core::ptr::null_mut();
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) == 0 {
            return match GetLastError() {
                ERROR_NOT_FOUND => Ok(None),
                code => Err(format!(
                    "Credential Manager would not read it (error {code})"
                )),
            };
        }
        let c = &*found;
        let bytes = if c.blob.is_null() {
            Vec::new()
        } else {
            core::slice::from_raw_parts(c.blob, c.blob_size as usize).to_vec()
        };
        CredFree(found as P);
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| String::from("what Credential Manager keeps there is not text"))
    }
}

fn keep(name: &str, key: &str) -> Result<(), String> {
    let target = target(name);
    let user = wide("Mogambo");
    let credential = Credential {
        flags: 0,
        kind: CRED_TYPE_GENERIC,
        target: target.as_ptr(),
        comment: core::ptr::null(),
        last_written: FileTime { low: 0, high: 0 },
        blob_size: key.len() as u32,
        blob: key.as_ptr(),
        persist: CRED_PERSIST_LOCAL_MACHINE,
        attribute_count: 0,
        attributes: NULL,
        target_alias: core::ptr::null(),
        user_name: user.as_ptr(),
    };
    // SAFETY: CredWriteW copies what the structure points to, all of which
    // lives until it returns.
    unsafe {
        if CredWriteW(&credential, 0) == 0 {
            return Err(format!(
                "Credential Manager would not keep it (error {})",
                GetLastError()
            ));
        }
    }
    Ok(())
}

fn forget(name: &str) -> Result<(), String> {
    let target = target(name);
    // SAFETY: CredDeleteW with a null-terminated name.
    unsafe {
        if CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) == 0 {
            return match GetLastError() {
                ERROR_NOT_FOUND => Ok(()),
                code => Err(format!(
                    "Credential Manager would not forget it (error {code})"
                )),
            };
        }
    }
    Ok(())
}

/// Asks the person for the key in the system's credential prompt and keeps
/// it. Returns what to tell them. Runs a modal dialog: never call it with
/// the shell's state borrowed.
pub fn ask_for_key(window: P) -> String {
    const GENERIC_CREDENTIALS: u32 = 0x4_0000;
    const ALWAYS_SHOW_UI: u32 = 0x80;
    const DO_NOT_PERSIST: u32 = 0x2;
    const EXCLUDE_CERTIFICATES: u32 = 0x8;
    const KEEP_USERNAME: u32 = 0x10_0000;
    let message = wide(
        "Paste the API key of your account with the assistant's service as the password. It \
         is kept in Credential Manager and used only to send what you write in the assistant \
         panel, with the document, to that service. Leave it empty to remove a key.",
    );
    let caption = wide("Assistant key");
    let info = PromptInfo {
        size: core::mem::size_of::<PromptInfo>() as u32,
        parent: window,
        message: message.as_ptr(),
        caption: caption.as_ptr(),
        banner: NULL,
    };
    let target = target(ACCOUNT);
    // The lengths the prompt allows, and a terminator.
    let mut user = [0u16; 514];
    for (to, from) in user.iter_mut().zip("API key".encode_utf16()) {
        *to = from;
    }
    let mut password = [0u16; 257];
    let mut save = 0i32;
    // SAFETY: the prompt writes at most the lengths given into buffers
    // that live until it returns.
    let answer = unsafe {
        CredUIPromptForCredentialsW(
            &info,
            target.as_ptr(),
            NULL,
            0,
            user.as_mut_ptr(),
            user.len() as u32,
            password.as_mut_ptr(),
            password.len() as u32,
            &mut save,
            GENERIC_CREDENTIALS
                | ALWAYS_SHOW_UI
                | DO_NOT_PERSIST
                | EXCLUDE_CERTIFICATES
                | KEEP_USERNAME,
        )
    };
    let end = password
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(password.len());
    let typed = String::from_utf16_lossy(&password[..end]);
    // The typed key does not linger in the buffer.
    for c in &mut password {
        // SAFETY: a write to a live element, kept from being optimised away.
        unsafe { core::ptr::write_volatile(c, 0) };
    }
    if answer != 0 {
        return String::from("The key was left as it was.");
    }
    let typed = typed.trim();
    if typed.is_empty() {
        match forget(ACCOUNT) {
            Ok(()) => String::from("The key was removed from Credential Manager."),
            Err(why) => format!("The key could not be removed: {why}."),
        }
    } else {
        match keep(ACCOUNT, typed) {
            Ok(()) => String::from("The key is in Credential Manager."),
            Err(why) => format!("The key could not be kept: {why}."),
        }
    }
}

// ---- The service ---------------------------------------------------------

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> P;
    fn WinHttpSetTimeouts(handle: P, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpConnect(session: P, host: *const u16, port: u16, reserved: u32) -> P;
    fn WinHttpOpenRequest(
        connection: P,
        verb: *const u16,
        path: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> P;
    fn WinHttpSendRequest(
        request: P,
        headers: *const u16,
        headers_len: u32,
        body: *const c_void,
        body_len: u32,
        total_len: u32,
        context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(request: P, reserved: P) -> i32;
    fn WinHttpQueryHeaders(
        request: P,
        level: u32,
        name: *const u16,
        buffer: P,
        len: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpReadData(request: P, buffer: P, len: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(handle: P) -> i32;
}

/// A WinHTTP handle, closed when dropped.
struct Handle(P);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle WinHTTP gave, closed once.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

/// The host, port and path of an `https://` address.
fn parts(url: &str) -> Result<(&str, u16, &str), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| String::from("the address is not an https one"))?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (
            host,
            port.parse()
                .map_err(|_| String::from("the address's port is not a number"))?,
        ),
        None => (authority, 443),
    };
    if host.is_empty() {
        return Err(String::from("the address names no host"));
    }
    Ok((host, port, path))
}

/// Sends `body` to `url` with `key` and waits for the status and the
/// reply. Blocks: call it off the window's thread.
pub fn request(url: &str, key: &str, body: &str) -> Result<(u16, String), String> {
    const AUTOMATIC_PROXY: u32 = 4;
    const SECURE: u32 = 0x0080_0000;
    const STATUS_CODE_AS_NUMBER: u32 = 19 | 0x2000_0000;
    let (host, port, path) = parts(url)?;
    let failed = |what: &str| {
        // SAFETY: reads the calling thread's last error.
        let code = unsafe { GetLastError() };
        format!("{what} (Windows error {code})")
    };
    let mut headers = String::new();
    for (name, value) in HEADERS.iter().copied().chain([(KEY_HEADER, key)]) {
        headers.push_str(name);
        headers.push_str(": ");
        headers.push_str(value);
        headers.push_str("\r\n");
    }
    let (agent, host, verb, path, headers) = (
        wide("Mogambo"),
        wide(host),
        wide("POST"),
        wide(path),
        wide(&headers),
    );
    let length = u32::try_from(body.len()).map_err(|_| String::from("the request is too long"))?;
    // SAFETY: WinHTTP's documented calls, in order, with strings and
    // buffers that outlive each call; every handle is closed by its guard.
    unsafe {
        let session = WinHttpOpen(
            agent.as_ptr(),
            AUTOMATIC_PROXY,
            core::ptr::null(),
            core::ptr::null(),
            0,
        );
        if session.is_null() {
            return Err(failed("the system's networking would not start"));
        }
        let session = Handle(session);
        // Replies to hard requests can take minutes.
        WinHttpSetTimeouts(session.0, 30_000, 30_000, 120_000, 900_000);
        let connection = WinHttpConnect(session.0, host.as_ptr(), port, 0);
        if connection.is_null() {
            return Err(failed("the service's address was refused"));
        }
        let connection = Handle(connection);
        let request = WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            core::ptr::null(),
            core::ptr::null(),
            core::ptr::null(),
            SECURE,
        );
        if request.is_null() {
            return Err(failed("the request could not be made"));
        }
        let request = Handle(request);
        if WinHttpSendRequest(
            request.0,
            headers.as_ptr(),
            u32::MAX,
            body.as_ptr().cast(),
            length,
            length,
            0,
        ) == 0
        {
            return Err(failed("the service could not be reached"));
        }
        if WinHttpReceiveResponse(request.0, NULL) == 0 {
            return Err(failed("the service did not answer"));
        }
        let mut status = 0u32;
        let mut size = core::mem::size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            STATUS_CODE_AS_NUMBER,
            core::ptr::null(),
            (&raw mut status).cast(),
            &mut size,
            core::ptr::null_mut(),
        ) == 0
        {
            return Err(failed("the answer had no status"));
        }
        let mut reply = Vec::new();
        let mut buffer = vec![0u8; 16 * 1024];
        loop {
            let mut read = 0u32;
            if WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            ) == 0
            {
                return Err(failed("the answer broke off"));
            }
            if read == 0 {
                break;
            }
            reply.extend_from_slice(&buffer[..read as usize]);
        }
        Ok((status as u16, String::from_utf8_lossy(&reply).into_owned()))
    }
}

/// The person's key, if one is kept.
pub fn person_key() -> Result<Option<String>, String> {
    key(ACCOUNT)
}
