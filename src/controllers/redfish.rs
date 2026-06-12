use axum::{Router, routing::get, extract::Path, response::Json, http::{StatusCode, HeaderMap}};
use serde_json::{json, Value};

use super::{api_ok, api_error};
use crate::state;

pub fn routes() -> Router {
    Router::new()
        .route("/redfish/v1/", get(get_redfish_root))
        .route("/redfish/v1/Chassis", get(get_chassis_collection))
        .route("/redfish/v1/Chassis/1", get(get_chassis))
        .route("/redfish/v1/Chassis/1/Thermal", get(get_thermal))
        .route("/redfish/v1/Chassis/1/Alarms", get(get_alarms_route))
        .route("/redfish/v1/Chassis/1/Alarms/Clear", get(clear_alarms_route))
}

type AuthResult<T> = Result<T, (StatusCode, Json<Value>)>;

fn check_auth(h: &HeaderMap) -> bool {
    use base64::Engine as _;
    h.get("Authorization").and_then(|a| a.to_str().ok())
        .filter(|a| a.starts_with("Basic "))
        .and_then(|a| base64::engine::general_purpose::STANDARD.decode(&a[6..]).ok())
        .map(|d| String::from_utf8_lossy(&d) == "admin:admin")
        .unwrap_or(false)
}

fn require_auth(h: &HeaderMap) -> AuthResult<()> {
    if check_auth(h) { Ok(()) } else { Err((StatusCode::UNAUTHORIZED, api_error("需要认证"))) }
}

async fn get_redfish_root() -> Json<Value> {
    Json(json!({"@odata.id": "/redfish/v1", "Id": "RootService", "Name": "Root Service", "RedfishVersion": "1.6.0"}))
}

async fn get_chassis_collection() -> Json<Value> {
    Json(json!({"Members": [{"@odata.id": "/redfish/v1/Chassis/1"}], "Members@odata.count": 1}))
}

async fn get_chassis() -> Json<Value> {
    Json(json!({"Id": "1", "Name": "CDU-20U", "ChassisType": "RackMount"}))
}

async fn get_thermal(h: HeaderMap) -> AuthResult<Json<Value>> {
    require_auth(&h)?;
    if let Some(ref mgr) = *state::PLUGIN_MANAGER.read() {
        let mut r = json!({"@odata.id": "/redfish/v1/Chassis/1/Thermal", "Id": "Thermal"});
        if let Some(obj) = r.as_object_mut() {
            for (name, devices) in mgr.get_all_plugin_data() { obj.insert(name, json!(devices)); }
        }
        return Ok(Json(r));
    }
    Ok(Json(json!({"error": "插件未初始化"})))
}

async fn get_alarms_route(h: HeaderMap) -> AuthResult<Json<Value>> {
    require_auth(&h)?;
    if let Some(ref log) = *state::ALARM_LOG.read() {
        let members: Vec<Value> = log.get_realtime_alarms().iter().map(|a| {
            json!({"AlarmId": a.id, "AlarmName": a.name, "Message": a.message, "Timestamp": a.timestamp})
        }).collect();
        return Ok(Json(json!({"Members": members, "Members@odata.count": members.len()})));
    }
    Ok(Json(json!({"Members": [], "Members@odata.count": 0})))
}

async fn clear_alarms_route(h: HeaderMap) -> AuthResult<Json<Value>> {
    require_auth(&h)?;
    if let Some(ref log) = *state::ALARM_LOG.read() { log.clear_all_alarms(); }
    Ok(api_ok(Value::Null))
}
