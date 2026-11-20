//! xlsx 导出共享层：Workbook 构建 + snake_case→camelCase 行归一 + 值序列化。
//!
//! infra-server 与 system-server 的导出 handler 共用（原先两份逐字重复）。
//! 纯转换层不碰数据库——行查询（to_jsonb 为 PG 家族方言）留在调用方。

use axum::{body::Body, response::Response};
use rust_xlsxwriter::Workbook;
use serde_json::Value;

/// 一个导出种类的静态描述（表名/列名只来自编译期常量，非用户输入）。
pub struct ExportSpec {
    pub table: &'static str,
    pub filename: &'static str,
    pub sheet_name: &'static str,
    pub columns: &'static [(&'static str, &'static str)],
    /// 调用方 handler 层的权限码（None = 该导出不走 require）。
    pub permission: Option<&'static str>,
    /// 行查询是否按 tenant_id 过滤（由调用方绑定参数）。
    pub tenant_scoped: bool,
}

/// 构建 xlsx 下载响应（最多 1 万行，全量缓冲后一次性返回）。
pub fn workbook_response(
    filename: &str,
    sheet_name: &str,
    columns: &[(&str, &str)],
    rows: &[Value],
) -> Result<Response, String> {
    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    worksheet.set_name(sheet_name).ok();
    for (col, (_, title)) in columns.iter().enumerate() {
        worksheet
            .write_string(0, col as u16, *title)
            .map_err(|_| "failed to write excel header".to_string())?;
    }
    for (row_index, row) in rows.iter().enumerate() {
        for (col_index, (key, _)) in columns.iter().enumerate() {
            worksheet
                .write_string(
                    (row_index + 1) as u32,
                    col_index as u16,
                    value_string(row.get(*key)),
                )
                .map_err(|_| "failed to write excel row".to_string())?;
        }
    }
    let bytes = workbook
        .save_to_buffer()
        .map_err(|_| "failed to build excel".to_string())?;
    Response::builder()
        .header(
            "content-type",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        )
        .header(
            "content-disposition",
            format!("attachment; filename=\"{filename}\""),
        )
        .body(Body::from(bytes))
        .map_err(|_| "failed to build download".to_string())
}

/// to_jsonb 行归一：剥 deleted 键、snake_case→camelCase、内嵌 JSON 字符串展开。
pub fn snake_object_to_camel(value: Value) -> Value {
    let Value::Object(object) = value else {
        return value;
    };
    Value::Object(
        object
            .into_iter()
            .filter(|(key, _)| key != "deleted")
            .map(|(key, value)| (snake_to_camel(&key), parse_jsonish_value(value)))
            .collect(),
    )
}

pub fn snake_to_camel(value: &str) -> String {
    let mut output = String::new();
    let mut uppercase = false;
    for character in value.chars() {
        if character == '_' {
            uppercase = true;
        } else if uppercase {
            output.push(character.to_ascii_uppercase());
            uppercase = false;
        } else {
            output.push(character);
        }
    }
    output
}

/// JSON 形状的字符串（{ 或 [ 开头）尝试展开为结构，失败保持原样。
pub fn parse_jsonish_value(value: Value) -> Value {
    let Value::String(text) = &value else {
        return value;
    };
    if !(text.starts_with('{') || text.starts_with('[')) {
        return value;
    }
    serde_json::from_str(text).unwrap_or(value)
}

/// 单元格值序列化：null→空串、数组→逗号连接、对象→JSON 文本。
pub fn value_string(value: Option<&Value>) -> String {
    match value {
        Some(Value::Null) | None => String::new(),
        Some(Value::String(value)) => value.clone(),
        Some(Value::Number(value)) => value.to_string(),
        Some(Value::Bool(value)) => value.to_string(),
        Some(Value::Array(value)) => value
            .iter()
            .map(|value| value_string(Some(value)))
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => value.unwrap().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camelizes_and_expands_jsonish_strings() {
        let input = serde_json::json!({
            "deleted": 0,
            "user_name": "u",
            "payload": "{\"a\":1}",
            "plain": "text"
        });
        let output = snake_object_to_camel(input);
        assert!(output.get("deleted").is_none());
        assert_eq!(output["userName"], "u");
        assert_eq!(output["payload"]["a"], 1);
        assert_eq!(output["plain"], "text");
    }

    #[test]
    fn value_string_flattens_arrays_and_nulls() {
        assert_eq!(value_string(None), "");
        assert_eq!(value_string(Some(&Value::Null)), "");
        assert_eq!(
            value_string(Some(&serde_json::json!([1, "a"]))),
            "1,a".to_string()
        );
        assert_eq!(
            value_string(Some(&serde_json::json!({"k":1}))),
            "{\"k\":1}"
        );
    }
}
