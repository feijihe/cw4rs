use axum::{
    Router,
    routing::{get, post},
    extract::Json as JsonExt,
    response::Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{api_ok, api_error};
use crate::state;
use crate::event_bus::EMITER;

pub fn routes() -> Router {
    Router::new()
        .route("/cdu/control-mode", get(get_control_mode).post(set_control_mode))
}

#[derive(Debug, Deserialize)]
struct ControlModeBody {
    mode: u16,
}

async fn get_control_mode() -> Json<Value> {
    let mode = *state::CONTROL_MODE.read();
    api_ok(json!({ "mode": mode }))
}

async fn set_control_mode(JsonExt(body): JsonExt<ControlModeBody>) -> Json<Value> {
    if body.mode > 4 {
        return api_error("无效的控制模式 (0-4)");
    }

    *state::CONTROL_MODE.write() = body.mode;

    // 发送事件
    EMITER.emit("change_control_mode", body.mode);

    let mode_names = ["手动模式", "流量&阀门", "差压&阀门", "流量&温度", "差压&温度"];
    let name = mode_names.get(body.mode as usize).unwrap_or(&"未知");

    api_ok(json!({ "message": format!("已切换到 {}", name) }))
}
