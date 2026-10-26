use std::string::String;
use std::vec::Vec;

use scenekit_loader::AssetLoadStatus;

/// 浏览器模型保留的行数上限。
pub const BROWSER_ROW_LIMIT: usize = 256;

/// 浏览器标签的截断长度（路径可能很长）。
pub const BROWSER_LABEL_CAP: usize = 64;

/// 宿主据此绘制徽标的粗粒度状态类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AssetStatusClass {
    /// 已排队，尚未开始。
    Pending,
    /// 加载中，带有 `0..=1` 的进度比。
    Loading,
    /// 完全驻留。
    Loaded,
    /// 被宿主显式取消。
    Cancelled,
    /// 失败，并附带诊断信息。
    Failed,
}

impl From<&AssetLoadStatus> for AssetStatusClass {
    fn from(status: &AssetLoadStatus) -> Self {
        match status {
            AssetLoadStatus::Pending => Self::Pending,
            AssetLoadStatus::Loading { .. } => Self::Loading,
            AssetLoadStatus::Loaded => Self::Loaded,
            AssetLoadStatus::Cancelled => Self::Cancelled,
            AssetLoadStatus::Failed(_) => Self::Failed,
        }
    }
}

/// 基于加载器状态展平后的一行浏览器记录。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AssetBrowserRow {
    /// 显示标签：请求路径的末端（截断到上限）。
    pub label: String,
    /// 粗粒度状态类别。
    pub status: AssetStatusClass,
    /// 加载行的进度比（`0..=1`，否则为 `1.0`）。
    pub progress: f32,
}

impl AssetBrowserRow {
    /// 由请求标签与加载器的当前状态构建一行。
    ///
    /// 标签在 [`BROWSER_LABEL_CAP`] 处截断，进度钳到 `[0, 1]`，
    /// 因此再恶劣的加载器报告也无法破坏面板。
    pub fn new(label: impl Into<String>, status: &AssetLoadStatus) -> Self {
        let label: String = label.into();
        let label = if label.chars().count() > BROWSER_LABEL_CAP {
            label.chars().take(BROWSER_LABEL_CAP).collect()
        } else {
            label
        };
        let progress = match status {
            AssetLoadStatus::Loading { progress } => progress.clamp(0.0, 1.0),
            // 失败行的进度报为零，使重试进度条从头开始。
            AssetLoadStatus::Failed(_) => 0.0,
            _ => 1.0,
        };
        Self {
            label,
            status: AssetStatusClass::from(status),
            progress,
        }
    }
}

/// 资源浏览器模型：各行加上当前的过滤状态。
///
/// 行由宿主从加载器的监视集合喂入（加载器有意不设全局登记表——宿主本就
/// 跟踪自己的请求）。过滤是简单的、少分配的「子串 + 状态」谓词。
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AssetBrowserModel {
    rows: Vec<AssetBrowserRow>,
    filter: String,
    status_filter: Option<AssetStatusClass>,
}

impl AssetBrowserModel {
    /// 空浏览器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 压入一行；超过上限时静默丢弃该行。
    pub fn push_row(&mut self, label: impl Into<String>, status: &AssetLoadStatus) -> bool {
        if self.rows.len() >= BROWSER_ROW_LIMIT {
            return false;
        }
        self.rows.push(AssetBrowserRow::new(label, status));
        true
    }

    /// 替换整个行集合（每帧同步），遵守上限。
    pub fn sync(&mut self, rows: Vec<(String, AssetLoadStatus)>) {
        self.rows.clear();
        for (label, status) in rows {
            if !self.push_row(label, &status) {
                break;
            }
        }
    }

    /// 所有保留的行，未经过滤。
    pub fn rows(&self) -> &[AssetBrowserRow] {
        &self.rows
    }

    /// 当前的子串过滤器（为空表示全部显示）。
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// 设置不区分大小写的子串过滤器。
    pub fn set_filter(&mut self, filter: impl Into<String>) {
        self.filter = filter.into();
    }

    /// 当前的状态过滤器，若有。
    pub fn status_filter(&self) -> Option<AssetStatusClass> {
        self.status_filter
    }

    /// 按状态类别过滤。
    pub fn set_status_filter(&mut self, status: Option<AssetStatusClass>) {
        self.status_filter = status;
    }

    /// 匹配当前过滤条件的行，按保留顺序返回。
    pub fn visible(&self) -> impl Iterator<Item = &AssetBrowserRow> {
        let filter = self.filter.trim().to_lowercase();
        let status = self.status_filter;
        self.rows.iter().filter(move |row| {
            let text_ok = filter.is_empty() || row.label.to_lowercase().contains(&filter);
            let status_ok = status.is_none_or(|class| row.status == class);
            text_ok && status_ok
        })
    }

    /// 统计某一状态类别的行数。
    pub fn count_by(&self, class: AssetStatusClass) -> usize {
        self.rows.iter().filter(|row| row.status == class).count()
    }
}
