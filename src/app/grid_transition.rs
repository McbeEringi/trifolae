use crate::{
    camera::Camera,
    time::{Duration, Instant},
};

const GRID_FADE_DURATION: Duration = Duration::from_millis(200);
const GRID_SWITCH_MARGIN: f32 = 0.06;
const XY_PLANE_WEIGHT: f32 = 2.0;

pub(super) struct GridTransition {
    target: usize,
    fade: Option<GridFade>,
    camera_reset_pending: bool,
}

struct GridFade {
    from: [f32; 3],
    started: Instant,
}

impl GridTransition {
    pub(super) fn new(camera: Camera) -> Self {
        Self {
            target: if camera.orthographic {
                closest_plane(plane_scores(camera))
            } else {
                0
            },
            fade: None,
            camera_reset_pending: false,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.fade.is_some()
    }

    pub(super) fn set_camera_reset_pending(&mut self, pending: bool) {
        self.camera_reset_pending = pending;
    }

    pub(super) fn advance(&mut self, camera: Camera, camera_following: bool, now: Instant) -> bool {
        if !camera.orthographic {
            return false;
        }

        let was_fading = self.is_active();
        let scores = plane_scores(camera);
        let candidate = closest_plane(scores);
        // A completed reset should choose the best plane without inheriting the orbit's hysteresis.
        let reset_completed = !camera_following && std::mem::take(&mut self.camera_reset_pending);
        if candidate != self.target
            && (reset_completed || scores[candidate] > scores[self.target] + GRID_SWITCH_MARGIN)
        {
            self.fade = Some(GridFade {
                from: self.opacity(now),
                started: now,
            });
            self.target = candidate;
        } else if self
            .fade
            .as_ref()
            .is_some_and(|fade| now.duration_since(fade.started) >= GRID_FADE_DURATION)
        {
            self.fade = None;
        }
        // Present the final one-plane frame even when the fade has just ended.
        was_fading || self.is_active()
    }

    pub(super) fn opacity(&self, now: Instant) -> [f32; 3] {
        let mut target = [0.0; 3];
        target[self.target] = 1.0;
        let Some(fade) = &self.fade else {
            return target;
        };
        let t = (now.duration_since(fade.started).as_secs_f32() / GRID_FADE_DURATION.as_secs_f32())
            .min(1.0);
        let eased = t * t * (3.0 - 2.0 * t);
        std::array::from_fn(|plane| fade.from[plane] * (1.0 - eased) + target[plane] * eased)
    }
}

fn plane_scores(camera: Camera) -> [f32; 3] {
    let [x, y, z] = camera.orbit_direction().map(f32::abs);
    [XY_PLANE_WEIGHT * z, x, y] // XY, YZ, XZ
}

fn closest_plane([xy, yz, xz]: [f32; 3]) -> usize {
    if xy >= yz.max(xz) {
        0
    } else if yz >= xz {
        1
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn resetting_the_camera_fades_to_xy_from_either_vertical_plane() {
        let now = Instant::now();
        let reset_camera = Camera {
            orthographic: true,
            ..Camera::default()
        };
        assert_eq!(
            GridTransition::new(reset_camera).opacity(now),
            [1.0, 0.0, 0.0]
        );
        for yaw in [0.0, FRAC_PI_2] {
            let mut grid = GridTransition::new(Camera {
                yaw,
                pitch: 0.0,
                ..reset_camera
            });
            let original = grid.opacity(now);
            assert!(!grid.advance(reset_camera, false, now));
            grid.set_camera_reset_pending(true);
            assert!(!grid.advance(reset_camera, true, now));
            assert_eq!(grid.opacity(now), original);
            assert!(grid.advance(reset_camera, false, now));
            assert_eq!(grid.opacity(now), original);
            assert_eq!(grid.opacity(now + GRID_FADE_DURATION), [1.0, 0.0, 0.0]);
        }
    }

    #[test]
    fn grid_waits_for_the_switch_margin_in_both_directions() {
        let now = Instant::now();
        let mut camera = Camera {
            orthographic: true,
            yaw: 0.0,
            pitch: 0.0,
            ..Camera::default()
        };
        let mut grid = GridTransition::new(camera);
        assert_eq!(grid.opacity(now), [0.0, 1.0, 0.0]);

        camera.yaw = 0.81;
        assert!(!grid.advance(camera, false, now));
        camera.yaw = 0.85;
        assert!(grid.advance(camera, false, now));
        assert_eq!(grid.opacity(now + GRID_FADE_DURATION / 2), [0.0, 0.5, 0.5]);

        let finished = now + GRID_FADE_DURATION;
        camera.yaw = 0.76;
        assert!(grid.advance(camera, false, finished));
        assert!(!grid.is_active());
        assert_eq!(grid.opacity(finished), [0.0, 0.0, 1.0]);
        camera.yaw = 0.72;
        assert!(grid.advance(camera, false, finished));
        assert_eq!(grid.opacity(finished + GRID_FADE_DURATION), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn grid_retargets_from_the_current_mix_and_settles_after_camera_stops() {
        let now = Instant::now();
        let mut camera = Camera {
            orthographic: true,
            yaw: 0.0,
            pitch: FRAC_PI_2,
            ..Camera::default()
        };
        let mut grid = GridTransition::new(camera);
        camera.pitch = 0.0;
        grid.advance(camera, false, now);

        let middle = now + GRID_FADE_DURATION / 2;
        camera.yaw = FRAC_PI_2;
        assert_eq!(grid.opacity(middle), [0.5, 0.5, 0.0]);
        grid.advance(camera, false, middle);
        assert_eq!(grid.opacity(middle), [0.5, 0.5, 0.0]);
        assert_eq!(
            grid.opacity(middle + GRID_FADE_DURATION / 2),
            [0.25, 0.25, 0.5]
        );

        let finished = middle + GRID_FADE_DURATION;
        assert!(grid.advance(camera, false, finished));
        assert!(!grid.advance(camera, false, finished));
        assert_eq!(grid.opacity(finished), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn perspective_grid_always_uses_xy() {
        let camera = Camera {
            yaw: 0.0,
            pitch: 0.0,
            ..Camera::default()
        };
        let now = Instant::now();
        let mut grid = GridTransition::new(camera);
        assert!(!grid.advance(camera, false, now));
        assert_eq!(grid.opacity(now), [1.0, 0.0, 0.0]);
    }
}
