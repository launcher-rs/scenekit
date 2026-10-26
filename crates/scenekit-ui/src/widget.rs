use alloc::string::String;

use scenekit_math::Vec2;

/// [`SmallTextBuffer`] 保留的最大字符数。
pub const TEXT_BUFFER_CAP: usize = 48;

/// 单个 [`FocusChain`] 跟踪的最大控件 id 数。
pub const FOCUS_CHAIN_MAX: usize = 8;

/// [`Slider`] 拖拽的默认数值步长。
pub const SLIDER_DEFAULT_STEP: f32 = 0.01;

/// 某个叠加层/面板内工具控件的标识。
///
/// 宿主按应用为其分配；UI 层只比较 id，因此普通的 `u16` 就让拷贝保持零成本。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct WidgetId(pub u16);

impl WidgetId {
    pub const FIRST: Self = Self(0);
}

/// 编辑所返回的、由输入驱动的控件状态转换。
///
/// 编辑器以利于重放的语义记录它们：`Button::press` 仅在由未激活转为激活的
/// 边沿产生 `Pressed`，因此长按输入绝不会把历史记录刷屏。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum WidgetEvent {
    Pressed,
    Toggled(bool),
    Dragged(f32),
    Typed,
    Submitted,
}

/// 锁定的开关状态。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Toggle {
    pub on: bool,
}

impl Toggle {
    pub const OFF: Self = Self { on: false };
    pub const ON: Self = Self { on: true };

    /// 翻转状态，返回由此产生的边沿以供历史/遥测日志。
    pub fn flip(&mut self) -> WidgetEvent {
        self.on = !self.on;
        WidgetEvent::Toggled(self.on)
    }
}

/// 瞬时按钮：记录状态而非释放时机。
///
/// `press`/`release` 对应指针的按下/抬起，因此叠加层宿主可直接用原始指针事件
/// 驱动它们，无需自行记账。
#[derive(Clone, Copy, Debug, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Button {
    pub held: bool,
}

impl Button {
    /// 从未激活状态按下；仅在边沿返回 `Some(Pressed)`，若已按住则返回 `None`，
    /// 因此按键重复绝不会淹没历史记录。
    pub fn press(&mut self) -> Option<WidgetEvent> {
        if self.held {
            None
        } else {
            self.held = true;
            Some(WidgetEvent::Pressed)
        }
    }

    /// 指针在控件上方/附近抬起。
    pub fn release(&mut self) {
        self.held = false;
    }
}

/// 带吸附步长、拖拽状态与钳制运算的数值滑块。
///
/// 所有运算都无分配；`set_ratio`/`nudge` 是仅有的两条变更路径，
/// 因此每个输入源记录的都是同一与确定性相关的值。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Slider {
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub value: f32,
    pub dragging: bool,
}

impl Slider {
    /// 跨越 `[min, max]` 的滑块，钳制为有限跨度，默认步长为 [`SLIDER_DEFAULT_STEP`]。
    pub fn new(min: f32, max: f32) -> Self {
        let (min, max) = if min < max { (min, max) } else { (max, min) };
        Self {
            min,
            max,
            step: SLIDER_DEFAULT_STEP,
            value: min,
            dragging: false,
        }
    }

    /// 把任意值吸附到 `[min, max]` 内的步长网格上。
    ///
    /// 取整不借助 `f32::round`（在 `no_std` 下不可用）：值先被钳制，
    /// 因此步长索引就是一次简单的非负 `as u32` 截断（`+ 0.5` 模拟四舍五入）。
    pub fn snap(&self, value: f32) -> f32 {
        let value = value.clamp(self.min, self.max);
        let span = self.max - self.min;
        let step = if self.step > 0.0 {
            self.step
        } else if span > 0.0 {
            span
        } else {
            return self.min;
        };
        let steps = ((value - self.min) / step + 0.5) as u32;
        (self.min + steps as f32 * step).min(self.max)
    }

    /// 通过把指针位置除以滑块在屏幕上的长度，将其吸附到标量范围内
    /// （矩形由宿主合成；运算与轴无关，只用一个标量 `length`）。
    pub fn from_ratio(&mut self, ratio: f32) -> WidgetEvent {
        self.value = self.snap(self.min + ratio.clamp(0.0, 1.0) * (self.max - self.min));
        WidgetEvent::Dragged(self.value)
    }

    /// 按整数步长移动数值（键盘），钳制到 `[min, max]`。
    pub fn nudge(&mut self, steps: f32) -> WidgetEvent {
        self.value = self.snap((self.value + steps * self.step).clamp(self.min, self.max));
        WidgetEvent::Dragged(self.value)
    }
}

/// 固定容量的文本输入缓冲区。
///
/// 受 [`TEXT_BUFFER_CAP`] 限制，因此检查器行中失控的粘贴绝不会把叠加层
/// 挤出其帧预算。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SmallTextBuffer {
    text: String,
    cap: usize,
}

impl SmallTextBuffer {
    /// 容量为 [`TEXT_BUFFER_CAP`] 的空缓冲区。
    pub fn new() -> Self {
        Self::with_capacity(TEXT_BUFFER_CAP)
    }

    /// 自定义上限的空缓冲区。
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            text: String::with_capacity(cap.min(TEXT_BUFFER_CAP)),
            cap: cap.min(TEXT_BUFFER_CAP),
        }
    }

    /// 当前文本（绝非拷贝；宿主直接读取以廉价渲染）。
    pub fn text(&self) -> &str {
        &self.text
    }

    /// 追加字符，触及上限时丢弃其余。
    pub fn push_str(&mut self, text: &str) -> WidgetEvent {
        for ch in text.chars() {
            if self.text.chars().count() >= self.cap {
                break;
            }
            self.text.push(ch);
        }
        WidgetEvent::Typed
    }

    /// 删除末尾的字素（模拟退格）。
    pub fn pop(&mut self) -> WidgetEvent {
        self.text.pop();
        WidgetEvent::Typed
    }

    /// 清空缓冲区。
    pub fn clear(&mut self) {
        self.text.clear();
    }
}

impl Default for SmallTextBuffer {
    fn default() -> Self {
        Self::new()
    }
}

/// RGBA 颜色预览色块。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ColorSwatch {
    /// 红/绿/蓝/alpha 字节，直接透传给宿主渲染。
    pub rgba: [u8; 4],
}

impl ColorSwatch {
    /// 直接来自编辑器颜色选择器的未钳制字节。
    pub const fn from_rgba(rgba: [u8; 4]) -> Self {
        Self { rgba }
    }

    /// 供已感知环境光的宿主使用的线性空间浮点颜色。
    ///
    /// 各分量以 `[0,1]` 线性空间传入；alpha 字节是最后一个通道。
    pub fn from_linear(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self {
            rgba: [to_byte(r), to_byte(g), to_byte(b), to_byte(a)],
        }
    }

    /// 供 HTML/web 叠加层使用的 `#RRGGBBAA`。
    pub fn hex(&self) -> String {
        let [r, g, b, a] = self.rgba;
        alloc::format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

fn to_byte(linear: f32) -> u8 {
    if linear.is_finite() {
        (linear.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
    } else {
        0
    }
}

/// 跨工具控件键盘导航的焦点顺序记账。
///
/// `next`/`prev` 只在已注册的顺序内循环：焦点绝不逃出链条，
/// 因此脚本化演示不会在宿主关闭面板后意外地重新选定目标。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FocusChain {
    order: [Option<WidgetId>; FOCUS_CHAIN_MAX],
    index: usize,
}

impl FocusChain {
    /// 空链。
    pub const fn new() -> Self {
        Self {
            order: [None; FOCUS_CHAIN_MAX],
            index: 0,
        }
    }

    /// 在链中登记（或覆写）一个槽位。
    pub fn register(&mut self, index: usize, id: WidgetId) {
        if index < FOCUS_CHAIN_MAX {
            self.order[index] = Some(id);
        }
    }

    /// 清空链（所有面板都已关闭）。
    pub fn clear(&mut self) {
        self.order = [None; FOCUS_CHAIN_MAX];
        self.index = 0;
    }

    /// 当前聚焦的控件，若有槽位被填充。
    pub fn focused(&self) -> Option<WidgetId> {
        self.order[self.index]
    }

    /// 在链内前移焦点（并回绕）。
    pub fn focus_next(&mut self) -> Option<WidgetId> {
        self.cycle(1)
    }

    /// 在链内后退焦点（并回绕）。
    pub fn focus_prev(&mut self) -> Option<WidgetId> {
        self.cycle(-1)
    }

    fn cycle(&mut self, direction: isize) -> Option<WidgetId> {
        if self.order.iter().all(Option::is_none) {
            return None;
        }
        loop {
            self.index =
                (self.index as isize + direction).rem_euclid(FOCUS_CHAIN_MAX as isize) as usize;
            if self.order[self.index].is_some() {
                return self.order[self.index];
            }
        }
    }
}

impl Default for FocusChain {
    fn default() -> Self {
        Self::new()
    }
}

/// 命中测试辅助函数：宿主在把指针事件转发进控件之前调用的矩形包含检查。
///
/// 复用矩形包含逻辑，使面板、滑块和色块都使用同一条确定性规则
/// （含左/上、不含右/下）。
pub fn widget_hit(point: Vec2, rect_min: Vec2, rect_size: Vec2) -> bool {
    let hx = rect_min.x <= point.x && point.x < rect_min.x + rect_size.x;
    let hy = rect_min.y <= point.y && point.y < rect_min.y + rect_size.y;
    hx && hy
}
