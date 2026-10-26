//! XR 控制器输入映射（scenekit v1.9）。
//!
//! [`XrControllerInput`] 快照对应 WebXR 的 `xr-standard`
//! 交互配置：一个模拟扳机、一个模拟挤压握把、一个带可按压中心的摇杆、
//! 一个触控板，以及 A/B/拇指托 按钮。对原生 OpenXR 目标，同样的词汇适用，
//! 宿主运行时会把值拷贝过来。
//!
//! 手部侧的词汇放在这里，使 `scenekit-input` 和
//! `scenekit-xr` 无需 crate 重复即可共享。

/// 无需分配即可跟踪的最大 XR 控制器数量：每只手一个。
pub const MAX_XR_CONTROLLERS: usize = 2;

/// XR 控制器输入被视为已按压的模拟量阈值。
pub const XR_PRESS_THRESHOLD: f32 = 0.5;

/// XR 控制器握在哪只手中。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum XrHand {
    /// 左手控制器，槽位 `0`。
    #[default]
    Left,
    /// 右手控制器，槽位 `1`。
    Right,
}

impl XrHand {
    /// 返回稠密的槽位索引（左为 `0`，右为 `1`）。
    #[inline]
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }

    /// 返回这只手是否为左手。
    #[inline]
    #[must_use]
    pub const fn is_left(self) -> bool {
        matches!(self, Self::Left)
    }

    /// 返回相反的手。
    #[inline]
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    /// 返回供 inspector 工具使用的简短人类可读标签。
    #[inline]
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// 为一个 XR 输入源报告的每帧跟踪质量。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum XrTrackingStatus {
    /// 位姿过期或隐藏；不要信任变换。
    #[default]
    Untracked,
    /// 位姿有效但为抖动估计（运行时很少使用）。
    Approximate,
    /// 位姿本帧被直接跟踪。
    Tracked,
}

impl XrTrackingStatus {
    /// 返回本帧是否应消费该位姿。
    #[inline]
    #[must_use]
    pub const fn is_usable(self) -> bool {
        !matches!(self, Self::Untracked)
    }

    /// 返回供 inspector 工具使用的简短人类可读标签。
    #[inline]
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Untracked => "untracked",
            Self::Approximate => "approximate",
            Self::Tracked => "tracked",
        }
    }
}

/// 单个 XR 控制器的值快照，对应 WebXR 的 `xr-standard`
/// 交互配置。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrControllerInput {
    /// 此控制器所属的手。
    pub hand: XrHand,
    /// 控制器当前是否已连接。
    pub connected: bool,
    /// 本帧位姿的跟踪质量。
    pub tracking: XrTrackingStatus,
    /// 模拟扳机 `0..=1`（`xr-standard` 中的按钮 `0`）。
    pub trigger: f32,
    /// 模拟挤压/握把 `0..=1`（按钮 `1`）。
    pub squeeze: f32,
    /// 触控板 `X` 轴 `-1..=1`（轴 `2`），缺失时为 `NaN`。
    pub trackpad_x: f32,
    /// 触控板 `Y` 轴 `-1..=1`（轴 `3`），缺失时为 `NaN`。
    pub trackpad_y: f32,
    /// 摇杆 `X` 轴 `-1..=1`（轴 `0`）。
    pub thumbstick_x: f32,
    /// 摇杆 `Y` 轴 `-1..=1`（轴 `1`）。
    pub thumbstick_y: f32,
    /// 触控板按下状态（按钮 `2`）。
    pub trackpad_pressed: bool,
    /// 摇杆按下状态（按钮 `3`）。
    pub thumbstick_pressed: bool,
    /// A/x 按钮按下状态（按钮 `4`）。
    pub button_a: bool,
    /// B/y 按钮按下状态（按钮 `5`）。
    pub button_b: bool,
    /// 拇指托触碰状态（按钮 `6`）。
    pub thumbrest_touched: bool,
}

impl XrControllerInput {
    /// 为 `hand` 创建一个空的控制器输入。
    #[inline]
    #[must_use]
    pub const fn new(hand: XrHand) -> Self {
        Self {
            hand,
            connected: false,
            tracking: XrTrackingStatus::Untracked,
            trigger: 0.0,
            squeeze: 0.0,
            trackpad_x: 0.0,
            trackpad_y: 0.0,
            thumbstick_x: 0.0,
            thumbstick_y: 0.0,
            trackpad_pressed: false,
            thumbstick_pressed: false,
            button_a: false,
            button_b: false,
            thumbrest_touched: false,
        }
    }

    /// 返回模拟扳机是否越过 [`XR_PRESS_THRESHOLD`]。
    #[inline]
    #[must_use]
    pub fn trigger_pressed(&self) -> bool {
        self.connected && self.trigger >= XR_PRESS_THRESHOLD
    }

    /// 返回模拟挤压是否越过 [`XR_PRESS_THRESHOLD`]。
    #[inline]
    #[must_use]
    pub fn squeeze_pressed(&self) -> bool {
        self.connected && self.squeeze >= XR_PRESS_THRESHOLD
    }

    /// 对两个摇杆轴施加 `0..1` 范围内的死区。
    #[inline]
    pub fn apply_thumbstick_dead_zone(&mut self, dead_zone: f32) {
        self.thumbstick_x = dead_zone_axis(self.thumbstick_x, dead_zone);
        self.thumbstick_y = dead_zone_axis(self.thumbstick_y, dead_zone);
    }

    /// 从 WebXR 的 `xr-standard` 手柄数据填充此快照。
    ///
    /// `buttons` 的索引遵循配置顺序：`0` 扳机、`1`
    /// 挤压、`2` 触控板、`3` 摇杆、`4` A/x、`5` B/y、
    /// `6` 拇指托，其中每一项为 `(value, pressed)`。缺失的
    /// 项回退为释放值。
    pub fn from_xr_standard(
        &mut self,
        connected: bool,
        tracking: XrTrackingStatus,
        buttons: &[(f32, bool)],
        axes: &[f32],
    ) {
        self.connected = connected;
        self.tracking = tracking;
        let at = |i: usize| buttons.get(i).copied().unwrap_or((0.0, false));
        let trigger = at(0);
        self.trigger = trigger.0.clamp(0.0, 1.0);
        let squeeze = at(1);
        self.squeeze = squeeze.0.clamp(0.0, 1.0);
        let trackpad = at(2);
        self.trackpad_pressed = trackpad.1;
        let thumbstick = at(3);
        self.thumbstick_pressed = thumbstick.1;
        let a = at(4);
        self.button_a = a.1;
        let b = at(5);
        self.button_b = b.1;
        let thumbrest = at(6);
        self.thumbrest_touched = thumbrest.1;
        self.thumbstick_x = axes.first().copied().unwrap_or(0.0).clamp(-1.0, 1.0);
        self.thumbstick_y = axes.get(1).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
        self.trackpad_x = axes.get(2).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
        self.trackpad_y = axes.get(3).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
    }
}

/// 两只手的 XR 控制器输入的固定槽位容器。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrControllerInputs {
    slots: [XrControllerInput; MAX_XR_CONTROLLERS],
}

impl XrControllerInputs {
    /// 创建一对空的控制器输入。
    #[inline]
    #[must_use]
    pub fn new() -> Self {
        Self {
            slots: [
                XrControllerInput::new(XrHand::Left),
                XrControllerInput::new(XrHand::Right),
            ],
        }
    }

    /// 返回 `hand` 的输入快照。
    #[inline]
    #[must_use]
    pub fn get(&self, hand: XrHand) -> &XrControllerInput {
        &self.slots[hand.index()]
    }

    /// 返回 `hand` 的可变输入快照。
    #[inline]
    #[must_use]
    pub fn get_mut(&mut self, hand: XrHand) -> &mut XrControllerInput {
        &mut self.slots[hand.index()]
    }

    /// 返回当前报告为已连接的槽位数量。
    #[inline]
    #[must_use]
    pub const fn connected(&self) -> usize {
        let mut count = 0;
        if self.slots[0].connected {
            count += 1;
        }
        if self.slots[1].connected {
            count += 1;
        }
        count
    }
    /// 将两个槽位标记为断开且未跟踪，保留模拟量值，以便宿主运行时
    /// 平滑过渡。
    #[inline]
    pub fn reset(&mut self) {
        for slot in &mut self.slots {
            slot.connected = false;
            slot.tracking = XrTrackingStatus::Untracked;
        }
    }
}

/// 对单个轴值施加对称死区。
#[inline]
#[must_use]
fn dead_zone_axis(axis: f32, dead_zone: f32) -> f32 {
    if !axis.is_finite() {
        return 0.0;
    }
    let dz = dead_zone.clamp(0.0, 1.0);
    let magnitude = axis.abs();
    if magnitude <= dz {
        0.0
    } else {
        let center = dz + (1.0 - dz) * 0.5;
        let scaled = (magnitude - dz) / (1.0 - dz);
        axis * (center / magnitude).min(1.0) * scaled / center
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_helpers() {
        assert_eq!(XrHand::Left.index(), 0);
        assert_eq!(XrHand::Right.index(), 1);
        assert!(XrHand::Left.is_left());
        assert!(!XrHand::Right.is_left());
        assert_eq!(XrHand::Left.other(), XrHand::Right);
        assert_eq!(XrHand::Right.label(), "right");
    }

    #[test]
    fn tracking_usability() {
        assert!(!XrTrackingStatus::Untracked.is_usable());
        assert!(XrTrackingStatus::Approximate.is_usable());
        assert!(XrTrackingStatus::Tracked.is_usable());
    }

    #[test]
    fn xr_standard_mapping() {
        let mut input = XrControllerInput::new(XrHand::Right);
        input.from_xr_standard(
            true,
            XrTrackingStatus::Tracked,
            &[(0.9, true), (0.2, false), (0.0, false), (0.0, false)],
            &[0.5, -0.25],
        );
        assert!(input.connected);
        assert_eq!(input.hand, XrHand::Right);
        assert!(input.trigger_pressed());
        assert!(!input.squeeze_pressed());
        assert!((input.thumbstick_x - 0.5).abs() < 1e-6);
        assert!((input.thumbstick_y + 0.25).abs() < 1e-6);
        assert!(!input.button_a);
    }

    #[test]
    fn slots_and_reset() {
        let mut inputs = XrControllerInputs::new();
        assert_eq!(inputs.connected(), 0);
        inputs.get_mut(XrHand::Left).connected = true;
        inputs.get_mut(XrHand::Right).connected = true;
        assert_eq!(inputs.connected(), 2);
        inputs.reset();
        assert_eq!(inputs.connected(), 0);
        assert!(!inputs.get(XrHand::Right).connected);
    }

    #[test]
    fn dead_zone_kills_and_scales() {
        assert_eq!(dead_zone_axis(0.05, 0.2), 0.0);
        assert!(dead_zone_axis(1.0, 0.2).abs() <= 1.0);
    }
}
