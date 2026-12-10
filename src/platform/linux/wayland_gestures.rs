use std::{ffi::c_void, ptr::NonNull, thread};

use wayland_backend::client::Backend;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, event_created_child,
    protocol::{wl_pointer, wl_registry, wl_seat},
};
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_pinch_v1 as pinch, zwp_pointer_gestures_v1 as gestures,
};
use winit::event::TouchPhase;

struct PinchTracker {
    last_scale: f64,
}

impl Default for PinchTracker {
    fn default() -> Self {
        Self { last_scale: 1.0 }
    }
}

impl PinchTracker {
    fn begin(&mut self) {
        self.last_scale = 1.0;
    }

    fn update(&mut self, scale: f64) -> f32 {
        if !scale.is_finite() || scale <= 0.0 {
            return 0.0;
        }
        let change = scale / self.last_scale.max(f64::EPSILON) - 1.0;
        self.last_scale = scale;
        change as f32
    }
}

struct Listener<F> {
    on_pinch: F,
    tracker: PinchTracker,
    seat: Option<wl_seat::WlSeat>,
    gestures: Option<gestures::ZwpPointerGesturesV1>,
    _pointer_and_pinch: Option<(wl_pointer::WlPointer, pinch::ZwpPointerGesturePinchV1)>,
}

impl<F: Fn(f32, TouchPhase) + 'static> Listener<F> {
    fn bind_pinch(&mut self, queue: &QueueHandle<Self>) {
        if self._pointer_and_pinch.is_some() {
            return;
        }
        if let (Some(seat), Some(gestures)) = (&self.seat, &self.gestures) {
            let pointer = seat.get_pointer(queue, ());
            let pinch = gestures.get_pinch_gesture(&pointer, queue, ());
            self._pointer_and_pinch = Some((pointer, pinch));
        }
    }
}

impl<F: Fn(f32, TouchPhase) + 'static> Dispatch<wl_registry::WlRegistry, ()> for Listener<F> {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            if interface == wl_seat::WlSeat::interface().name && state.seat.is_none() {
                state.seat = Some(registry.bind(name, 1, queue, ()));
            } else if interface == gestures::ZwpPointerGesturesV1::interface().name
                && state.gestures.is_none()
            {
                state.gestures = Some(registry.bind(name, 1, queue, ()));
            }
            state.bind_pinch(queue);
        }
    }
}

impl<F: Fn(f32, TouchPhase) + 'static> Dispatch<wl_seat::WlSeat, ()> for Listener<F> {
    fn event(
        _: &mut Self,
        _: &wl_seat::WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl<F: Fn(f32, TouchPhase) + 'static> Dispatch<wl_pointer::WlPointer, ()> for Listener<F> {
    fn event(
        _: &mut Self,
        _: &wl_pointer::WlPointer,
        _: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl<F: Fn(f32, TouchPhase) + 'static> Dispatch<gestures::ZwpPointerGesturesV1, ()>
    for Listener<F>
{
    fn event(
        _: &mut Self,
        _: &gestures::ZwpPointerGesturesV1,
        _: gestures::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    event_created_child!(Listener<F>, gestures::ZwpPointerGesturesV1, []);
}

impl<F: Fn(f32, TouchPhase) + 'static> Dispatch<pinch::ZwpPointerGesturePinchV1, ()>
    for Listener<F>
{
    fn event(
        state: &mut Self,
        _: &pinch::ZwpPointerGesturePinchV1,
        event: pinch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            pinch::Event::Begin { .. } => {
                state.tracker.begin();
                (state.on_pinch)(0.0, TouchPhase::Started);
            }
            pinch::Event::Update { scale, .. } => {
                let change = state.tracker.update(scale);
                if change != 0.0 {
                    (state.on_pinch)(change, TouchPhase::Moved);
                }
            }
            pinch::Event::End { cancelled, .. } => {
                (state.on_pinch)(
                    0.0,
                    if cancelled != 0 {
                        TouchPhase::Cancelled
                    } else {
                        TouchPhase::Ended
                    },
                );
            }
            _ => {}
        }
    }
}

/// Listen for touchpad pinch updates using winit's live Wayland display.
/// The listener exits when the Wayland connection closes.
pub fn listen<F>(display: NonNull<c_void>, on_pinch: F) -> Result<(), String>
where
    F: Fn(f32, TouchPhase) + Send + 'static,
{
    // SAFETY: the caller obtains this display from its live winit window and
    // keeps the application/window alive for the listener's lifetime.
    let backend = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
    let connection = Connection::from_backend(backend);
    let mut queue = connection.new_event_queue();
    let queue_handle = queue.handle();
    let _registry = connection.display().get_registry(&queue_handle, ());
    let mut state = Listener {
        on_pinch,
        tracker: PinchTracker::default(),
        seat: None,
        gestures: None,
        _pointer_and_pinch: None,
    };
    queue
        .roundtrip(&mut state)
        .map_err(|error| error.to_string())?;
    if state.gestures.is_none() {
        return Err("Wayland compositor does not advertise zwp_pointer_gestures_v1".into());
    }

    thread::Builder::new()
        .name("trifolae-wayland-gestures".into())
        .spawn(move || while queue.blocking_dispatch(&mut state).is_ok() {})
        .map(|_| ())
        .map_err(|error| error.to_string())
}
