use anyhow::Context;
use glam::{Mat4, Vec3, Vec4};
use rend3::types::{Camera, Handedness, MeshBuilder, Object, ObjectMeshKind, Skeleton};
use rend3_test::{no_gpu_return, test_attr, FrameRenderSettings, TestRunner};

/// Renders one skinned triangle per position, removes the first of them and renders again. Ensures that each triangle
/// ends up where its joint moved it.
async fn render_skeletons(positions: &[f32]) -> anyhow::Result<()> {
    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    let runner = TestRunner::builder().iad(iad.clone()).handedness(Handedness::Left).build().await?;

    runner.set_camera_data(Camera {
        projection: rend3::types::CameraProjection::Raw(Mat4::IDENTITY),
        view: Mat4::IDENTITY,
    });

    let material = runner.add_unlit_material(Vec4::ONE);

    let mut objects = Vec::new();
    for (i, &x) in positions.iter().enumerate() {
        // Clockwise triangle, which only uses the last of its joints. Every skeleton has a different amount of them.
        let mesh = MeshBuilder::new(
            vec![Vec3::new(0.1, -0.25, 0.0), Vec3::new(-0.1, -0.25, 0.0), Vec3::new(0.0, 0.25, 0.0)],
            Handedness::Left,
        )
        .with_vertex_joint_indices(vec![[i as u16; 4]; 3])
        .with_vertex_joint_weights(vec![Vec4::X; 3])
        .build()
        .context("Failed to create mesh")?;

        // The other joints would move the triangle out of the picture.
        let mut joint_matrices = vec![Mat4::from_translation(Vec3::new(0.0, 10.0, 0.0)); i];
        joint_matrices.push(Mat4::from_translation(Vec3::new(x, 0.0, 0.0)));

        let skeleton = Skeleton { joint_matrices, mesh: runner.add_mesh(mesh).unwrap() };
        objects.push(runner.add_object(Object {
            mesh_kind: ObjectMeshKind::Animated(runner.add_skeleton(skeleton).unwrap()),
            material: material.clone(),
            transform: Mat4::IDENTITY,
        }));
    }

    for removed in 0..2 {
        objects.drain(..removed);

        let image = runner.render_frame(FrameRenderSettings::new()).await?;
        for (i, &x) in positions.iter().enumerate() {
            let pixel = ((x * 0.5 + 0.5) * image.width() as f32) as u32;
            let visible = image.get_pixel(pixel, image.height() / 2).0 == [255; 4];
            assert_eq!(visible, i >= removed, "triangle {i} at {x} after removing {removed}");
        }
    }

    Ok(())
}

#[test_attr]
pub async fn one_skeleton() -> anyhow::Result<()> {
    render_skeletons(&[0.5]).await
}

#[test_attr]
pub async fn multiple_skeletons() -> anyhow::Result<()> {
    render_skeletons(&[-0.75, -0.25, 0.25, 0.75]).await
}
