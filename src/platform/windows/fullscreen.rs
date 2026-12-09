//! Windows-specific z-order adjustment for borderless fullscreen.

use std::{ffi::c_void, io};

use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

type Hwnd = *mut c_void;

const HWND_NOTOPMOST: Hwnd = (-2_isize) as Hwnd;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOACTIVATE: u32 = 0x0010;

#[link(name = "user32")]
unsafe extern "system" {
    fn SetWindowPos(
        hwnd: Hwnd,
        hwnd_insert_after: Hwnd,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
}

/// Keeps a fullscreen window in the normal z-order band while winit hides the taskbar.
pub(crate) fn keep_below_topmost(window: &Window) -> io::Result<()> {
    let handle = window
        .window_handle()
        .map_err(|error| io::Error::other(error.to_string()))?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err(io::Error::other("window does not have a Win32 handle"));
    };

    let success = unsafe {
        SetWindowPos(
            handle.hwnd.get() as Hwnd,
            HWND_NOTOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
    if success == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
