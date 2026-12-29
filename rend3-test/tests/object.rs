use anyhow::Context;
use glam::{camera, Mat4, Quat, Vec3, Vec4};
use rend3::{
    types::{Camera, Handedness, ObjectChange, ObjectHandle},
    util::freelist::FreelistDerivedBuffer,
};
use rend3_routine::pbr::PbrMaterial;
use rend3_test::{no_gpu_return, test_attr, FrameRenderSettings, TestRunner, Threshold};

/// Ensure that duplicate_object doesn't retain the object for an extra frame.
#[test_attr]
pub async fn deuplicate_object_retain() -> anyhow::Result<()> {
    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    let runner = TestRunner::builder().iad(iad.clone()).handedness(Handedness::Left).build().await?;

    runner.set_camera_data(Camera {
        projection: rend3::types::CameraProjection::Raw(Mat4::IDENTITY),
        view: Mat4::IDENTITY,
    });

    let material = runner.add_unlit_material(Vec4::ONE);
    let object1 = runner.plane(
        material,
        Mat4::from_scale_rotation_translation(Vec3::new(-0.25, 0.25, 0.25), Quat::IDENTITY, Vec3::new(-0.5, 0.0, 0.0)),
    );

    runner
        .render_and_compare(
            FrameRenderSettings::new(),
            "tests/results/object/duplicate-object-retain-left.png",
            Threshold::Mean(0.0),
        )
        .await?;

    let _object2 = runner.duplicate_object(
        &object1,
        ObjectChange {
            transform: Some(Mat4::from_scale_rotation_translation(
                Vec3::new(-0.25, 0.25, 0.25),
                Quat::IDENTITY,
                Vec3::new(0.5, 0.0, 0.0),
            )),
            ..Default::default()
        },
    );
    drop(object1);

    runner
        .render_and_compare(
            FrameRenderSettings::new(),
            "tests/results/object/duplicate-object-retain-right.png",
            Threshold::Mean(0.0),
        )
        .await?;

    Ok(())
}

/// Ensure that materials and objects can be added and removed in the same frame, and that their indices can be
/// used again. Updating the buffers used to panic because of the unused material.
#[test_attr]
pub async fn add_and_remove_in_one_frame() -> anyhow::Result<()> {
    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    let runner = TestRunner::builder().iad(iad.clone()).handedness(Handedness::Left).build().await?;

    runner.set_camera_data(Camera {
        projection: rend3::types::CameraProjection::Raw(Mat4::IDENTITY),
        view: Mat4::IDENTITY,
    });

    let transform =
        |x| Mat4::from_scale_rotation_translation(Vec3::new(-0.25, 0.25, 0.25), Quat::IDENTITY, Vec3::new(x, 0.0, 0.0));

    let material = runner.add_unlit_material(Vec4::ONE);
    let removed = runner.plane(material, transform(0.5));
    runner.set_object_transform(&removed, transform(0.0));
    drop(removed);
    // Removed right away, while the material of an object is only removed in the frame after the object.
    drop(runner.add_unlit_material(Vec4::ONE));
    runner.render_frame(FrameRenderSettings::new()).await?;

    // Takes the indices of the removed ones.
    let material = runner.add_unlit_material(Vec4::ONE);
    let object = runner.plane(material, transform(0.5));
    runner.set_object_transform(&object, transform(0.0));
    runner.set_object_transform(&object, transform(-0.5));

    // One object on the left, the same as in the test above.
    runner
        .render_and_compare(
            FrameRenderSettings::new(),
            "tests/results/object/duplicate-object-retain-left.png",
            Threshold::Mean(0.0),
        )
        .await?;

    Ok(())
}

/// Ensure that exactly the existing objects are enumerated, in the order of their handles.
#[test_attr]
pub async fn enumerate_objects() -> anyhow::Result<()> {
    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    let runner = TestRunner::builder().iad(iad.clone()).handedness(Handedness::Left).build().await?;

    let check = |objects: &[ObjectHandle]| {
        let mut expected: Vec<_> = objects.iter().map(|object| object.idx).collect();
        expected.sort_unstable();

        let data_core = runner.data_core.lock();
        let enumerated = data_core.object_manager.enumerated_objects::<PbrMaterial>().unwrap();
        assert_eq!(enumerated.len(), expected.len());
        assert_eq!(enumerated.map(|(handle, _)| handle.idx).collect::<Vec<_>>(), expected);
    };

    let material = runner.add_unlit_material(Vec4::ONE);
    let objects: Vec<_> = (0..100).map(|_| runner.plane(material.clone(), Mat4::IDENTITY)).collect();
    runner.render_frame(FrameRenderSettings::new()).await?;
    check(&objects);

    // Removes most of them, which leaves gaps.
    let mut objects: Vec<_> = objects.into_iter().skip(39).step_by(40).collect();
    runner.render_frame(FrameRenderSettings::new()).await?;
    check(&objects);

    // These take indices of the removed ones.
    objects.push(runner.plane(material, Mat4::IDENTITY));
    objects.push(runner.duplicate_object(&objects[0], ObjectChange::default()));
    assert!(objects.iter().all(|object| object.idx < 100));
    runner.render_frame(FrameRenderSettings::new()).await?;
    check(&objects);

    objects.clear();
    runner.render_frame(FrameRenderSettings::new()).await?;
    check(&objects);

    Ok(())
}

/// There was a bug in the culling implementation where the per-material buffer
/// was never resized to fit the number of objects in the scene once it was initially
/// created. This manifested as objects above the initial frame count would get all-zero
/// transforms and be completely hidden. We reproduce those conditions here, and ensure
/// that the bug is fixed.
#[test_attr]
pub async fn multi_frame_add() -> anyhow::Result<()> {
    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    let runner = TestRunner::builder().iad(iad.clone()).handedness(Handedness::Left).build().await?;

    let material = runner.add_unlit_material(Vec4::ONE);

    // Make a plane whose (0, 0) is at the top left, and is 1 unit large.
    let base_matrix = Mat4::from_translation(Vec3::new(0.5, 0.5, 0.0)) * Mat4::from_scale(Vec3::new(0.5, 1.0, 1.0));

    runner.set_camera_data(Camera {
        projection: rend3::types::CameraProjection::Raw(camera::lh::proj::directx::orthographic(
            0.0, 2.0, 16.0, 0.0, 0.0, 1.0,
        )),
        view: Mat4::IDENTITY,
    });

    // We use the starting size amount of objects for each column, ensuring that the buffer
    // will need to be resized on the second column.
    let count = FreelistDerivedBuffer::STARTING_SIZE;

    // 2 side by side columns made up of `count` rows
    let mut planes = Vec::with_capacity(2);
    for x in 0..2 {
        for y in 0..count {
            planes.push(
                runner
                    .plane(material.clone(), Mat4::from_translation(Vec3::new(x as f32, y as f32, 0.0)) * base_matrix),
            );
        }
        runner
            .render_and_compare(
                FrameRenderSettings::new(),
                &format!("tests/results/object/multi-frame-add-{}.png", x),
                Threshold::Mean(0.0),
            )
            .await?;
    }

    Ok(())
}
