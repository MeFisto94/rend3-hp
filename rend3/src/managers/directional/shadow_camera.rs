use glam::{
    camera::{lh, rh},
    Vec3, Vec3A,
};
use rend3_types::{Camera, CameraProjection, Handedness};

use crate::managers::{CameraState, InternalDirectionalLight};

pub(super) fn shadow_camera(l: &InternalDirectionalLight, user_camera: &CameraState) -> CameraState {
    let camera_location = user_camera.location();

    let shadow_texel_size = l.inner.distance / l.inner.resolution as f32;

    let look_at = match user_camera.handedness() {
        Handedness::Left => lh::view::look_at_mat4,
        Handedness::Right => rh::view::look_at_mat4,
    };

    // Up must not be parallel to the direction of the light.
    let up = if l.inner.direction.normalize().y.abs() < 0.999 { Vec3::Y } else { Vec3::Z };

    let origin_view = look_at(Vec3::ZERO, l.inner.direction, up);
    let camera_origin_view = origin_view.transform_point3(camera_location);

    let offset = camera_origin_view.truncate() % shadow_texel_size;
    let shadow_location = camera_origin_view - Vec3::from((offset, 0.0));

    let inv_origin_view = origin_view.inverse();
    let new_shadow_location = inv_origin_view.transform_point3(shadow_location);

    CameraState::new(
        Camera {
            projection: CameraProjection::Orthographic { size: Vec3A::splat(l.inner.distance) },
            view: look_at(new_shadow_location, new_shadow_location + l.inner.direction, up),
        },
        user_camera.handedness(),
        None,
    )
}
