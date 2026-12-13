//! 映射与透传边界

use super::*;
use serde_json::{Value, json};

fn map(config: &Config, api: Api, v: Value) -> Option<Value> {
    config
        .compile()
        .unwrap()
        .rewrite(api, None, &serde_json::to_vec(&v).unwrap())
        .map(|b| serde_json::from_slice(&b).unwrap())
}

#[test]
fn null_blank_and_none_are_not_absence() {
    let cfg = Config::default();
    for x in [
        json!("none"),
        json!(null),
        json!(""),
        json!(" \t\n"),
        json!("\u{3000}"),
    ] {
        assert_eq!(
            map(&cfg, Api::Chat, json!({"reasoning_effort":x})),
            Some(json!({"reasoning_effort":"high"}))
        );
        assert_eq!(
            map(&cfg, Api::Responses, json!({"reasoning":{"effort":x}})),
            Some(json!({"reasoning":{"effort":"high"}}))
        );
    }
    for x in [
        json!(1),
        json!(false),
        json!([]),
        json!({}),
        json!("low"),
        json!(" none "),
    ] {
        assert_eq!(map(&cfg, Api::Chat, json!({"reasoning_effort":x})), None);
        assert_eq!(
            map(&cfg, Api::Responses, json!({"reasoning":{"effort":x}})),
            None
        );
    }
    for api in [Api::Responses, Api::Chat] {
        for v in [
            json!({}),
            json!({"reasoning":null}),
            json!({"reasoning":{"summary":"auto"}}),
        ] {
            assert_eq!(map(&cfg, api, v), None);
        }
    }
}

#[test]
fn updates_only_direct_paths_even_if_input_precedes_top_level() {
    let mut cfg = Config::default();
    cfg.rules.push(Rule {
        from: "high".into(),
        to: "none".into(),
        enabled: true,
    });
    let raw = r#"{"type":"response.create", "input":[{"type":"configuration_update","reasoning":{"effort":"high"}},{"type":"message","reasoning":{"effort":"none"}},{"type":"configuration_update","reasoning":{"effort":null}}], "n":123456789012345678901.123, "reasoning":{"effort":"none"}}"#;
    let out = cfg
        .compile()
        .unwrap()
        .rewrite(Api::Responses, None, raw.as_bytes())
        .unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        r#"{"type":"response.create", "input":[{"type":"configuration_update","reasoning":{"effort":"none"}},{"type":"message","reasoning":{"effort":"none"}},{"type":"configuration_update","reasoning":{"effort":"high"}}], "n":123456789012345678901.123, "reasoning":{"effort":"high"}}"#
    );
}

#[test]
fn chat_precedence_and_custom_targets() {
    let mut cfg = Config::default();
    cfg.rules[0].to = "fast\"mode".into();
    let result = map(
        &cfg,
        Api::Chat,
        json!({"reasoning_effort":"none","reasoning":{"effort":"none"}}),
    );
    assert_eq!(
        result,
        Some(json!({"reasoning_effort":"fast\"mode","reasoning":{"effort":"none"}}))
    );
    assert_eq!(
        map(&cfg, Api::Chat, json!({"reasoning":{"effort":"none"}})),
        Some(json!({"reasoning":{"effort":"fast\"mode"}}))
    );
    cfg.rules[0].enabled = false;
    assert!(map(&cfg, Api::Chat, json!({"reasoning_effort":"none"})).is_none());
}

#[test]
fn model_scope_and_bypass() {
    let cfg = Config {
        scope: Scope::Selected,
        models: vec!["alias".into(), "another".into()],
        ..Config::default()
    };
    let plan = cfg.compile().unwrap();
    let body = br#"{"reasoning":{"effort":"none"}}"#;
    assert!(plan.rewrite(Api::Responses, Some("alias"), body).is_some());
    assert!(plan.rewrite(Api::Responses, None, body).is_none());
    assert!(
        plan.rewrite(
            Api::Responses,
            Some("alias"),
            br#"{"model":"other","reasoning":{"effort":"none"}}"#
        )
        .is_none()
    );
    assert!(plan.rewrite(Api::Chat, None, b"{").is_none());
    assert!(Api::from_head("/v1/responses/input_tokens", "openai").is_none());
    assert!(Api::from_head("/v1/responses", "chat_completions").is_none());
    assert!(Api::from_head("/v1/chat/completions", "chat_completions").is_some());
}

#[test]
fn reject_ambiguous_settings() {
    let mut cfg = Config::default();
    cfg.rules.push(cfg.rules[0].clone());
    assert!(cfg.compile().is_err());
    cfg.rules.pop();
    cfg.rules[0].to = "none".into();
    assert!(cfg.compile().is_err());
    cfg.rules[0].to = "  ".into();
    assert!(cfg.compile().is_err());
    cfg.rules.clear();
    assert!(cfg.compile().is_ok());
    cfg.scope = Scope::Selected;
    assert!(cfg.compile().is_err());
}
