use std::net::SocketAddr;
use std::sync::Arc;
use parking_lot::RwLock;
use tokio::net::{TcpListener, TcpStream};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing::{info, error};

/// Modbus功能码
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionCode {
    ReadCoils = 1,
    ReadDiscreteInputs = 2,
    ReadHoldingRegisters = 3,
    ReadInputRegisters = 4,
    WriteSingleCoil = 5,
    WriteSingleRegister = 6,
    WriteMultipleCoils = 15,
    WriteMultipleRegisters = 16,
}

impl FunctionCode {
    pub fn from_u8(code: u8) -> Option<Self> {
        match code {
            1 => Some(FunctionCode::ReadCoils),
            2 => Some(FunctionCode::ReadDiscreteInputs),
            3 => Some(FunctionCode::ReadHoldingRegisters),
            4 => Some(FunctionCode::ReadInputRegisters),
            5 => Some(FunctionCode::WriteSingleCoil),
            6 => Some(FunctionCode::WriteSingleRegister),
            15 => Some(FunctionCode::WriteMultipleCoils),
            16 => Some(FunctionCode::WriteMultipleRegisters),
            _ => None,
        }
    }
}

/// Modbus数据存储（4个区的寄存器，堆分配避免栈溢出）
pub struct ModbusDataStore {
    pub coils: Vec<bool>,              // 线圈 (0x)
    pub discrete_inputs: Vec<bool>,    // 离散输入 (1x)
    pub holding_registers: Vec<u16>,   // 保持寄存器 (4x)
    pub input_registers: Vec<u16>,     // 输入寄存器 (3x)
}

impl ModbusDataStore {
    pub fn new(length: u16) -> Self {
        Self {
            coils: vec![false; length as usize],
            discrete_inputs: vec![false; length as usize],
            holding_registers: vec![0u16; length as usize],
            input_registers: vec![0u16; length as usize],
        }
    }
}

use crate::event_bus::EMITER;

/// 写拦截器类型 — 接收地址和值列表，返回是否允许写入
pub type WriteInterceptorFn = Arc<dyn Fn(u16, &[u16]) -> bool + Send + Sync>;

/// Modbus TCP/RTU 服务器
pub struct ModbusServer {
    pub data_store: Arc<RwLock<ModbusDataStore>>,
    _config: serde_json::Value,
    write_interceptor: RwLock<Option<WriteInterceptorFn>>,
    based: u8,
    block_length: u16,
}

impl ModbusServer {
    pub fn new(config: &serde_json::Value, block_length: u16, based: Option<u8>) -> Self {
        Self {
            data_store: Arc::new(RwLock::new(ModbusDataStore::new(block_length))),
            _config: config.clone(),
            write_interceptor: RwLock::new(None),
            based: based.unwrap_or(1),
            block_length,
        }
    }

    pub fn based(&self) -> u8 { self.based }
    pub fn block_length(&self) -> u16 { self.block_length }

    /// 设置写拦截器（在写入保持寄存器前调用）
    pub fn set_write_interceptor<F: Fn(u16, &[u16]) -> bool + Send + Sync + 'static>(&self, f: F) {
        *self.write_interceptor.write() = Some(Arc::new(f));
    }

    /// 启动TCP服务器
    pub async fn start_tcp(&self) -> Result<(), crate::error::AppError> {
        let host = self._config["modbus_server"]["tcp"]["host"].as_str().unwrap_or("0.0.0.0");
        let port = self._config["modbus_server"]["tcp"]["port"].as_u64().unwrap_or(5020) as u16;
        let addr: SocketAddr = format!("{}:{}", host, port).parse()?;

        let listener = TcpListener::bind(addr).await?;
        info!("Modbus TCP服务器启动: {} (based={}, length={})", addr, self.based, self.block_length);

        let data_store = self.data_store.clone();
        let interceptor = self.write_interceptor.read().clone();
        let based = self.based;
        let block_length = self.block_length;

        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, peer_addr)) => {
                        info!("Modbus客户端连接: {}", peer_addr);
                        let ds = data_store.clone();
                        let inter = interceptor.clone();
                        tokio::spawn(async move {
                            if let Err(e) = handle_modbus_connection(
                                stream, ds, inter, based, block_length,
                            ).await {
                                error!("Modbus连接处理错误: {}", e);
                            }
                        });
                    }
                    Err(e) => {
                        error!("Modbus接受连接错误: {}", e);
                    }
                }
            }
        });

        Ok(())
    }

    /// 设置线圈值（addr 使用服务端地址约定）
    pub fn set_coil(&self, addr: u16, value: bool) {
        let idx = match to_internal_addr(addr, self.based) {
            Some(i) => i,
            None => return,
        };
        if idx < self.block_length as usize {
            self.data_store.write().coils[idx] = value;
        }
    }

    /// 设置保持寄存器值（addr 使用服务端地址约定）
    pub fn set_holding_register(&self, addr: u16, value: u16) {
        let idx = match to_internal_addr(addr, self.based) {
            Some(i) => i,
            None => return,
        };
        if idx < self.block_length as usize {
            self.data_store.write().holding_registers[idx] = value;
        }
    }

    /// 设置多个保持寄存器（addr 使用服务端地址约定）
    pub fn set_holding_registers(&self, addr: u16, values: &[u16]) {
        let start = match to_internal_addr(addr, self.based) {
            Some(i) => i,
            None => return,
        };
        let mut store = self.data_store.write();
        for (i, &val) in values.iter().enumerate() {
            let idx = start + i;
            if idx < self.block_length as usize {
                store.holding_registers[idx] = val;
            }
        }
    }
}

/// 地址转换：服务端地址约定 → 内部 0-based 索引
fn to_internal_addr(addr: u16, based: u8) -> Option<usize> {
    if based == 0 {
        Some(addr as usize)
    } else {
        if addr == 0 { None } else { Some((addr + 1) as usize) }
    }
}

/// 处理单个Modbus TCP连接
async fn handle_modbus_connection(
    mut stream: TcpStream,
    data_store: Arc<RwLock<ModbusDataStore>>,
    write_interceptor: Option<WriteInterceptorFn>,
    based: u8,
    block_length: u16,
) -> Result<(), crate::error::AppError> {
    let len = block_length as usize;
    let mut buf = [0u8; 1024];

    loop {
        let n = stream.read(&mut buf).await?;
        if n == 0 {
            break; // 连接关闭
        }

        if n < 8 {
            continue; // 帧太短
        }

        // 解析MBAP头
        let transaction_id = u16::from_be_bytes([buf[0], buf[1]]);
        let protocol_id = u16::from_be_bytes([buf[2], buf[3]]);
        let _length = u16::from_be_bytes([buf[4], buf[5]]);
        let unit_id = buf[6];
        let function_code = buf[7];

        let response = match FunctionCode::from_u8(function_code) {
            Some(fc) => {
                let store = data_store.read();
                match fc {
                    FunctionCode::ReadCoils =>
                        handle_read_coils(&buf[8..n], &store, based, len),
                    FunctionCode::ReadDiscreteInputs =>
                        handle_read_discrete_inputs(&buf[8..n], &store, based, len),
                    FunctionCode::ReadHoldingRegisters =>
                        handle_read_holding_registers(&buf[8..n], &store, based, len),
                    FunctionCode::ReadInputRegisters =>
                        handle_read_input_registers(&buf[8..n], &store, based, len),
                    FunctionCode::WriteSingleCoil => {
                        drop(store);
                        handle_write_single_coil(&buf[8..n], &data_store, &write_interceptor, based, len)
                    }
                    FunctionCode::WriteSingleRegister => {
                        drop(store);
                        handle_write_single_register(&buf[8..n], &data_store, &write_interceptor, based, len)
                    }
                    FunctionCode::WriteMultipleCoils => {
                        drop(store);
                        handle_write_multiple_coils(&buf[8..n], &data_store, &write_interceptor, based, len)
                    }
                    FunctionCode::WriteMultipleRegisters => {
                        drop(store);
                        handle_write_multiple_registers(&buf[8..n], &data_store, &write_interceptor, based, len)
                    }
                }
            }
            None => {
                // 不支持的功能码
                let mut resp = Vec::new();
                resp.extend_from_slice(&transaction_id.to_be_bytes());
                resp.extend_from_slice(&0u16.to_be_bytes());
                resp.push(unit_id);
                resp.push(function_code | 0x80); // 异常响应
                resp.push(0x01); // 非法功能码
                let data_len = unit_id as usize + 2;
                resp[4] = (data_len >> 8) as u8;
                resp[5] = data_len as u8;
                resp
            }
        };

        // 填充MBAP头
        let mut full_response = Vec::with_capacity(7 + response.len());
        full_response.extend_from_slice(&transaction_id.to_be_bytes());
        full_response.extend_from_slice(&protocol_id.to_be_bytes());
        let data_len = (unit_id as usize) + response.len();
        full_response.extend_from_slice(&(data_len as u16).to_be_bytes());
        full_response.push(unit_id);
        full_response.extend_from_slice(&response);

        stream.write_all(&full_response).await?;
    }

    Ok(())
}

// ========== 读操作处理 ==========

fn handle_read_coils(data: &[u8], store: &ModbusDataStore, based: u8, len: usize) -> Vec<u8> {
    if data.len() < 4 { return make_exception_response(1, 0x02); }
    let raw_addr = u16::from_be_bytes([data[0], data[1]]);
    let quantity = u16::from_be_bytes([data[2], data[3]]) as usize;
    let start = match to_internal_addr(raw_addr, based) {
        Some(a) => a,
        None => return make_exception_response(1, 0x02),
    };
    if quantity == 0 || quantity > 2000 || start + quantity > len {
        return make_exception_response(1, 0x02);
    }
    let byte_count = (quantity + 7) / 8;
    let mut resp = vec![1, byte_count as u8];
    let mut current_byte = 0u8;
    let mut bit_pos = 0;
    for i in 0..quantity {
        if store.coils[start + i] { current_byte |= 1 << bit_pos; }
        bit_pos += 1;
        if bit_pos == 8 { resp.push(current_byte); current_byte = 0; bit_pos = 0; }
    }
    if bit_pos > 0 { resp.push(current_byte); }
    resp
}

fn handle_read_discrete_inputs(data: &[u8], store: &ModbusDataStore, based: u8, len: usize) -> Vec<u8> {
    if data.len() < 4 { return make_exception_response(2, 0x02); }
    let raw_addr = u16::from_be_bytes([data[0], data[1]]);
    let quantity = u16::from_be_bytes([data[2], data[3]]) as usize;
    let start = match to_internal_addr(raw_addr, based) {
        Some(a) => a,
        None => return make_exception_response(2, 0x02),
    };
    if quantity == 0 || quantity > 2000 || start + quantity > len {
        return make_exception_response(2, 0x02);
    }
    let byte_count = (quantity + 7) / 8;
    let mut resp = vec![2, byte_count as u8];
    let mut current_byte = 0u8;
    let mut bit_pos = 0;
    for i in 0..quantity {
        if store.discrete_inputs[start + i] { current_byte |= 1 << bit_pos; }
        bit_pos += 1;
        if bit_pos == 8 { resp.push(current_byte); current_byte = 0; bit_pos = 0; }
    }
    if bit_pos > 0 { resp.push(current_byte); }
    resp
}

fn handle_read_holding_registers(data: &[u8], store: &ModbusDataStore, based: u8, len: usize) -> Vec<u8> {
    if data.len() < 4 { return make_exception_response(3, 0x02); }
    let raw_addr = u16::from_be_bytes([data[0], data[1]]);
    let quantity = u16::from_be_bytes([data[2], data[3]]) as usize;
    let start = match to_internal_addr(raw_addr, based) {
        Some(a) => a,
        None => return make_exception_response(3, 0x02),
    };
    if quantity == 0 || quantity > 125 || start + quantity > len {
        return make_exception_response(3, 0x02);
    }
    let byte_count = quantity * 2;
    let mut resp = vec![3, byte_count as u8];
    for i in 0..quantity {
        let val = store.holding_registers[start + i];
        resp.extend_from_slice(&val.to_be_bytes());
    }
    resp
}

fn handle_read_input_registers(data: &[u8], store: &ModbusDataStore, based: u8, len: usize) -> Vec<u8> {
    if data.len() < 4 { return make_exception_response(4, 0x02); }
    let raw_addr = u16::from_be_bytes([data[0], data[1]]);
    let quantity = u16::from_be_bytes([data[2], data[3]]) as usize;
    let start = match to_internal_addr(raw_addr, based) {
        Some(a) => a,
        None => return make_exception_response(4, 0x02),
    };
    if quantity == 0 || quantity > 125 || start + quantity > len {
        return make_exception_response(4, 0x02);
    }
    let byte_count = quantity * 2;
    let mut resp = vec![4, byte_count as u8];
    for i in 0..quantity {
        let val = store.input_registers[start + i];
        resp.extend_from_slice(&val.to_be_bytes());
    }
    resp
}

// ========== 写操作处理 ==========

fn handle_write_single_coil(
    data: &[u8], store: &Arc<RwLock<ModbusDataStore>>,
    _interceptor: &Option<WriteInterceptorFn>,
    based: u8, len: usize,
) -> Vec<u8> {
    if data.len() < 4 { return make_exception_response(5, 0x02); }
    let raw_addr = u16::from_be_bytes([data[0], data[1]]);
    let value = u16::from_be_bytes([data[2], data[3]]);
    let addr = match to_internal_addr(raw_addr, based) {
        Some(a) => a,
        None => return make_exception_response(5, 0x02),
    };
    if addr < len { store.write().coils[addr] = value == 0xFF00; }
    vec![5, data[0], data[1], data[2], data[3]]
}

fn handle_write_single_register(
    data: &[u8], store: &Arc<RwLock<ModbusDataStore>>,
    interceptor: &Option<WriteInterceptorFn>,
    based: u8, len: usize,
) -> Vec<u8> {
    if data.len() < 4 { return make_exception_response(6, 0x02); }
    let raw_addr = u16::from_be_bytes([data[0], data[1]]);
    let value = u16::from_be_bytes([data[2], data[3]]);
    let addr = match to_internal_addr(raw_addr, based) {
        Some(a) => a as u16,
        None => return make_exception_response(6, 0x02),
    };
    // interceptor 接收 0-based 地址，与 config constants 对齐
    if let Some(ref inter) = interceptor {
        if !inter(addr, &[value]) { return make_exception_response(6, 0x02); }
    }
    if (addr as usize) < len { store.write().holding_registers[addr as usize] = value; }
    // 事件 emit 用 0-based 地址，保持与 ModbusConfigStore 一致
    EMITER.emit("mb_server_written", (addr, value, "holding_registers".to_string()));
    vec![6, data[0], data[1], data[2], data[3]]
}

fn handle_write_multiple_coils(
    data: &[u8], store: &Arc<RwLock<ModbusDataStore>>,
    _interceptor: &Option<WriteInterceptorFn>,
    based: u8, len: usize,
) -> Vec<u8> {
    if data.len() < 5 { return make_exception_response(15, 0x02); }
    let raw_addr = u16::from_be_bytes([data[0], data[1]]);
    let quantity = u16::from_be_bytes([data[2], data[3]]) as usize;
    let byte_count = data[4] as usize;
    if byte_count + 5 > data.len() { return make_exception_response(15, 0x02); }
    let start = match to_internal_addr(raw_addr, based) {
        Some(a) => a,
        None => return make_exception_response(15, 0x02),
    };
    if start + quantity > len { return make_exception_response(15, 0x02); }
    let mut store = store.write();
    for i in 0..quantity {
        let byte_idx = i / 8;
        let bit_idx = i % 8;
        if 5 + byte_idx < data.len() {
            store.coils[start + i] = (data[5 + byte_idx] & (1 << bit_idx)) != 0;
        }
    }
    vec![15, data[0], data[1], data[2], data[3]]
}

fn handle_write_multiple_registers(
    data: &[u8], store: &Arc<RwLock<ModbusDataStore>>,
    interceptor: &Option<WriteInterceptorFn>,
    based: u8, len: usize,
) -> Vec<u8> {
    if data.len() < 5 { return make_exception_response(16, 0x02); }
    let raw_addr = u16::from_be_bytes([data[0], data[1]]);
    let quantity = u16::from_be_bytes([data[2], data[3]]) as usize;
    let byte_count = data[4] as usize;
    if byte_count + 5 > data.len() || quantity * 2 != byte_count {
        return make_exception_response(16, 0x02);
    }
    let mut values = Vec::with_capacity(quantity);
    for i in 0..quantity {
        let idx = 5 + i * 2;
        values.push(u16::from_be_bytes([data[idx], data[idx + 1]]));
    }
    let addr = match to_internal_addr(raw_addr, based) {
        Some(a) => a as u16,
        None => return make_exception_response(16, 0x02),
    };
    // interceptor 接收 0-based 地址，与 config constants 对齐
    if let Some(ref inter) = interceptor {
        if !inter(addr, &values) { return make_exception_response(16, 0x02); }
    }
    let start = addr as usize;
    if start + quantity > len { return make_exception_response(16, 0x02); }
    let mut store = store.write();
    for (i, &val) in values.iter().enumerate() {
        store.holding_registers[start + i] = val;
    }
    // 事件 emit 用 0-based 地址
    EMITER.emit("mb_server_written", (addr, values, "holding_registers".to_string()));
    vec![16, data[0], data[1], data[2], data[3]]
}

fn make_exception_response(func_code: u8, exception_code: u8) -> Vec<u8> {
    vec![func_code | 0x80, exception_code]
}

/// 常量定义 (0-based, 与Modbus协议地址一致)
pub mod address {
    pub const SYSTEM_RUN_STATE: u16 = 0;
    pub const LANGUAGE: u16 = 2;
    pub const RESET_ALL_SETTINGS: u16 = 3;
    pub const RESET_THRESHOLD_SETTINGS: u16 = 4;
    pub const RESET_PARAMS_SETTINGS: u16 = 5;
    pub const BACKUP_MODE: u16 = 9;
    pub const CONTROL_MODE_ADDR: u16 = 9;
    pub const AUTO_SWITCH_TO_AUTO_MODE: u16 = 10;
    pub const AUTO_SHUTDOWN: u16 = 11;
    pub const AUTO_RUN: u16 = 12;
    pub const RUN_PUMP: u16 = 14;
    pub const RESET_PUMPS_RUN_TIME: u16 = 15;
    pub const DEBUG_MODE: u16 = 16;
    pub const F1_DISABLE: u16 = 19;
    pub const AUTO_SWITCH_HOUR: u16 = 30;
    pub const AUTO_SWITCH_MIN: u16 = 31;
    pub const AUTO_SWITCH_SEC: u16 = 32;
    pub const RUN_PUMP_HOUR: u16 = 33;
    pub const RUN_PUMP_MIN: u16 = 34;
    pub const RUN_PUMP_SEC: u16 = 35;
    pub const SWITCH_TO_AUTO_MODE: u16 = 36;
    pub const TIME_ZONE: u16 = 40;
    pub const TIME_YEAR: u16 = 41;
    pub const TIME_MONTH: u16 = 42;
    pub const TIME_DAY: u16 = 43;
    pub const TIME_HOUR: u16 = 44;
    pub const TIME_MINUTE: u16 = 45;
    pub const TIME_SECOND: u16 = 46;
    pub const TEMP_PID_KP: u16 = 50;
    pub const TEMP_PID_KI: u16 = 51;
    pub const TEMP_PID_KD: u16 = 52;
    pub const TEMP_PID_DT: u16 = 53;
    pub const TEMP_PID_MIN: u16 = 54;
    pub const TEMP_PID_MAX: u16 = 55;
    pub const TEMP_PID_DELTA: u16 = 56;
    pub const FLOW_PID_KP: u16 = 60;
    pub const FLOW_PID_KI: u16 = 61;
    pub const FLOW_PID_KD: u16 = 62;
    pub const FLOW_PID_DT: u16 = 63;
    pub const FLOW_PID_MIN: u16 = 64;
    pub const FLOW_PID_MAX: u16 = 65;
    pub const FLOW_PID_DELTA: u16 = 66;
    pub const PRESSURE_PID_KP: u16 = 70;
    pub const PRESSURE_PID_KI: u16 = 71;
    pub const PRESSURE_PID_KD: u16 = 72;
    pub const PRESSURE_PID_DT: u16 = 73;
    pub const PRESSURE_PID_MIN: u16 = 74;
    pub const PRESSURE_PID_MAX: u16 = 75;
    pub const PRESSURE_PID_DELTA: u16 = 76;
    pub const IP_START: u16 = 80;
    pub const VALVE_BASE: u16 = 199;
    pub const PUMP_BASE: u16 = 299;
    pub const FLOW_BASE: u16 = 399;
    pub const PRESSURE_BASE: u16 = 499;
    pub const TEMP_BASE: u16 = 599;
    pub const PH_BASE: u16 = 699;
    pub const PHT_BASE: u16 = 799;
    pub const LIGHT_R: u16 = 767;
    pub const LIGHT_Y: u16 = 768;
    pub const LIGHT_G: u16 = 769;
    pub const BUZZER: u16 = 770;
    pub const COMPUTED_BASE: u16 = 1600;
    pub const FLOW_TARGET: u16 = 1999;
    pub const TEMP_TARGET: u16 = 2000;
    pub const PRESSURE_TARGET: u16 = 2001;
    pub const VALVE_TARGET: u16 = 2002;
    pub const POWER_OFF: u16 = 2097;
    pub const POWER_OFF_STATUS: u16 = 2098;
    pub const ERROR_BACKUP_BASE: u16 = 2099;
    pub const ALARM_COIL_BASE: u16 = 2599;
}
