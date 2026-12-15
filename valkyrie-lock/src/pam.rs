//! Just enough of the PAM interface to check one password.

use std::ffi::{c_char, c_int, c_void, CStr, CString};

const SUCCESS: c_int = 0;
const BUF_ERR: c_int = 5;
const NEW_AUTHTOK_REQD: c_int = 12;
const CONV_ERR: c_int = 19;
const PROMPT_ECHO_OFF: c_int = 1;

#[repr(C)]
struct Message {
    style: c_int,
    text: *const c_char,
}

#[repr(C)]
struct Response {
    text: *mut c_char,
    retcode: c_int,
}

#[repr(C)]
struct Conversation {
    function: unsafe extern "C" fn(c_int, *mut *const Message, *mut *mut Response, *mut c_void) -> c_int,
    data: *mut c_void,
}

#[link(name = "pam")]
extern "C" {
    fn pam_start(
        service: *const c_char,
        user: *const c_char,
        conversation: *const Conversation,
        handle: *mut *mut c_void,
    ) -> c_int;
    fn pam_authenticate(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_acct_mgmt(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
}

extern "C" {
    fn calloc(count: usize, size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
    fn strdup(text: *const c_char) -> *mut c_char;
}

/// PAM asks its questions here. Hidden prompts get the password, everything else nothing.
/// PAM frees the replies, so they have to come from the C allocator.
unsafe extern "C" fn converse(
    count: c_int,
    messages: *mut *const Message,
    responses: *mut *mut Response,
    data: *mut c_void,
) -> c_int {
    if count <= 0 || count > 32 || messages.is_null() || responses.is_null() || data.is_null() {
        return CONV_ERR;
    }
    let replies = calloc(count as usize, std::mem::size_of::<Response>()) as *mut Response;
    if replies.is_null() {
        return BUF_ERR;
    }
    let password = CStr::from_ptr(data as *const c_char);
    for index in 0..count as usize {
        let message = *messages.add(index);
        if !message.is_null() && (*message).style == PROMPT_ECHO_OFF {
            let copy = strdup(password.as_ptr());
            if copy.is_null() {
                for prev in 0..index {
                    let text = (*replies.add(prev)).text;
                    if !text.is_null() {
                        let mut p = text as *mut u8;
                        while *p != 0 {
                            std::ptr::write_volatile(p, 0);
                            p = p.add(1);
                        }
                        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
                        free(text as *mut c_void);
                    }
                }
                free(replies as *mut c_void);
                return BUF_ERR;
            }
            (*replies.add(index)).text = copy;
        }
    }
    *responses = replies;
    SUCCESS
}

/// Ask the PAM service whether this user is who they say and whether their account is allowed.
/// Blocks, sometimes for seconds.
pub fn authenticate(service: &str, user: &str, password: &CStr) -> bool {
    let (Ok(service), Ok(user)) = (CString::new(service), CString::new(user)) else { return false };
    let conversation = Conversation { function: converse, data: password.as_ptr() as *mut c_void };
    let mut handle = std::ptr::null_mut();
    // SAFETY: every pointer outlives the pam_start..pam_end pair, which is all in this call.
    unsafe {
        if pam_start(service.as_ptr(), user.as_ptr(), &conversation, &mut handle) != SUCCESS {
            return false;
        }
        let auth = pam_authenticate(handle, 0);
        let (status, ok) = if auth == SUCCESS {
            let acct = pam_acct_mgmt(handle, 0);
            (acct, acct == SUCCESS || acct == NEW_AUTHTOK_REQD)
        } else {
            (auth, false)
        };
        pam_end(handle, status);
        ok
    }
}
