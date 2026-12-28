use std::f32::consts::FRAC_PI_2;

use anyhow::Context;
use glam::{camera, Mat4, Quat, Vec3, Vec3A, Vec4};
use rend3::types::{Camera, DirectionalLight, Handedness};
use rend3_test::{no_gpu_return, test_attr, FrameRenderSettings, TestRunner, Threshold};

#[test_attr]
pub async fn shadows() -> anyhow::Result<()> {
    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    let runner = TestRunner::builder().iad(iad.clone()).handedness(Handedness::Left).build().await?;

    let _light = runner.add_directional_light(Vec3::new(-1.0, -1.0, 1.0));

    let material1 = runner.add_lit_material(Vec4::new(0.25, 0.5, 0.75, 1.0));

    let _plane = runner.plane(material1, Mat4::from_rotation_x(-FRAC_PI_2));

    runner.set_camera_data(Camera {
        projection: rend3::types::CameraProjection::Orthographic { size: Vec3A::new(2.5, 2.5, 5.0) },
        view: camera::lh::view::look_at_mat4(Vec3::new(0.0, 1.0, -1.0), Vec3::ZERO, Vec3::Y),
    });

    let file_name = "tests/results/shadow/plane.png";
    runner
        .render_and_compare(
            FrameRenderSettings::new().size(256)?,
            file_name,
            Threshold::Percentile { percentile: 0.5, threshold: 0.04 },
        )
        .await?;

    let material2 = runner.add_lit_material(Vec4::new(0.75, 0.5, 0.25, 1.0));

    let _cube = runner.cube(
        material2,
        Mat4::from_scale_rotation_translation(Vec3::splat(0.25), Quat::IDENTITY, Vec3::new(0.25, 0.25, -0.25)),
    );

    let file_name = "tests/results/shadow/cube.png";
    runner
        .render_and_compare(
            FrameRenderSettings::new().size(256)?,
            file_name,
            Threshold::Percentile { percentile: 0.5, threshold: 0.04 },
        )
        .await?;

    Ok(())
}

/// Lights a wall with one light per color channel, given as distance and resolution. Two bars that are longer than the
/// shadow maps cast a shadow on it, which has to end where the shadow map of each light ends.
async fn shadow_bounds(lights: &[(f32, u16)]) -> anyhow::Result<()> {
    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    let runner = TestRunner::builder().iad(iad.clone()).handedness(Handedness::Left).build().await?;

    let _lights: Vec<_> = lights
        .iter()
        .enumerate()
        .map(|(channel, &(distance, resolution))| {
            runner.renderer.add_directional_light(DirectionalLight {
                color: Vec3::AXES[channel],
                resolution,
                intensity: 1.0,
                direction: Vec3::Z,
                distance,
            })
        })
        .collect();

    let material = runner.add_lit_material(Vec4::ONE);
    let cuboid = |center, half_size| {
        runner.cube(material.clone(), Mat4::from_scale_rotation_translation(half_size, Quat::IDENTITY, center))
    };
    let _wall = cuboid(Vec3::new(0.0, 0.0, 0.01), Vec3::new(2.0, 2.0, 0.01));
    // The camera is between the bars and the wall, so it only sees the shadows.
    let _horizontal = cuboid(Vec3::new(0.0, 0.2, -0.65), Vec3::new(2.0, 0.1, 0.01));
    let _vertical = cuboid(Vec3::new(-0.3, 0.0, -0.65), Vec3::new(0.1, 2.0, 0.01));

    runner.set_camera_data(Camera {
        projection: rend3::types::CameraProjection::Orthographic { size: Vec3A::new(4.0, 4.0, 0.6) },
        view: camera::lh::view::look_at_mat4(Vec3::new(0.0, 0.0, -0.25), Vec3::ZERO, Vec3::Y),
    });

    let image = runner.render_frame(FrameRenderSettings::new().size(128)?).await?;
    for (pixel_x, pixel_y, pixel) in image.enumerate_pixels() {
        let x = (pixel_x as f32 + 0.5) / 32.0 - 2.0;
        let y = 2.0 - (pixel_y as f32 + 0.5) / 32.0;

        // Negative inside of the bars or the shadow map
        let bars = f32::min((y - 0.2).abs() - 0.1, (x + 0.3).abs() - 0.1);
        for (channel, &(distance, _)) in lights.iter().enumerate() {
            let shadow_map = f32::max(x.abs(), y.abs()) - distance / 2.0;

            // The edges are blurry.
            if bars.abs() < 0.04 || shadow_map.abs() < 0.04 {
                continue;
            }

            let expect_shadow = bars < 0.0 && shadow_map < 0.0;
            assert_eq!(pixel[channel] == 0, expect_shadow, "light {channel} at {x}, {y}: {pixel:?}");
        }
    }

    Ok(())
}

#[test_attr]
pub async fn shadow_bounds_single_light() -> anyhow::Result<()> {
    shadow_bounds(&[(2.0, 256)]).await
}

#[test_attr]
pub async fn shadow_bounds_multiple_lights() -> anyhow::Result<()> {
    shadow_bounds(&[(2.0, 256), (1.0, 128), (1.5, 128)]).await
}

/// A light can point straight down or up. The shadow map used to have no valid orientation then.
#[test_attr]
pub async fn vertical_light() -> anyhow::Result<()> {
    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    // The side of the plane that the light and the camera are on.
    for side in [1.0, -1.0] {
        let runner = TestRunner::builder().iad(iad.clone()).handedness(Handedness::Left).build().await?;

        let _light = runner.renderer.add_directional_light(DirectionalLight {
            color: Vec3::ONE,
            resolution: 256,
            intensity: 1.0,
            direction: Vec3::new(0.0, -side, 0.0),
            distance: 2.0,
        });

        let material = runner.add_lit_material(Vec4::ONE);
        let cuboid = |center, half_size| {
            runner.cube(material.clone(), Mat4::from_scale_rotation_translation(half_size, Quat::IDENTITY, center))
        };
        let _plane = cuboid(Vec3::new(0.0, -0.01 * side, 0.0), Vec3::new(2.0, 0.01, 2.0));
        // The camera is between the box and the plane, so it only sees the shadow.
        let _box = cuboid(Vec3::new(0.3, 0.65 * side, -0.2), Vec3::new(0.2, 0.01, 0.1));

        runner.set_camera_data(Camera {
            projection: rend3::types::CameraProjection::Orthographic { size: Vec3A::new(2.0, 2.0, 0.6) },
            view: camera::lh::view::look_at_mat4(Vec3::new(0.0, 0.25 * side, 0.0), Vec3::ZERO, Vec3::Z),
        });

        let image = runner.render_frame(FrameRenderSettings::new().size(128)?).await?;
        for (pixel_x, pixel_y, pixel) in image.enumerate_pixels() {
            let x = ((pixel_x as f32 + 0.5) / 64.0 - 1.0) * side;
            let z = 1.0 - (pixel_y as f32 + 0.5) / 64.0;

            // Negative inside of the box
            let distance = f32::max((x - 0.3).abs() - 0.2, (z + 0.2).abs() - 0.1);

            // The edges are blurry.
            if distance.abs() < 0.04 {
                continue;
            }

            assert_eq!(pixel[0] == 0, distance < 0.0, "light from side {side} at {x}, {z}: {pixel:?}");
        }
    }

    Ok(())
}
