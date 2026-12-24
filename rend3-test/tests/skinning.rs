use anyhow::Context;
use glam::{Mat4, Vec3, Vec4};
use rend3::types::{Camera, Handedness, MeshBuilder, Object, ObjectMeshKind, Skeleton};
use rend3_test::{no_gpu_return, test_attr, FrameRenderSettings, TestRunner};

/// Renders one skinned triangle per position and ensures that each one ends up where its joint moved it.
async fn render_skeletons(positions: &[f32]) -> anyhow::Result<()> {
    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    let runner = TestRunner::builder().iad(iad.clone()).handedness(Handedness::Left).build().await?;

    runner.set_camera_data(Camera {
        projection: rend3::types::CameraProjection::Raw(Mat4::IDENTITY),
        view: Mat4::IDENTITY,
    });

    // Clockwise triangle
    let mesh = MeshBuilder::new(
        vec![Vec3::new(0.25, -0.25, 0.0), Vec3::new(-0.25, -0.25, 0.0), Vec3::new(0.0, 0.25, 0.0)],
        Handedness::Left,
    )
    .with_vertex_joint_indices(vec![[0; 4]; 3])
    .with_vertex_joint_weights(vec![Vec4::X; 3])
    .build()
    .context("Failed to create mesh")?;

    let mesh = runner.add_mesh(mesh).unwrap();
    let material = runner.add_unlit_material(Vec4::ONE);

    let _objects: Vec<_> = positions
        .iter()
        .map(|&x| {
            let skeleton =
                Skeleton { joint_matrices: vec![Mat4::from_translation(Vec3::new(x, 0.0, 0.0))], mesh: mesh.clone() };
            runner.add_object(Object {
                mesh_kind: ObjectMeshKind::Animated(runner.add_skeleton(skeleton).unwrap()),
                material: material.clone(),
                transform: Mat4::IDENTITY,
            })
        })
        .collect();

    let image = runner.render_frame(FrameRenderSettings::new()).await?;
    for &x in positions {
        let pixel = ((x * 0.5 + 0.5) * image.width() as f32) as u32;
        assert_eq!(image.get_pixel(pixel, image.height() / 2).0, [255; 4], "no triangle at {x}");
    }

    Ok(())
}

#[test_attr]
pub async fn one_skeleton() -> anyhow::Result<()> {
    render_skeletons(&[0.5]).await
}

#[test_attr]
#[ignore = "known bug: panics with BufferTooSmall as soon as there is more than one skeleton"]
pub async fn two_skeletons() -> anyhow::Result<()> {
    render_skeletons(&[-0.5, 0.5]).await
}
