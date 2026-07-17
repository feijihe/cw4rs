use axum::{Router, routing::get, extract::{Path, Query}, response::Json};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{api_ok, api_error};
use crate::state;

pub fn routes() -> Router {
    Router::new()
        .route("/cdu/sensors", get(get_all_sensors))
        .route("/cdu/components", get(get_all_components))
        .route("/cdu/system-state", get(get_system_state).post(set_system_state))
        .route("/cdu/modbus/address", get(get_address_map))
        .route("/cdu/data-export/{name}", get(list_data_files).post(download_data_file))
        .route("/cdu/history-data", get(get_history_data))
        .route("/cdu/alarms/{alarm_type}", get(get_alarms))
}

async fn get_all_sensors() -> Json<Value> {
    if let Some(ref mgr) = *state::PLUGIN_MANAGER.read() {
        let mut data = mgr.get_all_plugin_data();
        let computed = mgr.get_computed_values();
        let mut obj = serde_json::Map::new();
        // for (k, v) in data {
        //     obj.insert(k, Value::Array(v));
        // }
        // obj.insert("computed".to_string(), Value::Array(computed));
        data.extend(computed);
        return api_ok(Value::Array(data));
    }
    api_ok(json!({}))
}

async fn get_all_components() -> Json<Value> {
    if let Some(ref mgr) = *state::PLUGIN_MANAGER.read() {
        return api_ok(Value::Array(mgr.get_all_plugin_data()));
    }
    api_ok(json!([]))
}

#[derive(Debug, Deserialize)]
struct SystemStateBody { status: u8 }

async fn get_system_state() -> Json<Value> {
    api_ok(json!({"status": if *state::SYSTEM_STATE.read() { 1 } else { 0 }}))
}

async fn set_system_state(axum::Json(b): axum::Json<SystemStateBody>) -> Json<Value> {
    *state::SYSTEM_STATE.write() = b.status == 1;
    api_ok(Value::Null)
}

async fn get_address_map() -> Json<Value> {
    api_ok(json!({"description": "Modbus寄存器地址映射"}))
}

async fn list_data_files(Path(name): Path<String>) -> Json<Value> {
    let dir = format!("logs/datas/{}", name);
    match std::fs::read_dir(&dir) {
        Ok(entries) => {
            let files: Vec<String> = entries.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().to_string()).collect();
            api_ok(json!(files))
        }
        Err(_) => api_ok(json!([])),
    }
}

#[derive(Debug, Deserialize)]
struct DownloadBody { file: Option<String>, files: Option<Vec<String>> }

async fn download_data_file(Path(name): Path<String>, axum::Json(b): axum::Json<DownloadBody>) -> Json<Value> {
    let file_names = b.files.or(b.file.map(|f| vec![f])).unwrap_or_default();
    let all_data: Vec<Value> = file_names.iter().filter_map(|fname| {
        std::fs::read_to_string(format!("logs/datas/{}/{}", name, fname)).ok()
            .map(|c| json!({"filename": fname, "content": c}))
    }).collect();
    api_ok(json!(all_data))
}

#[derive(Debug, Deserialize)]
struct HistoryQuery { start: Option<String>, end: Option<String>, keys: Option<String> }

async fn get_history_data(Query(q): Query<HistoryQuery>) -> Json<Value> {
    api_ok(json!({"message": "历史数据查询需要InfluxDB"}))
}

async fn get_alarms(Path(t): Path<String>) -> Json<Value> {
    if let Some(ref log) = *state::ALARM_LOG.read() {
        let alarms = match t.as_str() {
            "real-time" => log.get_realtime_alarms(),
            "history" => log.get_history_alarms(),
            _ => return api_error("无效报警类型"),
        };
        return api_ok(json!(alarms));
    }
    api_ok(json!([]))
}
