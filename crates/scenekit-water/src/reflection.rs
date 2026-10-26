//! 平面反射辅助工具：镜像变换、镜像相机，以及渲染器水面管线所采样的
//! 反射/折射纹理流程。
//!
//! Scenekit 的水面反射遵循"把镜像世界渲染进一个目标，再让水面着色器
//! 采样它"的流程 —— 与 HDR 渲染目标已支持的流程相同。这些辅助函数构建
//! 镜像相机与场景镜像变换；镜像会翻转三角形绕序，这在 environment 管线
//! 上无害（它们双面渲染）。

use scenekit_camera::PerspectiveCamera;
use scenekit_math::{Transform, Vec3};

/// 构建沿平面 `y == plane_height` 镜像世界几何的变换。
///
/// `Transform::to_mat4` 复合 `T · S`，因此在 Y 翻转之后平移即可得到
/// 精确的平面镜像。将其应用于应出现在反射中的地形/天空/物体，
/// 再渲染进反射目标。
#[must_use]
#[inline]
pub fn mirror_transform(plane_height: f32) -> Transform {
    Transform::new(
        Vec3::new(0.0, 2.0 * plane_height, 0.0),
        scenekit_math::Quat::IDENTITY,
        Vec3::new(1.0, -1.0, 1.0),
    )
}

/// 为反射通道构建沿水面镜像的相机。
///
/// 位置与注视目标关于 `y == plane_height` 反射；up 向量同样翻转，
/// 使目标渲染成为水面着色器所期待的镜像。
#[must_use]
#[inline]
pub fn reflected_camera(camera: &PerspectiveCamera, plane_height: f32) -> PerspectiveCamera {
    let mirror = |value: f32| 2.0 * plane_height - value;
    // `new` 接受角度并会钳制；构造后恢复精确的弧度 fov，
    // 使镜像逐位复制投影。
    let mut mirrored = PerspectiveCamera::new(
        camera.fov_y.to_degrees(),
        camera.aspect,
        camera.near,
        camera.far,
    );
    mirrored.fov_y = camera.fov_y;
    mirrored = mirrored
        .position(Vec3::new(
            camera.position.x,
            mirror(camera.position.y),
            camera.position.z,
        ))
        .target(Vec3::new(
            camera.target.x,
            mirror(camera.target.y),
            camera.target.z,
        ))
        .up(Vec3::new(camera.up.x, -camera.up.y, camera.up.z));
    mirrored
}

/// 一个已注册的反射配置：用于渲染镜像世界与折射水下视图的两个纹理 id，
/// 以及这些目标应有的尺寸。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ReflectionSetup {
    /// 镜像场景渲染进的纹理 id。
    pub reflection_texture: u64,
    /// 水下场景渲染进的纹理 id（`0` 禁用折射）。
    pub refraction_texture: u64,
    /// 以像素计的目标边长（目标为正方形）。
    pub size: u32,
}

impl ReflectionSetup {
    /// 仅反射的最小配置，目标为 512 px。
    #[inline]
    #[must_use]
    pub const fn minimal(reflection_texture: u64) -> Self {
        Self {
            reflection_texture,
            refraction_texture: 0,
            size: 512,
        }
    }

    /// 返回带有折射目标的配置。
    #[inline]
    #[must_use]
    pub const fn with_refraction(mut self, refraction_texture: u64) -> Self {
        self.refraction_texture = refraction_texture;
        self
    }

    /// 返回带有正方形目标边长的配置（钳制 `64..=2048`）。
    #[inline]
    #[must_use]
    pub fn with_size(mut self, size: u32) -> Self {
        self.size = size.clamp(64, 2048);
        self
    }
}

#[cfg(test)]
mod tests {
    use scenekit_camera::PerspectiveCamera;
    use scenekit_math::Vec3;

    use super::{ReflectionSetup, mirror_transform, reflected_camera};

    #[test]
    fn mirror_transform_reflects_points_through_the_plane() {
        use scenekit_math::Vec4;

        let mirror = mirror_transform(3.0).to_mat4();
        let point = mirror.mul_vec4(Vec4::new(1.0, 5.0, 2.0, 1.0));
        assert!((point.y - 1.0).abs() < 1.0e-5, "5 → 2·3 − 5 = 1");
        assert!((point.x - 1.0).abs() < 1.0e-5 && (point.z - 2.0).abs() < 1.0e-5);
        // 平面下方的点对称地向上反射。
        let trough = mirror.mul_vec4(Vec4::new(0.0, 1.5, 0.0, 1.0));
        assert!((trough.y - 4.5).abs() < 1.0e-5);
    }

    #[test]
    fn reflected_camera_flips_position_target_and_up() {
        let camera = PerspectiveCamera::new(60.0, 16.0 / 9.0, 0.1, 500.0)
            .position(Vec3::new(0.0, 8.0, 12.0))
            .target(Vec3::new(0.0, 4.0, 0.0))
            .up(Vec3::Y);
        let mirrored = reflected_camera(&camera, 2.0);
        assert!((mirrored.position.y - (4.0 - 8.0)).abs() < 1.0e-6);
        assert!((mirrored.target.y - (4.0 - 4.0)).abs() < 1.0e-6);
        assert!((mirrored.up.y + 1.0).abs() < 1.0e-6);
        assert!((mirrored.fov_y - camera.fov_y).abs() < 1.0e-6);
        // XZ 保持不变。
        assert!((mirrored.position.z - 12.0).abs() < 1.0e-6);
    }

    #[test]
    fn reflection_setup_carries_targets_and_size() {
        let setup = ReflectionSetup::minimal(7).with_refraction(9).with_size(9);
        assert_eq!(setup.reflection_texture, 7);
        assert_eq!(setup.refraction_texture, 9);
        assert_eq!(setup.size, 64, "size clamps into the allowed range");
    }
}
