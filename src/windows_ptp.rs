//! Windows Precision Touchpad input via the Windows 11 PTP pointer APIs.
//!
//! winit does not expose the PTP pointer-frame APIs. We register the native
//! window as touchpad-capable and inspect WM_POINTER messages before winit sees
//! them. Other messages continue through winit unchanged.

use std::{
    collections::VecDeque,
    ffi::{OsStr, c_void},
    mem::size_of,
    os::windows::ffi::OsStrExt,
    ptr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

const WM_POINTERUPDATE: u32 = 0x0245;
const WM_POINTERDOWN: u32 = 0x0246;
const WM_POINTERUP: u32 = 0x0247;
const POINTER_FLAG_UP: u32 = 0x0000_0400;
const POINTER_FLAG_CANCELED: u32 = 0x0000_0800;
const HIMETRIC_TO_POINTS: f32 = 72.0 / (25.4 * 100.0);

#[derive(Clone, Copy, Debug)]
pub struct Gesture {
    /// Horizontal and vertical two-finger movement in logical points.
    pub pan_points: [f32; 2],
    /// Logarithmic pinch scale; negative values zoom in.
    pub pinch_log: f32,
}

#[derive(Default)]
struct Recognizer {
    previous: Option<([u32; 2], [[f32; 2]; 2])>,
}

impl Recognizer {
    fn update(&mut self, frame: &[PointerTouchInfo]) -> Option<Gesture> {
        let mut contacts: Vec<_> = frame
            .iter()
            .filter(|contact| {
                contact.pointer_info.pointer_flags & (POINTER_FLAG_UP | POINTER_FLAG_CANCELED) == 0
            })
            .map(|contact| {
                (
                    contact.pointer_info.pointer_id,
                    [
                        contact.pointer_info.pt_himetric_location.x as f32,
                        contact.pointer_info.pt_himetric_location.y as f32,
                    ],
                )
            })
            .collect();
        contacts.sort_unstable_by_key(|contact| contact.0);

        if contacts.len() != 2 {
            self.previous = None;
            return None;
        }

        let ids = [contacts[0].0, contacts[1].0];
        let positions = [contacts[0].1, contacts[1].1];
        let result = self.previous.and_then(|(old_ids, old_positions)| {
            if ids != old_ids {
                return None;
            }
            let center_delta = [
                ((positions[0][0] + positions[1][0]) - (old_positions[0][0] + old_positions[1][0]))
                    * 0.5
                    * HIMETRIC_TO_POINTS,
                ((positions[0][1] + positions[1][1]) - (old_positions[0][1] + old_positions[1][1]))
                    * 0.5
                    * HIMETRIC_TO_POINTS,
            ];
            let old_distance = distance(old_positions[0], old_positions[1]);
            let new_distance = distance(positions[0], positions[1]);
            let pinch_log = if old_distance > 1.0 && new_distance > 1.0 {
                -(new_distance / old_distance).ln()
            } else {
                0.0
            };
            let gesture = Gesture {
                pan_points: center_delta,
                pinch_log: pinch_log.clamp(-0.25, 0.25),
            };
            (center_delta[0].hypot(center_delta[1]) >= 0.05 || gesture.pinch_log.abs() >= 0.0005)
                .then_some(gesture)
        });
        self.previous = Some((ids, positions));
        result
    }
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub struct PrecisionTouchpad {
    ui_hovered: Arc<AtomicBool>,
    gestures: Arc<Mutex<VecDeque<Gesture>>>,
    registered: bool,
}

impl PrecisionTouchpad {
    pub fn new() -> Self {
        Self {
            ui_hovered: Arc::new(AtomicBool::new(false)),
            gestures: Arc::new(Mutex::new(VecDeque::new())),
            registered: false,
        }
    }

    pub fn set_ui_hovered(&self, hovered: bool) {
        self.ui_hovered.store(hovered, Ordering::Relaxed);
    }

    pub fn register_window(&mut self, window: &Window) -> bool {
        if self.registered {
            return true;
        }
        let Ok(handle) = window.window_handle() else {
            return false;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return false;
        };
        // SAFETY: the HWND is owned by the live winit window and is valid here.
        let registered = unsafe { register_touchpad_window(handle.hwnd.get() as *mut c_void) };
        self.registered = registered;
        registered
    }

    pub fn message_hook(&self) -> impl FnMut(*const c_void) -> bool + 'static {
        let ui_hovered = Arc::clone(&self.ui_hovered);
        let gestures = Arc::clone(&self.gestures);
        let recognizer = Arc::new(Mutex::new(Recognizer::default()));
        move |message| {
            if message.is_null() {
                return false;
            }
            if ui_hovered.load(Ordering::Relaxed) {
                if let Ok(mut state) = recognizer.lock() {
                    state.previous = None;
                }
                return false;
            }
            // SAFETY: winit passes a pointer to the active Win32 MSG for the
            // duration of the callback.
            let msg = unsafe { &*(message.cast::<Msg>()) };
            if !matches!(
                msg.message,
                WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP
            ) {
                return false;
            }
            let pointer_id = (msg.wparam & 0xffff) as u32;
            let Some(frame) = get_touchpad_frame(pointer_id) else {
                if let Ok(mut state) = recognizer.lock() {
                    state.previous = None;
                }
                return false;
            };
            let gesture = recognizer
                .lock()
                .ok()
                .and_then(|mut state| state.update(&frame));
            if let Some(gesture) = gesture {
                if let Ok(mut queue) = gestures.lock() {
                    if queue.len() == 64 {
                        queue.pop_front();
                    }
                    queue.push_back(gesture);
                }
            }
            // Registered PTP frames are consumed to prevent duplicate mouse-wheel
            // or pointer gestures from reaching winit.
            true
        }
    }

    pub fn take_gestures(&self) -> Vec<Gesture> {
        self.gestures
            .lock()
            .map(|mut queue| queue.drain(..).collect())
            .unwrap_or_default()
    }
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct PointerInfo {
    pointer_type: u32,
    pointer_id: u32,
    frame_id: u32,
    pointer_flags: u32,
    source_device: *mut c_void,
    hwnd_target: *mut c_void,
    pt_pixel_location: Point,
    pt_himetric_location: Point,
    pt_pixel_location_raw: Point,
    pt_himetric_location_raw: Point,
    dw_time: u32,
    history_count: u32,
    input_data: i32,
    dw_key_states: u32,
    performance_count: u64,
    button_change_type: i32,
}

#[repr(C)]
struct PointerTouchInfo {
    pointer_info: PointerInfo,
    touch_flags: u32,
    touch_mask: u32,
    rc_contact: Rect,
    rc_contact_raw: Rect,
    orientation: u32,
    pressure: u32,
}

#[repr(C)]
struct Msg {
    hwnd: *mut c_void,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    point: Point,
    private: u32,
}

type RegisterTouchpadCapableWindow = unsafe extern "system" fn(*mut c_void) -> i32;
type GetPointerFrameTouchpadInfo =
    unsafe extern "system" fn(u32, *mut u32, *mut PointerTouchInfo) -> i32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

fn user32_proc(ordinal: usize) -> Option<*mut c_void> {
    let name: Vec<u16> = OsStr::new("user32.dll")
        .encode_wide()
        .chain(Some(0))
        .collect();
    // GetProcAddress represents ordinal values as pointers in the low word.
    let module = unsafe { GetModuleHandleW(name.as_ptr()) };
    if module.is_null() {
        return None;
    }
    let proc = unsafe { GetProcAddress(module, ordinal as *const u8) };
    (!proc.is_null()).then_some(proc)
}

unsafe fn register_touchpad_window(hwnd: *mut c_void) -> bool {
    let Some(proc) = user32_proc(2689) else {
        return false;
    };
    // SAFETY: ordinal 2689 is RegisterTouchpadCapableWindow on supported Windows.
    let register: RegisterTouchpadCapableWindow = unsafe { std::mem::transmute(proc) };
    unsafe { register(hwnd) != 0 }
}

fn get_touchpad_frame(pointer_id: u32) -> Option<Vec<PointerTouchInfo>> {
    let proc = user32_proc(2693)?;
    // SAFETY: ordinal 2693 is GetPointerFrameTouchpadInfo on supported Windows.
    let get_frame: GetPointerFrameTouchpadInfo = unsafe { std::mem::transmute(proc) };
    let mut count = 0;
    if unsafe { get_frame(pointer_id, &mut count, ptr::null_mut()) } == 0 || count == 0 {
        return None;
    }
    // Reject implausibly large values from a broken or incompatible API response.
    if count > 32 {
        return None;
    }
    let mut frame = Vec::<PointerTouchInfo>::with_capacity(count as usize);
    // The API initializes exactly `count` entries when it succeeds.
    if unsafe { get_frame(pointer_id, &mut count, frame.as_mut_ptr()) } == 0
        || count == 0
        || count > 32
    {
        return None;
    }
    // SAFETY: the successful API call initialized `count` records in the allocation.
    unsafe { frame.set_len(count as usize) };
    Some(frame)
}

const _: () = assert!(size_of::<Point>() == 8);
