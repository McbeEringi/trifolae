use std::{
    collections::HashMap,
    ffi::c_void,
    io::Read,
    os::{
        fd::AsFd,
        unix::{ffi::OsStringExt, net::UnixStream},
    },
    path::PathBuf,
    ptr::NonNull,
    thread,
};

use wayland_backend::{client::Backend, sys::client::ObjectId};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, event_created_child,
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::{self, DndAction, WlDataDeviceManager},
        wl_data_offer::{self, WlDataOffer},
        wl_pointer, wl_registry,
        wl_seat::{self, WlSeat},
        wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_pinch_v1 as pinch, zwp_pointer_gestures_v1 as gestures,
};
use winit::event::TouchPhase;

const URI_LIST_MIME: &str = "text/uri-list";

pub enum Event {
    Capabilities { dnd: bool, gestures: bool },
    Hovered(bool),
    Dropped(Vec<PathBuf>),
    Pinch(f32, TouchPhase),
}

struct Listener<F> {
    surface: WlSurface,
    on_event: F,
    seat: Option<WlSeat>,
    manager: Option<WlDataDeviceManager>,
    data_device: Option<WlDataDevice>,
    offers: HashMap<ObjectId, Vec<String>>,
    current_offer: Option<WlDataOffer>,
    current_serial: Option<u32>,
    current_action: Option<DndAction>,
    gestures: Option<gestures::ZwpPointerGesturesV1>,
    pointer_and_pinch: Option<(wl_pointer::WlPointer, pinch::ZwpPointerGesturePinchV1)>,
    last_pinch_scale: f64,
}

impl<F: Fn(Event) + Send + 'static> Listener<F> {
    fn bind_data_device(&mut self, queue: &QueueHandle<Self>) {
        if self.data_device.is_none()
            && let (Some(manager), Some(seat)) = (&self.manager, &self.seat)
        {
            self.data_device = Some(manager.get_data_device(seat, queue, ()))
        }
    }

    fn bind_pinch(&mut self, queue: &QueueHandle<Self>) {
        if self.pointer_and_pinch.is_none()
            && let (Some(seat), Some(gestures)) = (&self.seat, &self.gestures)
        {
            let pointer = seat.get_pointer(queue, ());
            let pinch = gestures.get_pinch_gesture(&pointer, queue, ());
            self.pointer_and_pinch = Some((pointer, pinch));
        }
    }

    fn receive_drop(&mut self, offer: WlDataOffer, connection: &Connection) {
        let mime_type = self
            .offers
            .get(&offer.id())
            .and_then(|types| types.iter().find(|mime| mime.as_str() == URI_LIST_MIME))
            .cloned();
        let Some(mime_type) = mime_type else {
            offer.destroy();
            (self.on_event)(Event::Dropped(Vec::new()));
            return;
        };

        let paths = (|| -> std::io::Result<Vec<PathBuf>> {
            let (mut reader, writer) = UnixStream::pair()?;
            offer.receive(mime_type, writer.as_fd());
            connection.flush().map_err(std::io::Error::other)?;
            // The compositor owns its duplicated write FD after receive/flush.
            // Close our copy before waiting for EOF on the read end.
            drop(writer);
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes)?;
            Ok(parse_uri_list(&bytes))
        })();

        if offer.version() >= 3 {
            if self.current_action == Some(DndAction::Copy) {
                offer.finish();
            } else {
                eprintln!("WaylandのDnDを完了できません: Copyアクションが選択されませんでした");
            }
        }
        offer.destroy();
        let paths = paths.unwrap_or_else(|error| {
            eprintln!("Waylandのドロップデータを読み込めません: {error}");
            Vec::new()
        });
        (self.on_event)(Event::Dropped(paths));
    }
}

impl<F: Fn(Event) + Send + 'static> Dispatch<wl_registry::WlRegistry, ()> for Listener<F> {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            if interface == WlSeat::interface().name && state.seat.is_none() {
                state.seat = Some(registry.bind(name, version.min(7), queue, ()));
            } else if interface == WlDataDeviceManager::interface().name && state.manager.is_none()
            {
                state.manager = Some(registry.bind(name, version.min(3), queue, ()));
            } else if interface == gestures::ZwpPointerGesturesV1::interface().name
                && state.gestures.is_none()
            {
                state.gestures = Some(registry.bind(name, 1, queue, ()));
            }
            state.bind_data_device(queue);
            state.bind_pinch(queue);
        }
    }
}

impl<F: Fn(Event) + Send + 'static> Dispatch<WlSeat, ()> for Listener<F> {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl<F: Fn(Event) + Send + 'static> Dispatch<WlDataDeviceManager, ()> for Listener<F> {
    fn event(
        _: &mut Self,
        _: &WlDataDeviceManager,
        _: wl_data_device_manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl<F: Fn(Event) + Send + 'static> Dispatch<wl_pointer::WlPointer, ()> for Listener<F> {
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

impl<F: Fn(Event) + Send + 'static> Dispatch<gestures::ZwpPointerGesturesV1, ()> for Listener<F> {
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

impl<F: Fn(Event) + Send + 'static> Dispatch<pinch::ZwpPointerGesturePinchV1, ()> for Listener<F> {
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
                state.last_pinch_scale = 1.0;
                (state.on_event)(Event::Pinch(0.0, TouchPhase::Started));
            }
            pinch::Event::Update { scale, .. } => {
                let scale = f64::from(scale);
                if scale.is_finite() && scale > 0.0 {
                    let change = scale / state.last_pinch_scale.max(f64::EPSILON) - 1.0;
                    state.last_pinch_scale = scale;
                    if change != 0.0 {
                        (state.on_event)(Event::Pinch(change as f32, TouchPhase::Moved));
                    }
                }
            }
            pinch::Event::End { cancelled, .. } => {
                (state.on_event)(Event::Pinch(
                    0.0,
                    if cancelled != 0 {
                        TouchPhase::Cancelled
                    } else {
                        TouchPhase::Ended
                    },
                ));
            }
            _ => {}
        }
    }
}

impl<F: Fn(Event) + Send + 'static> Dispatch<WlDataDevice, ()> for Listener<F> {
    event_created_child!(Listener<F>, WlDataDevice, [0 => (WlDataOffer, ())]);

    fn event(
        state: &mut Self,
        _device: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        connection: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::DataOffer { id } => {
                state.offers.entry(id.id()).or_default();
            }
            wl_data_device::Event::Enter {
                serial,
                surface,
                id,
                ..
            } => {
                if surface == state.surface {
                    state.current_offer = id;
                    state.current_serial = Some(serial);
                    if let Some(offer) = &state.current_offer {
                        let accepts_uri_list = state
                            .offers
                            .get(&offer.id())
                            .is_some_and(|types| types.iter().any(|mime| mime == URI_LIST_MIME));
                        if accepts_uri_list {
                            if offer.version() >= 3 {
                                offer.set_actions(DndAction::Copy, DndAction::Copy);
                            }
                            offer.accept(serial, Some(URI_LIST_MIME.to_owned()));
                        } else {
                            offer.accept(serial, None);
                        }
                    }
                    state.current_action = None;
                    (state.on_event)(Event::Hovered(true));
                } else {
                    state.current_offer = None;
                    state.current_serial = None;
                    state.current_action = None;
                }
            }
            wl_data_device::Event::Motion { .. } => {}
            wl_data_device::Event::Leave => {
                state.current_offer = None;
                state.current_serial = None;
                state.current_action = None;
                (state.on_event)(Event::Hovered(false));
            }
            wl_data_device::Event::Drop => {
                (state.on_event)(Event::Hovered(false));
                state.current_serial = None;
                if let Some(offer) = state.current_offer.take() {
                    state.receive_drop(offer, connection);
                } else {
                    (state.on_event)(Event::Dropped(Vec::new()));
                }
                state.current_action = None;
            }
            wl_data_device::Event::Selection { .. } => {}
            _ => {}
        }
    }
}

impl<F: Fn(Event) + Send + 'static> Dispatch<WlDataOffer, ()> for Listener<F> {
    fn event(
        state: &mut Self,
        offer: &WlDataOffer,
        event: wl_data_offer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_offer::Event::Offer { mime_type } => {
                let types = state.offers.entry(offer.id()).or_default();
                types.push(mime_type.clone());
                if mime_type == URI_LIST_MIME
                    && state
                        .current_offer
                        .as_ref()
                        .is_some_and(|current| current.id() == offer.id())
                    && let Some(serial) = state.current_serial
                {
                    if offer.version() >= 3 {
                        offer.set_actions(DndAction::Copy, DndAction::Copy);
                    }
                    offer.accept(serial, Some(URI_LIST_MIME.to_owned()));
                }
            }
            wl_data_offer::Event::Action { dnd_action } => {
                if state
                    .current_offer
                    .as_ref()
                    .is_some_and(|current| current.id() == offer.id())
                {
                    state.current_action = match dnd_action {
                        WEnum::Value(action) => Some(action),
                        WEnum::Unknown(_) => None,
                    };
                }
            }
            _ => {}
        }
    }
}

/// Listen for file drops and pointer gestures on a winit Wayland window.
/// Both protocols share one queue because they are attached to winit's live display.
pub fn listen<F>(
    display: NonNull<c_void>,
    surface: NonNull<c_void>,
    on_event: F,
) -> Result<(), String>
where
    F: Fn(Event) + Send + 'static,
{
    // SAFETY: both pointers come from the live winit window, which the caller keeps alive.
    let backend = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
    let connection = Connection::from_backend(backend);
    // SAFETY: the raw handle is the live wl_surface owned by the same display.
    let surface_id = unsafe {
        ObjectId::from_ptr(WlSurface::interface(), surface.as_ptr().cast())
            .map_err(|error| error.to_string())?
    };
    let surface = WlSurface::from_id(&connection, surface_id).map_err(|error| error.to_string())?;
    let mut queue = connection.new_event_queue();
    let queue_handle = queue.handle();
    let _registry = connection.display().get_registry(&queue_handle, ());
    let mut state = Listener {
        surface,
        on_event,
        seat: None,
        manager: None,
        data_device: None,
        offers: HashMap::new(),
        current_offer: None,
        current_serial: None,
        current_action: None,
        gestures: None,
        pointer_and_pinch: None,
        last_pinch_scale: 1.0,
    };
    queue
        .roundtrip(&mut state)
        .map_err(|error| error.to_string())?;
    let has_dnd = state.data_device.is_some();
    let has_gestures = state.pointer_and_pinch.is_some();
    if !has_dnd && !has_gestures {
        return Err("WaylandのDnDまたはポインタジェスチャプロトコルがありません".into());
    }
    connection.flush().map_err(|error| error.to_string())?;
    (state.on_event)(Event::Capabilities {
        dnd: has_dnd,
        gestures: has_gestures,
    });

    thread::Builder::new()
        .name("trifolae-wayland-input".into())
        .spawn(move || {
            loop {
                if let Err(error) = queue.blocking_dispatch(&mut state) {
                    eprintln!("Wayland入力イベントの受信を終了しました: {error}");
                    break;
                }
            }
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn parse_uri_list(bytes: &[u8]) -> Vec<PathBuf> {
    bytes
        .split(|byte| *byte == b'\n')
        .filter_map(|line| {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if line.is_empty() || line.starts_with(b"#") {
                return None;
            }
            let uri = std::str::from_utf8(line).ok()?;
            let path = uri.strip_prefix("file://")?;
            let path = if let Some(path) = path.strip_prefix("localhost/") {
                let mut absolute = Vec::with_capacity(path.len() + 1);
                absolute.push(b'/');
                absolute.extend_from_slice(path.as_bytes());
                absolute
            } else if path.starts_with('/') {
                path.as_bytes().to_vec()
            } else {
                return None;
            };
            let decoded = percent_decode(&path)?;
            Some(PathBuf::from(std::ffi::OsString::from_vec(decoded)))
        })
        .collect()
}

fn percent_decode(input: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        if input[index] == b'%' {
            let high = hex_digit(*input.get(index + 1)?)?;
            let low = hex_digit(*input.get(index + 2)?)?;
            output.push((high << 4) | low);
            index += 3;
        } else {
            output.push(input[index]);
            index += 1;
        }
    }
    Some(output)
}

fn hex_digit(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}
