use anyhow::Context;
use glam::{Mat4, Quat, Vec3, Vec4};
use rend3::types::{Camera, Handedness, MeshBuilder, Object, ObjectMeshKind};
use rend3_routine::pbr::{AlbedoComponent, PbrMaterial, Transparency};
use rend3_test::{no_gpu_return, test_attr, FrameRenderSettings, TestRunner, Threshold};

/// Ensure that transparency is ordered correctly
//
// Todo: This test never fails, even if I remove the sort.
#[test_attr]
pub async fn transparency() -> anyhow::Result<()> {
    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    let runner = TestRunner::builder().iad(iad.clone()).handedness(Handedness::Left).build().await?;

    runner.set_camera_data(Camera {
        projection: rend3::types::CameraProjection::Raw(Mat4::IDENTITY),
        view: Mat4::IDENTITY,
    });

    let material1 = runner.add_transparent_material(Vec4::new(1.0, 0.0, 0.0, 0.5));
    let material2 = runner.add_transparent_material(Vec4::new(0.0, 1.0, 0.0, 0.5));
    let _object_left_1 = runner.plane(
        material1.clone(),
        Mat4::from_scale_rotation_translation(Vec3::new(-0.25, 0.25, 0.25), Quat::IDENTITY, Vec3::new(-0.5, 0.0, -0.5)),
    );

    let _object_left_2 = runner.plane(
        material2.clone(),
        Mat4::from_scale_rotation_translation(Vec3::new(-0.25, 0.25, 0.25), Quat::IDENTITY, Vec3::new(-0.5, 0.0, 0.5)),
    );

    let _object_right_2 = runner.plane(
        material2,
        Mat4::from_scale_rotation_translation(Vec3::new(-0.25, 0.25, 0.25), Quat::IDENTITY, Vec3::new(0.5, 0.0, 0.5)),
    );

    let _object_right_1 = runner.plane(
        material1,
        Mat4::from_scale_rotation_translation(Vec3::new(-0.25, 0.25, 0.25), Quat::IDENTITY, Vec3::new(0.5, 0.0, -0.5)),
    );

    runner
        .render_and_compare(FrameRenderSettings::new(), "tests/results/transparency/blending.png", Threshold::Mean(0.0))
        .await?;

    Ok(())
}

/// Transparent objects need to be blended from back to front, no matter in which order they were added,
/// and the result needs to be the same every frame.
#[test_attr]
pub async fn blending_order() -> anyhow::Result<()> {
    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    let runner = TestRunner::builder().iad(iad.clone()).handedness(Handedness::Left).build().await?;

    runner.set_camera_data(Camera {
        projection: rend3::types::CameraProjection::Raw(Mat4::IDENTITY),
        view: Mat4::IDENTITY,
    });

    // From far to near
    let layers = [(Vec3::X, 0.75), (Vec3::Y, 0.5), (Vec3::Z, 0.25)]
        .map(|(color, depth)| (runner.add_transparent_material(color.extend(0.5)), depth));

    let mut expected = None;
    for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
        let _objects = order.map(|index| {
            let (material, depth) = &layers[index];
            runner.plane(
                material.clone(),
                Mat4::from_scale_rotation_translation(
                    Vec3::new(-0.5, 0.5, 0.5),
                    Quat::IDENTITY,
                    Vec3::new(0.0, 0.0, *depth),
                ),
            )
        });

        for frame in 0..4 {
            let image = runner.render_frame(FrameRenderSettings::new()).await?;
            let [r, g, b, _] = image.get_pixel(image.width() / 2, image.height() / 2).0;

            assert!(b > g && g > r && r > 0, "wrong blending, order {order:?}, frame {frame}: {:?}", [r, g, b]);
            assert_eq!(*expected.get_or_insert([r, g, b]), [r, g, b], "order {order:?}, frame {frame}");
        }
    }

    Ok(())
}

/// Moving an object must not change what it is sorted by. This needs a mesh that isn't at the origin of its object.
#[test_attr]
pub async fn blending_order_after_move() -> anyhow::Result<()> {
    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    let runner = TestRunner::builder().iad(iad.clone()).handedness(Handedness::Left).build().await?;

    runner.set_camera_data(Camera {
        projection: rend3::types::CameraProjection::Raw(Mat4::IDENTITY),
        view: Mat4::IDENTITY,
    });

    let scale = Mat4::from_scale(Vec3::new(-0.5, 0.5, 0.5));

    // The object is at the camera, but its mesh is behind the other object.
    let mesh = MeshBuilder::new(
        [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)].map(|(x, y)| Vec3::new(x, y, 1.5)).to_vec(),
        Handedness::Left,
    )
    .with_indices(vec![0, 2, 1, 0, 3, 2])
    .build()?;
    let far = runner.add_object(Object {
        mesh_kind: ObjectMeshKind::Static(runner.add_mesh(mesh)?),
        material: runner.add_transparent_material(Vec4::new(1.0, 0.0, 0.0, 0.5)),
        transform: scale,
    });
    let _near = runner.plane(
        runner.add_transparent_material(Vec4::new(0.0, 1.0, 0.0, 0.5)),
        Mat4::from_translation(Vec3::new(0.0, 0.0, 0.25)) * scale,
    );

    for moved in [false, true] {
        if moved {
            runner.set_object_transform(&far, scale);
        }

        let image = runner.render_frame(FrameRenderSettings::new()).await?;
        let [r, g, b, _] = image.get_pixel(image.width() / 2, image.height() / 2).0;
        assert!(g > r && r > 0, "wrong blending, moved: {moved}: {:?}", [r, g, b]);
    }

    Ok(())
}

/// The layer of a material comes before the distance to the camera.
#[test_attr]
pub async fn blending_order_of_layers() -> anyhow::Result<()> {
    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    let runner = TestRunner::builder().iad(iad.clone()).handedness(Handedness::Left).build().await?;

    runner.set_camera_data(Camera {
        projection: rend3::types::CameraProjection::Raw(Mat4::IDENTITY),
        view: Mat4::IDENTITY,
    });

    let plane = |color: Vec3, depth: f32, sort_layer: i8| {
        let material = runner.add_material(PbrMaterial {
            albedo: AlbedoComponent::Value(color.extend(0.5)),
            unlit: true,
            transparency: Transparency::Blend,
            sort_layer,
            ..Default::default()
        });
        runner.plane(
            material,
            Mat4::from_translation(Vec3::new(0.0, 0.0, depth)) * Mat4::from_scale(Vec3::new(-0.5, 0.5, 0.5)),
        )
    };

    for (far_layer, near_layer) in [(0, 0), (-1, 0), (0, 1), (1, 0), (0, -1)] {
        let _far = plane(Vec3::X, 0.75, far_layer);
        let _near = plane(Vec3::Y, 0.25, near_layer);

        let image = runner.render_frame(FrameRenderSettings::new()).await?;
        let [r, g, b, _] = image.get_pixel(image.width() / 2, image.height() / 2).0;
        let far_is_on_top = far_layer > near_layer;
        assert!(
            r.min(g) > 0 && (r > g) == far_is_on_top,
            "wrong blending, layers {far_layer} and {near_layer}: {:?}",
            [r, g, b]
        );
    }

    Ok(())
}
