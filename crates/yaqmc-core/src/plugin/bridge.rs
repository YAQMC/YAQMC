use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};

use crate::player::PlayerService;
use crate::plugin::api::PluginBridgeRequest;
use crate::plugin::host::ExtensionHost;
use crate::plugin::permissions::PluginPermission;

/// Upper bound for one API v4 page/navigation/layout payload. The renderer enforces the
/// structural schema; Core bounds what any single call can push across the bridge.
pub const MAX_PAGE_UI_PAYLOAD_BYTES: usize = 64 * 1024;

fn is_page_ui_method(method: &str) -> bool {
    method.starts_with("ui.pages.")
        || method.starts_with("ui.navigation.")
        || method.starts_with("ui.layout.")
        || method.starts_with("ui.lyrics.")
        || matches!(
            method,
            "shortcuts.register" | "shortcuts.unregister" | "shortcuts.list"
        )
}

pub fn required_permission(method: &str) -> Result<Option<PluginPermission>, String> {
    match method {
        "track.get" | "track.read" => Ok(Some(PluginPermission::TrackRead)),
        "track.readDownloadChunk" => Ok(Some(PluginPermission::TrackDownload)),
        "lyrics.get" | "lyrics.read" => Ok(Some(PluginPermission::LyricsRead)),
        "player.get" | "player.read" => Ok(Some(PluginPermission::PlayerRead)),
        "player.play" | "player.pause" | "player.toggle" | "player.next" | "player.previous"
        | "player.seek" | "player.setVolume" | "player.toggleMuted" => {
            Ok(Some(PluginPermission::PlayerControl))
        }
        "shortcuts.register" | "shortcuts.unregister" | "shortcuts.list" | "shortcuts.set" => {
            Ok(Some(PluginPermission::ShortcutsRegister))
        }
        "playlists.list" | "playlists.get" | "playlists.export" => {
            Ok(Some(PluginPermission::PlaylistsRead))
        }
        "playlists.create" | "playlists.update" | "playlists.remove" | "playlists.import" => {
            Ok(Some(PluginPermission::PlaylistsWrite))
        }
        "theme.get" => Ok(Some(PluginPermission::ThemeRead)),
        "storage.get" | "storage.set" | "settings.get" | "settings.set" => {
            Ok(Some(PluginPermission::PluginStorage))
        }
        "ui.contextMenu.track.register" => Ok(Some(PluginPermission::UiContextMenu)),
        "ui.playerBar.register" => Ok(Some(PluginPermission::UiPlayerBar)),
        "ui.sidebar.register" => Ok(Some(PluginPermission::UiSidebar)),
        "ui.notify" => Ok(Some(PluginPermission::UiNotify)),
        "ui.pages.register" | "ui.pages.render" | "ui.pages.unregister" => {
            Ok(Some(PluginPermission::UiPages))
        }
        "ui.navigation.register" | "ui.navigation.unregister" => {
            Ok(Some(PluginPermission::UiNavigation))
        }
        "ui.layout.set" | "ui.layout.clear" => Ok(Some(PluginPermission::UiLayout)),
        "ui.lyrics.register" | "ui.lyrics.unregister" => Ok(Some(PluginPermission::UiLyrics)),
        "network.request" => Ok(Some(PluginPermission::Network)),
        "files.pickFile"
        | "files.pickDirectory"
        | "files.stat"
        | "files.list"
        | "files.readFile" => Ok(Some(PluginPermission::FilesRead)),
        "files.writeFile" | "files.appendFile" | "files.mkdir" | "files.rename"
        | "files.remove" => Ok(Some(PluginPermission::FilesWrite)),
        "files.capabilities" | "files.close" => Ok(None),
        "scenes.onMount"
        | "scenes.onUnmount"
        | "scenes.setVariable"
        | "scenes.setState"
        | "scenes.setWidgetProperty"
        | "scenes.animate"
        | "scenes.background.register"
        | "scenes.background.unregister" => Ok(Some(PluginPermission::SceneRegister)),
        "log.info" | "log.warn" | "log.error" => Ok(None),
        "fs.read"
        | "fs.write"
        | "shell.open"
        | "account.credentials"
        | "invoke"
        | "network.fetch" => Err("this capability is not available to plugins".into()),
        _ => Err("unknown plugin API method".into()),
    }
}

fn validate_lyrics_action(method: &str, payload: &Value) -> Result<(), String> {
    let invalid = || "invalid-lyrics-action".to_owned();
    let object = payload.as_object().ok_or_else(invalid)?;
    let unregister = method == "ui.lyrics.unregister";
    let fields: &[&str] = if unregister {
        &["id"]
    } else {
        &["id", "label", "icon", "windowAction"]
    };
    if object.keys().any(|key| !fields.contains(&key.as_str())) {
        return Err(invalid());
    }
    let id = payload
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    if id.is_empty()
        || id.len() > 40
        || !id.as_bytes()[0].is_ascii_alphanumeric()
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    {
        return Err(invalid());
    }
    if unregister {
        return Ok(());
    }
    let label = payload
        .get("label")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    if label.trim().is_empty() || label.chars().count() > 40 {
        return Err(invalid());
    }
    for (field, allowed) in [
        (
            "icon",
            &["minus", "maximize", "close", "settings", "info", "music"][..],
        ),
        ("windowAction", &["minimize", "toggleMaximize", "close"][..]),
    ] {
        if let Some(value) = payload.get(field) {
            if !value.as_str().is_some_and(|value| allowed.contains(&value)) {
                return Err(invalid());
            }
        }
    }
    Ok(())
}

pub async fn dispatch_bridge(
    host: &ExtensionHost,
    player: &PlayerService,
    request: &PluginBridgeRequest,
) -> Result<Value, String> {
    let call = host.begin_bridge_call(&request.token)?;
    tokio::select! {
        _ = call.cancelled() => Err("plugin-request-cancelled".into()),
        result = dispatch_active_bridge(host, player, request) => result,
    }
}

async fn dispatch_active_bridge(
    host: &ExtensionHost,
    player: &PlayerService,
    request: &PluginBridgeRequest,
) -> Result<Value, String> {
    if request.method.len() > 64 {
        return Err("invalid plugin API method".into());
    }
    let permission = required_permission(&request.method)?;
    let runtime = if let Some(permission) = permission {
        host.check_permission(&request.token, permission)
            .map_err(|error| error.to_string())?
    } else {
        host.runtime(&request.token)
            .ok_or_else(|| "unknown plugin runtime".to_owned())?
    };
    if host.update_in_progress(&runtime.plugin_id)
        // Declarative UI is staged by the renderer until candidate validation completes.
        && !is_page_ui_method(&request.method)
        && !matches!(
            request.method.as_str(),
            "storage.get"
                | "storage.set"
                | "settings.get"
                | "log.info"
                | "log.warn"
                | "log.error"
                | "ui.contextMenu.track.register"
                | "ui.playerBar.register"
                | "ui.sidebar.register"
                | "files.capabilities"
                | "files.close"
                | "playlists.list"
                | "playlists.get"
                | "playlists.export"
        )
    {
        return Err("update-validation-in-progress".into());
    }
    if request.method.starts_with("files.") {
        if serde_json::to_vec(&request.payload).map_or(true, |bytes| bytes.len() > 768 * 1024) {
            return Err("files.payload-too-large".into());
        }
        if matches!(
            request.method.as_str(),
            "files.pickFile" | "files.pickDirectory"
        ) && request.payload.get("writable").and_then(Value::as_bool) == Some(true)
        {
            host.check_permission(&request.token, PluginPermission::FilesWrite)
                .map_err(|error| error.to_string())?;
        }
    }
    if is_page_ui_method(&request.method)
        && serde_json::to_vec(&request.payload)
            .map_or(true, |bytes| bytes.len() > MAX_PAGE_UI_PAYLOAD_BYTES)
    {
        return Err("plugin-ui-payload-too-large".into());
    }
    let rate_key = if request.method == "player.seek" {
        "player.seek"
    } else if request.method == "files.appendFile" {
        "files.appendFile"
    } else if request.method.starts_with("player.") {
        "player"
    } else if request.method.starts_with("storage.") || request.method.starts_with("settings.") {
        "storage"
    } else if request.method.starts_with("playlists.") {
        "playlists"
    } else if request.method.starts_with("log.") {
        "log"
    } else if request.method.starts_with("network.") {
        "network"
    } else if request.method.starts_with("ui.notify") {
        "notify"
    } else {
        "api"
    };
    let limit = match rate_key {
        "player.seek" => 4,
        "player" => 8,
        "storage" => 20,
        "playlists" => 8,
        "log" => 10,
        "network" => 4,
        "notify" => 4,
        _ => 30,
    };
    host.rate_limit(&runtime.plugin_id, rate_key, limit)
        .map_err(|error| error.to_string())?;
    match request.method.as_str() {
        method if method.starts_with("playlists.") => {
            host.playlists_call(&runtime.plugin_id, method, &request.payload)
        }
        method if method.starts_with("shortcuts.") => {
            validate_shortcut(method, &request.payload)?;
            Ok(json!({"ok":true}))
        }
        "player.setVolume" => {
            let volume = request.payload["volume"].as_f64().ok_or("invalid-volume")?;
            player.set_volume(volume).await.map_err(|e| e.to_string())?;
            Ok(json!({"ok":true}))
        }
        "player.toggleMuted" => {
            player.toggle_muted().await.map_err(|e| e.to_string())?;
            Ok(json!({"ok":true}))
        }
        // Native hosts own the system picker and opaque handles. This only authorizes one call;
        // no path or URI supplied by a script is ever used by Core as a filesystem capability.
        method if method.starts_with("files.") => {
            Ok(json!({ "ok": true, "pluginId": runtime.plugin_id }))
        }
        "track.get" | "track.read" => {
            let snapshot = player.snapshot().await;
            let current = snapshot
                .current_index
                .and_then(|index| snapshot.queue.get(index));
            Ok(json!({
                "id": current.map(|song| song.id.clone()),
                "title": current.map(|song| song.title.clone()),
                "artists": current.map(|song| song.artists.iter().map(|artist| artist.name.clone()).collect::<Vec<_>>()),
                "album": current.map(|song| song.album.title.clone()),
                "durationMs": current.map(|song| song.duration_ms),
                "quality": current.map(|song| song.quality),
                "artwork": current.map(|song| json!({
                    "alt": song.artwork.alt,
                    "dominantColor": song.artwork.dominant_color,
                })),
                "queueEntryId": snapshot.current_queue_entry_id,
                "sessionId": snapshot.session_id,
            }))
        }
        "track.readDownloadChunk" => {
            let params = &request.payload;
            let session = params["sessionId"]
                .as_u64()
                .ok_or("invalid-track-session")?;
            let number = |key: &str| {
                params[key]
                    .as_u64()
                    .and_then(|value| usize::try_from(value).ok())
                    .ok_or("invalid-download-range")
            };
            let offset = number("offset")?;
            let (format, total, bytes) = player
                .download_chunk(session, offset, number("length")?)
                .await?;
            Ok(
                json!({ "data": STANDARD.encode(&bytes), "bytesRead": bytes.len(), "totalBytes": total,
                "extension": format.extension(), "eof": offset + bytes.len() == total }),
            )
        }
        "lyrics.get" | "lyrics.read" => {
            let snapshot = player.snapshot().await;
            let document = player.lyrics().await;
            let position = snapshot.position_ms;
            let lines = document
                .as_ref()
                .map(|value| {
                    value
                        .lines
                        .iter()
                        .map(|line| {
                            json!({
                                "id": line.id,
                                "text": line.text,
                                "translation": line.translation,
                                "romanization": line.romanization,
                                "startMs": line.start_ms,
                                "endMs": line.end_ms,
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let current_index = document.as_ref().and_then(|value| {
                value
                    .lines
                    .iter()
                    .enumerate()
                    .rev()
                    .find_map(|(index, line)| {
                        line.start_ms
                            .filter(|start| *start <= position)
                            .map(|_| index)
                    })
            });
            Ok(json!({
                "songId": document.as_ref().map(|value| value.song_id.clone()),
                "syncMode": document.as_ref().map(|value| value.sync_mode),
                "lines": document.as_ref().map(|value| value.lines.iter().map(|line| line.text.clone()).collect::<Vec<_>>()).unwrap_or_default(),
                "timedLines": lines,
                "currentLine": current_index,
                "positionMs": position,
            }))
        }
        "player.get" | "player.read" => {
            let snapshot = player.snapshot().await;
            Ok(json!({
                "state": snapshot.playback_state,
                "isPlaying": snapshot.is_playing,
                "positionMs": snapshot.position_ms,
                "durationMs": snapshot.playback_duration_ms,
                "volume": snapshot.volume,
                "muted": snapshot.is_muted,
                "sessionId": snapshot.session_id,
                "snapshotRevision": snapshot.snapshot_revision,
                "repeat": snapshot.repeat,
                "playbackOrder": snapshot.playback_order,
                "primaryPlaybackMode": snapshot.primary_playback_mode,
                "queueEntryId": snapshot.current_queue_entry_id,
            }))
        }
        "theme.get" => Ok(json!({ "source": "yaqmc" })),
        "player.play" => {
            player.play().await.map_err(|error| error.to_string())?;
            Ok(json!({ "ok": true }))
        }
        "player.pause" => {
            player.pause().await.map_err(|error| error.to_string())?;
            Ok(json!({ "ok": true }))
        }
        "player.toggle" => {
            player.toggle().await.map_err(|error| error.to_string())?;
            Ok(json!({ "ok": true }))
        }
        "player.next" => {
            player.next().await.map_err(|error| error.to_string())?;
            Ok(json!({ "ok": true }))
        }
        "player.previous" => {
            player.previous().await.map_err(|error| error.to_string())?;
            Ok(json!({ "ok": true }))
        }
        "player.seek" => {
            let position = request
                .payload
                .get("positionMs")
                .and_then(Value::as_u64)
                .ok_or_else(|| "positionMs must be a number".to_owned())?;
            if position > 24 * 60 * 60 * 1000 {
                return Err("seek position is out of range".into());
            }
            player
                .seek(position)
                .await
                .map_err(|error| error.to_string())?;
            Ok(json!({ "ok": true, "positionMs": position }))
        }
        "storage.get" => {
            let key = request
                .payload
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(|| "storage key is required".to_owned())?;
            Ok(json!({ "value": host.storage_get(&runtime.plugin_id, key) }))
        }
        "storage.set" => {
            let key = request
                .payload
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(|| "storage key is required".to_owned())?;
            let value = request
                .payload
                .get("value")
                .and_then(Value::as_str)
                .ok_or_else(|| "storage value must be a string".to_owned())?;
            host.storage_set(&runtime.plugin_id, key, value)
                .map_err(|error| error.to_string())?;
            Ok(json!({ "ok": true }))
        }
        "log.info" | "log.warn" | "log.error" => {
            let message = request
                .payload
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("plugin log")
                .chars()
                .take(240)
                .collect::<String>();
            tracing::info!(
                target: "plugin.runtime",
                plugin_id = runtime.plugin_id.as_str(),
                method = request.method.as_str(),
                "{message}"
            );
            Ok(json!({ "ok": true }))
        }
        "settings.get" => host
            .settings_get(&runtime.plugin_id, true)
            .map_err(|error| error.to_string()),
        "settings.set" => {
            let patch = request
                .payload
                .get("values")
                .and_then(Value::as_object)
                .cloned()
                .ok_or_else(|| "settings values must be an object".to_owned())?;
            host.settings_set(&runtime.plugin_id, patch)
                .map_err(|error| error.to_string())
        }
        "ui.lyrics.register" | "ui.lyrics.unregister" => {
            validate_lyrics_action(&request.method, &request.payload)?;
            Ok(json!({ "ok": true, "pluginId": runtime.plugin_id }))
        }
        "ui.contextMenu.track.register"
        | "ui.playerBar.register"
        | "ui.sidebar.register"
        | "ui.pages.register"
        | "ui.pages.render"
        | "ui.pages.unregister"
        | "ui.navigation.register"
        | "ui.navigation.unregister"
        | "ui.layout.set"
        | "ui.layout.clear"
        | "scenes.onMount"
        | "scenes.onUnmount"
        | "scenes.setVariable"
        | "scenes.setState"
        | "scenes.setWidgetProperty"
        | "scenes.animate"
        | "scenes.background.register"
        | "scenes.background.unregister" => {
            Ok(json!({ "ok": true, "pluginId": runtime.plugin_id }))
        }
        "ui.notify" => {
            let message = request
                .payload
                .get("message")
                .and_then(Value::as_str)
                .ok_or_else(|| "notification message is required".to_owned())?;
            if message.len() > 180 {
                return Err("notification message is too long".into());
            }
            let level = request
                .payload
                .get("level")
                .and_then(Value::as_str)
                .unwrap_or("info");
            if !matches!(level, "info" | "success" | "warning" | "error") {
                return Err("notification level is invalid".into());
            }
            Ok(json!({
                "ok": true,
                "pluginId": runtime.plugin_id,
                "level": level,
                "message": message,
            }))
        }
        "network.request" => {
            super::network::proxy_request(&runtime.network_origins, &request.payload).await
        }
        _ => Err("unknown plugin API method".into()),
    }
}

fn validate_shortcut(method: &str, payload: &Value) -> Result<(), String> {
    if method == "shortcuts.list" {
        return Ok(());
    }
    let invalid = || "shortcuts.invalid-command".to_owned();
    let id = payload["id"].as_str().ok_or_else(invalid)?;
    if id.is_empty()
        || id.len() > 40
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(invalid());
    }
    if method == "shortcuts.unregister" {
        return Ok(());
    }
    if method == "shortcuts.register" {
        let label = payload["label"].as_str().ok_or_else(invalid)?;
        if label.trim().is_empty()
            || label.chars().count() > 60
            || label.chars().any(char::is_control)
        {
            return Err(invalid());
        }
    }
    match payload.get("accelerator") {
        Some(Value::Null) => (),
        Some(Value::String(value))
            if value.len() <= 80 && value.is_ascii() && !value.chars().any(char::is_control) => {}
        _ => return Err(invalid()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_methods_are_explicit_and_split_read_write_permissions() {
        assert_eq!(
            required_permission("track.readDownloadChunk").unwrap(),
            Some(PluginPermission::TrackDownload)
        );
        for method in [
            "files.pickFile",
            "files.pickDirectory",
            "files.readFile",
            "files.stat",
            "files.list",
        ] {
            assert_eq!(
                required_permission(method).unwrap(),
                Some(PluginPermission::FilesRead)
            );
        }
        for method in [
            "files.writeFile",
            "files.appendFile",
            "files.rename",
            "files.remove",
            "files.mkdir",
        ] {
            assert_eq!(
                required_permission(method).unwrap(),
                Some(PluginPermission::FilesWrite)
            );
        }
        assert_eq!(required_permission("files.capabilities").unwrap(), None);
        assert_eq!(required_permission("files.close").unwrap(), None);
        for method in [
            "files.open",
            "files.read",
            "files.deleteRecursive",
            "fs.read",
        ] {
            assert!(required_permission(method).is_err());
        }
    }

    #[test]
    fn reserved_bridge_methods_are_denied() {
        for method in [
            "invoke",
            "fs.read",
            "shell.open",
            "account.credentials",
            "network.fetch",
        ] {
            let error = required_permission(method).expect_err(method);
            assert!(error.contains("not available"), "{method}");
        }
        assert_eq!(
            required_permission("player.seek").unwrap(),
            Some(PluginPermission::PlayerControl)
        );
        assert_eq!(
            required_permission("scenes.background.register").unwrap(),
            Some(PluginPermission::SceneRegister)
        );
        assert_eq!(
            required_permission("scenes.background.unregister").unwrap(),
            Some(PluginPermission::SceneRegister)
        );
        assert!(required_permission("player_seek").is_err());
    }

    #[test]
    fn page_ui_methods_require_their_own_v4_permission() {
        for (method, permission) in [
            ("ui.pages.register", PluginPermission::UiPages),
            ("ui.pages.render", PluginPermission::UiPages),
            ("ui.pages.unregister", PluginPermission::UiPages),
            ("ui.navigation.register", PluginPermission::UiNavigation),
            ("ui.navigation.unregister", PluginPermission::UiNavigation),
            ("ui.layout.set", PluginPermission::UiLayout),
            ("ui.layout.clear", PluginPermission::UiLayout),
            ("ui.lyrics.register", PluginPermission::UiLyrics),
            ("ui.lyrics.unregister", PluginPermission::UiLyrics),
        ] {
            assert_eq!(
                required_permission(method).unwrap(),
                Some(permission),
                "{method}"
            );
            assert!(is_page_ui_method(method));
        }
        // No undeclared method under the v4 namespaces is routable.
        for method in [
            "ui.pages.html",
            "ui.navigation.open",
            "ui.layout.css",
            "ui.pages",
        ] {
            assert!(required_permission(method).is_err(), "{method}");
        }
        assert!(!is_page_ui_method("ui.sidebar.register"));
    }

    #[test]
    fn lyrics_actions_accept_only_declarative_user_gesture_commands() {
        assert!(validate_lyrics_action(
            "ui.lyrics.register",
            &json!({
                "id": "minimize", "label": "最小化", "windowAction": "minimize"
            })
        )
        .is_ok());
        assert!(validate_lyrics_action("ui.lyrics.unregister", &json!({"id": "minimize"})).is_ok());
        for payload in [
            json!({"id": "bad/id", "label": "bad"}),
            json!({"id": "ok", "label": " "}),
            json!({"id": "ok", "label": "bad", "windowAction": "shell.open"}),
            json!({"id": "ok", "label": "bad", "icon": "https://example.com/icon.svg"}),
            json!({"id": "ok", "label": "bad", "pluginId": "another.plugin"}),
        ] {
            assert_eq!(
                validate_lyrics_action("ui.lyrics.register", &payload),
                Err("invalid-lyrics-action".into())
            );
        }
        assert!(required_permission("window.close").is_err());
        assert!(required_permission("ui.lyrics.click").is_err());
    }

    #[test]
    fn plugin_id_from_payload_is_not_an_authorization_input() {
        let source = include_str!("bridge.rs");
        assert!(source.contains("check_permission(&request.token"));
        assert!(!source.contains("payload[\"pluginId\"]"));
        assert!(!source.contains("payload.get(\"pluginId\")"));
    }
}
