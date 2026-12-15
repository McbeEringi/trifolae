use crate::time::{Duration, Instant};

use winit::event::{Touch, TouchPhase};

use super::State;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TouchGesture {
    Idle,
    Orbit,
    Pan,
    Pinch,
}

impl State {
    pub(super) fn handle_touch(&mut self, touch: Touch) {
        let position = [touch.location.x, touch.location.y];
        let now = Instant::now();

        match touch.phase {
            TouchPhase::Started => {
                if self.touch_points.is_empty() {
                    if self.egui_ctx.is_pointer_over_egui() {
                        return;
                    }
                    self.interrupt_keyboard_camera_motion();
                    let pan_armed = self
                        .touch_pan_armed_at
                        .is_some_and(|time| now.duration_since(time) <= Duration::from_millis(800));
                    self.touch_pan_armed_at = None;
                    self.touch_gesture = if pan_armed {
                        TouchGesture::Pan
                    } else {
                        TouchGesture::Orbit
                    };
                    self.touch_started_at = Some(now);
                    self.touch_start_position = position;
                    self.touch_moved = false;
                    self.dragging = self.touch_gesture == TouchGesture::Orbit;
                    self.panning = self.touch_gesture == TouchGesture::Pan;
                    self.last_cursor = Some((position[0], position[1]));
                    self.last_cursor_at = Some(now);
                    self.cancel_camera_inertia();
                } else if self.touch_points.len() == 1 {
                    self.interrupt_keyboard_camera_motion();
                    self.dragging = false;
                    self.panning = false;
                    self.touch_gesture = TouchGesture::Pinch;
                    self.touch_moved = true;
                    self.touch_pinch_distance = 0.0;
                }
                self.touch_points.insert(touch.id, position);
                if self.touch_gesture == TouchGesture::Pinch && self.touch_points.len() == 2 {
                    let mut points = self.touch_points.values();
                    if let (Some(a), Some(b)) = (points.next(), points.next()) {
                        self.touch_pinch_distance = (a[0] - b[0]).hypot(a[1] - b[1]);
                    }
                }
            }
            TouchPhase::Moved => {
                let Some(previous) = self.touch_points.insert(touch.id, position) else {
                    return;
                };
                match self.touch_gesture {
                    TouchGesture::Orbit | TouchGesture::Pan if self.touch_points.len() == 1 => {
                        let dx = (position[0] - previous[0]) as f32;
                        let dy = (position[1] - previous[1]) as f32;
                        let from_start = (position[0] - self.touch_start_position[0])
                            .hypot(position[1] - self.touch_start_position[1]);
                        self.touch_moved |= from_start >= 3.0;
                        if self.touch_moved && dx.hypot(dy) >= 0.5 {
                            if self.touch_gesture == TouchGesture::Orbit {
                                let elapsed = self
                                    .last_cursor_at
                                    .map(|last| now.duration_since(last).as_secs_f32().max(0.001))
                                    .unwrap_or(0.016);
                                self.orbit_by_pixels(dx, dy, elapsed);
                            } else {
                                self.pan_by_pixels(dx, dy);
                            }
                        }
                        self.last_cursor_at = Some(now);
                    }
                    TouchGesture::Pinch if self.touch_points.len() == 2 => {
                        let mut points = self.touch_points.values();
                        if let (Some(a), Some(b)) = (points.next(), points.next()) {
                            let distance = (a[0] - b[0]).hypot(a[1] - b[1]);
                            if self.touch_pinch_distance > 0.0 && distance > 0.0 {
                                let log_delta = -(distance / self.touch_pinch_distance).ln() as f32;
                                if log_delta.is_finite() && log_delta.abs() >= 0.002 {
                                    let elapsed = self
                                        .last_zoom_input
                                        .map(|last| now.duration_since(last).as_secs_f32())
                                        .unwrap_or(0.016);
                                    self.zoom_by_log_gesture(
                                        (log_delta * 0.25).clamp(-0.25, 0.25),
                                        now,
                                        elapsed,
                                    );
                                }
                            }
                            self.touch_pinch_distance = distance;
                        }
                    }
                    _ => {}
                }
            }
            TouchPhase::Ended => {
                self.touch_points.remove(&touch.id);
                if self.touch_gesture == TouchGesture::Pinch {
                    self.start_zoom_inertia(now);
                }
                if self.touch_points.is_empty() {
                    if self.touch_gesture == TouchGesture::Orbit {
                        self.start_orbit_inertia(now);
                    }
                    let was_tap = self.touch_gesture == TouchGesture::Orbit
                        && !self.touch_moved
                        && self.touch_started_at.is_some_and(|start| {
                            now.duration_since(start) < Duration::from_millis(500)
                        });
                    self.touch_pan_armed_at = was_tap.then_some(now);
                    self.touch_gesture = TouchGesture::Idle;
                    self.touch_started_at = None;
                    self.dragging = false;
                    self.panning = false;
                    self.last_cursor = None;
                    self.last_cursor_at = None;
                } else {
                    self.touch_gesture = TouchGesture::Idle;
                    self.dragging = false;
                    self.panning = false;
                    self.touch_pan_armed_at = None;
                }
            }
            TouchPhase::Cancelled => {
                self.touch_points.remove(&touch.id);
                self.touch_gesture = TouchGesture::Idle;
                self.touch_started_at = None;
                self.touch_pan_armed_at = None;
                self.dragging = false;
                self.panning = false;
                self.last_cursor = None;
                self.last_cursor_at = None;
                self.cancel_camera_inertia();
            }
        }
    }
}
