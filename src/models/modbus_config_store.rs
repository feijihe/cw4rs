use std::collections::HashMap;
use serde_json::Value;
use tracing::{info, warn};

use crate::config::file_store::FileStore;
use crate::models::modbus_server::address;
use crate::state;
use crate::event_bus::EMITER;

/// 配置节点的 Modbus 寄存器映射信息
#[derive(Debug, Clone)]
pub struct ConfigEntry {
    pub store_key: String,
    pub config_path: String,
    pub data_type: String,
    pub decimal_places: u8,
    pub value_key: String,
    pub special_rules: Vec<i64>,
    /// 节点自身的范围约束
    pub range: Option<(f64, f64)>,
}

/// Modbus 配置存储
pub struct ModbusConfigStore {
    addr_map: HashMap<u16, ConfigEntry>,
}

impl ModbusConfigStore {
    pub fn new() -> Self {
        Self { addr_map: HashMap::new() }
    }

    pub fn scan_config(&mut self, store_key: &str, store: &FileStore) {
        let config = store.config.read();
        self.scan_value(store_key, &config, &[]);
        info!("[ModbusConfigStore] 已扫描 {} 配置", store_key);
    }

    fn scan_value(&mut self, store_key: &str, value: &Value, path: &[String]) {
        match value {
            Value::Object(map) => {
                if let Some(addr_val) = map.get("address") {
                    if let Some(addr) = addr_val.as_u64() {
                        let addr = addr as u16;
                        let data_type = map.get("data_type")
                            .and_then(|v| v.as_str())
                            .unwrap_or("holding_registers").to_string();
                        let decimal_places = map.get("decimal_places")
                            .and_then(|v| v.as_u64()).unwrap_or(0) as u8;
                        let special_rules: Vec<i64> = map.get("special_rules")
                            .and_then(|v| v.as_array())
                            .map(|arr| arr.iter().filter_map(|v| v.as_i64()).collect())
                            .unwrap_or_default();
                        let range = map.get("range").and_then(|r| {
                            let from = r.get("from").and_then(|v| v.as_f64());
                            let to = r.get("to").and_then(|v| v.as_f64());
                            match (from, to) { (Some(f), Some(t)) => Some((f, t)), _ => None }
                        });

                        self.addr_map.insert(addr, ConfigEntry {
                            store_key: store_key.to_string(),
                            config_path: path.join("."),
                            data_type,
                            decimal_places,
                            value_key: "value".to_string(),
                            special_rules,
                            range,
                        });
                    }
                }

                for (key, val) in map {
                    if key == "address" || key == "data_type" || key == "decimal_places"
                        || key == "special_rules" || key == "description" || key == "comparator"
                        || key == "unit" || key == "seconds" || key == "delay" || key == "pid_key"
                        || key == "label" || key == "Key" || key == "range"
                    { continue; }

                    let mut new_path = path.to_vec();
                    new_path.push(key.clone());
                    self.scan_value(store_key, val, &new_path);

                    if let Value::Array(children) = val {
                        for (i, child) in children.iter().enumerate() {
                            let mut cp = new_path.clone();
                            cp.push(format!("[{}]", i));
                            self.scan_value(store_key, child, &cp);
                        }
                    }
                }
            }
            Value::Array(arr) => {
                for (i, item) in arr.iter().enumerate() {
                    let mut np = path.to_vec();
                    np.push(format!("[{}]", i));
                    self.scan_value(store_key, item, &np);
                }
            }
            _ => {}
        }
    }

    pub fn write_register_all(&self) {
        let configs = [
            ("run_config", &state::RUN_CONFIG),
            ("params_config", &state::PARAMS_CONFIG),
            ("system_config", &state::SYSTEM_CONFIG),
            ("alarm_config", &state::ALARM_CONFIG),
            ("sensor_config", &state::SENSOR_CONFIG),
        ];
        for (key, store_lock) in &configs {
            if let Some(ref store) = *store_lock.read() {
                let config = store.config.read();
                self.write_config_values(&config, key);
            }
        }
        info!("[ModbusConfigStore] 初始配置值已写入 Modbus 寄存器");
    }

    fn write_config_values(&self, config: &Value, store_key: &str) {
        for (addr, entry) in &self.addr_map {
            if entry.store_key != store_key { continue; }
            if let Some(val) = self.get_config_value(config, &entry.config_path) {
                let raw = self.to_register_value(&val, entry.decimal_places);
                if entry.data_type == "coils" {
                    EMITER.emit("mb_config_write_coil", (*addr, val.as_bool().unwrap_or(false)));
                } else {
                    EMITER.emit("mb_config_write_holding", (*addr, raw));
                }
            }
        }
    }

    /// 配置写入拦截器 — 等同于 Python ModbusConfigStore.write_interceptors
    pub fn validate_write(&self, addr: u16, value: u16) -> bool {
        let entry = match self.addr_map.get(&addr) { Some(e) => e, None => return true };

        let config_val = self.from_register_value(value, entry.decimal_places);

        // 1. special_rules 验证
        if !entry.special_rules.is_empty() {
            let int_val = config_val.as_i64().unwrap_or(-1);
            if !entry.special_rules.contains(&int_val) {
                warn!("写入拒绝(特殊规则): addr={} val={}", addr, value);
                return false;
            }
        }

        // 2. range 验证
        if let Some((from, to)) = entry.range {
            if let Some(v) = config_val.as_f64() {
                if v < from || v > to {
                    warn!("写入拒绝(范围): addr={} val={} not in [{},{}]", addr, v, from, to);
                    return false;
                }
            }
        }

        // 3. path 中有 "max" 或 "min" → 交叉验证
        if entry.config_path.ends_with(".max") || entry.config_path.ends_with(".min") {
            return self.validate_min_max_cross(entry, &config_val);
        }

        // 4. 节点自身的 min/max 属性验证
        if let Some(ref_store) = self.get_store_ref(&entry.store_key) {
            let config = ref_store.config.read();
            if let Some(node) = self.navigate_path(&config, &entry.config_path) {
                if let Some(min_v) = node.get("min").and_then(|v| v.as_f64()) {
                    if let Some(cv) = config_val.as_f64() {
                        if cv < min_v {
                            warn!("写入拒绝(阈值min): addr={} val={} < min={}", addr, cv, min_v);
                            return false;
                        }
                    }
                }
                if let Some(max_v) = node.get("max").and_then(|v| v.as_f64()) {
                    if let Some(cv) = config_val.as_f64() {
                        if cv > max_v {
                            warn!("写入拒绝(阈值max): addr={} val={} > max={}", addr, cv, max_v);
                            return false;
                        }
                    }
                }
            }
        }

        true
    }

    /// 交叉验证 min < max 同胞节点
    fn validate_min_max_cross(&self, entry: &ConfigEntry, new_val: &Value) -> bool {
        // 构建同胞路径
        let suffix = if entry.config_path.ends_with(".max") { ".min" } else { ".max" };
        let sibling_path = entry.config_path.trim_end_matches(if entry.config_path.ends_with(".max") { ".max" } else { ".min" }).to_string() + suffix;

        // 查找同胞地址
        let sibling_addr = self.addr_map.iter()
            .find(|(_, e)| e.store_key == entry.store_key && e.config_path == sibling_path)
            .map(|(a, _)| *a);

        let sibling_addr = match sibling_addr {
            Some(a) => a,
            None => return true, // 没有同胞节点，跳过
        };

        // 读取同胞当前值
        let sibling_entry = &self.addr_map[&sibling_addr];
        let sibling_val = if let Some(store) = self.get_store_ref(&entry.store_key) {
            let config = store.config.read();
            self.get_config_value(&config, &sibling_path)
                .map(|v| self.from_register_value(
                    self.to_register_value(&v, sibling_entry.decimal_places),
                    sibling_entry.decimal_places
                ))
        } else {
            None
        };

        let sibling_f64 = sibling_val.as_ref().and_then(|v| v.as_f64());
        let new_f64 = new_val.as_f64();

        match (new_f64, sibling_f64) {
            (Some(new), Some(sib)) => {
                if entry.config_path.ends_with(".min") && new > sib {
                    warn!("写入拒绝(交叉min>max): addr={} new_min={} > max={}", entry.config_path, new, sib);
                    return false;
                }
                if entry.config_path.ends_with(".max") && new < sib {
                    warn!("写入拒绝(交叉max<min): addr={} new_max={} < min={}", entry.config_path, new, sib);
                    return false;
                }
                true
            }
            _ => true,
        }
    }

    pub fn write_config(&self, addr: u16, value: u16) -> bool {
        let entry = match self.addr_map.get(&addr) { Some(e) => e, None => return false };
        let store = match self.get_store_ref(&entry.store_key) { Some(s) => s, None => return false };
        let config_value = self.from_register_value(value, entry.decimal_places);
        if !self.set_config_value(store, &entry.config_path, &config_value) { return false; }
        if let Err(e) = store.save_config() { warn!("[ModbusConfigStore] 保存配置失败: {}", e); }
        EMITER.emit("on_modbus_config_change", (entry.store_key.clone(), entry.config_path.clone()));
        true
    }

    pub fn reset_config(&self, store_key: &str) {
        if let Some(store) = self.get_store_ref(store_key) {
            if let Err(e) = store.reset_config(None) {
                warn!("[ModbusConfigStore] 重置失败 {}: {}", store_key, e);
            }
            let config = store.config.read();
            self.write_config_values(&config, store_key);
            info!("[ModbusConfigStore] 已重置配置: {}", store_key);
        }
    }

    pub fn address_in_config(&self, _data_type: &str, addr: u16) -> bool {
        self.addr_map.contains_key(&addr)
    }

    // ----- helpers -----

    fn get_store_ref(&self, store_key: &str) -> Option<&'static FileStore> {
        let lock = match store_key {
            "run_config" => &state::RUN_CONFIG,
            "params_config" => &state::PARAMS_CONFIG,
            "system_config" => &state::SYSTEM_CONFIG,
            "alarm_config" => &state::ALARM_CONFIG,
            "sensor_config" => &state::SENSOR_CONFIG,
            _ => return None,
        };
        unsafe {
            match *lock.read() {
                Some(ref store) => Some(&*(store as *const FileStore)),
                None => None,
            }
        }
    }

    fn get_config_value(&self, config: &Value, path: &str) -> Option<Value> {
        let node = self.navigate_path(config, path)?;
        node.get("value").cloned().or_else(|| {
            if !node.is_object() { Some(node.clone()) } else { None }
        })
    }

    fn navigate_path<'a>(&self, mut current: &'a Value, path: &str) -> Option<&'a Value> {
        for part in path.split('.') {
            if part.starts_with('[') {
                let idx: usize = part[1..part.len()-1].parse().ok()?;
                current = current.get(idx)?;
            } else if part.starts_with("children[") {
                let idx: usize = part[9..part.len()-1].parse().ok()?;
                current = current.get("children")?.get(idx)?;
            } else {
                current = current.get(part)?;
            }
        }
        Some(current)
    }

    fn set_config_value(&self, store: &FileStore, path: &str, value: &Value) -> bool {
        let parts: Vec<&str> = path.split('.').collect();
        let mut config = store.config.write();
        let mut current = &mut *config;
        for part in &parts {
            if part.starts_with("children[") {
                let idx: usize = part[9..part.len()-1].parse().ok().unwrap_or(0);
                current = match current.get_mut("children")
                    .and_then(|c| c.as_array_mut())
                    .and_then(|arr| arr.get_mut(idx)) {
                    Some(c) => c,
                    None => return false,
                };
            } else if let Value::Object(map) = current {
                let key: &str = part;
                if !map.contains_key(key) { return false; }
                current = map.get_mut(key).unwrap();
            } else {
                return false;
            }
        }
        if let Value::Object(map) = current {
            map.insert("value".to_string(), value.clone());
            return true;
        }
        false
    }

    fn to_register_value(&self, value: &Value, dp: u8) -> u16 {
        if let Some(b) = value.as_bool() { return if b { 0xFF00 } else { 0x0000 }; }
        if let Some(n) = value.as_f64() {
            ((n * 10f64.powi(dp as i32)).round() as i64).clamp(0, 65535) as u16
        } else if let Some(n) = value.as_i64() {
            ((n as f64 * 10f64.powi(dp as i32)).round() as i64).clamp(0, 65535) as u16
        } else { 0 }
    }

    fn from_register_value(&self, raw: u16, dp: u8) -> Value {
        if dp == 0 { Value::Number((raw as i64).into()) }
        else {
            Value::Number(serde_json::Number::from_f64(raw as f64 / 10f64.powi(dp as i32))
                .unwrap_or_else(|| (raw as i64).into()))
        }
    }
}

/// Modbus 写拦截器 — 外部访问入口
pub fn write_interceptor(addr: u16, _values: &[u16]) -> bool {
    // 特殊地址总是允许
    if [address::SYSTEM_RUN_STATE, address::CONTROL_MODE_ADDR, address::RUN_PUMP, address::TIME_ZONE]
        .contains(&addr) { return true; }

    // 阀门地址总是允许
    if (address::VALVE_BASE..address::VALVE_BASE + 100).contains(&addr) { return true; }

    // 配置管理的地址 → 用 ConfigStore 验证
    if let Some(ref mb) = *state::MB_CONFIG_STORE.read() {
        if mb.address_in_config("holding_registers", addr) {
            return mb.validate_write(addr, _values[0]);
        }
        if mb.address_in_config("coils", addr) {
            return true; // coils 总是允许
        }
    }

    // 非配置地址 → 系统必须运行且手动模式
    if !*state::SYSTEM_STATE.read() {
        warn!("写入拒绝(系统未运行): addr={}", addr);
        return false;
    }
    if *state::CONTROL_MODE.read() != 0 {
        warn!("写入拒绝(非手动模式): addr={}", addr);
        return false;
    }

    true
}
