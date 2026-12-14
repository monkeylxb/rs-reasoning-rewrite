//! 精确匹配原始档位，替换命中的 JSON 值或补入缺省字段，保留其余字节

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub from: String,
    pub to: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MissingRule {
    pub to: String,
    pub enabled: bool,
}

// 旧配置没有 missing，按默认规则升级。显式 null 表示用户已删除该规则。
fn default_missing() -> Option<MissingRule> {
    Some(MissingRule {
        to: "high".into(),
        enabled: true,
    })
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "default_missing")]
    pub missing: Option<MissingRule>,
    pub scope: Scope,
    pub models: Vec<String>,
    pub rules: Vec<Rule>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    All,
    Selected,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            scope: Scope::All,
            missing: default_missing(),
            models: Vec::new(),
            rules: ["none", ""]
                .into_iter()
                .map(|from| Rule {
                    from: from.into(),
                    to: "high".into(),
                    enabled: true,
                })
                .collect(),
        }
    }
}

#[derive(Debug)]
pub struct Plan {
    models: Option<HashSet<String>>,
    // 预编码目标，避免每次请求重新转义自定义档位
    targets: HashMap<String, Vec<u8>>,
    missing: Option<Vec<u8>>,
}

impl Config {
    pub fn compile(&self) -> Result<Plan, &'static str> {
        let valid = |s: &str| !s.is_empty() && s == s.trim() && !s.chars().any(char::is_control);
        let models = match self.scope {
            Scope::All => None,
            Scope::Selected => {
                if self.models.is_empty() || self.models.iter().any(|s| !valid(s)) {
                    return Err("请填写有效的模型 ID");
                }
                Some(self.models.iter().cloned().collect())
            }
        };
        let mut seen = HashSet::new();
        let mut targets = HashMap::new();
        for rule in &self.rules {
            if !seen.insert(&rule.from) {
                return Err("同一个传入值只能配置一条规则");
            }
            if (!rule.from.is_empty() && !valid(&rule.from)) || !valid(&rule.to) {
                return Err("请填写有效的推理档位");
            }
            if rule.from == rule.to {
                return Err("目标档位不能与传入值相同");
            }
            if rule.enabled {
                targets.insert(
                    rule.from.clone(),
                    serde_json::to_vec(&rule.to).map_err(|_| "档位编码失败")?,
                );
            }
        }
        let missing = match &self.missing {
            Some(rule) if !valid(&rule.to) => return Err("请填写有效的推理档位"),
            Some(rule) if rule.enabled => {
                Some(serde_json::to_vec(&rule.to).map_err(|_| "档位编码失败")?)
            }
            _ => None,
        };
        Ok(Plan {
            models,
            targets,
            missing,
        })
    }
}

#[derive(Clone, Copy)]
pub enum Api {
    Responses,
    Chat,
}

impl Api {
    pub fn from_head(endpoint: &str, protocol: &str) -> Option<Self> {
        match (endpoint, protocol) {
            ("/v1/responses", "openai") => Some(Self::Responses),
            ("/v1/chat/completions", "chat_completions") => Some(Self::Chat),
            _ => None,
        }
    }
}

type Object<'a> = HashMap<String, &'a RawValue>;
fn fields(raw: &RawValue) -> Option<Object<'_>> {
    serde_json::from_str(raw.get()).ok()
}
fn nested<'a>(body: &Object<'a>) -> Option<&'a RawValue> {
    fields(body.get("reasoning")?)?.get("effort").copied()
}

// 仅在缺省时插入一个成员，保留原始数字、空白、转义和其他字段。
fn insert_member(bytes: &[u8], object: &[u8], key: &[u8], value: &[u8]) -> Option<Vec<u8>> {
    let start = object.iter().position(|b| !b.is_ascii_whitespace())?;
    if object[start] != b'{' {
        return None;
    }
    let rest = &object[start + 1..];
    let comma = *rest.iter().find(|b| !b.is_ascii_whitespace())? != b'}';
    let pos = rest.as_ptr() as usize - bytes.as_ptr() as usize;
    let mut out = Vec::with_capacity(bytes.len() + key.len() + value.len() + 1);
    out.extend_from_slice(bytes.get(..pos)?);
    out.extend_from_slice(key);
    out.extend_from_slice(value);
    if comma {
        out.push(b',');
    }
    out.extend_from_slice(bytes.get(pos..)?);
    Some(out)
}

fn fill_missing(api: Api, body: &Object<'_>, bytes: &[u8], target: &[u8]) -> Option<Vec<u8>> {
    if matches!(api, Api::Chat) {
        return insert_member(bytes, bytes, br#""reasoning_effort":"#, target);
    }
    // 原生续接可能继承上一轮的档位。
    if body
        .get("previous_response_id")
        .is_some_and(|id| !matches!(id.get(), "null" | r#""""#))
    {
        return None;
    }
    if let Some(raw) = body.get("reasoning") {
        if raw.get() != "null" {
            return insert_member(bytes, raw.get().as_bytes(), br#""effort":"#, target);
        }
        let offset = raw.get().as_ptr() as usize - bytes.as_ptr() as usize;
        return Some(
            [
                &bytes[..offset],
                br#"{"effort":"#,
                target,
                b"}",
                &bytes[offset + 4..],
            ]
            .concat(),
        );
    }
    let value = [br#"{"effort":"#.as_slice(), target, b"}"].concat();
    insert_member(bytes, bytes, br#""reasoning":"#, &value)
}

impl Plan {
    fn target(&self, raw: &RawValue) -> Option<&[u8]> {
        let value: Option<String> = serde_json::from_str(raw.get()).ok()?;
        let level = value.as_deref().unwrap_or_default();
        let key = if level.trim().is_empty() { "" } else { level };
        self.targets.get(key).map(Vec::as_slice)
    }

    pub fn rewrite(&self, api: Api, model_hint: Option<&str>, bytes: &[u8]) -> Option<Vec<u8>> {
        if self.targets.is_empty() && self.missing.is_none() {
            return None;
        }
        let body: Object<'_> = serde_json::from_slice(bytes).ok()?;
        if let Some(models) = &self.models {
            // 上一层中间件可能修改过正文，WebSocket 续接缺少模型名时使用入口提示
            let id = match body.get("model") {
                Some(v) => serde_json::from_str::<String>(v.get()).ok()?,
                None => model_hint?.to_owned(),
            };
            if !models.contains(&id) {
                return None;
            }
        }
        let mut has_effort = false;
        let mut edits = Vec::new();
        let mut collect = |field: Option<&RawValue>| {
            has_effort |= field.is_some();
            if let Some(raw) = field
                && let Some(replacement) = self.target(raw)
            {
                // RawValue 借用原始请求的连续切片，偏移只用于安全切片
                let start = raw.get().as_ptr() as usize - bytes.as_ptr() as usize;
                edits.push((start, start + raw.get().len(), replacement));
            }
        };
        match api {
            Api::Chat => {
                // 显式的扁平字段优先，包括要由空值规则接管的 null
                collect(
                    body.get("reasoning_effort")
                        .copied()
                        .or_else(|| nested(&body)),
                );
            }
            Api::Responses => {
                collect(nested(&body));
                if let Some(input) = body.get("input").map(|v| v.get())
                    && input.starts_with('[')
                    && (input.contains("configuration_update") || input.contains(r"\u"))
                {
                    for item in serde_json::from_str::<Vec<&RawValue>>(input).ok()? {
                        if let Some(entry) = fields(item)
                            && let Some(kind) = entry.get("type")
                            && serde_json::from_str::<String>(kind.get())
                                .is_ok_and(|k| k == "configuration_update")
                        {
                            collect(nested(&entry));
                        }
                    }
                }
            }
        }
        if !has_effort {
            return fill_missing(api, &body, bytes, self.missing.as_deref()?);
        }
        if edits.is_empty() {
            return None;
        }
        edits.sort_unstable_by_key(|e| e.0);
        let mut out = Vec::with_capacity(bytes.len() + 64);
        let mut offset = 0;
        for (start, end, replacement) in edits {
            out.extend_from_slice(bytes.get(offset..start)?);
            out.extend_from_slice(replacement);
            offset = end;
        }
        out.extend_from_slice(bytes.get(offset..)?);
        Some(out)
    }
}

#[cfg(test)]
mod tests;
