//! Zero-dependency W3C Design Tokens (DTCG) & Figma Variables JSON importer.
//! Parses nested `$value`/`$type` (and Figma Tokens `value`/`type`) token trees, resolves
//! `{alias.path}` references with cycle detection, and exports flat `$token_name` variables
//! usable anywhere in `.vrn` files (`@tokens "brand.json";` or `--tokens brand.json`).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::dsl::json::{parse_json, JsonValue};
use crate::error::{Result, VernisError};

/// Loads and resolves a W3C Design Tokens / Figma Variables JSON file into flat `.vrn` variables.
pub fn load_design_tokens_file(path: &Path) -> Result<HashMap<String, String>> {
    let text = std::fs::read_to_string(path)?;
    parse_design_tokens_str(&text)
}

/// Parses a W3C Design Tokens / Figma Variables JSON string into flat `.vrn` variables.
/// Every leaf token at dot-path `a.b.c` is exported under `a.b.c`, `a_b_c`, and `a-b-c`.
pub fn parse_design_tokens_str(json_src: &str) -> Result<HashMap<String, String>> {
    let root = parse_json(json_src)?;
    let JsonValue::Object(map) = &root else {
        return Err(VernisError::Parse(
            "Design tokens JSON root must be an object".into(),
        ));
    };

    // Pass 1: collect all raw leaf tokens keyed by canonical dot-path
    let mut raw_tokens: HashMap<String, (Option<String>, String)> = HashMap::new();
    collect_tokens(map, "", None, &mut raw_tokens)?;

    // Pass 2: resolve `{alias.path}` references with cycle detection
    let mut resolved_dot: HashMap<String, String> = HashMap::with_capacity(raw_tokens.len());
    let mut visiting: HashSet<String> = HashSet::new();
    let keys: Vec<String> = raw_tokens.keys().cloned().collect();
    for key in keys {
        let val = resolve_token(&key, &raw_tokens, &mut resolved_dot, &mut visiting, 0)?;
        resolved_dot.insert(key, val);
    }

    // Pass 3: expose canonical dot, underscore (`$color_brand_primary`), and hyphen aliases
    let mut vars = HashMap::with_capacity(resolved_dot.len() * 3);
    for (dot_path, val) in resolved_dot {
        let under = dot_path.replace(['.', '-', ' '], "_");
        let hyphen = dot_path.replace(['.', '_', ' '], "-");
        vars.insert(dot_path, val.clone());
        vars.entry(under).or_insert_with(|| val.clone());
        vars.entry(hyphen).or_insert(val);
    }
    Ok(vars)
}

fn collect_tokens(
    obj: &std::collections::BTreeMap<String, JsonValue>,
    prefix: &str,
    inherited_type: Option<&str>,
    out: &mut HashMap<String, (Option<String>, String)>,
) -> Result<()> {
    let group_type = obj
        .get("$type")
        .or_else(|| obj.get("type"))
        .and_then(JsonValue::as_str)
        .or(inherited_type);

    // Leaf token node if it defines `$value` (W3C DTCG) or `value` (Figma Tokens Studio)
    if let Some(val_node) = obj.get("$value").or_else(|| obj.get("value")) {
        if prefix.is_empty() {
            return Err(VernisError::Parse(
                "Root object cannot itself be a single design token".into(),
            ));
        }
        let formatted = format_token_value(val_node, group_type)?;
        out.insert(
            prefix.to_string(),
            (group_type.map(String::from), formatted),
        );
        return Ok(());
    }

    for (k, v) in obj {
        // Skip W3C metadata fields (`$description`, `$extensions`, `$type`, etc.)
        if k.starts_with('$') {
            continue;
        }
        let path = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        match v {
            JsonValue::Object(child_map) => {
                collect_tokens(child_map, &path, group_type, out)?;
            }
            // Allow flat key-value Figma variable maps (e.g., `{"brandPrimary": "#38BDF8"}`)
            JsonValue::String(_) | JsonValue::Number(_) | JsonValue::Bool(_) => {
                let formatted = format_token_value(v, group_type)?;
                out.insert(path, (group_type.map(String::from), formatted));
            }
            _ => {}
        }
    }
    Ok(())
}

fn format_token_value(v: &JsonValue, token_type: Option<&str>) -> Result<String> {
    match v {
        JsonValue::String(s) => {
            let trimmed = s.trim();
            if matches!(token_type, Some("dimension" | "spacing" | "borderRadius" | "fontSize"))
                && let Some(px) = trimmed.strip_suffix("px")
                && px.trim().parse::<f32>().is_ok()
            {
                return Ok(px.trim().to_string());
            }
            if matches!(token_type, Some("fontFamily"))
                && !trimmed.starts_with('{')
                && !trimmed.starts_with('"')
            {
                return Ok(format!("\"{trimmed}\""));
            }
            Ok(trimmed.to_string())
        }
        JsonValue::Number(n) => {
            if !n.is_finite() {
                return Err(VernisError::Parse("Non-finite number in design tokens".into()));
            }
            if (n.fract()).abs() < 1e-6 {
                Ok(format!("{}", *n as i64))
            } else {
                Ok(format!("{n}"))
            }
        }
        JsonValue::Bool(b) => Ok(if *b { "true" } else { "false" }.to_string()),
        JsonValue::Array(arr) => {
            // W3C fontFamily array -> first font family
            if let Some(first) = arr.first().and_then(JsonValue::as_str) {
                if matches!(token_type, Some("fontFamily")) {
                    return Ok(format!("\"{}\"", first.trim()));
                }
                return Ok(first.trim().to_string());
            }
            let items: Vec<String> = arr
                .iter()
                .filter_map(|x| format_token_value(x, None).ok())
                .collect();
            Ok(items.join(" "))
        }
        JsonValue::Object(map) => {
            // W3C DTCG Color Object: `{ "hex": "#38BDF8" }` or `{ "components": [r, g, b], "alpha": a }`
            if let Some(hex) = map.get("hex").and_then(JsonValue::as_str) {
                return Ok(hex.trim().to_string());
            }
            if let Some(JsonValue::Array(comps)) = map.get("components")
                && comps.len() >= 3
                && let (Some(r), Some(g), Some(b)) = (
                    comps[0].as_f64(),
                    comps[1].as_f64(),
                    comps[2].as_f64(),
                )
            {
                let a = map.get("alpha").and_then(JsonValue::as_f64).unwrap_or(1.0);
                let r8 = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
                let g8 = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
                let b8 = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
                if (a - 1.0).abs() < 1e-4 {
                    return Ok(format!("#{r8:02X}{g8:02X}{b8:02X}"));
                }
                return Ok(format!("rgba({r8},{g8},{b8},{a:.4})"));
            }
            // W3C DTCG Dimension Object: `{ "value": 24, "unit": "px" }`
            if let Some(num) = map.get("value").and_then(JsonValue::as_f64) {
                let unit = map.get("unit").and_then(JsonValue::as_str).unwrap_or("px");
                let px = if unit.eq_ignore_ascii_case("rem") {
                    num * 16.0
                } else {
                    num
                };
                if px.fract().abs() < 1e-6 {
                    return Ok(format!("{}", px as i64));
                }
                return Ok(format!("{px}"));
            }
            Err(VernisError::Parse(
                "Unsupported composite object in design token $value".into(),
            ))
        }
        JsonValue::Null => Err(VernisError::Parse(
            "Design token $value cannot be null".into(),
        )),
    }
}

fn resolve_token(
    key: &str,
    raw: &HashMap<String, (Option<String>, String)>,
    cache: &mut HashMap<String, String>,
    visiting: &mut HashSet<String>,
    depth: usize,
) -> Result<String> {
    if let Some(hit) = cache.get(key) {
        return Ok(hit.clone());
    }
    if depth > 16 || !visiting.insert(key.to_string()) {
        return Err(VernisError::Parse(format!(
            "Circular design token alias detected involving '{key}'"
        )));
    }
    let Some((tok_type, expr)) = raw.get(key) else {
        return Err(VernisError::Parse(format!(
            "Undefined design token alias '{{{key}}}'"
        )));
    };

    let mut out = String::with_capacity(expr.len());
    let mut rest = expr.as_str();
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            return Err(VernisError::Parse(format!(
                "Unterminated alias reference in token '{key}': '{expr}'"
            )));
        };
        let target = after[..close].trim();
        let resolved_target = resolve_token(target, raw, cache, visiting, depth + 1)?;
        // If an alias resolves to a quoted fontFamily inside a bare alias, keep cleanly
        out.push_str(&resolved_target);
        rest = &after[close + 1..];
    }
    out.push_str(rest);

    // Preserve quotes if this alias itself is a fontFamily and target wasn't quoted
    if matches!(tok_type.as_deref(), Some("fontFamily"))
        && !out.starts_with('"')
        && !out.is_empty()
    {
        out = format!("\"{out}\"");
    }

    visiting.remove(key);
    cache.insert(key.to_string(), out.clone());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_w3c_design_tokens_nested_and_chained_aliases() {
        let json = r##"{
            "$description": "Fintech Brand Design Tokens",
            "color": {
                "$type": "color",
                "palette": {
                    "cyan": { "$value": "#38BDF8" },
                    "obsidian": { "$value": { "components": [0.02, 0.03, 0.08], "alpha": 1.0 } }
                },
                "brand": {
                    "primary": { "$value": "{color.palette.cyan}" },
                    "accent": { "$value": "{color.brand.primary}" }
                }
            },
            "radius": {
                "$type": "dimension",
                "card": { "$value": "24px" },
                "pill": { "$value": { "value": 1.5, "unit": "rem" } }
            },
            "font": {
                "display": { "$type": "fontFamily", "$value": ["Avenir Next", "sans"] }
            }
        }"##;

        let vars = parse_design_tokens_str(json).unwrap();
        assert_eq!(vars.get("color_brand_accent").map(String::as_str), Some("#38BDF8"));
        assert_eq!(vars.get("color.brand.primary").map(String::as_str), Some("#38BDF8"));
        assert_eq!(vars.get("color-palette-obsidian").map(String::as_str), Some("#050814"));
        assert_eq!(vars.get("radius_card").map(String::as_str), Some("24"));
        assert_eq!(vars.get("radius_pill").map(String::as_str), Some("24"));
        assert_eq!(vars.get("font_display").map(String::as_str), Some("\"Avenir Next\""));
    }

    #[test]
    fn test_w3c_design_tokens_rejects_cycles_missing_and_malformed() {
        // Circular alias
        let cyc = r#"{"a":{"$value":"{b}"},"b":{"$value":"{a}"}}"#;
        assert!(parse_design_tokens_str(cyc).is_err());

        // Missing alias target
        let missing = r#"{"a":{"$value":"{does.not.exist}"}}"#;
        assert!(parse_design_tokens_str(missing).is_err());

        // Malformed JSON & non-object root
        assert!(parse_design_tokens_str("{broken").is_err());
        assert!(parse_design_tokens_str("[1, 2, 3]").is_err());
    }
}
