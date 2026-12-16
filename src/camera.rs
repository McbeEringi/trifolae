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
        let vertical_distance = extent(up) * focal_scale / (2.0 * fill);
        let horizontal_distance = extent(right) * focal_scale / (2.0 * aspect * fill);
        self.distance = vertical_distance.max(horizontal_distance);
        self.ortho_half_height = self.distance / focal_scale;
        self
    }

    pub(crate) fn screen_axes(self) -> ([f32; 3], [f32; 3]) {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        let right = [-sin_yaw, cos_yaw, 0.0];
        let up = [-cos_yaw * sin_pitch, -sin_yaw * sin_pitch, cos_pitch];
        (right, up)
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
