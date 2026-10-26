//! XR 会话计划：模式、参考空间、feature 协商与会话生命周期状态机。

use core::fmt;

use scenekit_core::XrSessionId;

/// 请求会话时所针对的运行时环境。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum XrSessionMode {
    /// 内嵌 AR：体验在现有页面/窗口内渲染。
    Inline,
    /// 完全沉浸的虚拟现实头显显示。
    ImmersiveVr,
    /// 沉浸式透视增强现实，scenekit 针对移动 WebXR 的默认模式。
    #[default]
    ImmersiveAr,
}

impl XrSessionMode {
    /// 返回该模式是否期望混合透视视频。
    #[inline]
    #[must_use]
    pub const fn is_passthrough(self) -> bool {
        matches!(self, Self::ImmersiveAr | Self::Inline)
    }

    /// 返回会话是否完全沉浸（头部跟踪）。
    #[inline]
    #[must_use]
    pub const fn is_immersive(self) -> bool {
        !matches!(self, Self::Inline)
    }

    /// 返回供 inspector 工具使用的简短标签。
    #[inline]
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Inline => "inline",
            Self::ImmersiveVr => "immersive-vr",
            Self::ImmersiveAr => "immersive-ar",
        }
    }
}

/// 会话用来挂接世界内容的本地参考空间。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum XrReferenceSpace {
    /// 头部锁定空间，从不静止，用于 HUD 内容。
    Viewer,
    /// 位于初始观看位置的静止空间。
    #[default]
    Local,
    /// 地面位于 `Y = 0` 的静止空间。
    BoundedFloor,
    /// 规格最高的房间级空间，地面原点可复现。
    Stage,
}

impl XrReferenceSpace {
    /// 返回该空间是否保证已知地面高度。
    #[inline]
    #[must_use]
    pub const fn has_floor(self) -> bool {
        matches!(self, Self::BoundedFloor | Self::Stage)
    }

    /// 返回供 inspector 工具使用的简短标签。
    #[inline]
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Local => "local",
            Self::BoundedFloor => "local-floor",
            Self::Stage => "stage",
        }
    }
}

/// 已协商 XR 会话 feature 的定容量位集。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrFeatures {
    bits: u32,
}

/// 可识别的 XR feature 数量，也就是协商位集的宽度。
pub const XR_FEATURE_COUNT: usize = 8;

impl XrFeatures {
    /// 手部输入源（握持姿态加指针姿态）。
    pub const CONTROLLERS: Self = Self::from_bits(1 << 0);
    /// 完整的关节手部跟踪。
    pub const HANDS: Self = Self::from_bits(1 << 1);
    /// 针对真实世界的射线/平面相交探测。
    pub const HIT_TEST: Self = Self::from_bits(1 << 2);
    /// 持久的世界锁定锚点。
    pub const ANCHORS: Self = Self::from_bits(1 << 3);
    /// 真实世界平面检测（地面、墙面、桌面等）。
    pub const PLANES: Self = Self::from_bits(1 << 4);
    /// 带深度信息的相机图像或原始深度缓冲。
    pub const DEPTH_SENSING: Self = Self::from_bits(1 << 5);
    /// 运行时提供、可作用于场景灯光的光照估算。
    pub const LIGHT_ESTIMATION: Self = Self::from_bits(1 << 6);
    /// 视频透视或环境混合。
    pub const PASSTHROUGH: Self = Self::from_bits(1 << 7);

    /// 由原始位构造 feature 集合。
    #[inline]
    #[must_use]
    pub const fn from_bits(bits: u32) -> Self {
        Self {
            bits: bits & ((1 << XR_FEATURE_COUNT) - 1),
        }
    }

    /// 返回原始 feature 位。
    #[inline]
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.bits
    }

    /// 返回空的 feature 集合。
    #[inline]
    #[must_use]
    pub const fn empty() -> Self {
        Self { bits: 0 }
    }

    /// 返回 `self` 是否包含 `other` 的全部 feature。
    #[inline]
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.bits & other.bits) == other.bits
    }

    /// 返回 `self` 是否完全不包含 `other`。
    #[inline]
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        (self.bits & other.bits) != 0
    }

    /// 返回是否未协商任何 feature。
    #[inline]
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.bits == 0
    }

    /// 两个 feature 集合的并集。
    #[inline]
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self::from_bits(self.bits | other.bits)
    }

    /// 移除 `other` 中的全部 feature。
    #[inline]
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self::from_bits(self.bits & !other.bits)
    }

    /// 只保留 `other` 中的 feature。
    #[inline]
    #[must_use]
    pub const fn intersection(self, other: Self) -> Self {
        Self::from_bits(self.bits & other.bits)
    }

    /// 返回序号 `index` 的 feature 名称；越界时返回 `None`。
    #[inline]
    #[must_use]
    pub fn name_at(self, index: usize) -> Option<&'static str> {
        if index >= XR_FEATURE_COUNT {
            return None;
        }
        if (self.bits & (1 << index)) == 0 {
            return None;
        }
        Some(FEATURE_NAMES[index])
    }

    /// 按稳定的位序遍历已启用的 feature 名称。
    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        (0..XR_FEATURE_COUNT)
            .filter(move |&i| (self.bits & (1 << i)) != 0)
            .filter_map(move |i| self.name_at(i))
            .take(XR_FEATURE_COUNT)
    }

    /// 移动 AR 的典型 feature 集合（透视 + 命中测试 + 平面）。
    #[inline]
    #[must_use]
    pub const fn mobile_ar() -> Self {
        Self::from_bits((1 << 2) | (1 << 3) | (1 << 4) | (1 << 5) | (1 << 6) | (1 << 7))
    }

    /// 房间级 VR 的典型 feature 集合：控制器与手部，不含透视（那属于 AR 会话）。
    #[inline]
    #[must_use]
    pub const fn room_scale_vr() -> Self {
        Self::from_bits((1 << 0) | (1 << 1))
    }
}

impl core::ops::BitOr for XrFeatures {
    type Output = Self;

    #[inline]
    fn bitor(self, rhs: Self) -> Self::Output {
        self.union(rhs)
    }
}

impl core::ops::BitOrAssign for XrFeatures {
    #[inline]
    fn bitor_assign(&mut self, rhs: Self) {
        self.bits |= rhs.bits;
    }
}

/// [`XR_FEATURE_COUNT`] 个 feature 的名称，索引与位集一一对应。
pub const FEATURE_NAMES: [&str; XR_FEATURE_COUNT] = [
    "controllers",
    "hands",
    "hit-test",
    "anchors",
    "planes",
    "depth-sensing",
    "light-estimation",
    "passthrough",
];

/// 遍历已启用 feature 名称的稳定迭代器。
#[derive(Clone, Debug)]
pub struct XrFeatureIter<'a> {
    features: &'a XrFeatures,
    next: usize,
}

impl Iterator for XrFeatureIter<'_> {
    type Item = &'static str;

    fn next(&mut self) -> Option<Self::Item> {
        while self.next < XR_FEATURE_COUNT {
            let index = self.next;
            self.next += 1;
            let name = self.features.name_at(index);
            if name.is_some() {
                return name;
            }
        }
        None
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(XR_FEATURE_COUNT))
    }
}

impl XrFeatures {
    /// 返回遍历已启用 feature 名称的稳定且确定的迭代器。
    #[inline]
    #[must_use]
    pub fn iter(&self) -> XrFeatureIter<'_> {
        XrFeatureIter {
            features: self,
            next: 0,
        }
    }
}

/// 注视点渲染等级：对视野边缘像素的压缩强度。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum XrFoveation {
    /// 不做注视点渲染，周边细节保留最多。
    None,
    /// 轻微压缩，安全的默认值。
    #[default]
    Low,
    /// 压缩可见，推荐用于负载较重的场景。
    Medium,
    /// 激进压缩，吞吐最大。
    High,
}

impl XrFoveation {
    /// 返回 `0..=3`，便于在 WGSL 中打包进 WebGPU 的 uniform 字。
    #[inline]
    #[must_use]
    pub const fn to_unit(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Low => 1,
            Self::Medium => 2,
            Self::High => 3,
        }
    }

    /// 由整数得到等级，未知值会被钳制。
    #[inline]
    #[must_use]
    pub const fn from_unit(value: u32) -> Self {
        match value {
            0 => Self::None,
            1 => Self::Low,
            2 => Self::Medium,
            3 => Self::High,
            _ => Self::Low,
        }
    }
}

/// 协商会话计划时产生的错误。
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum XrSessionPlanError {
    /// 内嵌会话请求了只有沉浸模式才支持的 feature。
    FeatureRequiresImmersive,
    /// VR 会话请求了只有透视才能提供的 feature。
    PassthroughRequiresAr,
    /// 请求的地面参考空间缺少透视支持。
    FloorWithoutPassthrough,
    /// 请求的状态转换不符合生命周期规则。
    IllegalTransition {
        /// 计划当时所处的状态。
        from: XrSessionState,
        /// 计划被要求转入的状态。
        to: XrSessionState,
    },
}

impl fmt::Debug for XrSessionPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FeatureRequiresImmersive => write!(f, "feature requires an immersive mode"),
            Self::PassthroughRequiresAr => write!(f, "passthrough requires immersive-ar"),
            Self::FloorWithoutPassthrough => write!(f, "floor space requires passthrough"),
            Self::IllegalTransition { from, to } => {
                write!(f, "illegal transition from {from:?} to {to:?}")
            }
        }
    }
}

impl fmt::Display for XrSessionPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FeatureRequiresImmersive => f.write_str("feature requires an immersive mode"),
            Self::PassthroughRequiresAr => f.write_str("passthrough requires immersive-ar"),
            Self::FloorWithoutPassthrough => f.write_str("floor space requires passthrough"),
            Self::IllegalTransition { from, to } => {
                write!(f, "illegal transition from {from:?} to {to:?}")
            }
        }
    }
}

impl core::error::Error for XrSessionPlanError {}

/// XR 会话的生命周期阶段。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum XrSessionState {
    /// 尚未请求任何会话。
    #[default]
    Idle,
    /// 请求正在处理（等待用户授权）。
    Requesting,
    /// 请求已获准，运行时正在启动。
    Starting,
    /// 正在输出呈现帧。
    Active,
    /// 呈现已暂停（失焦、通知等）。
    Paused,
    /// 已请求优雅地调用 `end()`。
    Ending,
    /// 会话已结束，不再有帧输出。
    Ended,
}

impl XrSessionState {
    /// 返回是否可以从 `from` 直接推进到 `to`。
    #[inline]
    #[must_use]
    pub const fn can_transition(from: Self, to: Self) -> bool {
        matches!(
            (from, to),
            (Self::Idle, Self::Requesting)
                | (Self::Requesting, Self::Starting)
                | (Self::Starting, Self::Active)
                | (Self::Active, Self::Paused)
                | (Self::Paused, Self::Active)
                | (Self::Active | Self::Paused, Self::Ending)
                | (Self::Ending, Self::Ended)
                | (
                    Self::Requesting | Self::Starting | Self::Active | Self::Paused,
                    Self::Ended
                )
        )
    }
}

/// XR 会话的确定性 CPU 计划：模式、参考空间、已协商 feature 与注视点等级。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrSessionPlan {
    /// 不透明的会话标识。
    pub id: XrSessionId,
    /// 请求的会话模式。
    pub mode: XrSessionMode,
    /// 世界内容挂接所依据的参考空间。
    pub reference_space: XrReferenceSpace,
    /// 向运行时请求的 feature。
    pub features: XrFeatures,
    /// 头显上的注视点渲染等级。
    pub foveation: XrFoveation,
    /// 当前的生命周期状态。
    pub state: XrSessionState,
}

impl XrSessionPlan {
    /// 创建完全沉浸的 VR 会话计划。
    #[inline]
    #[must_use]
    pub fn immersive_vr() -> Self {
        Self {
            id: XrSessionId::new(1),
            mode: XrSessionMode::ImmersiveVr,
            reference_space: XrReferenceSpace::Local,
            features: XrFeatures::room_scale_vr(),
            foveation: XrFoveation::Low,
            state: XrSessionState::Idle,
        }
    }

    /// 创建带移动 AR feature 的沉浸 AR 会话计划。
    #[inline]
    #[must_use]
    pub fn immersive_ar() -> Self {
        Self {
            id: XrSessionId::new(1),
            mode: XrSessionMode::ImmersiveAr,
            reference_space: XrReferenceSpace::BoundedFloor,
            features: XrFeatures::mobile_ar(),
            foveation: XrFoveation::Low,
            state: XrSessionState::Idle,
        }
    }

    /// 创建内嵌（嵌入页面）的会话计划。
    #[inline]
    #[must_use]
    pub fn inline() -> Self {
        Self {
            id: XrSessionId::new(1),
            mode: XrSessionMode::Inline,
            reference_space: XrReferenceSpace::Viewer,
            features: XrFeatures::empty(),
            foveation: XrFoveation::None,
            state: XrSessionState::Idle,
        }
    }

    /// 返回设置了新会话 id 的计划。
    #[inline]
    #[must_use]
    pub const fn with_id(mut self, id: XrSessionId) -> Self {
        self.id = id;
        self
    }

    /// 返回设置了新参考空间的计划。
    #[inline]
    #[must_use]
    pub const fn with_reference_space(mut self, space: XrReferenceSpace) -> Self {
        self.reference_space = space;
        self
    }

    /// 返回设置了新请求 feature 的计划。
    #[inline]
    #[must_use]
    pub const fn with_features(mut self, features: XrFeatures) -> Self {
        self.features = features;
        self
    }

    /// 返回设置了新注视点等级的计划。
    #[inline]
    #[must_use]
    pub const fn with_foveation(mut self, foveation: XrFoveation) -> Self {
        self.foveation = foveation;
        self
    }

    /// 校验模式、feature 与空间三者是否自洽。
    ///
    /// 若任何已知运行时都无法授予该计划，返回 `Err` 并指明违反的具体约束。
    pub fn validate(&self) -> Result<(), XrSessionPlanError> {
        if !self.mode.is_immersive()
            && self.features.intersects(
                XrFeatures::HIT_TEST
                    | XrFeatures::ANCHORS
                    | XrFeatures::PLANES
                    | XrFeatures::DEPTH_SENSING,
            )
        {
            return Err(XrSessionPlanError::FeatureRequiresImmersive);
        }
        if self.mode == XrSessionMode::ImmersiveVr
            && self.features.contains(XrFeatures::PASSTHROUGH)
        {
            return Err(XrSessionPlanError::PassthroughRequiresAr);
        }
        if self.reference_space.has_floor()
            && !self.features.contains(XrFeatures::PASSTHROUGH)
            && self.mode == XrSessionMode::ImmersiveAr
        {
            return Err(XrSessionPlanError::FloorWithoutPassthrough);
        }
        Ok(())
    }

    /// 当 `to` 是合法转换时推进生命周期。
    ///
    /// 非法转换会返回 `Err` 且不改动计划，从而保证状态机依然确定。
    pub fn advance(&mut self, to: XrSessionState) -> Result<(), XrSessionPlanError> {
        let from = self.state;
        if XrSessionState::can_transition(from, to) {
            self.state = to;
            Ok(())
        } else {
            Err(XrSessionPlanError::IllegalTransition { from, to })
        }
    }

    /// 返回当前是否应当输出呈现帧。
    #[inline]
    #[must_use]
    pub const fn is_presenting(&self) -> bool {
        matches!(self.state, XrSessionState::Active)
    }

    /// 依据本会话的头部姿态估计构建立体相机装置。
    ///
    /// 装置总是携带默认头显视锥；当运行时上报真实投影值时，由调用方用
    /// `with_eye` 覆盖。
    #[must_use]
    pub fn camera_rig(&self, head: scenekit_math::Transform) -> scenekit_camera::XrCameraRig {
        let _ = self.foveation; // 注视点等级是合成器的设置，与投影无关。
        scenekit_camera::XrCameraRig::new().with_head(head)
    }
}

impl Default for XrSessionPlan {
    #[inline]
    fn default() -> Self {
        Self::immersive_ar()
    }
}
