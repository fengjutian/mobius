//! The clipboard of the system.
//!
//! Copying puts the text into the clipboard of the system, so that it can be
//! pasted into another program; pasting takes the text from there.
//!
//! The clipboard of Windows belongs to the thread that has it open, and only
//! one thread can have it open at a time. So the calls are made on the thread
//! of the window, they are quick, and when another program is holding the
//! clipboard the editor says so instead of waiting for it.

use mobius_ui::clipboard::{ClipboardFormat, ClipboardOffer, ClipboardOperation, ClipboardState};

const TEXT_MIME: &str = "text/plain;charset=utf-8";

static CLIPBOARD_STATE: std::sync::LazyLock<std::sync::Mutex<ClipboardState<()>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(ClipboardState::default()));

/// The format of the clipboard that holds text.
///
/// This is the `CF_UNICODETEXT` of Windows. It is written down here so that
/// the whole of `Win32_System_Ole` is not pulled in for one number.
#[cfg(windows)]
const CF_UNICODETEXT: u32 = 13;

/// The clipboard of the editor, for the systems that have no clipboard of
/// their own.
#[cfg(not(windows))]
static THE_CLIPBOARD: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Puts `text` into the clipboard of the system.
///
/// The text of Windows is UTF-16, so the text is turned into that here.
pub fn set_text(text: &str) -> Result<(), String> {
    #[cfg(windows)]
    let result = windows_clipboard::set_text(text);
    #[cfg(not(windows))]
    let result = {
        let mut clipboard = THE_CLIPBOARD
            .lock()
            .map_err(|_| "剪贴板被锁住了".to_owned())?;
        *clipboard = Some(text.to_owned());
        Ok(())
    };
    if result.is_ok() {
        remember(text, ClipboardOperation::Copy);
    }
    result
}

/// The text of the clipboard of the system.
///
/// `None` means that there is no text on the clipboard: there may be a
/// picture there, or nothing at all.
///
/// The line breaks of Windows come back as they were written there, so the
/// caller has to say what to do with them.
pub fn text() -> Result<Option<String>, String> {
    #[cfg(windows)]
    let result = windows_clipboard::text();
    #[cfg(not(windows))]
    let result = {
        let clipboard = THE_CLIPBOARD
            .lock()
            .map_err(|_| "剪贴板被锁住了".to_owned())?;
        Ok(clipboard.clone())
    };
    if let Ok(Some(text)) = &result
        && let Ok(mut state) = CLIPBOARD_STATE.lock()
    {
        let request = state.request_paste([TEXT_MIME.to_owned()]);
        let offer = offer(text, ClipboardOperation::Copy);
        state.resolve_paste(request.token, Ok(offer), &[TEXT_MIME]);
        state.commit_preview();
    }
    result
}

fn offer(text: &str, operation: ClipboardOperation) -> ClipboardOffer<()> {
    ClipboardOffer::new(
        None,
        operation,
        [ClipboardFormat {
            mime: TEXT_MIME.to_owned(),
            data: text.as_bytes().to_vec(),
        }],
    )
}

fn remember(text: &str, operation: ClipboardOperation) {
    if let Ok(mut state) = CLIPBOARD_STATE.lock() {
        state.write(offer(text, operation));
    }
}

/// The clipboard of Windows.
#[cfg(windows)]
mod windows_clipboard {
    use std::mem::size_of;

    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

    use super::CF_UNICODETEXT;

    /// Puts the text into the clipboard of Windows.
    pub fn set_text(text: &str) -> Result<(), String> {
        // The clipboard of Windows wants UTF-16 with a zero at the end.
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        wide.push(0);
        let bytes = wide.len() * size_of::<u16>();

        unsafe {
            open().map_err(|error| format!("打不开剪贴板：{error}"))?;
            let result = put_the_text_into_it(&wide, bytes);
            // The clipboard is closed either way: the window has to answer
            // again even when the text did not go in.
            let _ = CloseClipboard();
            result
        }
    }

    /// The text of the clipboard of Windows.
    pub fn text() -> Result<Option<String>, String> {
        unsafe {
            open().map_err(|error| format!("打不开剪贴板：{error}"))?;
            let result = read_the_text_out_of_it();
            let _ = CloseClipboard();
            result
        }
    }

    /// Opens the clipboard of Windows.
    ///
    /// No window owns it: the editor does not need one, and a window that
    /// owns the clipboard has to close it before the window goes away.
    unsafe fn open() -> windows::core::Result<()> {
        let mut last_error = None;
        for attempt in 0..20 {
            match unsafe { OpenClipboard(HWND(std::ptr::null_mut())) } {
                Ok(()) => return Ok(()),
                Err(error) => last_error = Some(error),
            }
            if attempt + 1 < 20 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        Err(last_error.expect("the clipboard open loop always runs"))
    }

    /// Puts the text into the clipboard that is open.
    ///
    /// # Safety
    ///
    /// The clipboard has to be open.
    unsafe fn put_the_text_into_it(wide: &[u16], bytes: usize) -> Result<(), String> {
        // The clipboard has to be emptied before the new text goes in.
        unsafe { EmptyClipboard() }.map_err(|error| format!("清空剪贴板失败：{error}"))?;
        let block = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) }
            .map_err(|error| format!("剪贴板没有内存：{error}"))?;
        let target = unsafe { GlobalLock(block) } as *mut u16;
        if target.is_null() {
            let _ = unsafe { GlobalFree(block) };
            return Err("剪贴板的内存拿不到".to_owned());
        }
        unsafe { std::ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len()) };
        let _ = unsafe { GlobalUnlock(block) };
        match unsafe { SetClipboardData(CF_UNICODETEXT, HANDLE(block.0)) } {
            Ok(_) => {
                // The system has the memory now: it belongs to the clipboard.
                Ok(())
            }
            Err(error) => {
                // The system did not take the memory, so it is still ours.
                let _ = unsafe { GlobalFree(block) };
                Err(format!("写不进剪贴板：{error}"))
            }
        }
    }

    /// Reads the text out of the clipboard that is open.
    ///
    /// # Safety
    ///
    /// The clipboard has to be open.
    unsafe fn read_the_text_out_of_it() -> Result<Option<String>, String> {
        // The clipboard does not hold text: the format is not there.
        let data = match unsafe { GetClipboardData(CF_UNICODETEXT) } {
            Ok(data) => data,
            Err(_) => return Ok(None),
        };
        let pointer = unsafe { GlobalLock(HGLOBAL(data.0)) } as *const u16;
        if pointer.is_null() {
            return Ok(None);
        }
        let mut length = 0usize;
        while unsafe { *pointer.add(length) } != 0 {
            length += 1;
        }
        let text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(pointer, length) });
        let _ = unsafe { GlobalUnlock(HGLOBAL(data.0)) };
        Ok(Some(text))
    }
}

/// The clipboard of the system belongs to the whole machine, so the checks
/// that use it wait for each other.
///
/// The tests of the crate run in threads of their own, and the clipboard of
/// the machine is one place: two checks that write to it would read each
/// other's text.
#[cfg(test)]
pub(crate) fn the_clipboard_of_the_machine() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_comes_back_where_it_went() {
        let _guard = the_clipboard_of_the_machine();
        set_text("hello 中文").expect("the text goes in");
        assert_eq!(
            text().expect("the clipboard answers").as_deref(),
            Some("hello 中文")
        );
    }

    #[test]
    fn an_empty_text_is_still_text() {
        let _guard = the_clipboard_of_the_machine();
        set_text("").expect("the text goes in");
        assert_eq!(text().expect("the clipboard answers").as_deref(), Some(""));
    }
}
