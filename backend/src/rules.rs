//! 精确匹配原始档位，仅替换命中的 JSON 值，保留其余字节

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
pub struct Config {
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
        Ok(Plan { models, targets })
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

impl Plan {
    fn target(&self, raw: &RawValue) -> Option<&[u8]> {
        let value: Option<String> = serde_json::from_str(raw.get()).ok()?;
        let level = value.as_deref().unwrap_or_default();
        let key = if level.trim().is_empty() { "" } else { level };
        self.targets.get(key).map(Vec::as_slice)
    }

    pub fn rewrite(&self, api: Api, model_hint: Option<&str>, bytes: &[u8]) -> Option<Vec<u8>> {
        if self.targets.is_empty() {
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
        let mut edits = Vec::new();
        let mut collect = |field: Option<&RawValue>| {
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
