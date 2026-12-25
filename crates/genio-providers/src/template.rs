use genio_domain::GenioError;
use serde_json::{Map, Value};

pub const ALLOWED_PLACEHOLDERS: &[&str] = &[
    "{{model}}",
    "{{system_prompt}}",
    "{{user_prompt}}",
    "{{questions_json}}",
    "{{messages_json}}",
    "{{max_output_tokens}}",
    "{{temperature}}",
];

#[derive(Debug, Clone)]
pub struct TemplateContext {
    pub model: String,
    pub system_prompt: String,
    pub user_prompt: String,
    pub questions_json: String,
    pub messages_json: Value,
    pub max_output_tokens: u32,
    pub temperature: f32,
}

/// Parses a Custom REST JSON body template and substitutes only whitelisted placeholders.
/// Rejects unknown `{{...}}` placeholders and never executes code.
pub fn render_safe_json_template(
    template_str: &str,
    ctx: &TemplateContext,
) -> Result<Value, GenioError> {
    let parsed: Value = serde_json::from_str(template_str).map_err(|e| GenioError::Validation {
        code: "INVALID_TEMPLATE_JSON".to_string(),
        user_message: "Body template phải là JSON hợp lệ.".to_string(),
        technical_detail: e.to_string(),
    })?;

    render_value(&parsed, ctx)
}

fn render_value(val: &Value, ctx: &TemplateContext) -> Result<Value, GenioError> {
    match val {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                if k.contains("{{") {
                    return Err(GenioError::Validation {
                        code: "PLACEHOLDER_IN_KEY".to_string(),
                        user_message: "Không cho phép placeholder trong tên key JSON.".to_string(),
                        technical_detail: format!("key={k}"),
                    });
                }
                out.insert(k.clone(), render_value(v, ctx)?);
            }
            Ok(Value::Object(out))
        }
        Value::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                out.push(render_value(item, ctx)?);
            }
            Ok(Value::Array(out))
        }
        Value::String(s) => render_string_node(s, ctx),
        other => Ok(other.clone()),
    }
}

fn render_string_node(s: &str, ctx: &TemplateContext) -> Result<Value, GenioError> {
    let trimmed = s.trim();
    if trimmed == "{{messages_json}}" {
        return Ok(ctx.messages_json.clone());
    }
    if trimmed == "{{questions_json}}" {
        if let Ok(v) = serde_json::from_str::<Value>(&ctx.questions_json) {
            return Ok(v);
        }
        return Ok(Value::String(ctx.questions_json.clone()));
    }
    if trimmed == "{{max_output_tokens}}" {
        return Ok(Value::Number(serde_json::Number::from(
            ctx.max_output_tokens,
        )));
    }
    if trimmed == "{{temperature}}"
        && let Some(num) = serde_json::Number::from_f64(f64::from(ctx.temperature))
    {
        return Ok(Value::Number(num));
    }

    // Check for unknown placeholders inside strings
    let mut scan = 0usize;
    while let Some(rel) = s[scan..].find("{{") {
        let start = scan + rel;
        let Some(rel_end) = s[start..].find("}}") else {
            return Err(GenioError::Validation {
                code: "UNCLOSED_PLACEHOLDER".to_string(),
                user_message: "Template chứa `{{` không đóng.".to_string(),
                technical_detail: s.to_string(),
            });
        };
        let placeholder = &s[start..start + rel_end + 2];
        if !ALLOWED_PLACEHOLDERS.contains(&placeholder) {
            return Err(GenioError::Validation {
                code: "UNKNOWN_PLACEHOLDER".to_string(),
                user_message: format!("Placeholder không được hỗ trợ: {placeholder}"),
                technical_detail: format!("rejected placeholder {placeholder}"),
            });
        }
        scan = start + rel_end + 2;
    }

    let replaced = s
        .replace("{{model}}", &ctx.model)
        .replace("{{system_prompt}}", &ctx.system_prompt)
        .replace("{{user_prompt}}", &ctx.user_prompt)
        .replace("{{questions_json}}", &ctx.questions_json)
        .replace("{{messages_json}}", &ctx.messages_json.to_string())
        .replace("{{max_output_tokens}}", &ctx.max_output_tokens.to_string())
        .replace("{{temperature}}", &ctx.temperature.to_string());

    Ok(Value::String(replaced))
}

/// Extracts a string or JSON-serialized value using a dot/index path such as `data.result.text` or `choices.0.message.content`.
pub fn extract_json_path(root: &Value, path: &str) -> Option<String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut cur = root;
    for segment in trimmed.split('.') {
        if segment.is_empty() {
            continue;
        }
        // Support array[0] syntax or plain numeric index
        if let Some(bracket) = segment.find('[')
            && segment.ends_with(']')
        {
            let key = &segment[..bracket];
            let idx_str = &segment[bracket + 1..segment.len() - 1];
            if !key.is_empty() {
                cur = cur.get(key)?;
            }
            let idx: usize = idx_str.parse().ok()?;
            cur = cur.get(idx)?;
        } else if let Ok(idx) = segment.parse::<usize>()
            && cur.is_array()
        {
            cur = cur.get(idx)?;
        } else {
            cur = cur.get(segment)?;
        }
    }

    match cur {
        Value::String(s) => Some(s.clone()),
        Value::Null => None,
        other => Some(other.to_string()),
    }
}
