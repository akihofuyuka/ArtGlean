use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::models::Platform;

/// Structured error payload returned across the Tauri IPC boundary.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ErrorPayload {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<Platform>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_epoch: Option<i64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    BilibiliRiskControl,
    XRateLimited,
    CookieExpired,
    XConfigOutdated,
    NetworkProxy,
    ArtistNotFound,
    InvalidInput,
    ParseError,
    IoError,
    Internal,
}

#[derive(Debug, Error)]
pub enum AppError {
    #[error("B 站风控拦截 (code={api_code:?}): {detail}")]
    BilibiliRiskControl {
        api_code: Option<i64>,
        detail: String,
    },

    #[error("X 接口触发限流 (429): {detail}")]
    XRateLimited {
        reset_at: Option<i64>,
        detail: String,
    },

    #[error("{platform} 登录态已失效或缺失: {detail}")]
    CookieExpired { platform: Platform, detail: String },

    #[error("X GraphQL 配置可能已过期: {detail}")]
    XConfigOutdated { detail: String },

    #[error("网络或代理连接失败: {detail}")]
    NetworkProxy { detail: String },

    #[error("未找到画师 ({platform}): {query}")]
    ArtistNotFound { platform: Platform, query: String },

    #[error("参数无效: {message}")]
    InvalidInput { message: String },

    #[error("接口响应解析失败: {detail}")]
    ParseError { detail: String },

    #[error("本地文件读写失败: {detail}")]
    IoError { detail: String },

    #[error("内部错误: {detail}")]
    Internal { detail: String },
}

impl AppError {
    pub fn to_payload(&self) -> ErrorPayload {
        match self {
            AppError::BilibiliRiskControl { api_code, detail } => ErrorPayload {
                code: ErrorCode::BilibiliRiskControl,
                message: "触发 B 站风控拦截（412 / -352），请稍候再试、放慢翻页频率或在账号设置中刷新登录态。".to_string(),
                detail: Some(match api_code {
                    Some(c) => format!("B 站返回码 {c}: {detail}"),
                    None => detail.clone(),
                }),
                platform: Some(Platform::Bilibili),
                retry_after_epoch: None,
            },
            AppError::XRateLimited { reset_at, detail } => ErrorPayload {
                code: ErrorCode::XRateLimited,
                message: "X (Twitter) 触发频率限制（HTTP 429），请稍后再继续浏览。".to_string(),
                detail: Some(detail.clone()),
                platform: Some(Platform::X),
                retry_after_epoch: *reset_at,
            },
            AppError::CookieExpired { platform, detail } => ErrorPayload {
                code: ErrorCode::CookieExpired,
                message: match platform {
                    Platform::Bilibili => "B 站登录态已过期或未配置 SESSDATA，请重新登录或更新 Cookie。".to_string(),
                    Platform::X => "X 登录态已过期或缺少 auth_token / ct0，请使用小号重新登录或更新 Cookie。".to_string(),
                },
                detail: Some(detail.clone()),
                platform: Some(*platform),
                retry_after_epoch: None,
            },
            AppError::XConfigOutdated { detail } => ErrorPayload {
                code: ErrorCode::XConfigOutdated,
                message: "X GraphQL 接口参数可能已更新，请在设置中刷新远端配置或手动覆盖 queryId。".to_string(),
                detail: Some(detail.clone()),
                platform: Some(Platform::X),
                retry_after_epoch: None,
            },
            AppError::NetworkProxy { detail } => ErrorPayload {
                code: ErrorCode::NetworkProxy,
                message: "网络连接失败或代理不可达，请检查网络环境及设置中的本地代理地址。".to_string(),
                detail: Some(detail.clone()),
                platform: None,
                retry_after_epoch: None,
            },
            AppError::ArtistNotFound { platform, query } => ErrorPayload {
                code: ErrorCode::ArtistNotFound,
                message: format!("未找到对应的画师：{query}"),
                detail: None,
                platform: Some(*platform),
                retry_after_epoch: None,
            },
            AppError::InvalidInput { message } => ErrorPayload {
                code: ErrorCode::InvalidInput,
                message: message.clone(),
                detail: None,
                platform: None,
                retry_after_epoch: None,
            },
            AppError::ParseError { detail } => ErrorPayload {
                code: ErrorCode::ParseError,
                message: "解析平台返回数据时出错，可能是接口结构已变动。".to_string(),
                detail: Some(detail.clone()),
                platform: None,
                retry_after_epoch: None,
            },
            AppError::IoError { detail } => ErrorPayload {
                code: ErrorCode::IoError,
                message: "读写本地配置或缓存文件失败。".to_string(),
                detail: Some(detail.clone()),
                platform: None,
                retry_after_epoch: None,
            },
            AppError::Internal { detail } => ErrorPayload {
                code: ErrorCode::Internal,
                message: "发生未预期的内部错误。".to_string(),
                detail: Some(detail.clone()),
                platform: None,
                retry_after_epoch: None,
            },
        }
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.to_payload().serialize(serializer)
    }
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        AppError::IoError {
            detail: err.to_string(),
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;
