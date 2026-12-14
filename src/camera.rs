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
