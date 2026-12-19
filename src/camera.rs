pub(crate) const REFERENCE_CUBE_SIZE_MM: f32 = 50.0;

#[derive(Clone, Copy)]
pub(crate) struct Camera {
    pub(crate) target: [f32; 3],
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    pub(crate) distance: f32,
    pub(crate) ortho_half_height: f32,
    pub(crate) fov_degrees: f32,
    pub(crate) orthographic: bool,
    pub(crate) morph: f32,
}

#[derive(Clone, Copy)]
pub(crate) enum CameraView {
    PositiveX,
    NegativeX,
    PositiveY,
    NegativeY,
    PositiveZ,
    NegativeZ,
}

impl Camera {
    pub(crate) fn fit_scene(
        mut self,
        (minimum, maximum): ([f32; 3], [f32; 3]),
        width: u32,
        height: u32,
    ) -> Self {
        let side_mm = (0..3)
            .map(|axis| {
                let target = self.target[axis];
                2.0 * (minimum[axis] - target)
                    .abs()
                    .max((maximum[axis] - target).abs())
            })
            .fold(REFERENCE_CUBE_SIZE_MM, f32::max);
        let (right, up) = self.screen_axes();
        let extent = |axis: [f32; 3]| side_mm * axis.into_iter().map(f32::abs).sum::<f32>();
        let focal_scale = 1.0 / (self.fov_degrees.to_radians() * 0.5).tan();
        let aspect = width.max(1) as f32 / height.max(1) as f32;
        let fill = 0.72;
        let vertical_half_height = extent(up) / (2.0 * fill);
        let horizontal_half_height = extent(right) / (2.0 * aspect * fill);
        self.ortho_half_height = vertical_half_height.max(horizontal_half_height);
        self.distance = self.ortho_half_height * focal_scale;
        self
    }

    pub(crate) fn orthographic_depth(self, (min, max): ([f32; 3], [f32; 3])) -> [f32; 3] {
        if (0..3)
            .any(|axis| !min[axis].is_finite() || !max[axis].is_finite() || min[axis] > max[axis])
        {
            return [0.0; 3];
        }

        let forward = self.orbit_direction().map(|component| -component);
        let mut near = 0.0;
        let mut far = 0.0;
        let mut diagonal = 0.0_f32;
        let mut magnitude = 0.0_f32;
        for axis in 0..3 {
            let a = (min[axis] - self.target[axis]) * forward[axis];
            let b = (max[axis] - self.target[axis]) * forward[axis];
            near += a.min(b);
            far += a.max(b);
            diagonal = diagonal.hypot(max[axis] - min[axis]);
            magnitude = magnitude
                .max(min[axis].abs())
                .max(max[axis].abs())
                .max(self.target[axis].abs());
        }
        // Start outside the surface hit tolerance, with room for roundoff at large coordinates.
        let margin = (magnitude * (8.0 * f32::EPSILON)).max(0.01);
        [
            near - margin,
            far - near + 2.0 * margin,
            diagonal + 2.0 * margin,
        ]
    }

    pub(crate) fn toggle_projection(&mut self) {
        let focal_scale = 1.0 / (self.fov_degrees.to_radians() * 0.5).tan();
        if self.orthographic {
            self.distance = self.ortho_half_height * focal_scale;
        } else {
            self.ortho_half_height = self.distance / focal_scale;
        }
        self.orthographic = !self.orthographic;
    }

    pub(crate) fn screen_axes(self) -> ([f32; 3], [f32; 3]) {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        let right = [-sin_yaw, cos_yaw, 0.0];
        let up = [-cos_yaw * sin_pitch, -sin_yaw * sin_pitch, cos_pitch];
        (right, up)
    }

    pub(crate) fn orbit_direction(self) -> [f32; 3] {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        [cos_yaw * cos_pitch, sin_yaw * cos_pitch, sin_pitch]
    }
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: [0.0; 3],
            yaw: std::f32::consts::FRAC_PI_4,
            pitch: 0.35,
            distance: 80.0,
            ortho_half_height: 40.0,
            fov_degrees: 55.0,
            orthographic: false,
            morph: 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Camera;

    #[test]
    fn orthographic_depth_covers_the_scene_and_ignores_perspective_parameters() {
        let bounds = ([10.0, -5.0, -5.0], [20.0, 5.0, 5.0]);
        let camera = Camera {
            target: [5.0, 1.0, 2.0],
            yaw: 0.0,
            pitch: 0.0,
            orthographic: true,
            ..Camera::default()
        };
        let depth = camera.orthographic_depth(bounds);
        assert!(depth[0] < -15.0);
        assert!(depth[0] + depth[1] > -5.0);
        assert!(depth[2] > 3.0_f32.sqrt() * 10.0);
        let zoomed = Camera {
            distance: 5000.0,
            fov_degrees: 120.0,
            ortho_half_height: 0.5,
            ..camera
        };
        assert_eq!(zoomed.orthographic_depth(bounds), depth);
    }

    #[test]
    fn projection_round_trip_preserves_large_orthographic_scale() {
        let mut camera = Camera {
            orthographic: true,
            ortho_half_height: 5000.0,
            ..Camera::default()
        };
        camera.toggle_projection();
        assert!(camera.distance > 5000.0);
        camera.toggle_projection();
        assert!((camera.ortho_half_height - 5000.0).abs() < 0.001);
    }
}
