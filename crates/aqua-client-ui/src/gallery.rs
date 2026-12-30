//! Recent photos and videos for the attach sheet (like Telegram's grid).
//! Android only: the MediaStore lives in Kotlin (android/AquaRelay.kt,
//! AquaGalleryPlugin). Other platforms answer "unsupported" and the sheet
//! shows the system picker instead.

/// The newest photos and videos — of one album (`bucket`, from
/// `gallery_albums`) or of all of them.
#[tauri::command]
pub async fn gallery_recent(offset: Option<u32>, limit: Option<u32>, bucket: Option<String>) -> Result<serde_json::Value, String> {
    #[cfg(target_os = "android")]
    {
        let limit = limit.unwrap_or(60);
        let bucket = bucket.unwrap_or_default();
        return tauri::async_runtime::spawn_blocking(move || android::call("recent", serde_json::json!({ "limit": limit, "offset": offset.unwrap_or(0), "bucket": bucket })))
            .await
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (offset, limit, bucket);
        Err("unsupported".into())
    }
}

/// The albums (Camera, Screenshots, Telegram, …) with a count and a cover,
/// for the menu at the top of the attach sheet.
#[tauri::command]
pub async fn gallery_albums() -> Result<serde_json::Value, String> {
    #[cfg(target_os = "android")]
    {
        return tauri::async_runtime::spawn_blocking(|| android::call("albums", serde_json::json!({})))
            .await
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "android"))]
    Err("unsupported".into())
}

#[tauri::command]
pub async fn gallery_ask() -> Result<serde_json::Value, String> {
    #[cfg(target_os = "android")]
    {
        return tauri::async_runtime::spawn_blocking(|| android::call("ask", serde_json::json!({})))
            .await
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "android"))]
    Err("unsupported".into())
}

#[tauri::command]
pub async fn file_pick_volumes() -> Result<serde_json::Value, String> {
    #[cfg(target_os = "android")]
    return android::files("listVolumes", serde_json::Value::Null).await;
    #[cfg(not(target_os = "android"))]
    Err("unsupported".into())
}

#[tauri::command]
pub async fn file_pick_from(location: Option<String>, audio: bool) -> Result<serde_json::Value, String> {
    #[cfg(target_os = "android")]
    return android::files("pickFiles", serde_json::json!({ "location": location.unwrap_or_default(), "audio": audio })).await;
    #[cfg(not(target_os = "android"))]
    {
        let _ = (location, audio);
        Err("unsupported".into())
    }
}

#[cfg(target_os = "android")]
pub mod android {
    use std::sync::OnceLock;
    use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
    use tauri::Wry;

    static HANDLE: OnceLock<PluginHandle<Wry>> = OnceLock::new();

    pub fn plugin() -> TauriPlugin<Wry> {
        Builder::new("aquagallery")
            .setup(|_app, api| {
                match api.register_android_plugin("app.aquamarine.messenger", "AquaGalleryPlugin") {
                    Ok(h) => { let _ = HANDLE.set(h); }
                    Err(e) => tracing::warn!(?e, "gallery: Android plugin missing"),
                }
                Ok(())
            })
            .build()
    }

    static FILES: OnceLock<PluginHandle<Wry>> = OnceLock::new();

    pub fn files_plugin() -> TauriPlugin<Wry> {
        Builder::new("aquafiles")
            .setup(|_app, api| {
                match api.register_android_plugin("app.aquamarine.messenger", "AquaFilesPlugin") {
                    Ok(handle) => { let _ = FILES.set(handle); }
                    Err(e) => tracing::warn!(?e, "file picker: Android plugin missing"),
                }
                Ok(())
            })
            .build()
    }

    pub async fn files(command: &'static str, args: serde_json::Value) -> Result<serde_json::Value, String> {
        tauri::async_runtime::spawn_blocking(move || {
            FILES.get().ok_or("file picker plugin not loaded")?
                .run_mobile_plugin::<serde_json::Value>(command, args).map_err(|e| e.to_string())
        }).await.map_err(|e| e.to_string())?
    }

    pub fn call(cmd: &str, args: serde_json::Value) -> Result<serde_json::Value, String> {
        HANDLE.get().ok_or("gallery plugin not loaded")?.run_mobile_plugin::<serde_json::Value>(cmd, args).map_err(|e| e.to_string())
    }
}
