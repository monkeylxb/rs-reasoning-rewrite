//! 进程握手与请求、管理页面注册

mod host;
mod management;
mod rules;
mod store;

use gateway_plugin_sdk::{
    Manifest,
    client::{PluginBuilder, PluginSession, SessionConfig, SessionError},
};
use std::sync::Arc;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let session = PluginSession::accept(
        tokio::io::stdin(),
        tokio::io::stdout(),
        SessionConfig::default(),
    )
    .await?;
    let manifest = Manifest::from_author_slice(include_bytes!("../../plugin.json"))?;
    if session.handshake().plugin_id != manifest.plugin_id()?
        || session.handshake().contributes != manifest.contributes
    {
        return Err(SessionError::Handshake.into());
    }
    let app = Arc::new(store::App::default());
    let middleware_app = Arc::clone(&app);
    let management_app = Arc::clone(&app);
    let plugin = PluginBuilder::from_json(include_bytes!("../../plugin.json"))?
        .middleware(move |call| {
            let app = Arc::clone(&middleware_app);
            async move { app.handle(call).await }
        })?
        .management(management::registration(), move |call| {
            let app = Arc::clone(&management_app);
            async move { management::handle(app, call).await }
        })?
        .build()?;
    session.run(plugin).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use gateway_plugin_sdk::Manifest;

    #[test]
    fn manifest_is_valid() {
        let manifest =
            Manifest::from_author_slice(include_bytes!("../../plugin.json")).expect("manifest");
        assert_eq!(manifest.plugin_id().unwrap(), "personal.reasoning-rewrite");
        manifest.validate().unwrap();
    }
}
