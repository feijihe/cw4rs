use std::path::Path;
use std::sync::Arc;
use tracing::{info, warn};
use axum::middleware;
use tower_http::services::ServeDir;

use crate::config::file_store::{FileStore, load_global_config};
use crate::models::modbus_server::ModbusServer;
use crate::models::modbus_client::ReconnectManager;
use crate::models::modbus_config_store::{self, ModbusConfigStore};
use crate::models::plugin_manager::PluginManager;
use crate::models::pid::{self, PidController};
use crate::models::control_mode::ControlModeManager;
use crate::models::alarm::AlarmLog;
use crate::models::pump_manager::{PumpManager, BackupMode};
use crate::models::light::LightManager;
use crate::models::clock::TimeZoneClock;
use crate::state;
use crate::event_bus::EMITER;
use crate::controllers;

/// 初始化所有系统模块并创建axum应用
pub async fn create_app() -> Result<axum::Router, crate::error::AppError> {
    info!("开始初始化CDU工作台系统...");

    // 1. 加载全局配置
    let global_config = load_global_config()?;
    *state::GLOBAL_CONFIG.write() = global_config.clone();

    // 2. 初始化各配置存储
    init_config_stores()?;

    // 3. 初始化Modbus服务器
    let modbus_enabled = global_config["modbus_server"]["tcp"]["enable"]
        .as_bool()
        .unwrap_or(true);
    if modbus_enabled {
        let modbus_host = global_config["modbus_server"]["tcp"]["host"].as_str().unwrap_or("");
        let modbus_port = global_config["modbus_server"]["tcp"]["port"].as_u64().unwrap_or(5000);
        let server = ModbusServer::new(modbus_host.to_string(), modbus_port as u16, 6000, None);

        server.set_write_interceptor(|addr, values| {
            modbus_config_store::write_interceptor(addr, values)
        });

        server.start_tcp().await?;
        *state::MODBUS_SERVER.write() = Some(Arc::new(server));
    }

    // 3.5 初始化 ModbusConfigStore（连接配置文件与Modbus寄存器）
    let mut mb_config = ModbusConfigStore::new();
    let store_names = ["run_config", "params_config", "system_config", "alarm_config", "sensor_config"];
    let store_locks = [&state::RUN_CONFIG, &state::PARAMS_CONFIG, &state::SYSTEM_CONFIG, &state::ALARM_CONFIG, &state::SENSOR_CONFIG];
    for (name, lock) in store_names.iter().zip(store_locks.iter()) {
        if let Some(ref store) = *lock.read() {
            mb_config.scan_config(name, store);
        }
    }

    // 先注册配置写入事件监听器，再写入初始值
    setup_config_listeners();

    mb_config.write_register_all();
    *state::MB_CONFIG_STORE.write() = Some(mb_config);
    info!("ModbusConfigStore 已初始化，配置值已写入寄存器");

    // 4. 初始化插件管理器
    let plugin_mgr = Arc::new(PluginManager::new());
    let sensors_path = "configuration/sensors.yaml";
    if Path::new(sensors_path).exists() {
        plugin_mgr.load_config(sensors_path)?;
    } else {
        warn!("sensors.yaml 不存在: {}", sensors_path);
    }
    *state::PLUGIN_MANAGER.write() = Some(plugin_mgr.clone());

    // 4.5 启动Modbus重连管理器（后台持续重连TCP/Serial）
    let client_enabled = global_config["modbus_client"]["tcp"]["enable"]
        .as_bool()
        .unwrap_or(false);
    if client_enabled {
        let reconnect_mgr = ReconnectManager::from_config(&global_config);
        reconnect_mgr.start();
        info!("Modbus重连管理器已启动");
    }

    // 始终启动轮询（内部根据连接状态决定是否读取）
    plugin_mgr.clone().start_polling();

    // 5. 初始化报警日志
    let alarm_log = Arc::new(AlarmLog::new("logs/alarms"));
    *state::ALARM_LOG.write() = Some(alarm_log.clone());

    // 6. 初始化泵管理器
    let hot_backup = global_config["system"]["hot_backup_mode"]
        .as_bool()
        .unwrap_or(false);
    let pump_manager = Arc::new(PumpManager::new(
        2,
        if hot_backup { BackupMode::Hot } else { BackupMode::Cold },
        120,
    ));
    *state::PUMP_MANAGER.write() = Some(pump_manager.clone());

    // 7. 初始化灯管理器
    let light_manager = Arc::new(LightManager::new());
    *state::LIGHT_MANAGER.write() = Some(light_manager.clone());

    // 8. 初始化PID控制器
    let params_config = state::PARAMS_CONFIG.read();
    let mut pids = std::collections::HashMap::new();

    if let Some(ref store) = *params_config {
        let config = store.config.read();
        if let Some(temp_params) = config.get("temp_pid") {
            pids.insert("temp_pid".to_string(), pid::create_pid_from_config("temp_pid", temp_params));
        }
        if let Some(flow_params) = config.get("flow_pid") {
            pids.insert("flow_pid".to_string(), pid::create_pid_from_config("flow_pid", flow_params));
        }
        if let Some(pressure_params) = config.get("pressure_pid") {
            pids.insert("pressure_pid".to_string(), pid::create_pid_from_config("pressure_pid", pressure_params));
        }
    }
    *state::PID_OBJECTS.write() = pids;

    // 9. 初始化控制模式管理器
    let control_mode_mgr = Arc::new(ControlModeManager::new());
    {
        let pid_list: Vec<PidController> = state::PID_OBJECTS.read().values().cloned().collect();
        control_mode_mgr.set_pids(pid_list);
    }

    // 10. 初始化时钟
    let clock = Arc::new(TimeZoneClock::new());
    *state::CLOCK.write() = Some(clock.clone());

    // 11. 注册事件监听
    setup_event_listeners(
        plugin_mgr.clone(),
        alarm_log.clone(),
        pump_manager.clone(),
        light_manager.clone(),
        clock.clone(),
        control_mode_mgr.clone(),
    );

    // 12. 构建axum路由
    let api_routes = controllers::create_routes();

    let app = axum::Router::new()
        .merge(api_routes)
        .fallback_service(ServeDir::new("static_resources"))
        .layer(middleware::from_fn(log_request));

    info!("CDU工作台系统初始化完成");
    Ok(app)
}

async fn log_request(
    req: axum::http::Request<axum::body::Body>,
    next: middleware::Next,
) -> axum::response::Response {
    let method = req.method().clone();
    let uri = req.uri().clone();
    let start = std::time::Instant::now();
    let response = next.run(req).await;
    info!("{} {} -> {} ({:.1}ms)", method, uri, response.status(), start.elapsed().as_secs_f64() * 1000.0);
    response
}

/// 注册配置写入 Modbus 寄存器的事件监听器（在 write_register_all 之前注册）
fn setup_config_listeners() {
    {
        let mut rx = EMITER.subscribe("mb_config_write_holding");
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(msg) => {
                        if let Some(&(addr, val)) = msg.data::<(u16, u16)>() {
                            if let Some(ref server) = *state::MODBUS_SERVER.read() {
                                server.set_holding_register(addr, val);
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }
    {
        let mut rx = EMITER.subscribe("mb_config_write_coil");
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(msg) => {
                        if let Some(&(addr, val)) = msg.data::<(u16, bool)>() {
                            if let Some(ref server) = *state::MODBUS_SERVER.read() {
                                server.set_coil(addr, val);
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }
}

/// 初始化配置存储
fn init_config_stores() -> Result<(), crate::error::AppError> {
    *state::RUN_CONFIG.write() = Some(FileStore::new(
        "configuration/run_config/config.yaml",
        Some("configuration/run_config/default.yaml"),
    )?);

    *state::PARAMS_CONFIG.write() = Some(FileStore::new(
        "configuration/params_config/config.yaml",
        Some("configuration/params_config/default.yaml"),
    )?);

    *state::SENSOR_CONFIG.write() = Some(FileStore::new(
        "configuration/sensor_config/config.yaml",
        Some("configuration/sensor_config/default.yaml"),
    )?);

    *state::SYSTEM_CONFIG.write() = Some(FileStore::new(
        "configuration/system_config/config.yaml",
        Some("configuration/system_config/default.yaml"),
    )?);

    *state::ALARM_CONFIG.write() = Some(FileStore::new(
        "configuration/alarm_config/config.yaml",
        Some("configuration/alarm_config/default.yaml"),
    )?);

    info!("5个配置存储已初始化");
    Ok(())
}

/// 注册事件监听器
fn setup_event_listeners(
    _plugin_mgr: Arc<PluginManager>,
    _alarm_log: Arc<AlarmLog>,
    _pump_manager: Arc<PumpManager>,
    light_manager: Arc<LightManager>,
    _clock: Arc<TimeZoneClock>,
    control_mode_mgr: Arc<ControlModeManager>,
) {
    // 系统运行状态变更 -> 灯控制
    {
        let lm = light_manager.clone();
        let mut rx = EMITER.subscribe("change_system_run_state");
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(msg) => {
                        if let Some(&running) = msg.data::<bool>() {
                            if running {
                                lm.indicate_running();
                            } else {
                                lm.indicate_stopped();
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }

    // 控制模式变更
    {
        let cm = control_mode_mgr.clone();
        let mut rx = EMITER.subscribe("change_control_mode");
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(msg) => {
                        if let Some(&mode) = msg.data::<u16>() {
                            cm.switch_mode(
                                crate::models::control_mode::ControlModeType::from_u16(mode),
                            );
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }

    // Modbus连接状态变更
    {
        let mut rx = EMITER.subscribe("modbus_connected_change");
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(msg) => {
                        if let Some(&connected) = msg.data::<bool>() {
                            *state::MODBUS_CONNECTED.write() = connected;
                            if connected {
                                info!("Modbus已连接");
                            } else {
                                warn!("Modbus断开");
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }

    // 报警通知 -> 灯
    {
        let lm = light_manager.clone();
        let mut rx = EMITER.subscribe("on_plugin_alarm_change");
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(_msg) => {
                        lm.indicate_alarm();
                    }
                    Err(_) => break,
                }
            }
        });
    }

    // HMI Modbus Server 寄存器同步
    {
        let mut rx = EMITER.subscribe("mb_server_set_values_hr");
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(msg) => {
                        if let Some(&(addr, ref values)) = msg.data::<(u16, Vec<u16>)>() {
                            if let Some(ref server) = *state::MODBUS_SERVER.read() {
                                server.set_holding_registers(addr, values);
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }

    // Modbus Server 写后通知 → ModbusConfigStore
    {
        let mut rx = EMITER.subscribe("mb_server_written");
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(msg) => {
                        // holding_registers 单写: (u16, u16, &str)
                        if let Some(&(addr, val, ref _dt)) = msg.data::<(u16, u16, String)>() {
                            if let Some(ref mb) = *state::MB_CONFIG_STORE.read() {
                                mb.write_config(addr, val);
                            }
                        }
                        // holding_registers 多写: (u16, Vec<u16>, &str)
                        if let Some(&(addr, ref values, ref _dt)) = msg.data::<(u16, Vec<u16>, String)>() {
                            if let Some(ref mb) = *state::MB_CONFIG_STORE.read() {
                                for (i, &val) in values.iter().enumerate() {
                                    mb.write_config(addr + i as u16, val);
                                }
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }

    info!("事件监听器已全部注册");
}
