use serde_json::Value;
use std::collections::HashMap;

/// 合并连续Modbus地址
pub fn merge_contiguous_addresses(addresses: &[u16]) -> Vec<(u16, u16)> {
    if addresses.is_empty() {
        return Vec::new();
    }

    let mut sorted: Vec<u16> = addresses.to_vec();
    sorted.sort();
    sorted.dedup();

    let mut merged = Vec::new();
    let mut start = sorted[0];
    let mut count = 1u16;

    for &addr in &sorted[1..] {
        if addr == start + count {
            count += 1;
        } else {
            merged.push((start, count));
            start = addr;
            count = 1;
        }
    }
    merged.push((start, count));

    merged
}

/// f64转u16（用于Modbus写入）
pub fn f64_to_u16(value: f64, decimal_places: u8) -> u16 {
    let scaled = value * 10f64.powi(decimal_places as i32);
    (scaled.round() as u32).min(65535) as u16
}

/// u16转f64（用于Modbus读取）
pub fn u16_to_f64(value: u16, decimal_places: u8) -> f64 {
    value as f64 / 10f64.powi(decimal_places as i32)
}

/// 获取JSON嵌套值（点号分隔路径）
pub fn get_json_value<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let parts: Vec<&str> = path.split('.').collect();
    let mut current = value;
    for part in parts {
        match current {
            Value::Object(map) => {
                current = map.get(part)?;
            }
            _ => return None,
        }
    }
    Some(current)
}

/// 设置JSON嵌套值
pub fn set_json_value(value: &mut Value, path: &str, new_value: Value) {
    let parts: Vec<&str> = path.split('.').collect();
    let last_idx = parts.len() - 1;
    let mut current = value;

    for (i, part) in parts.iter().enumerate() {
        if i == last_idx {
            if let Value::Object(map) = current {
                map.insert(part.to_string(), new_value.clone());
            }
        } else {
            if let Value::Object(map) = current {
                if !map.contains_key(*part) {
                    map.insert(part.to_string(), Value::Object(serde_json::Map::new()));
                }
                current = map.get_mut(*part).unwrap();
            }
        }
    }
}

/// 生成传感器数据CSV文件名
pub fn generate_csv_filename(prefix: &str) -> String {
    let now = chrono::Local::now();
    format!("{}_{}.csv", prefix, now.format("%Y%m%d_%H%M%S"))
}
