use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("系统未运行")]
    SystemNotRunning,

    #[error("未连接Modbus客户端")]
    ModbusNotConnected,

    #[error("权限不足")]
    Unauthorized,

    #[error("配置错误: {0}")]
    ConfigError(String),

    #[error("Modbus错误: {0}")]
    ModbusError(String),

    #[error("插件不存在: {0}")]
    PluginNotFound(String),

    #[error("传感器不存在: {0}")]
    SensorNotFound(String),

    #[error("参数无效: {0}")]
    InvalidParameter(String),

    #[error("IO错误: {0}")]
    IoError(#[from] std::io::Error),

    #[error("地址解析错误: {0}")]
    AddrParseError(#[from] std::net::AddrParseError),

    #[error("YAML错误: {0}")]
    YamlError(#[from] serde_yaml::Error),

    #[error("JSON错误: {0}")]
    JsonError(#[from] serde_json::Error),

    #[error("内部错误: {0}")]
    Internal(#[from] anyhow::Error),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, message) = match &self {
            AppError::SystemNotRunning => (StatusCode::FORBIDDEN, 1, self.to_string()),
            AppError::ModbusNotConnected => (StatusCode::SERVICE_UNAVAILABLE, 1, self.to_string()),
            AppError::Unauthorized => (StatusCode::UNAUTHORIZED, 1, self.to_string()),
            AppError::ConfigError(_) => (StatusCode::INTERNAL_SERVER_ERROR, 1, self.to_string()),
            AppError::ModbusError(_) => (StatusCode::INTERNAL_SERVER_ERROR, 1, self.to_string()),
            AppError::PluginNotFound(_) => (StatusCode::NOT_FOUND, 1, self.to_string()),
            AppError::SensorNotFound(_) => (StatusCode::NOT_FOUND, 1, self.to_string()),
            AppError::InvalidParameter(_) => (StatusCode::BAD_REQUEST, 1, self.to_string()),
            AppError::IoError(_) => (StatusCode::INTERNAL_SERVER_ERROR, 1, self.to_string()),
            AppError::AddrParseError(_) => (StatusCode::INTERNAL_SERVER_ERROR, 1, self.to_string()),
            AppError::YamlError(_) => (StatusCode::INTERNAL_SERVER_ERROR, 1, self.to_string()),
            AppError::JsonError(_) => (StatusCode::BAD_REQUEST, 1, self.to_string()),
            AppError::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, 1, self.to_string()),
        };

        let body = serde_json::json!({
            "code": code,
            "message": message,
            "data": null
        });

        (status, axum::Json(body)).into_response()
    }
}
