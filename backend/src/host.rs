//! 通过宿主私有状态保存单个带版本的配置

use gateway_plugin_sdk::{
    ErrorCode, PluginFault,
    call::host::{
        STATE_GET, STATE_PUT, StateGetRequest, StateGetResult, StatePutRequest, StatePutResult,
    },
    client::HostClient,
};
use serde::{Serialize, de::DeserializeOwned};

const STATE_NAMESPACE: &str = "reasoning-rewrite";

pub fn fault(message: &str) -> PluginFault {
    PluginFault::new(ErrorCode::Rejected, message)
}

pub async fn load<T: DeserializeOwned + Default>(
    host: &HostClient,
    key: &str,
) -> Result<(T, Option<u64>), PluginFault> {
    let request = StateGetRequest {
        namespace: STATE_NAMESPACE.into(),
        key: key.into(),
    };
    let reply = host
        .call(
            STATE_GET,
            serde_json::to_value(request).map_err(|_| fault("插件状态查询参数无效"))?,
            vec![],
        )
        .await
        .map_err(|error| error.into_plugin_fault())?;
    let result: StateGetResult =
        serde_json::from_value(reply.result).map_err(|_| fault("插件状态无法读取"))?;
    match result.record {
        Some(record) => Ok((
            serde_json::from_value(record.value).map_err(|_| fault("插件状态格式不匹配"))?,
            Some(record.version),
        )),
        None => Ok((T::default(), None)),
    }
}

pub async fn save<T: Serialize>(
    host: &HostClient,
    key: &str,
    value: &T,
    version: Option<u64>,
) -> Result<u64, PluginFault> {
    let request = StatePutRequest {
        namespace: STATE_NAMESPACE.into(),
        key: key.into(),
        value: serde_json::to_value(value).map_err(|_| fault("插件状态编码失败"))?,
        expected_version: version,
    };
    let reply = host
        .call(
            STATE_PUT,
            serde_json::to_value(request).map_err(|_| fault("插件状态保存参数无效"))?,
            vec![],
        )
        .await
        .map_err(|error| error.into_plugin_fault())?;
    let result: StatePutResult =
        serde_json::from_value(reply.result).map_err(|_| fault("插件状态保存结果无效"))?;
    Ok(result.version)
}
