//! 管理页面注册、加载和带版本保存

use crate::{host::fault, store::App, store::Snapshot};
use gateway_plugin_sdk::{
    ErrorCode, PluginFault,
    call::management::*,
    client::{TypedCall, TypedReply},
};
use serde_json::json;
use std::sync::Arc;

pub fn registration() -> ManagementRegistration {
    let route = |method: &str, path: &str| ManagementRoute {
        method: method.into(),
        path: path.into(),
        request_content_types: if method == "GET" {
            vec![]
        } else {
            vec!["application/json".into()]
        },
        response_content_types: vec!["application/json".into()],
    };
    ManagementRegistration {
        routes: vec![route("GET", "api/config"), route("POST", "api/config")],
        resources: ["web/index.html", "web/app.js", "web/app.css"]
            .into_iter()
            .map(|path| ManagementResource {
                path: path.into(),
                public: false,
            })
            .collect(),
        pages: vec![ManagementPage {
            id: "reasoning-rewrite".into(),
            title: "推理强度映射".into(),
            description: Some("在 RS 模型映射前按传入值改写一次".into()),
            entry: "web/index.html".into(),
            icon: None,
        }],
        callbacks: vec![],
    }
}

pub async fn handle(
    app: Arc<App>,
    call: TypedCall<ManagementRequest>,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    let (status, value) = match handle_inner(app, call).await {
        Ok(value) => (200, json!(value)),
        Err(error) => (
            if error.code == ErrorCode::Conflict {
                409
            } else {
                400
            },
            json!({"error":{"message": error.message}}),
        ),
    };
    Ok(TypedReply::new(ManagementResponse {
        status,
        content_type: "application/json".into(),
        headers: vec![],
    })
    .with_payload(serde_json::to_vec(&value).map_err(|_| fault("响应编码失败"))?))
}

async fn handle_inner(
    app: Arc<App>,
    call: TypedCall<ManagementRequest>,
) -> Result<Snapshot, PluginFault> {
    match (call.request.method.as_str(), call.request.path.as_str()) {
        ("GET", "api/config") if call.payload.is_empty() => app.reload(&call.host).await,
        ("POST", "api/config") => {
            if call.payload.len() > 262144 {
                return Err(fault("配置超过 256 KiB"));
            }
            let snapshot =
                serde_json::from_slice(&call.payload).map_err(|_| fault("配置格式无效"))?;
            app.save(&call.host, snapshot).await
        }
        _ => Err(fault("不支持的管理请求")),
    }
}
