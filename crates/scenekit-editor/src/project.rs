use std::fmt;
use std::string::String;
use std::vec::Vec;

use crate::EDITOR_VERSION;
use crate::shell::EditorSession;

/// 当前的项目元数据 schema 版本。
///
/// 宿主把该值嵌入 `.scenekitproject` 文件中；[`ProjectMetadata::upgrade_to_current`]
/// 会随 schema 增长，确定性地向前迁移旧文件。
pub const PROJECT_SCHEMA_VERSION: u32 = 1;

/// 项目中的一处场景引用。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SceneRoute {
    /// 场景的显示名称。
    pub name: String,
    /// 场景加载来源的资源路径（或编辑器构建的场景名）。
    pub asset: String,
}

impl SceneRoute {
    /// 两个字段都已设置的路由。
    pub fn new(name: impl Into<String>, asset: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            asset: asset.into(),
        }
    }
}

/// 编辑器宿主之间交换的带版本项目元数据。
///
/// 刻意保持精简：标识、作者、schema 版本以及场景路由列表。场景图的*内容*经
/// `scenekit-scene` 序列化；本记录是宿主随其文件一并或于其中保存的外壳。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ProjectMetadata {
    /// 项目标题（trim 后非空）。
    pub title: String,
    /// 作者或团队名称。
    pub author: String,
    /// 本记录据以验证的 schema 版本。
    pub schema_version: u32,
    /// 按保存顺序排列的场景路由。
    pub scenes: Vec<SceneRoute>,
    /// 产生本记录的 scenekit 编辑器版本。
    pub created_with: String,
}

impl ProjectMetadata {
    /// 带有当前 schema 与编辑器版本的全新空项目。
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            author: String::new(),
            schema_version: PROJECT_SCHEMA_VERSION,
            scenes: Vec::new(),
            created_with: String::from(EDITOR_VERSION),
        }
    }

    /// 描述某个打开会话的元数据（标题取自会话）。
    pub fn from_session(session: &EditorSession) -> Self {
        Self {
            title: String::from(session.title()),
            author: String::new(),
            schema_version: PROJECT_SCHEMA_VERSION,
            scenes: Vec::new(),
            created_with: String::from(EDITOR_VERSION),
        }
    }

    /// 追加一条场景路由。
    pub fn add_scene(&mut self, route: SceneRoute) {
        self.scenes.push(route);
    }

    /// 验证不变量：标题非空、路由名称唯一且非空、路由资源非空，
    /// 以及 schema 版本受支持。
    pub fn validate(&self) -> Result<(), ProjectError> {
        if self.title.trim().is_empty() {
            return Err(ProjectError::EmptyTitle);
        }
        if self.schema_version > PROJECT_SCHEMA_VERSION {
            return Err(ProjectError::UnsupportedSchema);
        }
        let mut seen: Vec<&str> = Vec::with_capacity(self.scenes.len());
        for route in &self.scenes {
            if route.name.trim().is_empty() || route.asset.trim().is_empty() {
                return Err(ProjectError::EmptyRoute);
            }
            if seen.contains(&route.name.as_str()) {
                return Err(ProjectError::DuplicateScene);
            }
            seen.push(route.name.as_str());
        }
        Ok(())
    }

    /// 尽可能将 schema 版本升级到当前版本。
    ///
    /// schema v1 是基线，因此本方法仅报告是否有变化；未来的版本才会有真正的迁移步骤。
    /// 降级与未知的未来版本都会报错。
    pub fn upgrade_to_current(&mut self) -> Result<bool, ProjectError> {
        match self.schema_version {
            PROJECT_SCHEMA_VERSION => Ok(false),
            version if version < PROJECT_SCHEMA_VERSION => {
                self.schema_version = PROJECT_SCHEMA_VERSION;
                Ok(true)
            }
            _ => Err(ProjectError::UnsupportedSchema),
        }
    }

    /// 序列化为美化 JSON（feature `serde`）。
    #[cfg(feature = "serde")]
    pub fn to_json(&self) -> Result<String, ProjectError> {
        serde_json::to_string_pretty(self).map_err(|_| ProjectError::Serialization)
    }

    /// 从 JSON 解析，随后进行验证（feature `serde`）。
    #[cfg(feature = "serde")]
    pub fn from_json(text: &str) -> Result<Self, ProjectError> {
        let metadata: Self = serde_json::from_str(text).map_err(|_| ProjectError::Serialization)?;
        metadata.validate()?;
        Ok(metadata)
    }
}

/// 项目元数据的验证与（反）序列化失败。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectError {
    /// 标题为空或仅空白。
    EmptyTitle,
    /// 某场景路由的名称或资源为空。
    EmptyRoute,
    /// 两个场景共用了一个名称。
    DuplicateScene,
    /// 本记录的 schema 版本比此构建更新。
    UnsupportedSchema,
    /// JSON 编码或解码失败。
    Serialization,
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyTitle => write!(f, "project title is empty"),
            Self::EmptyRoute => write!(f, "scene route has an empty name or asset"),
            Self::DuplicateScene => write!(f, "duplicate scene name in project"),
            Self::UnsupportedSchema => write!(f, "project schema version is unsupported"),
            Self::Serialization => write!(f, "project JSON encoding failed"),
        }
    }
}

impl std::error::Error for ProjectError {}
