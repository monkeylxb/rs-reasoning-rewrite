//! 每个进程复用已编译的配置；请求路径按宿主状态版本核对后决定是否重载

use crate::{
    host,
    rules::{Api, Config, Plan},
};
use gateway_plugin_sdk::{
    ErrorCode, PluginFault,
    client::{HostClient, MiddlewareResponse, RequestCall},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::Mutex;

const KEY: &str = "config";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    version: Option<u64>,
    config: Config,
}

struct Cached {
    version: Option<u64>,
    plan: Arc<Plan>,
}

#[derive(Default)]
pub struct App {
    plan: Mutex<Option<Cached>>,
}

impl App {
    fn remember(cache: &mut Option<Cached>, version: Option<u64>, plan: Arc<Plan>) {
        *cache = Some(Cached { version, plan });
    }

    async fn read(host: &HostClient, cache: &mut Option<Cached>) -> Result<Snapshot, PluginFault> {
        let (config, version) = host::load::<Config>(host, KEY).await?;
        let plan = Arc::new(config.compile().map_err(host::fault)?);
        Self::remember(cache, version, plan);
        Ok(Snapshot { version, config })
    }

    pub async fn reload(&self, host: &HostClient) -> Result<Snapshot, PluginFault> {
        let mut guard = self.plan.lock().await;
        Self::read(host, &mut guard).await
    }

    pub async fn save(
        &self,
        host: &HostClient,
        mut input: Snapshot,
    ) -> Result<Snapshot, PluginFault> {
        let plan = Arc::new(input.config.compile().map_err(host::fault)?);
        let mut guard = self.plan.lock().await;
        // 写入被取消或结果未知时，下一次请求重新向宿主读取
        *guard = None;
        let version = host::save(host, KEY, &input.config, input.version)
            .await
            .map_err(|err| {
                if err.code == ErrorCode::Conflict {
                    PluginFault::new(
                        ErrorCode::Conflict,
                        "设置已在其他页面更新，请重新加载后再编辑",
                    )
                } else {
                    err
                }
            })?;
        Self::remember(&mut guard, Some(version), plan);
        input.version = Some(version);
        Ok(input)
    }

    async fn current(&self, host: &HostClient) -> Result<Arc<Plan>, PluginFault> {
        let mut cache = self.plan.lock().await;
        let (config, version) = host::load::<Config>(host, KEY).await?;
        if let Some(cached) = cache.as_ref()
            && cached.version == version
        {
            return Ok(cached.plan.clone());
        }
        let plan = match config.compile() {
            Ok(plan) => Arc::new(plan),
            Err(message) => {
                *cache = None;
                return Err(host::fault(message));
            }
        };
        Self::remember(&mut cache, version, plan.clone());
        Ok(plan)
    }

    pub async fn handle(&self, call: RequestCall) -> Result<MiddlewareResponse, PluginFault> {
        let RequestCall {
            mut request,
            next,
            host,
            ..
        } = call;
        let head = &request.head;
        if let Some(api) = Api::from_head(&head.endpoint, &head.protocol)
            && let Ok(plan) = self.current(&host).await
            && let Some(output) = plan.rewrite(api, head.model.as_deref(), &request.body)
        {
            request.replace_body(output);
        }
        next.run(request).await
    }
}
