use crate::time::{Duration, Instant};

use crate::{camera::REFERENCE_CUBE_SIZE_MM, wgpu_layer};

use super::{Camera, CameraKey, CameraView, State};

const MIN_CAMERA_DISTANCE: f32 = 0.5;
const MAX_CAMERA_DISTANCE: f32 = 5000.0;
const MAX_CAMERA_PITCH: f32 = std::f32::consts::FRAC_PI_2;

const CAMERA_FOLLOW_TIME_CONSTANT: f32 = 0.12;
const CAMERA_SETTLE_ANGLE: f32 = 0.005;
const CAMERA_SETTLE_POSITION_MM: f32 = 0.05;
const CAMERA_SETTLE_LOG_SCALE: f32 = 0.005;
const ORBIT_INERTIA_STOP_SPEED: f32 = 0.005;
const ZOOM_INERTIA_STOP_SPEED: f32 = 0.005;
const ORBIT_INERTIA_SAMPLE_WINDOW: Duration = Duration::from_millis(100);
const MIN_ORBIT_INERTIA_INPUT_PIXELS: f32 = 4.0;
const KEYBOARD_ORBIT_SPEED: f32 = 0.8;
const KEYBOARD_PAN_SCALE_SPEED: f32 = 0.5;
const KEYBOARD_ZOOM_LOG_SPEED: f32 = 1.2;

fn shortest_angle(from: f32, to: f32) -> f32 {
    (to - from + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

fn camera_with_scene_zoom(
    mut camera: Camera,
    (minimum, maximum): ([f32; 3], [f32; 3]),
    width: u32,
    height: u32,
) -> Camera {
    // Frame a cube centered on the target that encloses the scene, including
    // scenes translated away from the origin.
    let scene_size = (0..3)
        .map(|axis| {
            let target = camera.target[axis];
            2.0 * (minimum[axis] - target)
                .abs()
                .max((maximum[axis] - target).abs())
        })
        .fold(REFERENCE_CUBE_SIZE_MM, f32::max);
    camera.distance =
        wgpu_layer::fit_distance_for_cube(camera, width.max(1), height.max(1), scene_size, 0.72);
    let focal_scale = 1.0 / (camera.fov_degrees.to_radians() * 0.5).tan();
    camera.ortho_half_height = camera.distance / focal_scale;
    camera
}

pub(super) fn scene_reset_camera(
    camera: Camera,
    bounds: ([f32; 3], [f32; 3]),
    width: u32,
    height: u32,
) -> Camera {
    let defaults = Camera::default();
    let reset_pose = Camera {
        target: defaults.target,
        yaw: defaults.yaw,
        pitch: defaults.pitch,
        ..camera
    };
    camera_with_scene_zoom(reset_pose, bounds, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_fixes_the_pose_and_zooms_for_the_latest_bounds() {
        let camera = Camera {
            target: [20.0, 40.0, 60.0],
            yaw: 1.0,
            pitch: -0.5,
            fov_degrees: 42.0,
            orthographic: true,
            morph: 0.4,
            ..Camera::default()
        };
        let original = scene_reset_camera(camera, ([-10.0; 3], [10.0; 3]), 800, 600);
        let shifted = scene_reset_camera(
            camera,
            ([90.0, -10.0, -10.0], [110.0, 10.0, 10.0]),
            800,
            600,
        );
        let defaults = Camera::default();
        assert_eq!(shifted.target, [0.0; 3]);
        assert_eq!((shifted.yaw, shifted.pitch), (defaults.yaw, defaults.pitch));
        assert_eq!(shifted.fov_degrees, camera.fov_degrees);
        assert_eq!(shifted.orthographic, camera.orthographic);
        assert_eq!(shifted.morph, camera.morph);
        assert!(shifted.distance > original.distance);
        assert!(shifted.ortho_half_height > original.ortho_half_height);
    }
}

impl State {
    #[cfg(target_arch = "wasm32")]
    pub(super) fn fit_camera_to_scene(&mut self) {
        let (minimum, maximum) = self.scene.bounds();
        let camera = Camera {
            target: std::array::from_fn(|axis| minimum[axis].midpoint(maximum[axis])),
            ..self.camera
        };
        self.camera = camera_with_scene_zoom(
            camera,
            (minimum, maximum),
            self.config.width,
            self.scene_view_height.min(self.config.height),
        );
        self.camera_target = self.camera;
    }

    pub(super) fn reset_camera_view(&mut self) {
        self.interrupt_keyboard_camera_motion();
        self.camera_target = scene_reset_camera(
            self.camera,
            self.scene.bounds(),
            self.config.width,
            self.scene_view_height.min(self.config.height),
        );
        self.update_camera();
    }

    pub(super) fn cancel_camera_inertia(&mut self) {
        self.orbit_velocity = [0.0; 2];
        self.zoom_velocity = 0.0;
        self.orbit_samples.clear();
        self.orbit_input_distance = 0.0;
        self.last_orbit_input = None;
        self.zoom_samples.clear();
        self.last_zoom_input = None;
    }

    pub(super) fn sync_camera_target_to_actual(&mut self) {
        self.camera_target = self.camera;
    }

    pub(super) fn interrupt_keyboard_camera_motion(&mut self) {
        self.sync_camera_target_to_actual();
        self.cancel_camera_inertia();
        if !self.held_camera_keys.is_empty() {
            self.keyboard_camera_suppressed = true;
        }
    }

    pub(super) fn prepare_pointer_camera_delta(&mut self) {
        self.sync_camera_target_to_actual();
        self.orbit_velocity = [0.0; 2];
        self.zoom_velocity = 0.0;
        if !self.held_camera_keys.is_empty() {
            self.keyboard_camera_suppressed = true;
        }
    }

    pub(super) fn camera_following(&self) -> bool {
        let yaw_error = shortest_angle(self.camera.yaw, self.camera_target.yaw).abs();
        let pitch_error = (self.camera.pitch - self.camera_target.pitch).abs();
        let position_error = (0..3)
            .map(|axis| (self.camera.target[axis] - self.camera_target.target[axis]).powi(2))
            .sum::<f32>()
            .sqrt();
        let current_scale = if self.camera.orthographic {
            self.camera.ortho_half_height
        } else {
            self.camera.distance
        };
        let target_scale = if self.camera_target.orthographic {
            self.camera_target.ortho_half_height
        } else {
            self.camera_target.distance
        };
        yaw_error > CAMERA_SETTLE_ANGLE
            || pitch_error > CAMERA_SETTLE_ANGLE
            || position_error > CAMERA_SETTLE_POSITION_MM
            || (current_scale.ln() - target_scale.ln()).abs() > CAMERA_SETTLE_LOG_SCALE
    }

    pub(super) fn camera_interaction_active(&self) -> bool {
        self.animation_active
            || self.camera.morph < 1.0
            || self.camera_following()
            || (!self.keyboard_camera_suppressed && !self.held_camera_keys.is_empty())
            || self.orbit_velocity[0].abs() >= ORBIT_INERTIA_STOP_SPEED
            || self.orbit_velocity[1].abs() >= ORBIT_INERTIA_STOP_SPEED
            || self.zoom_velocity.abs() >= ZOOM_INERTIA_STOP_SPEED
    }

    pub(super) fn record_orbit_sample(&mut self, at: Instant, delta: [f32; 2], elapsed: f32) {
        while self.orbit_samples.front().is_some_and(|(sample_at, _, _)| {
            at.duration_since(*sample_at) > ORBIT_INERTIA_SAMPLE_WINDOW
        }) {
            self.orbit_samples.pop_front();
        }
        self.orbit_samples.push_back((
            at,
            delta,
            elapsed.clamp(0.001, ORBIT_INERTIA_SAMPLE_WINDOW.as_secs_f32()),
        ));
        self.orbit_input_distance += delta[0].hypot(delta[1]) / 0.008;
        self.last_orbit_input = Some(at);
    }

    pub(super) fn start_orbit_inertia(&mut self, at: Instant) {
        self.orbit_velocity = [0.0; 2];
        if self.orbit_input_distance < MIN_ORBIT_INERTIA_INPUT_PIXELS
            || self.orbit_samples.is_empty()
        {
            self.orbit_samples.clear();
            self.orbit_input_distance = 0.0;
            self.last_orbit_input = None;
            return;
        }
        while self.orbit_samples.front().is_some_and(|(sample_at, _, _)| {
            at.duration_since(*sample_at) > ORBIT_INERTIA_SAMPLE_WINDOW
        }) {
            self.orbit_samples.pop_front();
        }
        let Some((first_at, _, first_elapsed)) = self.orbit_samples.front().copied() else {
            self.orbit_input_distance = 0.0;
            self.last_orbit_input = None;
            return;
        };
        let total = self
            .orbit_samples
            .iter()
            .fold([0.0_f32; 2], |mut total, (_, delta, _)| {
                total[0] += delta[0];
                total[1] += delta[1];
                total
            });
        let duration = (at.duration_since(first_at).as_secs_f32() + first_elapsed)
            .clamp(0.016, ORBIT_INERTIA_SAMPLE_WINDOW.as_secs_f32());
        self.orbit_velocity = [
            (total[0] / duration).clamp(-8.0, 8.0),
            (total[1] / duration).clamp(-8.0, 8.0),
        ];
        self.orbit_samples.clear();
        self.orbit_input_distance = 0.0;
        self.last_orbit_input = None;
    }

    fn record_zoom_sample(&mut self, at: Instant, log_delta: f32, elapsed: f32) {
        while self.zoom_samples.front().is_some_and(|(sample_at, _, _)| {
            at.duration_since(*sample_at) > ORBIT_INERTIA_SAMPLE_WINDOW
        }) {
            self.zoom_samples.pop_front();
        }
        self.zoom_samples.push_back((
            at,
            log_delta,
            elapsed.clamp(0.001, ORBIT_INERTIA_SAMPLE_WINDOW.as_secs_f32()),
        ));
        self.last_zoom_input = Some(at);
    }

    pub(super) fn start_zoom_inertia(&mut self, at: Instant) {
        self.zoom_velocity = 0.0;
        while self.zoom_samples.front().is_some_and(|(sample_at, _, _)| {
            at.duration_since(*sample_at) > ORBIT_INERTIA_SAMPLE_WINDOW
        }) {
            self.zoom_samples.pop_front();
        }
        let Some((first_at, _, first_elapsed)) = self.zoom_samples.front().copied() else {
            self.last_zoom_input = None;
            return;
        };
        let total = self
            .zoom_samples
            .iter()
            .map(|(_, delta, _)| delta)
            .sum::<f32>();
        let duration = (at.duration_since(first_at).as_secs_f32() + first_elapsed)
            .clamp(0.016, ORBIT_INERTIA_SAMPLE_WINDOW.as_secs_f32());
        let velocity = (total / duration).clamp(-4.0, 4.0);
        if velocity.abs() >= ZOOM_INERTIA_STOP_SPEED {
            self.zoom_velocity = velocity;
        }
        self.zoom_samples.clear();
        self.last_zoom_input = None;
    }

    fn apply_held_camera_keys(&mut self, dt: f32) {
        if self.keyboard_camera_suppressed || self.held_camera_keys.is_empty() || dt <= 0.0 {
            return;
        }
        let key_down = |key| self.held_camera_keys.contains(&key);
        let orbit_yaw =
            key_down(CameraKey::OrbitRight) as i32 - key_down(CameraKey::OrbitLeft) as i32;
        let orbit_pitch =
            key_down(CameraKey::OrbitDown) as i32 - key_down(CameraKey::OrbitUp) as i32;
        self.camera_target.yaw += orbit_yaw as f32 * KEYBOARD_ORBIT_SPEED * dt;
        self.camera_target.pitch = (self.camera_target.pitch
            + orbit_pitch as f32 * KEYBOARD_ORBIT_SPEED * dt)
            .clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH);

        let horizontal = key_down(CameraKey::PanRight) as i32 - key_down(CameraKey::PanLeft) as i32;
        let forward =
            key_down(CameraKey::PanForward) as i32 - key_down(CameraKey::PanBackward) as i32;
        let vertical = key_down(CameraKey::Raise) as i32 - key_down(CameraKey::Lower) as i32;
        let pan_length = ((horizontal * horizontal + forward * forward) as f32).sqrt();
        if pan_length > 0.0 || vertical != 0 {
            let scale = if self.camera_target.orthographic {
                self.camera_target.ortho_half_height
            } else {
                self.camera_target.distance
            };
            let step = scale * KEYBOARD_PAN_SCALE_SPEED * dt / pan_length.max(1.0);
            let (right, _) = self.camera_target.screen_axes();
            let (sin_yaw, cos_yaw) = self.camera_target.yaw.sin_cos();
            let forward_axis = [-cos_yaw, -sin_yaw, 0.0];
            for axis in 0..2 {
                self.camera_target.target[axis] +=
                    (right[axis] * horizontal as f32 + forward_axis[axis] * forward as f32) * step;
            }
            self.camera_target.target[2] += vertical as f32 * scale * KEYBOARD_PAN_SCALE_SPEED * dt;
        }

        let zoom = key_down(CameraKey::ZoomOut) as i32 - key_down(CameraKey::ZoomIn) as i32;
        if zoom != 0 {
            let factor = (zoom as f32 * KEYBOARD_ZOOM_LOG_SPEED * dt).exp();
            if self.camera_target.orthographic {
                self.camera_target.ortho_half_height = (self.camera_target.ortho_half_height
                    * factor)
                    .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
            } else {
                self.camera_target.distance = (self.camera_target.distance * factor)
                    .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
            }
        }
    }

    pub(super) fn pan_by_pixels(&mut self, dx: f32, dy: f32) {
        self.prepare_pointer_camera_delta();
        let (right, up) = self.camera.screen_axes();
        let focal_scale = 1.0 / (self.camera.fov_degrees.to_radians() * 0.5).tan();
        let world_per_pixel = if self.camera.orthographic {
            2.0 * self.camera.ortho_half_height / self.scene_view_height.max(1) as f32
        } else {
            2.0 * self.camera.distance / (focal_scale * self.scene_view_height.max(1) as f32)
        };
        for axis in 0..3 {
            self.camera.target[axis] += (-right[axis] * dx + up[axis] * dy) * world_per_pixel;
        }
        self.update_camera();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn set_fov_degrees(&mut self, requested: f32) {
        self.camera.fov_degrees = requested.clamp(1.0, 120.0);
        self.camera_target.fov_degrees = self.camera.fov_degrees;
        self.update_camera();
    }

    pub(super) fn toggle_projection(&mut self) {
        let focal_scale = 1.0 / (self.camera.fov_degrees.to_radians() * 0.5).tan();
        if self.camera.orthographic {
            self.camera.distance = (self.camera.ortho_half_height * focal_scale)
                .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
            self.camera.orthographic = false;
        } else {
            self.camera.ortho_half_height = self.camera.distance / focal_scale;
            self.camera.orthographic = true;
        }
        self.camera_target.orthographic = self.camera.orthographic;
        self.camera_target.distance = self.camera.distance;
        self.camera_target.ortho_half_height = self.camera.ortho_half_height;
        self.update_camera();
    }

    pub(super) fn set_camera_view(&mut self, view: CameraView) {
        self.camera_target = self.camera;
        let (yaw, pitch) = match view {
            CameraView::PositiveX => (0.0, 0.0),
            CameraView::NegativeX => (std::f32::consts::PI, 0.0),
            CameraView::PositiveY => (std::f32::consts::FRAC_PI_2, 0.0),
            CameraView::NegativeY => (-std::f32::consts::FRAC_PI_2, 0.0),
            CameraView::PositiveZ => (self.camera.yaw, MAX_CAMERA_PITCH),
            CameraView::NegativeZ => (self.camera.yaw, -MAX_CAMERA_PITCH),
        };
        self.camera_target.yaw = self.camera.yaw + shortest_angle(self.camera.yaw, yaw);
        self.camera_target.pitch = pitch;
        self.cancel_camera_inertia();
        self.update_camera();
    }

    pub(super) fn zoom_by_log(&mut self, log_delta: f32) {
        self.interrupt_keyboard_camera_motion();
        self.apply_zoom_delta(log_delta, None);
    }

    pub(super) fn zoom_by_log_gesture(&mut self, log_delta: f32, at: Instant, elapsed: f32) {
        self.prepare_pointer_camera_delta();
        self.apply_zoom_delta(log_delta, Some((at, elapsed)));
    }

    fn apply_zoom_delta(&mut self, log_delta: f32, sample: Option<(Instant, f32)>) {
        if self.camera.orthographic {
            self.camera.ortho_half_height = (self.camera.ortho_half_height * log_delta.exp())
                .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
        } else {
            self.camera.distance = (self.camera.distance * log_delta.exp())
                .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
        }
        if let Some((at, elapsed)) = sample {
            self.record_zoom_sample(at, log_delta, elapsed);
        } else {
            self.zoom_samples.clear();
            self.last_zoom_input = None;
        }
        self.sync_camera_target_to_actual();
        self.update_camera();
    }

    pub(super) fn orbit_by_pixels(&mut self, dx: f32, dy: f32, elapsed: f32) {
        let now = Instant::now();
        if self
            .last_orbit_input
            .is_none_or(|last| now.duration_since(last) > Duration::from_millis(250))
        {
            self.orbit_samples.clear();
            self.orbit_input_distance = 0.0;
        }
        self.prepare_pointer_camera_delta();
        self.camera.yaw -= dx * 0.008;
        self.camera.pitch =
            (self.camera.pitch + dy * 0.008).clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH);
        self.record_orbit_sample(now, [-dx * 0.008, dy * 0.008], elapsed);
        self.update_camera();
    }

    #[cfg(target_os = "macos")]
    pub(super) fn orbit_by_trackpad_points(&mut self, dx: f32, dy: f32) {
        const TRACKPAD_RADIANS_PER_POINT: f32 = 0.002;
        let now = Instant::now();
        let elapsed = self
            .last_orbit_input
            .map(|last| now.duration_since(last).as_secs_f32().clamp(0.001, 0.1))
            .unwrap_or(0.016);
        if self
            .last_orbit_input
            .is_none_or(|last| now.duration_since(last) > Duration::from_millis(250))
        {
            self.orbit_samples.clear();
            self.orbit_input_distance = 0.0;
        }
        self.prepare_pointer_camera_delta();
        self.camera.yaw -= dx * TRACKPAD_RADIANS_PER_POINT;
        self.camera.pitch = (self.camera.pitch + dy * TRACKPAD_RADIANS_PER_POINT)
            .clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH);
        self.record_orbit_sample(
            now,
            [
                -dx * TRACKPAD_RADIANS_PER_POINT,
                dy * TRACKPAD_RADIANS_PER_POINT,
            ],
            elapsed,
        );
        self.update_camera();
    }

    #[cfg(target_os = "windows")]
    pub(super) fn orbit_by_windows_trackpad_points(
        &mut self,
        dx: f32,
        dy: f32,
        at: Instant,
        sample_inertia: bool,
    ) {
        const TRACKPAD_RADIANS_PER_POINT: f32 = 0.002;
        if self
            .last_orbit_input
            .is_none_or(|last| at.duration_since(last) > Duration::from_millis(250))
        {
            self.orbit_samples.clear();
            self.orbit_input_distance = 0.0;
        }
        let elapsed = self
            .last_orbit_input
            .map(|last| at.duration_since(last).as_secs_f32().clamp(0.01, 0.1))
            .unwrap_or(0.05);
        self.prepare_pointer_camera_delta();
        self.camera.yaw -= dx * TRACKPAD_RADIANS_PER_POINT;
        self.camera.pitch = (self.camera.pitch + dy * TRACKPAD_RADIANS_PER_POINT)
            .clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH);
        if sample_inertia {
            self.record_orbit_sample(
                at,
                [
                    -dx * TRACKPAD_RADIANS_PER_POINT,
                    dy * TRACKPAD_RADIANS_PER_POINT,
                ],
                elapsed,
            );
        } else {
            self.orbit_samples.clear();
            self.orbit_input_distance = 0.0;
            self.last_orbit_input = None;
        }
        self.update_camera();
    }

    pub(super) fn advance_camera(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        self.apply_held_camera_keys(dt);
        let morphing = self.camera.morph < 1.0;
        if morphing {
            self.camera.morph = (now.duration_since(self.morph_started).as_secs_f32()
                / self.morph_duration.as_secs_f32())
            .clamp(0.0, 1.0);
        }
        if morphing && self.camera.morph >= 1.0 {
            self.compact_morph_pipeline();
        }
        if dt <= 0.0 {
            return;
        }
        let rotating = self.orbit_velocity[0].abs() >= ORBIT_INERTIA_STOP_SPEED
            || self.orbit_velocity[1].abs() >= ORBIT_INERTIA_STOP_SPEED;
        let zooming = self.zoom_velocity.abs() >= ZOOM_INERTIA_STOP_SPEED;
        let following = self.camera_following();
        if !rotating && !zooming && !following && !morphing {
            self.orbit_velocity = [0.0; 2];
            self.zoom_velocity = 0.0;
            return;
        }
        if rotating {
            self.camera.yaw += self.orbit_velocity[0] * dt;
            self.camera.pitch = (self.camera.pitch + self.orbit_velocity[1] * dt)
                .clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH);
        }
        if zooming {
            let current_scale = if self.camera.orthographic {
                self.camera.ortho_half_height
            } else {
                self.camera.distance
            };
            let next_scale = (current_scale * (self.zoom_velocity * dt).exp())
                .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
            if (next_scale - current_scale).abs() <= f32::EPSILON {
                self.zoom_velocity = 0.0;
            } else if self.camera.orthographic {
                self.camera.ortho_half_height = next_scale;
            } else {
                self.camera.distance = next_scale;
            }
        }
        if rotating || zooming {
            // Inertia moves the actual camera; keep the follow target in lockstep
            // so it cannot pull the camera back on the next frame.
            self.sync_camera_target_to_actual();
        } else if following {
            let alpha = 1.0 - (-dt / CAMERA_FOLLOW_TIME_CONSTANT).exp();
            self.camera.yaw += shortest_angle(self.camera.yaw, self.camera_target.yaw) * alpha;
            self.camera.pitch += (self.camera_target.pitch - self.camera.pitch) * alpha;
            for axis in 0..3 {
                self.camera.target[axis] +=
                    (self.camera_target.target[axis] - self.camera.target[axis]) * alpha;
            }
            let current_scale = if self.camera.orthographic {
                self.camera.ortho_half_height
            } else {
                self.camera.distance
            };
            let target_scale = if self.camera_target.orthographic {
                self.camera_target.ortho_half_height
            } else {
                self.camera_target.distance
            };
            let next_scale =
                (current_scale.ln() + (target_scale.ln() - current_scale.ln()) * alpha).exp();
            if self.camera.orthographic {
                self.camera.ortho_half_height = next_scale;
            } else {
                self.camera.distance = next_scale;
            }
            if !self.camera_following() {
                self.camera.yaw = self.camera_target.yaw;
                self.camera.pitch = self.camera_target.pitch;
                self.camera.target = self.camera_target.target;
                self.camera.distance = self.camera_target.distance;
                self.camera.ortho_half_height = self.camera_target.ortho_half_height;
            }
        }
        let damping = (-5.0 * dt).exp();
        self.orbit_velocity[0] *= damping;
        self.orbit_velocity[1] *= damping;
        self.zoom_velocity *= damping;
        if self.orbit_velocity[0].abs() < ORBIT_INERTIA_STOP_SPEED {
            self.orbit_velocity[0] = 0.0;
        }
        if self.orbit_velocity[1].abs() < ORBIT_INERTIA_STOP_SPEED {
            self.orbit_velocity[1] = 0.0;
        }
        if self.zoom_velocity.abs() < ZOOM_INERTIA_STOP_SPEED {
            self.zoom_velocity = 0.0;
        }
        if rotating || zooming || following || morphing {
            self.update_camera();
        }
    }
}
