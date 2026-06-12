use std::collections::HashMap;

/// 表达式引擎 — 支持变量替换和基本数学运算
pub struct ExpressionEngine;

impl ExpressionEngine {
    /// 求值表达式，支持变量替换
    /// 变量格式: ${var_name}
    pub fn evaluate(expr: &str, variables: &HashMap<String, f64>) -> Result<f64, String> {
        let mut processed = expr.to_string();

        // 替换变量
        for (name, value) in variables {
            let placeholder = format!("${{{}}}", name);
            processed = processed.replace(&placeholder, &value.to_string());
            // 也支持不带${}的直接引用
            processed = processed.replace(name, &value.to_string());
        }

        // 使用meval求值
        meval::eval_str(&processed).map_err(|e| format!("表达式求值失败: {}", e))
    }

    /// 简单求值（无变量）
    pub fn eval_simple(expr: &str) -> Result<f64, String> {
        meval::eval_str(expr).map_err(|e| format!("表达式求值失败: {}", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_simple_expr() {
        assert_eq!(ExpressionEngine::eval_simple("2 + 3 * 4").unwrap(), 14.0);
    }

    #[test]
    fn test_variable_expr() {
        let mut vars = HashMap::new();
        vars.insert("x".to_string(), 5.0);
        vars.insert("y".to_string(), 3.0);
        assert_eq!(
            ExpressionEngine::evaluate("${x} + ${y} * 2", &vars).unwrap(),
            11.0
        );
    }
}
