//! Windows Shell notification for a normal, borderless window covering a monitor.

use std::{ffi::c_void, io, ptr};

use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

type Hwnd = *mut c_void;
type Hresult = i32;

const CLSCTX_ALL: u32 = 0x17;
const COINIT_APARTMENTTHREADED: u32 = 0x2;
const S_OK: Hresult = 0;
const S_FALSE: Hresult = 1;
const RPC_E_CHANGED_MODE: Hresult = 0x8001_0106_u32 as i32;

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
struct TaskbarList2 {
    vtable: *const TaskbarList2Vtable,
}

type QueryInterface =
    unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> Hresult;
type AddRef = unsafe extern "system" fn(*mut c_void) -> u32;
type Release = unsafe extern "system" fn(*mut c_void) -> u32;
type HrInit = unsafe extern "system" fn(*mut TaskbarList2) -> Hresult;
type TaskbarWindowMethod = unsafe extern "system" fn(*mut TaskbarList2, Hwnd) -> Hresult;
type MarkFullscreenWindow = unsafe extern "system" fn(*mut TaskbarList2, Hwnd, i32) -> Hresult;

#[repr(C)]
#[allow(dead_code)]
struct TaskbarList2Vtable {
    query_interface: QueryInterface,
    add_ref: AddRef,
    release: Release,
    hr_init: HrInit,
    add_tab: TaskbarWindowMethod,
    delete_tab: TaskbarWindowMethod,
    activate_tab: TaskbarWindowMethod,
    set_active_alt: TaskbarWindowMethod,
    mark_fullscreen_window: MarkFullscreenWindow,
}

const CLSID_TASKBAR_LIST: Guid = Guid {
    data1: 0x56fd_f344,
    data2: 0xfd6d,
    data3: 0x11d0,
    data4: [0x95, 0x8a, 0x00, 0x60, 0x97, 0xc9, 0xa0, 0x90],
};
const IID_TASKBAR_LIST2: Guid = Guid {
    data1: 0x602d_4995,
    data2: 0xb13a,
    data3: 0x429b,
    data4: [0xa6, 0x6e, 0x19, 0x35, 0xe4, 0x4f, 0x43, 0x17],
};

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> Hresult;
    fn CoUninitialize();
    fn CoCreateInstance(
        class_id: *const Guid,
        outer: *mut c_void,
        context: u32,
        interface_id: *const Guid,
        object: *mut *mut c_void,
    ) -> Hresult;
}

/// Tells the Windows Shell to put the taskbar behind this window while it is active.
/// The window itself stays a regular, non-topmost window.
pub(crate) fn mark_taskbar_fullscreen(window: &Window, fullscreen: bool) -> io::Result<()> {
    let handle = window
        .window_handle()
        .map_err(|error| io::Error::other(error.to_string()))?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err(io::Error::other("window does not have a Win32 handle"));
    };
    mark_hwnd_fullscreen(handle.hwnd.get() as Hwnd, fullscreen)
}

fn mark_hwnd_fullscreen(hwnd: Hwnd, fullscreen: bool) -> io::Result<()> {
    let init_result = unsafe { CoInitializeEx(ptr::null_mut(), COINIT_APARTMENTTHREADED) };
    let uninitialize = init_result == S_OK || init_result == S_FALSE;
    if init_result < 0 && init_result != RPC_E_CHANGED_MODE {
        return Err(hresult_error("CoInitializeEx", init_result));
    }

    let result = unsafe {
        let mut object = ptr::null_mut();
        let result = CoCreateInstance(
            &CLSID_TASKBAR_LIST,
            ptr::null_mut(),
            CLSCTX_ALL,
            &IID_TASKBAR_LIST2,
            &mut object,
        );
        if result < 0 {
            Err(hresult_error("CoCreateInstance(ITaskbarList2)", result))
        } else {
            let taskbar = object.cast::<TaskbarList2>();
            let vtable = &*(*taskbar).vtable;
            let init_result = (vtable.hr_init)(taskbar);
            let mark_result = if init_result >= 0 {
                (vtable.mark_fullscreen_window)(taskbar, hwnd, i32::from(fullscreen))
            } else {
                init_result
            };
            (vtable.release)(taskbar.cast());
            if mark_result < 0 {
                Err(hresult_error(
                    "ITaskbarList2::MarkFullscreenWindow",
                    mark_result,
                ))
            } else {
                Ok(())
            }
        }
    };

    if uninitialize {
        unsafe { CoUninitialize() };
    }
    result
}

fn hresult_error(operation: &str, result: Hresult) -> io::Error {
    io::Error::other(format!(
        "{operation} failed with HRESULT 0x{:08X}",
        result as u32
    ))
}
