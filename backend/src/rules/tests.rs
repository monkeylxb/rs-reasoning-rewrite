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

#[test]
fn fills_missing_without_touching_other_bytes() {
    let cfg = Config::default();
    for value in [
        json!({}),
        json!({"reasoning":null}),
        json!({"reasoning":{}}),
    ] {
        assert_eq!(
            map(&cfg, Api::Responses, value.clone()),
            Some(json!({"reasoning":{"effort":"high"}}))
        );
        assert_eq!(
            map(&cfg, Api::Chat, value).unwrap()["reasoning_effort"],
            "high"
        );
    }
    let raw=br#"  { "reasoning" : { "summary": "auto" }, "n":123456789012345678901.123, "input":"hello" } "#;
    let out = cfg
        .compile()
        .unwrap()
        .rewrite(Api::Responses, None, raw)
        .unwrap();
    assert_eq!(out,br#"  { "reasoning" : {"effort":"high", "summary": "auto" }, "n":123456789012345678901.123, "input":"hello" } "#);
    assert_eq!(
        map(&cfg, Api::Chat, json!({"reasoning":{"summary":"auto"}})),
        Some(json!({"reasoning":{"summary":"auto"},"reasoning_effort":"high"}))
    );
    assert!(map(&cfg, Api::Responses, json!({"reasoning":false})).is_none());
    assert!(map(&cfg, Api::Chat, json!({"reasoning":{"effort":"low"}})).is_none());
}

#[test]
fn missing_rule_is_independent_and_legacy_settings_upgrade() {
    let old = json!({"scope":"selected","models":["alias"],"rules":[
        {"from":"","to":"medium","enabled":true},
        {"from":"high","to":"xhigh","enabled":true},
        {"from":"missing","to":"low","enabled":true}
    ]});
    let mut cfg: Config = serde_json::from_value(old).unwrap();
    let body = json!({"model":"alias"});
    assert_eq!(
        map(&cfg, Api::Responses, body.clone()).unwrap()["reasoning"]["effort"],
        "high"
    );
    assert_eq!(
        map(
            &cfg,
            Api::Chat,
            json!({"model":"alias","reasoning_effort":null})
        )
        .unwrap()["reasoning_effort"],
        "medium"
    );
    assert_eq!(
        map(
            &cfg,
            Api::Chat,
            json!({"model":"alias","reasoning_effort":"missing"})
        )
        .unwrap()["reasoning_effort"],
        "low"
    );
    assert!(map(&cfg, Api::Responses, json!({"model":"other"})).is_none());
    cfg.rules.clear();
    cfg.missing.as_mut().unwrap().to = "custom\"target".into();
    assert_eq!(
        map(&cfg, Api::Responses, body.clone()).unwrap()["reasoning"]["effort"],
        "custom\"target"
    );
    assert!(
        map(
            &cfg,
            Api::Responses,
            json!({"model":"alias","reasoning":{"effort":null}})
        )
        .is_none()
    );
    cfg.missing.as_mut().unwrap().enabled = false;
    assert!(map(&cfg, Api::Chat, body.clone()).is_none());
    cfg.missing.as_mut().unwrap().to = " ".into();
    assert!(cfg.compile().is_err());
    cfg.missing = None;
    let saved: Config = serde_json::from_value(serde_json::to_value(cfg).unwrap()).unwrap();
    assert!(map(&saved, Api::Responses, body).is_none());
}

#[test]
fn respects_continuations_and_input_overrides() {
    let cfg = Config::default();
    let prev = json!({"type":"response.create","previous_response_id":"resp_123","input":[]});
    assert!(map(&cfg, Api::Responses, prev.clone()).is_none());
    let mut explicit = prev;
    explicit["reasoning"] = json!({"effort":"none"});
    assert_eq!(
        map(&cfg, Api::Responses, explicit).unwrap()["reasoning"]["effort"],
        "high"
    );
    for level in ["medium", "none"] {
        let req = json!({"input":[{"type":"configuration_update","reasoning":{"effort":level}}]});
        let mapped = map(&cfg, Api::Responses, req);
        if level == "medium" {
            assert!(mapped.is_none());
        } else {
            let out = mapped.unwrap();
            assert!(out.get("reasoning").is_none());
            assert_eq!(out["input"][0]["reasoning"]["effort"], "high");
        }
    }
    let msg = json!({"input":[{"type":"message","reasoning":{"effort":"low"}}]});
    let out = map(&cfg, Api::Responses, msg.clone()).unwrap();
    assert_eq!(out["input"], msg["input"]);
    assert_eq!(out["reasoning"]["effort"], "high");
}
