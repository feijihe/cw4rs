use serde::{Deserialize, Serialize};

/// PID控制器
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PidController {
    pub name: String,
    pub kp: f64,
    pub ki: f64,
    pub kd: f64,
    pub dt: f64,
    pub target_value: f64,
    pub max_value: f64,
    pub min_value: f64,
    pub max_delta: f64,

    #[serde(skip)]
    integral: f64,
    #[serde(skip)]
    previous_error: f64,
    #[serde(skip)]
    last_output: f64,
}

impl PidController {
    pub fn new(name: &str, kp: f64, ki: f64, kd: f64, dt: f64) -> Self {
        Self {
            name: name.to_string(),
            kp,
            ki,
            kd,
            dt,
            target_value: 0.0,
            max_value: 100.0,
            min_value: 0.0,
            max_delta: 0.0,
            integral: 0.0,
            previous_error: 0.0,
            last_output: 0.0,
        }
    }

    /// 计算PID输出
    /// - current_value: 当前过程值
    /// - 返回: 控制输出 (0-100%)
    pub fn calculate(&mut self, current_value: f64) -> f64 {
        let error = self.target_value - current_value;

        // 积分项（抗积分饱和）
        self.integral += error * self.dt;

        // 微分项
        let derivative = if self.dt > 0.0 {
            (error - self.previous_error) / self.dt
        } else {
            0.0
        };

        // PID输出
        let output = self.kp * error + self.ki * self.integral + self.kd * derivative;

        // 输出增量限制
        let mut final_output = output;
        if self.max_delta > 0.0 {
            let delta = final_output - self.last_output;
            if delta.abs() > self.max_delta {
                final_output = self.last_output + self.max_delta * delta.signum();
            }
        }

        // 输出限幅
        final_output = final_output.clamp(self.min_value, self.max_value);

        self.previous_error = error;
        self.last_output = final_output;

        // 限制积分项（防止积分饱和）
        if final_output == self.max_value || final_output == self.min_value {
            self.integral = self.integral.clamp(
                (self.min_value - self.kp * error - self.kd * derivative) / self.ki.max(0.001),
                (self.max_value - self.kp * error - self.kd * derivative) / self.ki.max(0.001),
            );
        }

        final_output
    }

    /// 重置PID状态
    pub fn reset(&mut self) {
        self.integral = 0.0;
        self.previous_error = 0.0;
        self.last_output = 0.0;
    }

    /// 更新参数
    pub fn update_params(&mut self, kp: f64, ki: f64, kd: f64, dt: f64) {
        self.kp = kp;
        self.ki = ki;
        self.kd = kd;
        self.dt = dt;
    }

    /// 更新限幅参数
    pub fn update_limits(&mut self, min: f64, max: f64, max_delta: f64) {
        self.min_value = min;
        self.max_value = max;
        self.max_delta = max_delta;
    }

    /// 设置目标值
    pub fn set_target(&mut self, target: f64) {
        self.target_value = target;
    }
}

/// 从params_config创建PID控制器
pub fn create_pid_from_config(
    name: &str,
    params: &serde_json::Value,
) -> PidController {
    let kp = params["Kp"].as_f64().unwrap_or(1.0);
    let ki = params["Ki"].as_f64().unwrap_or(0.0);
    let kd = params["Kd"].as_f64().unwrap_or(0.0);
    let dt = params["Dt"].as_f64().unwrap_or(2.0);
    let target = params["target_value"].as_f64().unwrap_or(0.0);
    let min = params["min_value"].as_f64().unwrap_or(0.0);
    let max = params["max_value"].as_f64().unwrap_or(100.0);
    let max_delta = params["max_delta"].as_f64().unwrap_or(0.0);

    PidController {
        name: name.to_string(),
        kp,
        ki,
        kd,
        dt,
        target_value: target,
        max_value: max,
        min_value: min,
        max_delta,
        integral: 0.0,
        previous_error: 0.0,
        last_output: 0.0,
    }
}
