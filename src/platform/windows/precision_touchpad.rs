//! Windows Precision Touchpad input using the native Interaction Context.
//!
//! winit does not expose PTP pointer frames. The message hook forwards their
//! full history to Interaction Context, which applies Windows gesture settings
//! and reports manipulation deltas back to the application.

use std::{
    collections::VecDeque,
    ffi::{OsStr, c_void},
    mem::size_of,
    os::windows::ffi::OsStrExt,
    ptr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicPtr, Ordering},
    },
    time::Instant,
};

use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

const WM_POINTERUPDATE: u32 = 0x0245;
const WM_POINTERDOWN: u32 = 0x0246;
const WM_POINTERUP: u32 = 0x0247;
const PT_TOUCHPAD: u32 = 5;
const GESTURE_QUEUE_LIMIT: usize = 64;
const HIMETRIC_TO_POINTS: f32 = 72.0 / (25.4 * 100.0);

#[derive(Clone, Copy, Debug)]
pub struct Gesture {
    /// Translation in logical points.
    pub pan_points: [f32; 2],
    /// Logarithmic pinch scale; negative values zoom in.
    pub pinch_log: f32,
    pub received_at: Instant,
    pub began: bool,
    pub ended: bool,
    pub native_inertia: bool,
}

pub struct PrecisionTouchpad {
    ui_hovered: Arc<AtomicBool>,
    gestures: Arc<Mutex<VecDeque<Gesture>>>,
    context: Arc<AtomicPtr<c_void>>,
    registered: bool,
}

impl PrecisionTouchpad {
    pub fn new() -> Self {
        Self {
            ui_hovered: Arc::new(AtomicBool::new(false)),
            gestures: Arc::new(Mutex::new(VecDeque::new())),
            context: Arc::new(AtomicPtr::new(ptr::null_mut())),
            registered: false,
        }
    }

    pub fn set_ui_hovered(&self, hovered: bool) {
        self.ui_hovered.store(hovered, Ordering::Relaxed);
    }

    pub fn register_window(&mut self, window: &Window) -> bool {
        if self.registered && !self.context.load(Ordering::Relaxed).is_null() {
            return true;
        }
        let Ok(handle) = window.window_handle() else {
            return false;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return false;
        };
        let hwnd = handle.hwnd.get() as *mut c_void;
        // RegisterTouchpadCapableWindow takes both the HWND and an enable flag.
        let registered = unsafe { register_touchpad_window(hwnd, true) };
        if !registered {
            return false;
        }
        self.registered = true;
        match create_interaction_context(&self.gestures) {
            Some(context) => {
                self.context.store(context, Ordering::Relaxed);
                true
            }
            None => {
                unsafe { register_touchpad_window(hwnd, false) };
                self.registered = false;
                eprintln!("Interaction Contextを初期化できません。PTPジェスチャを無効にします");
                false
            }
        }
    }

    pub fn shutdown(&mut self, window: &Window) {
        let context = self.context.swap(ptr::null_mut(), Ordering::Relaxed);
        if !context.is_null() {
            if let Some(destroy) = ninput_proc(b"DestroyInteractionContext\0") {
                let destroy: DestroyInteractionContext = unsafe { std::mem::transmute(destroy) };
                unsafe { destroy(context) };
            }
        }
        if self.registered {
            if let Ok(handle) = window.window_handle() {
                if let RawWindowHandle::Win32(handle) = handle.as_raw() {
                    unsafe { register_touchpad_window(handle.hwnd.get() as *mut c_void, false) };
                }
            }
            self.registered = false;
        }
    }

    pub fn message_hook(&self) -> impl FnMut(*const c_void) -> bool + 'static {
        let ui_hovered = Arc::clone(&self.ui_hovered);
        let context = Arc::clone(&self.context);
        move |message| {
            let context = context.load(Ordering::Relaxed);
            if message.is_null() || ui_hovered.load(Ordering::Relaxed) || context.is_null() {
                return false;
            }
            // SAFETY: winit passes the active Win32 MSG for the callback duration.
            let msg = unsafe { &*(message.cast::<Msg>()) };
            if !matches!(
                msg.message,
                WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP
            ) {
                return false;
            }
            let pointer_id = (msg.wparam & 0xffff) as u32;
            let Some(history) = get_touchpad_frame_history(pointer_id) else {
                return false;
            };
            if history.pointer_count == 0 || history.frames.is_empty() {
                return false;
            }
            let mut typed_frames = Vec::with_capacity(history.frames.len());
            for touch in history.frames {
                if touch.pointer_info.pointer_type != PT_TOUCHPAD {
                    return false;
                }
                typed_frames.push(PointerTypeInfo {
                    pointer_type: PT_TOUCHPAD,
                    info: PointerTypeInfoUnion { touch_info: touch },
                });
            }
            let Some(process_frames) = ninput_ordinal(2507) else {
                return false;
            };
            // SAFETY: `typed_frames` contains pointer_count entries per frame,
            // using the documented POINTER_TYPE_INFO layout.
            let result = unsafe {
                let process: ProcessPointerFramesInteractionContext2 =
                    std::mem::transmute(process_frames);
                process(
                    context,
                    history.entry_count,
                    history.pointer_count,
                    typed_frames.as_ptr(),
                )
            };
            if result < 0 {
                return false;
            }
            // Microsoft recommends skipping remaining messages from the same
            // native frame after supplying its history to Interaction Context.
            if let Some(skip) = user32_proc(b"SkipPointerFrameMessages\0") {
                let skip: SkipPointerFrameMessages = unsafe { std::mem::transmute(skip) };
                unsafe { skip(pointer_id) };
            }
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

impl Drop for PrecisionTouchpad {
    fn drop(&mut self) {
        let context = self.context.swap(ptr::null_mut(), Ordering::Relaxed);
        if context.is_null() {
            return;
        }
        if let Some(destroy) = ninput_proc(b"DestroyInteractionContext\0") {
            let destroy: DestroyInteractionContext = unsafe { std::mem::transmute(destroy) };
            unsafe { destroy(context) };
        }
    }
}

fn enqueue_gesture(gestures: &Mutex<VecDeque<Gesture>>, gesture: Gesture) {
    if !gesture.pan_points[0].is_finite()
        || !gesture.pan_points[1].is_finite()
        || !gesture.pinch_log.is_finite()
    {
        return;
    }
    if !gesture.began
        && !gesture.ended
        && !gesture.native_inertia
        && gesture.pan_points[0].abs() + gesture.pan_points[1].abs() < 0.001
        && gesture.pinch_log.abs() < 0.0001
    {
        return;
    }
    if let Ok(mut queue) = gestures.lock() {
        if queue.len() == GESTURE_QUEUE_LIMIT {
            queue.pop_front();
        }
        queue.push_back(gesture);
    }
}

unsafe extern "system" fn interaction_output_callback(
    client_data: *mut c_void,
    output: *const InteractionContextOutput2,
) {
    if client_data.is_null() || output.is_null() {
        return;
    }
    // SAFETY: client_data points to the Arc-owned gesture queue for the life of
    // the Interaction Context; output is valid for this callback invocation.
    let queue = unsafe { &*(client_data.cast::<Mutex<VecDeque<Gesture>>>()) };
    let output = unsafe { &*output };
    if output.interaction_id != INTERACTION_ID_MANIPULATION
        || output.interaction_flags & INTERACTION_FLAG_CANCEL != 0
    {
        return;
    }
    // SAFETY: the union contains manipulation arguments when interaction_id is
    // INTERACTION_ID_MANIPULATION.
    let delta = unsafe { output.arguments.manipulation.delta };
    // Interaction Context reports an identity scale of 1.0; convert its
    // multiplicative scale delta into the camera's logarithmic zoom input.
    let pinch_log = if delta.scale.is_finite() && delta.scale > 0.0 {
        -delta.scale.ln()
    } else {
        0.0
    };
    let began = output.interaction_flags & INTERACTION_FLAG_BEGIN != 0;
    let ended = output.interaction_flags & INTERACTION_FLAG_END != 0;
    let native_inertia = output.interaction_flags & INTERACTION_FLAG_INERTIA != 0;
    enqueue_gesture(
        queue,
        Gesture {
            pan_points: [
                delta.translation_x * HIMETRIC_TO_POINTS,
                delta.translation_y * HIMETRIC_TO_POINTS,
            ],
            pinch_log: pinch_log.clamp(-0.25, 0.25),
            received_at: Instant::now(),
            began,
            ended,
            native_inertia,
        },
    );
}

fn create_interaction_context(gestures: &Arc<Mutex<VecDeque<Gesture>>>) -> Option<*mut c_void> {
    let create: CreateInteractionContext =
        unsafe { std::mem::transmute(ninput_proc(b"CreateInteractionContext\0")?) };
    let register: RegisterOutputCallbackInteractionContext2 = unsafe {
        std::mem::transmute(ninput_proc(b"RegisterOutputCallbackInteractionContext2\0")?)
    };
    let configure: SetInteractionConfigurationInteractionContext = unsafe {
        std::mem::transmute(ninput_proc(
            b"SetInteractionConfigurationInteractionContext\0",
        )?)
    };
    let set_property: SetPropertyInteractionContext =
        unsafe { std::mem::transmute(ninput_proc(b"SetPropertyInteractionContext\0")?) };

    let mut context = ptr::null_mut();
    if unsafe { create(&mut context) } < 0 || context.is_null() {
        return None;
    }
    let cleanup = || {
        if let Some(destroy) = ninput_proc(b"DestroyInteractionContext\0") {
            let destroy: DestroyInteractionContext = unsafe { std::mem::transmute(destroy) };
            unsafe { destroy(context) };
        }
    };
    let config = InteractionContextConfiguration {
        interaction_id: INTERACTION_ID_MANIPULATION,
        flags: CONFIG_MANIPULATION
            | CONFIG_TRANSLATION_X
            | CONFIG_TRANSLATION_Y
            | CONFIG_SCALING
            | CONFIG_MULTIPLE_FINGER_PANNING,
    };
    let client_data = Arc::as_ptr(gestures) as *mut Mutex<VecDeque<Gesture>> as *mut c_void;
    let success = unsafe {
        register(context, Some(interaction_output_callback), client_data) >= 0
            && configure(context, 1, &config) >= 0
            // HIMETRIC coordinates preserve device-relative PTP motion and let
            // Windows apply its system touchpad sensitivity and direction.
            && set_property(context, PROPERTY_MEASUREMENT_UNITS, PROPERTY_HIMETRIC) >= 0
            // PTP contacts passed through the frame APIs are implicitly included.
            && set_property(context, PROPERTY_FILTER_POINTERS, PROPERTY_FILTER_OFF) >= 0
    };
    if !success {
        cleanup();
        return None;
    }
    Some(context)
}

struct PointerHistory {
    entry_count: u32,
    pointer_count: u32,
    frames: Vec<PointerTouchInfo>,
}

fn get_touchpad_frame_history(pointer_id: u32) -> Option<PointerHistory> {
    let get_history: GetPointerFrameTouchpadInfoHistory =
        unsafe { std::mem::transmute(user32_ordinal(2694)?) };
    let mut entry_count = 0;
    let mut pointer_count = 0;
    if unsafe {
        get_history(
            pointer_id,
            &mut entry_count,
            &mut pointer_count,
            ptr::null_mut(),
        )
    } == 0
        || entry_count == 0
        || pointer_count == 0
        || entry_count > 128
        || pointer_count > 16
    {
        return None;
    }
    let capacity = (entry_count as usize).checked_mul(pointer_count as usize)?;
    let mut frames = Vec::<PointerTouchInfo>::with_capacity(capacity);
    if unsafe {
        get_history(
            pointer_id,
            &mut entry_count,
            &mut pointer_count,
            frames.as_mut_ptr(),
        )
    } == 0
        || entry_count == 0
        || pointer_count == 0
        || entry_count > 128
        || pointer_count > 16
        || (entry_count as usize).checked_mul(pointer_count as usize)? > capacity
    {
        return None;
    }
    // SAFETY: the successful API call initialized entry_count * pointer_count
    // records in the allocation.
    unsafe { frames.set_len(entry_count as usize * pointer_count as usize) };
    Some(PointerHistory {
        entry_count,
        pointer_count,
        frames,
    })
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

impl Copy for Point {}
impl Clone for Point {
    fn clone(&self) -> Self {
        *self
    }
}

#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Copy for Rect {}
impl Clone for Rect {
    fn clone(&self) -> Self {
        *self
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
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
#[derive(Clone, Copy)]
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
union PointerTypeInfoUnion {
    touch_info: PointerTouchInfo,
}

#[repr(C)]
struct PointerTypeInfo {
    pointer_type: u32,
    info: PointerTypeInfoUnion,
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

#[repr(C)]
#[derive(Clone, Copy)]
struct ManipulationTransform {
    translation_x: f32,
    translation_y: f32,
    scale: f32,
    expansion: f32,
    rotation: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ManipulationVelocity {
    velocity_x: f32,
    velocity_y: f32,
    velocity_expansion: f32,
    velocity_angular: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ManipulationArguments {
    delta: ManipulationTransform,
    cumulative: ManipulationTransform,
    velocity: ManipulationVelocity,
    rails_state: u32,
}

#[repr(C)]
union InteractionContextArguments {
    manipulation: ManipulationArguments,
    alignment: [u32; 15],
}

#[repr(C)]
struct InteractionContextOutput2 {
    interaction_id: u32,
    interaction_flags: u32,
    input_type: u32,
    contact_count: u32,
    current_contact_count: u32,
    x: f32,
    y: f32,
    arguments: InteractionContextArguments,
}

#[repr(C)]
struct InteractionContextConfiguration {
    interaction_id: u32,
    flags: u32,
}

const INTERACTION_ID_MANIPULATION: u32 = 1;
const INTERACTION_FLAG_BEGIN: u32 = 1;
const INTERACTION_FLAG_END: u32 = 2;
const INTERACTION_FLAG_CANCEL: u32 = 4;
const INTERACTION_FLAG_INERTIA: u32 = 8;
const CONFIG_MANIPULATION: u32 = 0x0001;
const CONFIG_TRANSLATION_X: u32 = 0x0002;
const CONFIG_TRANSLATION_Y: u32 = 0x0004;
const CONFIG_SCALING: u32 = 0x0010;
const CONFIG_MULTIPLE_FINGER_PANNING: u32 = 0x0800;
const PROPERTY_MEASUREMENT_UNITS: u32 = 1;
const PROPERTY_HIMETRIC: u32 = 0;
const PROPERTY_FILTER_POINTERS: u32 = 3;
const PROPERTY_FILTER_OFF: u32 = 0;

type RegisterTouchpadCapableWindow = unsafe extern "system" fn(*mut c_void, i32) -> i32;
type GetPointerFrameTouchpadInfoHistory =
    unsafe extern "system" fn(u32, *mut u32, *mut u32, *mut PointerTouchInfo) -> i32;
type SkipPointerFrameMessages = unsafe extern "system" fn(u32) -> i32;
type CreateInteractionContext = unsafe extern "system" fn(*mut *mut c_void) -> i32;
type DestroyInteractionContext = unsafe extern "system" fn(*mut c_void) -> i32;
type InteractionOutputCallback2 =
    unsafe extern "system" fn(*mut c_void, *const InteractionContextOutput2);
type RegisterOutputCallbackInteractionContext2 =
    unsafe extern "system" fn(*mut c_void, Option<InteractionOutputCallback2>, *mut c_void) -> i32;
type SetInteractionConfigurationInteractionContext =
    unsafe extern "system" fn(*mut c_void, u32, *const InteractionContextConfiguration) -> i32;
type SetPropertyInteractionContext = unsafe extern "system" fn(*mut c_void, u32, u32) -> i32;
type ProcessPointerFramesInteractionContext2 =
    unsafe extern "system" fn(*mut c_void, u32, u32, *const PointerTypeInfo) -> i32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

fn user32_proc(name: &[u8]) -> Option<*mut c_void> {
    let wide: Vec<u16> = OsStr::new("user32.dll")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let module = unsafe { GetModuleHandleW(wide.as_ptr()) };
    if module.is_null() {
        return None;
    }
    let proc = unsafe { GetProcAddress(module, name.as_ptr()) };
    (!proc.is_null()).then_some(proc)
}

fn user32_ordinal(ordinal: usize) -> Option<*mut c_void> {
    let wide: Vec<u16> = OsStr::new("user32.dll")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let module = unsafe { GetModuleHandleW(wide.as_ptr()) };
    if module.is_null() {
        return None;
    }
    let proc = unsafe { GetProcAddress(module, ordinal as *const u8) };
    (!proc.is_null()).then_some(proc)
}

fn ninput_proc(name: &[u8]) -> Option<*mut c_void> {
    let wide: Vec<u16> = OsStr::new("ninput.dll")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut module = unsafe { GetModuleHandleW(wide.as_ptr()) };
    if module.is_null() {
        module = unsafe { LoadLibraryW(wide.as_ptr()) };
    }
    if module.is_null() {
        return None;
    }
    let proc = unsafe { GetProcAddress(module, name.as_ptr()) };
    (!proc.is_null()).then_some(proc)
}

fn ninput_ordinal(ordinal: usize) -> Option<*mut c_void> {
    let wide: Vec<u16> = OsStr::new("ninput.dll")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut module = unsafe { GetModuleHandleW(wide.as_ptr()) };
    if module.is_null() {
        module = unsafe { LoadLibraryW(wide.as_ptr()) };
    }
    if module.is_null() {
        return None;
    }
    let proc = unsafe { GetProcAddress(module, ordinal as *const u8) };
    (!proc.is_null()).then_some(proc)
}

unsafe fn register_touchpad_window(hwnd: *mut c_void, enable: bool) -> bool {
    let Some(proc) = user32_ordinal(2689) else {
        return false;
    };
    let register: RegisterTouchpadCapableWindow = unsafe { std::mem::transmute(proc) };
    unsafe { register(hwnd, i32::from(enable)) != 0 }
}

const _: () = {
    assert!(size_of::<Point>() == 8);
    assert!(size_of::<PointerTypeInfo>() == size_of::<PointerTouchInfo>() + 8);
    assert!(size_of::<ManipulationVelocity>() == 16);
    assert!(size_of::<ManipulationArguments>() == 60);
    assert!(size_of::<InteractionContextArguments>() == 60);
    assert!(size_of::<InteractionContextOutput2>() == 88);
};
