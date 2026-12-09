//! Native Windows borderless fullscreen without winit's fullscreen window marker.

use std::{ffi::c_void, io, mem::size_of, ptr};

use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

type Hwnd = *mut c_void;
type Hresult = i32;

const GWL_STYLE: i32 = -16;
const GWL_EXSTYLE: i32 = -20;
const WS_POPUP: i32 = 0x8000_0000_u32 as i32;
const WS_OVERLAPPEDWINDOW: i32 = 0x00cf_0000;
const WS_EX_TOPMOST: i32 = 0x0000_0008;
const MONITOR_DEFAULTTONEAREST: u32 = 2;
const HWND_TOPMOST: Hwnd = (-1_isize) as Hwnd;
const HWND_NOTOPMOST: Hwnd = (-2_isize) as Hwnd;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_FRAMECHANGED: u32 = 0x0020;
const CLSCTX_INPROC_SERVER: u32 = 0x1;
const COINIT_APARTMENTTHREADED: u32 = 0x2;
const S_OK: Hresult = 0;
const S_FALSE: Hresult = 1;
const RPC_E_CHANGED_MODE: Hresult = 0x8001_0106_u32 as i32;

#[derive(Clone, Copy)]
pub(crate) struct RestoreState {
    placement: WindowPlacement,
    style: i32,
    ex_style: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
#[allow(dead_code)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
#[allow(dead_code)]
struct WindowPlacement {
    length: u32,
    flags: u32,
    show_cmd: u32,
    min_position: Point,
    max_position: Point,
    normal_position: Rect,
}

#[repr(C)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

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

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindowLongW(hwnd: Hwnd, index: i32) -> i32;
    fn SetWindowLongW(hwnd: Hwnd, index: i32, value: i32) -> i32;
    fn GetWindowPlacement(hwnd: Hwnd, placement: *mut WindowPlacement) -> i32;
    fn SetWindowPlacement(hwnd: Hwnd, placement: *const WindowPlacement) -> i32;
    fn MonitorFromWindow(hwnd: Hwnd, flags: u32) -> Hwnd;
    fn GetMonitorInfoW(monitor: Hwnd, info: *mut MonitorInfo) -> i32;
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

pub(crate) fn enter(window: &Window) -> io::Result<RestoreState> {
    let hwnd = hwnd(window)?;
    let mut placement = WindowPlacement {
        length: size_of::<WindowPlacement>() as u32,
        ..WindowPlacement::default()
    };
    if unsafe { GetWindowPlacement(hwnd, &mut placement) } == 0 {
        return Err(io::Error::last_os_error());
    }

    let restore = RestoreState {
        placement,
        style: unsafe { GetWindowLongW(hwnd, GWL_STYLE) },
        ex_style: unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) },
    };

    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    if monitor.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut monitor_info = MonitorInfo {
        size: size_of::<MonitorInfo>() as u32,
        monitor: Rect::default(),
        work: Rect::default(),
        flags: 0,
    };
    if unsafe { GetMonitorInfoW(monitor, &mut monitor_info) } == 0 {
        return Err(io::Error::last_os_error());
    }

    mark_taskbar_fullscreen(hwnd, true)?;
    unsafe {
        SetWindowLongW(
            hwnd,
            GWL_STYLE,
            (restore.style & !WS_OVERLAPPEDWINDOW) | WS_POPUP,
        );
        SetWindowLongW(hwnd, GWL_EXSTYLE, restore.ex_style & !WS_EX_TOPMOST);
    }

    let width = monitor_info.monitor.right - monitor_info.monitor.left;
    let height = monitor_info.monitor.bottom - monitor_info.monitor.top;
    if unsafe {
        SetWindowPos(
            hwnd,
            HWND_NOTOPMOST,
            monitor_info.monitor.left,
            monitor_info.monitor.top,
            width,
            height,
            SWP_FRAMECHANGED | SWP_NOACTIVATE,
        )
    } == 0
    {
        restore_window(hwnd, restore);
        let _ = mark_taskbar_fullscreen(hwnd, false);
        return Err(io::Error::last_os_error());
    }

    Ok(restore)
}

pub(crate) fn exit(window: &Window, restore: RestoreState) -> io::Result<()> {
    let hwnd = hwnd(window)?;
    restore_window(hwnd, restore);
    mark_taskbar_fullscreen(hwnd, false)
}

fn hwnd(window: &Window) -> io::Result<Hwnd> {
    let handle = window
        .window_handle()
        .map_err(|error| io::Error::other(error.to_string()))?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err(io::Error::other("window does not have a Win32 handle"));
    };
    Ok(handle.hwnd.get() as Hwnd)
}

fn restore_window(hwnd: Hwnd, restore: RestoreState) {
    unsafe {
        SetWindowLongW(hwnd, GWL_STYLE, restore.style);
        SetWindowLongW(hwnd, GWL_EXSTYLE, restore.ex_style);
        let insert_after = if restore.ex_style & WS_EX_TOPMOST != 0 {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        SetWindowPlacement(hwnd, &restore.placement);
    }
}

fn mark_taskbar_fullscreen(hwnd: Hwnd, fullscreen: bool) -> io::Result<()> {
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
            CLSCTX_INPROC_SERVER,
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
