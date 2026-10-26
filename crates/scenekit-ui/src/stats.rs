use core::fmt::Write as _;

use alloc::string::String;

/// 每个滑动窗口保留的帧数。
///
/// 120 帧在 60 FPS 下大约覆盖两秒，既足够长以平滑加载尖峰，
/// 又足够短，使均值能反映叠加层中最近可见的行为。
pub const STATS_HISTORY_FRAMES: usize = 120;

/// 由运行时宿主记录、并供叠加层使用的每帧样本。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FrameSample {
    /// 该帧的墙上时间（毫秒）。
    pub frame_ms: f32,
    /// 该帧提交的绘制调用数。
    pub draw_calls: u32,
    /// 该帧绘制的三角形数。
    pub triangles: u32,
    /// 该帧上传的字节数（缓冲区、纹理、uniform）。
    pub resource_bytes: u64,
}

impl FrameSample {
    /// 零样本：预热帧不产生任何计数。
    pub const ZERO: Self = Self {
        frame_ms: 0.0,
        draw_calls: 0,
        triangles: 0,
        resource_bytes: 0,
    };

    /// 非有限的墙上时间（调试器暂停、宿主计时器）归零，
    /// 使统计绝不会污染均值。
    pub fn sanitized(frame_ms: f32, draw_calls: u32, triangles: u32, resource_bytes: u64) -> Self {
        Self {
            frame_ms: if frame_ms.is_finite() && frame_ms > 0.0 {
                frame_ms
            } else {
                0.0
            },
            draw_calls,
            triangles,
            resource_bytes,
        }
    }
}

/// 叠加层每个窗口所比对的静态阈值。
///
/// 默认值针对 60 FPS 的桌面/移动混合目标：每帧 16.7 ms、1000 次绘制调用、
/// 200 万三角形、64 MiB 流式上传。宿主按平台覆盖它们。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BudgetPolicy {
    /// 每帧墙上时间预算（毫秒）。
    pub max_frame_ms: f32,
    /// 平均每帧绘制调用预算。
    pub max_mean_draw_calls: u32,
    /// 平均每帧三角形预算。
    pub max_mean_triangles: u32,
    /// 平均每帧上传预算（字节）。
    pub max_mean_upload_bytes: u64,
}

impl BudgetPolicy {
    /// 60 Hz 混合目标预算。
    pub const SIXTY_HZ: Self = Self {
        max_frame_ms: 16.67,
        max_mean_draw_calls: 1_000,
        max_mean_triangles: 2_000_000,
        max_mean_upload_bytes: 64 * 1024 * 1024,
    };

    /// 30 Hz 省电/低配设备策略。
    pub const THIRTY_HZ: Self = Self {
        max_frame_ms: 33.3,
        max_mean_draw_calls: 2_000,
        max_mean_triangles: 4_000_000,
        max_mean_upload_bytes: 128 * 1024 * 1024,
    };
}

/// 某窗口超出了哪一项静态预算。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BudgetWarning {
    FrameTime,
    DrawCalls,
    Triangles,
    ResourceUploads,
}

/// 运行时窗口的 CPU 帧统计。
///
/// 在 [`STATS_HISTORY_FRAMES`] 个样本上的固定容量环形缓冲：记录从不分配，
/// 每个派生指标以 O(history) 重算，因此该结构在各宿主间保持确定性。
/// Serde 支持（feature `serde`）为手写实现，按记录顺序保留窗口——serde 无法
/// 为像 120 槽环形缓冲这么长的数组派生实现，而有序导出本就是 wasm/宿主检查器所需。
#[derive(Clone, Copy, Debug)]
pub struct RendererStats {
    samples: [FrameSample; STATS_HISTORY_FRAMES],
    head: usize,
    len: usize,
}

impl RendererStats {
    /// 空窗口——在出现一次记录之前，每个指标都为零。
    pub const fn new() -> Self {
        Self {
            samples: [FrameSample::ZERO; STATS_HISTORY_FRAMES],
            head: 0,
            len: 0,
        }
    }
    /// 记录一帧的样本，满时覆盖最旧的条目。
    pub fn record_frame(&mut self, sample: FrameSample) {
        if self.head >= STATS_HISTORY_FRAMES {
            self.head = 0;
        }
        self.samples[self.head] = sample;
        self.head += 1;
        if self.len < STATS_HISTORY_FRAMES {
            self.len += 1;
        }
    }

    /// 在场景重载等分隔事件后重置窗口。
    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    /// 窗口中当前的帧数。
    pub fn len(&self) -> usize {
        self.len
    }

    /// 是否尚未记录任何帧。
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// 以最新优先的顺序遍历样本窗口。
    pub fn frames(&self) -> impl Iterator<Item = &FrameSample> + '_ {
        self.samples[0..self.len].iter().rev()
    }

    /// 最近记录的样本，若有。
    pub fn last(&self) -> Option<&FrameSample> {
        if self.len == 0 {
            None
        } else {
            self.samples.get(self.head.wrapping_sub(1))
        }
    }

    /// 墙上时间的滑动均值（毫秒）。
    pub fn mean_frame_ms(&self) -> f32 {
        if self.len == 0 {
            return 0.0;
        }
        let sum: f64 = self.samples[0..self.len]
            .iter()
            .map(|sample| sample.frame_ms as f64)
            .sum();
        (sum / self.len as f64) as f32
    }

    /// 由均值墙上时间推算出的每秒帧数。
    pub fn fps(&self) -> f32 {
        let mean = self.mean_frame_ms();
        if mean > 0.0 { 1000.0 / mean } else { 0.0 }
    }

    /// 窗口内最差（最大）的墙上时间，用于卡顿报告。
    pub fn max_frame_ms(&self) -> f32 {
        self.samples[0..self.len]
            .iter()
            .map(|sample| sample.frame_ms)
            .fold(0.0_f32, f32::max)
    }

    /// 绘制调用的滑动均值。
    pub fn mean_draw_calls(&self) -> u32 {
        if self.len == 0 {
            return 0;
        }
        let sum: u64 = self.samples[0..self.len]
            .iter()
            .map(|sample| sample.draw_calls as u64)
            .sum();
        (sum / self.len as u64) as u32
    }

    /// 每帧三角形数的滑动均值。
    pub fn mean_triangles(&self) -> u32 {
        if self.len == 0 {
            return 0;
        }
        let sum: u64 = self.samples[0..self.len]
            .iter()
            .map(|sample| sample.triangles as u64)
            .sum();
        (sum / self.len as u64) as u32
    }

    /// 每帧上传字节数的滑动均值。
    pub fn mean_resource_bytes(&self) -> u64 {
        if self.len == 0 {
            return 0;
        }
        let sum: u64 = self
            .samples
            .iter()
            .map(|sample| sample.resource_bytes)
            .sum();
        sum / self.len as u64
    }

    /// 依据 `BudgetPolicy` 检查滑动窗口。
    ///
    /// 恰好把当前被违反的警告按枚举变体的固定顺序填入 `out`，且不分配内存。
    pub fn budget_warnings(&self, policy: &BudgetPolicy, out: &mut alloc::vec::Vec<BudgetWarning>) {
        out.clear();
        if self.mean_frame_ms() > policy.max_frame_ms {
            out.push(BudgetWarning::FrameTime);
        }
        if self.mean_draw_calls() > policy.max_mean_draw_calls {
            out.push(BudgetWarning::DrawCalls);
        }
        if self.mean_triangles() > policy.max_mean_triangles {
            out.push(BudgetWarning::Triangles);
        }
        if self.mean_resource_bytes() > policy.max_mean_upload_bytes {
            out.push(BudgetWarning::ResourceUploads);
        }
    }

    /// 供叠加横幅使用的一行人类可读文本。
    ///
    /// 预分配容量以避免在帧循环记录期间反复扩容，并做有限性保护，
    /// 使病态宿主绝不会渲染出 `nan`。
    pub fn summary_line(&self) -> String {
        let mut line = String::with_capacity(96);
        let _ = write!(
            line,
            "fps {:.1} | mean {:.1} ms | worst {:.1} ms",
            finite(self.fps()),
            finite(self.mean_frame_ms()),
            finite(self.max_frame_ms())
        );
        line
    }

    /// 第二行叠加文本，包含几何/上传计数器。
    pub fn summary_counts(&self) -> String {
        let mut line = String::with_capacity(96);
        let _ = write!(
            line,
            "draw {} | tris {} | upload {} KiB",
            self.mean_draw_calls(),
            self.mean_triangles(),
            self.mean_resource_bytes() / 1024
        );
        line
    }
}

impl Default for RendererStats {
    fn default() -> Self {
        Self::new()
    }
}

fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

#[cfg(feature = "serde")]
impl serde::Serialize for RendererStats {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // 按记录顺序（最旧优先）导出窗口以及游标状态，
        // 使宿主检查器能精确重放所显示过的内容。
        use serde::ser::SerializeStruct;
        let ordered: alloc::vec::Vec<FrameSample> = self.samples[0..self.len]
            .iter()
            .map(|sample| {
                FrameSample::sanitized(
                    sample.frame_ms,
                    sample.draw_calls,
                    sample.triangles,
                    sample.resource_bytes,
                )
            })
            .collect();
        let mut state = serializer.serialize_struct("RendererStats", 3)?;
        state.serialize_field("head", &self.head)?;
        state.serialize_field("len", &self.len)?;
        state.serialize_field("samples", &ordered)?;
        state.end()
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for RendererStats {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct Raw {
            head: usize,
            len: usize,
            samples: alloc::vec::Vec<FrameSample>,
        }

        let raw = Raw::deserialize(deserializer)?;
        let mut stats = RendererStats::new();
        for sample in raw.samples.into_iter().take(STATS_HISTORY_FRAMES) {
            stats.record_frame(sample);
        }
        stats.head = raw.head.min(STATS_HISTORY_FRAMES);
        stats.len = raw.len.min(STATS_HISTORY_FRAMES);
        Ok(stats)
    }
}
