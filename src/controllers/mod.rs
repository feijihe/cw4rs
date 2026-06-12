pub mod cdu;
pub mod configuration;
pub mod control_mode;
pub mod redfish;

use axum::Router;
use axum::response::Json;
use serde_json::{json, Value};

/// 统一API响应格式
pub fn api_response(code: i32, message: &str, data: Value) -> Json<Value> {
    Json(json!({
        "code": code,
        "message": message,
        "data": data
    }))
}

pub fn api_ok(data: Value) -> Json<Value> {
    api_response(0, "", data)
}

pub fn api_error(message: &str) -> Json<Value> {
    api_response(1, message, Value::Null)
}

/// 注册所有路由
pub fn create_routes() -> Router {
    Router::new()
        // CDU API
        .merge(cdu::routes())
        .merge(configuration::routes())
        .merge(control_mode::routes())
        // Redfish API
        .merge(redfish::routes())
}
