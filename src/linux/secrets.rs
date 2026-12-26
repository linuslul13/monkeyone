//! Passwords in the Secret Service (GNOME Keyring, KWallet, KeePassXC):
//! `application=monkeyone, config=<config object path>, key=<input label>`.

use std::collections::HashMap;

use secret_service::{EncryptionType, SecretService};

use crate::model::{APP_ID, APP_NAME, OLD_SECRET_APPLICATION};

async fn service() -> anyhow::Result<SecretService<'static>> {
    Ok(SecretService::connect(EncryptionType::Dh).await?)
}

/// All stored values for one configuration, keyed by input label.
pub async fn load(config: &str) -> HashMap<String, String> {
    match load_inner(config).await {
        Ok(m) => m,
        Err(e) => {
            log::warn!("Secret storage read failed: {e:#}");
            HashMap::new()
        }
    }
}

async fn load_inner(config: &str) -> anyhow::Result<HashMap<String, String>> {
    let ss = service().await?;
    let col = ss.get_default_collection().await?;
    if col.is_locked().await? {
        col.unlock().await?;
    }
    let mut out = HashMap::new();
    // What was saved under the current name wins.
    for application in [OLD_SECRET_APPLICATION, APP_ID] {
        for item in col.search_items(HashMap::from([("application", application), ("config", config)])).await? {
            let attrs = item.get_attributes().await?;
            if let Some(key) = attrs.get("key") {
                if let Ok(secret) = item.get_secret().await {
                    out.insert(key.clone(), String::from_utf8_lossy(&secret).into_owned());
                }
            }
        }
    }
    Ok(out)
}

pub async fn store(config: &str, values: &[(String, String)]) {
    if let Err(e) = store_inner(config, values).await {
        log::warn!("Secret storage write failed: {e:#}");
    }
}

async fn store_inner(config: &str, values: &[(String, String)]) -> anyhow::Result<()> {
    let ss = service().await?;
    let col = ss.get_default_collection().await?;
    if col.is_locked().await? {
        col.unlock().await?;
    }
    for (key, value) in values {
        let label = format!("{APP_NAME} {config} {key}");
        col.create_item(
            &label,
            HashMap::from([
                ("application", APP_ID),
                ("config", config),
                ("key", key.as_str()),
            ]),
            value.as_bytes(),
            true,
            "text/plain",
        )
        .await?;
    }
    Ok(())
}

/// Remove stored values. `keys == None` removes everything for the config.
pub async fn clear(config: &str, keys: Option<&[String]>) {
    if let Err(e) = clear_inner(config, keys).await {
        log::warn!("Secret storage delete failed: {e:#}");
    }
}

async fn clear_inner(config: &str, keys: Option<&[String]>) -> anyhow::Result<()> {
    let ss = service().await?;
    let col = ss.get_default_collection().await?;
    if col.is_locked().await? {
        col.unlock().await?;
    }
    let mut items = Vec::new();
    for application in [OLD_SECRET_APPLICATION, APP_ID] {
        items.extend(col.search_items(HashMap::from([("application", application), ("config", config)])).await?);
    }
    for item in items {
        let attrs = item.get_attributes().await?;
        let matches = match (keys, attrs.get("key")) {
            (None, _) => true,
            (Some(keys), Some(k)) => keys.iter().any(|x| x == k),
            (Some(_), None) => false,
        };
        if matches {
            item.delete().await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs an unlocked keyring: cargo test -- --ignored keyring
    #[tokio::test]
    #[ignore]
    async fn keyring_reads_old_names_and_forgets_everything() {
        let config = "/monkeyone/test";
        let ss = service().await.unwrap();
        let col = ss.get_default_collection().await.unwrap();
        for (key, value) in [("Username", "old"), ("Password", "old")] {
            let attributes = HashMap::from([("application", OLD_SECRET_APPLICATION), ("config", config), ("key", key)]);
            col.create_item("test", attributes, value.as_bytes(), true, "text/plain").await.unwrap();
        }
        store(config, &[("Password".into(), "new".into())]).await;
        let saved = load(config).await;
        assert_eq!((saved["Username"].as_str(), saved["Password"].as_str()), ("old", "new"));
        clear(config, None).await;
        assert!(load(config).await.is_empty());
    }
}
