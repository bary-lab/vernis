use std::collections::HashMap;
use std::path::Path;

use crate::dsl::json::{parse_json, JsonValue};
use crate::error::{Result, VernisError};

/// Loads batch template records from a JSON array (`.json`), JSON Lines (`.jsonl`/`.ndjson`),
/// or RFC 4180 CSV file (`.csv`).
pub fn load_dataset(path: &Path) -> Result<Vec<HashMap<String, String>>> {
    let text = std::fs::read_to_string(path)?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "json" => load_json_records(&text),
        "jsonl" | "ndjson" => {
            let mut rows = Vec::new();
            for line in text.lines() {
                let t = line.trim();
                if t.is_empty() {
                    continue;
                }
                let val = parse_json(t)?;
                rows.push(json_obj_to_map(&val)?);
            }
            Ok(rows)
        }
        "csv" => parse_csv(&text),
        _ => {
            let trimmed = text.trim_start();
            if trimmed.starts_with('[') || trimmed.starts_with('{') {
                load_json_records(&text)
            } else {
                parse_csv(&text)
            }
        }
    }
}

fn load_json_records(text: &str) -> Result<Vec<HashMap<String, String>>> {
    let val = parse_json(text)?;
    match val {
        JsonValue::Array(items) => items.iter().map(json_obj_to_map).collect(),
        JsonValue::Object(_) => Ok(vec![json_obj_to_map(&val)?]),
        _ => Err(VernisError::Parse(
            "Batch JSON dataset must be an array of objects".into(),
        )),
    }
}

fn json_obj_to_map(val: &JsonValue) -> Result<HashMap<String, String>> {
    let obj = val
        .as_object()
        .ok_or_else(|| VernisError::Parse("Expected JSON object for batch record".into()))?;
    let mut map = HashMap::with_capacity(obj.len());
    for (k, v) in obj {
        map.insert(k.clone(), v.to_string_value());
    }
    Ok(map)
}

pub fn parse_csv(text: &str) -> Result<Vec<HashMap<String, String>>> {
    let rows = parse_csv_rows(text);
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let headers = &rows[0];
    let mut out = Vec::with_capacity(rows.len().saturating_sub(1));
    for row in &rows[1..] {
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let mut map = HashMap::with_capacity(headers.len());
        for (i, h) in headers.iter().enumerate() {
            let val = row.get(i).cloned().unwrap_or_default();
            map.insert(h.trim().to_string(), val);
        }
        out.push(map);
    }
    Ok(out)
}

fn parse_csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut cur_row = Vec::new();
    let mut cur_field = String::new();
    let mut in_quotes = false;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        if in_quotes {
            if ch == '"' {
                if chars.get(i + 1) == Some(&'"') {
                    cur_field.push('"');
                    i += 2;
                } else {
                    in_quotes = false;
                    i += 1;
                }
            } else {
                cur_field.push(ch);
                i += 1;
            }
        } else {
            match ch {
                '"' => {
                    in_quotes = true;
                    i += 1;
                }
                ',' => {
                    cur_row.push(std::mem::take(&mut cur_field));
                    i += 1;
                }
                '\r' => {
                    if chars.get(i + 1) == Some(&'\n') {
                        i += 2;
                    } else {
                        i += 1;
                    }
                    cur_row.push(std::mem::take(&mut cur_field));
                    rows.push(std::mem::take(&mut cur_row));
                }
                '\n' => {
                    cur_row.push(std::mem::take(&mut cur_field));
                    rows.push(std::mem::take(&mut cur_row));
                    i += 1;
                }
                _ => {
                    cur_field.push(ch);
                    i += 1;
                }
            }
        }
    }
    if !cur_field.is_empty() || !cur_row.is_empty() {
        cur_row.push(cur_field);
        rows.push(cur_row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_csv_parse() {
        let data = "id,title,price\n1,\"Hello, World\",\"$99\"\n2,中文标题,¥299\n";
        let rows = parse_csv(data).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["title"], "Hello, World");
        assert_eq!(rows[1]["title"], "中文标题");
    }
}
