use std::net::SocketAddr;
use std::time::Duration;
use tokio_modbus::prelude::*;
use tracing::{info, warn, error};

use crate::event_bus::EMITER;
use crate::state;

/// 单个Modbus客户端连接
pub struct ModbusClient {
    pub ctx: tokio_modbus::client::Context,
    pub slave_id: u8,
    /// 连接类型 (用于断线重连)
    pub conn_type: ConnectionType,
}

#[derive(Debug, Clone)]
pub enum ConnectionType {
    Tcp { host: String, port: u16 },
    Serial { port: String, baud_rate: u32 },
}

impl ModbusClient {
    pub async fn connect_tcp(host: &str, port: u16, slave_id: u8) -> Result<Self, String> {
        let addr: SocketAddr = format!("{}:{}", host, port)
            .parse()
            .map_err(|e| format!("地址解析失败: {}", e))?;
        let ctx = tokio_modbus::client::tcp::connect(addr)
            .await
            .map_err(|e| format!("Modbus TCP连接失败 {}: {}", addr, e))?;
        info!("Modbus TCP客户端已连接: {} (slave={})", addr, slave_id);
        Ok(Self {
            ctx,
            slave_id,
            conn_type: ConnectionType::Tcp {
                host: host.to_string(),
                port,
            },
        })
    }

    pub async fn connect_serial(_port: &str, _baud_rate: u32, _slave_id: u8) -> Result<Self, String> {
        // tokio-modbus 0.13 移除了 RTU client 支持
        // 串口 RTU 连接需要 tokio-modbus 0.11 或使用 rmodbus 库
        Err("串口 RTU 连接暂不支持 (需降级 tokio-modbus 到 0.11 或使用 rmodbus)".to_string())
    }

    /// 健康检查 — 读取一个寄存器验证连接
    pub async fn health_check(&mut self) -> Result<(), String> {
        self.ctx.set_slave(self.slave_id.into());
        match self.ctx.read_holding_registers(0, 1).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(e)) => Err(format!("Modbus异常: {:?}", e)),
            Err(e) => Err(format!("通信错误: {}", e)),
        }
    }

    /// 读取保持寄存器
    pub async fn read_holding_registers(&mut self, addr: u16, count: u16) -> Result<Vec<u16>, String> {
        self.ctx.set_slave(self.slave_id.into());
        match self.ctx.read_holding_registers(addr, count).await {
            Ok(Ok(data)) => Ok(data),
            Ok(Err(e)) => Err(format!("Modbus异常: {:?}", e)),
            Err(e) => Err(format!("通信错误: {}", e)),
        }
    }

    /// 写单个寄存器
    pub async fn write_single_register(&mut self, addr: u16, value: u16) -> Result<(), String> {
        self.ctx.set_slave(self.slave_id.into());
        match self.ctx.write_single_register(addr, value).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(format!("Modbus异常: {:?}", e)),
            Err(e) => Err(format!("通信错误: {}", e)),
        }
    }

    /// 写多个寄存器
    pub async fn write_multiple_registers(&mut self, addr: u16, values: &[u16]) -> Result<(), String> {
        self.ctx.set_slave(self.slave_id.into());
        match self.ctx.write_multiple_registers(addr, values).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(format!("Modbus异常: {:?}", e)),
            Err(e) => Err(format!("通信错误: {}", e)),
        }
    }

    /// 读线圈
    pub async fn read_coils(&mut self, addr: u16, count: u16) -> Result<Vec<bool>, String> {
        self.ctx.set_slave(self.slave_id.into());
        match self.ctx.read_coils(addr, count).await {
            Ok(Ok(data)) => Ok(data),
            Ok(Err(e)) => Err(format!("Modbus异常: {:?}", e)),
            Err(e) => Err(format!("通信错误: {}", e)),
        }
    }

    /// 写单个线圈
    pub async fn write_single_coil(&mut self, addr: u16, value: bool) -> Result<(), String> {
        self.ctx.set_slave(self.slave_id.into());
        match self.ctx.write_single_coil(addr, value).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(format!("Modbus异常: {:?}", e)),
            Err(e) => Err(format!("通信错误: {}", e)),
        }
    }
}

/// 连接管理器 — 后台自动重连任务
pub struct ReconnectManager {
    tcp_host: String,
    tcp_port: u16,
    serial_enabled: bool,
    serial_port: String,
    serial_baud: u32,
    slave_id: u8,
    reconnect_interval: Duration,
    health_check_interval: Duration,
}

impl ReconnectManager {
    pub fn from_config(config: &serde_json::Value) -> Self {
        let tcp_host = config["modbus_client"]["tcp"]["host"]
            .as_str().unwrap_or("127.0.0.1").to_string();
        let tcp_port = config["modbus_client"]["tcp"]["port"]
            .as_u64().unwrap_or(5060) as u16;
        let serial_enabled = config["modbus_client"]["serial"]["enable"]
            .as_bool().unwrap_or(false);
        let serial_port = config["modbus_client"]["serial"]["port"]
            .as_str().unwrap_or("/dev/com2").to_string();
        let serial_baud = config["modbus_client"]["serial"]["baudrate"]
            .as_u64().unwrap_or(115200) as u32;

        Self {
            tcp_host,
            tcp_port,
            serial_enabled,
            serial_port,
            serial_baud,
            slave_id: 1,
            reconnect_interval: Duration::from_secs(3),
            health_check_interval: Duration::from_secs(5),
        }
    }

    /// 启动后台重连任务
    pub fn start(self) {
        tokio::spawn(async move {
            info!("Modbus重连管理器启动 (TCP: {}:{}, Serial: {})",
                self.tcp_host, self.tcp_port,
                if self.serial_enabled { self.serial_port.as_str() } else { "禁用" });

            let mut prefer_tcp = true;

            loop {
                // 检查当前连接状态
                let connected = *state::MODBUS_CONNECTED.read();

                if connected {
                    // 健康检查
                    tokio::time::sleep(self.health_check_interval).await;

                    let mut guard = state::MODBUS_CLIENT.lock().await;
                    if let Some(ref mut client) = *guard {
                        match client.health_check().await {
                            Ok(()) => {
                                // 连接正常
                                drop(guard);

                                // 如果当前是串口连接，尝试切回TCP
                                if prefer_tcp {
                                    if let Some(ref c) = *state::MODBUS_CLIENT.lock().await {
                                        if matches!(c.conn_type, ConnectionType::Serial { .. }) {
                                            info!("尝试切回TCP连接...");
                                            // 不中断当前串口，先尝试TCP连接
                                            let tcp_result = ModbusClient::connect_tcp(
                                                &self.tcp_host, self.tcp_port, self.slave_id
                                            ).await;
                                            if let Ok(tcp_client) = tcp_result {
                                                let mut g = state::MODBUS_CLIENT.lock().await;
                                                *g = Some(tcp_client);
                                                info!("已切回TCP连接");
                                            }
                                        }
                                    }
                                }
                                continue;
                            }
                            Err(e) => {
                                warn!("Modbus健康检查失败: {}，断开连接", e);
                            }
                        }
                    }
                    // 连接断开
                    *guard = None;
                    drop(guard);
                    *state::MODBUS_CONNECTED.write() = false;
                    EMITER.emit("modbus_connected_change", false);
                    warn!("Modbus连接已断开");
                }

                // 尝试重连
                info!("尝试重连Modbus (TCP: {}:{})...", self.tcp_host, self.tcp_port);
                match ModbusClient::connect_tcp(&self.tcp_host, self.tcp_port, self.slave_id).await {
                    Ok(client) => {
                        let mut guard = state::MODBUS_CLIENT.lock().await;
                        *guard = Some(client);
                        drop(guard);
                        *state::MODBUS_CONNECTED.write() = true;
                        EMITER.emit("modbus_connected_change", true);
                        prefer_tcp = true;
                        info!("Modbus TCP重连成功");
                        continue;
                    }
                    Err(e) => {
                        warn!("TCP重连失败: {}", e);
                    }
                }

                // TCP失败，尝试串口
                if self.serial_enabled {
                    info!("尝试串口连接 ({} @ {}bps)...", self.serial_port, self.serial_baud);
                    match ModbusClient::connect_serial(
                        &self.serial_port, self.serial_baud, self.slave_id
                    ).await {
                        Ok(client) => {
                            let mut guard = state::MODBUS_CLIENT.lock().await;
                            *guard = Some(client);
                            drop(guard);
                            *state::MODBUS_CONNECTED.write() = true;
                            EMITER.emit("modbus_connected_change", true);
                            prefer_tcp = true; // 下次健康检查时会尝试切回TCP
                            info!("Modbus串口连接成功 (将尝试切回TCP)");
                            continue;
                        }
                        Err(e) => {
                            warn!("串口连接失败: {}", e);
                        }
                    }
                }

                warn!("所有连接方式均失败，{}秒后重试...", self.reconnect_interval.as_secs());
                tokio::time::sleep(self.reconnect_interval).await;
            }
        });
    }
}
