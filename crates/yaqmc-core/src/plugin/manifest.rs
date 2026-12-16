use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;

use crate::plugin::permissions::{parse_permission, permission_allowed_for_api, PluginPermission};

pub const LEGACY_MANIFEST_VERSION: u32 = 1;
pub const CURRENT_MANIFEST_VERSION: u32 = 2;
pub const CURRENT_API_VERSION: u32 = 6;
pub const MIN_API_VERSION: u32 = 1;
pub const PROVIDER_WIT_VERSION: &str = "0.1.0";
pub const PROVIDER_WIT_WORLD: &str = "provider";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const ENGINE_MISMATCH: &str = "this plugin requires a different YAQMC version";

pub fn api_supported(version: u32) -> bool {
    (MIN_API_VERSION..=CURRENT_API_VERSION).contains(&version)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub manifest_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<crate::plugin::updates::ReleaseInfo>,
    pub api_version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default)]
    pub engines: PluginEngines,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub architectures: Vec<String>,
    #[serde(default)]
    pub entrypoints: PluginEntrypoints,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<ProviderPluginManifest>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<ProviderPluginManifest>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub federations: Vec<FederationPluginManifest>,
    /// Declarative UI contributions; platform-specific rules belong to plugins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub song_badges: Vec<SongBadgeDeclaration>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<String>,
    #[serde(default, skip_serializing_if = "indexmap_empty")]
    pub dependencies: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_schema: Option<serde_json::Value>,
    /// Reserved for a future publisher-signature model. v1 never treats this as verified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signatures: Option<serde_json::Value>,
}

fn indexmap_empty(map: &std::collections::BTreeMap<String, String>) -> bool {
    map.is_empty()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SongBadgeDeclaration {
    pub id: String,
    pub provider_ids: Vec<String>,
    pub label: String,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub labels: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl SongBadgeDeclaration {
    fn valid(&self) -> bool {
        let valid_text = |value: &str| {
            !value.trim().is_empty()
                && value.chars().count() <= 48
                && !value.chars().any(char::is_control)
        };
        !self.id.is_empty()
            && self.id.len() <= 48
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            && !self.provider_ids.is_empty()
            && self.provider_ids.len() <= 16
            && self.provider_ids.iter().all(|id| {
                !id.is_empty()
                    && id.len() <= 128
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            })
            && valid_text(&self.label)
            && self.labels.len() <= 8
            && self.labels.iter().all(|(locale, label)| {
                !locale.is_empty()
                    && locale.len() <= 35
                    && locale
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && valid_text(label)
            })
            && self.color.as_ref().is_none_or(|color| {
                color.len() == 7
                    && color.starts_with('#')
                    && color[1..].bytes().all(|b| b.is_ascii_hexdigit())
            })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginEngines {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yaqmc: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginEntrypoints {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub styles: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ProviderCapability {
    #[serde(rename = "provider.localFiles")]
    LocalFiles,
    #[serde(rename = "provider.catalog")]
    Catalog,
    #[serde(rename = "provider.playback")]
    Playback,
    #[serde(rename = "provider.recommendation")]
    Recommendation,
    #[serde(rename = "provider.lyrics")]
    Lyrics,
    #[serde(rename = "provider.comments")]
    Comments,
    #[serde(rename = "provider.account")]
    Account,
}

impl ProviderCapability {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalFiles => "provider.localFiles",
            Self::Catalog => "provider.catalog",
            Self::Playback => "provider.playback",
            Self::Recommendation => "provider.recommendation",
            Self::Lyrics => "provider.lyrics",
            Self::Comments => "provider.comments",
            Self::Account => "provider.account",
        }
    }

    pub fn permission(self) -> PluginPermission {
        match self {
            Self::LocalFiles => PluginPermission::ProviderLocalFiles,
            Self::Catalog => PluginPermission::ProviderCatalog,
            Self::Playback => PluginPermission::ProviderPlayback,
            Self::Recommendation => PluginPermission::ProviderRecommendation,
            Self::Lyrics => PluginPermission::ProviderLyrics,
            Self::Comments => PluginPermission::ProviderComments,
            Self::Account => PluginPermission::ProviderAccount,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderWorld {
    LocalFiles,
    LocalFilesStorage,
    LocalFilesNetwork,
    LocalFilesNetworkStorage,
    Isolated,
    Storage,
    Network,
    NetworkStorage,
    Account,
}

impl ProviderWorld {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "provider-local-files" => Some(Self::LocalFiles),
            "provider-local-files-storage" => Some(Self::LocalFilesStorage),
            "provider-local-files-network" => Some(Self::LocalFilesNetwork),
            "provider-local-files-network-storage" => Some(Self::LocalFilesNetworkStorage),
            "provider" => Some(Self::Isolated),
            "provider-storage" => Some(Self::Storage),
            "provider-network" => Some(Self::Network),
            "provider-network-storage" => Some(Self::NetworkStorage),
            "provider-account" => Some(Self::Account),
            _ => None,
        }
    }

    pub fn has_storage(self) -> bool {
        matches!(
            self,
            Self::Storage
                | Self::NetworkStorage
                | Self::Account
                | Self::LocalFilesStorage
                | Self::LocalFilesNetworkStorage
        )
    }

    pub fn has_network(self) -> bool {
        matches!(
            self,
            Self::Network
                | Self::NetworkStorage
                | Self::Account
                | Self::LocalFilesNetwork
                | Self::LocalFilesNetworkStorage
        )
    }

    pub fn has_credentials(self) -> bool {
        matches!(self, Self::Account)
    }

    pub fn has_local_files(self) -> bool {
        matches!(
            self,
            Self::LocalFiles
                | Self::LocalFilesStorage
                | Self::LocalFilesNetwork
                | Self::LocalFilesNetworkStorage
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderPluginManifest {
    pub id: String,
    #[serde(default = "default_session_schema")]
    pub session_schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub wit_version: String,
    pub world: String,
    pub capabilities: Vec<ProviderCapability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
}

fn default_session_schema() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FederationPluginManifest {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    #[serde(default)]
    pub include_default_provider: bool,
}

impl PluginManifest {
    pub fn provider_declarations(&self) -> Vec<&ProviderPluginManifest> {
        if self.providers.is_empty() {
            self.provider.iter().collect()
        } else {
            self.providers.iter().collect()
        }
    }

    pub fn federation_declarations(&self) -> &[FederationPluginManifest] {
        &self.federations
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ManifestError {
    #[error("the plugin manifest is not valid JSON")]
    InvalidJson,
    #[error("unsupported plugin manifest version")]
    UnsupportedManifestVersion,
    #[error("the plugin manifest and API versions are incompatible")]
    ManifestApiMismatch,
    #[error("the plugin id is invalid")]
    InvalidId,
    #[error("the plugin version is not valid semver")]
    InvalidVersion,
    #[error("a plugin entrypoint path is malformed")]
    MalformedEntrypoint,
    #[error("the provider component declaration is invalid")]
    InvalidProvider,
    #[error("the plugin song badge declarations are invalid or lack permission")]
    InvalidSongBadges,
    #[error("the plugin requests an unknown or forbidden permission")]
    UnknownPermission,
}

impl PluginManifest {
    pub fn parse(bytes: &[u8]) -> Result<Self, ManifestError> {
        let manifest: Self =
            serde_json::from_slice(bytes).map_err(|_| ManifestError::InvalidJson)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), ManifestError> {
        if !matches!(
            self.manifest_version,
            LEGACY_MANIFEST_VERSION | CURRENT_MANIFEST_VERSION
        ) {
            return Err(ManifestError::UnsupportedManifestVersion);
        }
        if !is_plugin_id(&self.id) {
            return Err(ManifestError::InvalidId);
        }
        if parse_semver(&self.version).is_none() {
            return Err(ManifestError::InvalidVersion);
        }
        if self
            .release
            .as_ref()
            .is_some_and(|release| !release.valid())
        {
            return Err(ManifestError::InvalidVersion);
        }
        if self.name.trim().is_empty() || self.name.len() > 80 {
            return Err(ManifestError::InvalidId);
        }
        validate_entrypoints(&self.entrypoints)?;
        // A newer API may define permissions this host has never heard of. Such packages stay
        // installed-but-incompatible via `compatibility_issue`, which also refuses activation,
        // instead of failing install as if the permission were malformed.
        if api_supported(self.api_version) {
            for permission in &self.permissions {
                let (permission, _) =
                    parse_permission(permission).map_err(|_| ManifestError::UnknownPermission)?;
                if !permission_allowed_for_api(permission, self.api_version) {
                    return Err(ManifestError::UnknownPermission);
                }
            }
        }
        self.validate_runtime_shape()?;
        let mut badge_ids = BTreeSet::new();
        if self.song_badges.len() > 16
            || (!self.song_badges.is_empty()
                && !self
                    .requested_permissions()
                    .contains(&PluginPermission::UiSongBadges))
            || self
                .song_badges
                .iter()
                .any(|badge| !badge.valid() || !badge_ids.insert(&badge.id))
        {
            return Err(ManifestError::InvalidSongBadges);
        }
        for (dependency, range) in &self.dependencies {
            if !is_plugin_id(dependency) || range.trim().is_empty() {
                return Err(ManifestError::InvalidId);
            }
        }
        for conflict in &self.conflicts {
            if !is_plugin_id(conflict) {
                return Err(ManifestError::InvalidId);
            }
        }
        Ok(())
    }

    fn validate_runtime_shape(&self) -> Result<(), ManifestError> {
        if self.manifest_version == LEGACY_MANIFEST_VERSION {
            if self.api_version == 3
                || self.entrypoints.component.is_some()
                || self.provider.is_some()
                || !self.providers.is_empty()
            {
                return Err(ManifestError::ManifestApiMismatch);
            }
            return Ok(());
        }

        if self.api_version != 3
            || self.entrypoints.component.is_none()
            || self.entrypoints.script.is_some()
            || !self.entrypoints.styles.is_empty()
            || !self.entrypoints.scenes.is_empty()
        {
            return Err(ManifestError::ManifestApiMismatch);
        }
        if self.provider.is_some() && !self.providers.is_empty() {
            return Err(ManifestError::InvalidProvider);
        }
        let providers = self.provider_declarations();
        if providers.is_empty() {
            return Err(ManifestError::InvalidProvider);
        }
        let mut provider_ids = BTreeSet::new();
        let requested = self.requested_permissions();
        for provider in providers {
            if !is_plugin_id(&provider.id)
                || provider.session_schema_version == 0
                || !provider_ids.insert(provider.id.as_str())
                || provider
                    .name
                    .as_ref()
                    .is_some_and(|name| name.trim().is_empty() || name.len() > 80)
                || provider.wit_version != PROVIDER_WIT_VERSION
                || provider.capabilities.is_empty()
                || provider.platform.as_deref().is_some_and(|platform| {
                    platform.is_empty()
                        || platform.len() > 32
                        || !platform.bytes().all(|byte| {
                            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                        })
                })
            {
                return Err(ManifestError::InvalidProvider);
            }
            let world =
                ProviderWorld::parse(&provider.world).ok_or(ManifestError::InvalidProvider)?;
            let capabilities = provider
                .capabilities
                .iter()
                .copied()
                .collect::<BTreeSet<_>>();
            if capabilities.len() != provider.capabilities.len()
                || capabilities
                    .iter()
                    .any(|capability| !requested.contains(&capability.permission()))
            {
                return Err(ManifestError::InvalidProvider);
            }
            let requests_storage = requested.contains(&PluginPermission::PluginStorage);
            let requests_network = requested.contains(&PluginPermission::Network);
            let has_account = capabilities.contains(&ProviderCapability::Account);
            if world.has_storage() != requests_storage
                || world.has_network() != requests_network
                || world.has_credentials() != has_account
                || world.has_local_files() != capabilities.contains(&ProviderCapability::LocalFiles)
            {
                return Err(ManifestError::InvalidProvider);
            }
        }
        let declared_provider_ids = self
            .provider_declarations()
            .into_iter()
            .map(|provider| provider.id.as_str())
            .collect::<BTreeSet<_>>();
        let mut federation_ids = BTreeSet::new();
        for federation in &self.federations {
            if !is_plugin_id(&federation.id)
                || provider_ids.contains(federation.id.as_str())
                || !federation_ids.insert(federation.id.as_str())
                || federation
                    .name
                    .as_ref()
                    .is_some_and(|name| name.trim().is_empty() || name.len() > 80)
                || federation.members.is_empty()
                || federation
                    .members
                    .iter()
                    .any(|member| !declared_provider_ids.contains(member.as_str()))
            {
                return Err(ManifestError::InvalidProvider);
            }
        }
        Ok(())
    }

    /// Structural parse succeeds for incompatible engines/API so the package can
    /// stay installed-but-disabled with an explanation. Activation still refuses.
    pub fn compatibility_issue(&self) -> Option<String> {
        self.compatibility_issue_for(APP_VERSION)
    }

    pub(crate) fn compatibility_issue_for(&self, app_version: &str) -> Option<String> {
        if !api_supported(self.api_version) {
            return Some("this plugin API version is not supported".into());
        }
        if let Some(engine) = &self.engines.yaqmc {
            if !engine_matches(engine, app_version) {
                return Some(ENGINE_MISMATCH.into());
            }
        }
        if !self.platforms.is_empty() {
            let current = current_platform();
            if !self
                .platforms
                .iter()
                .any(|platform| platform.eq_ignore_ascii_case(current))
            {
                return Some(format!("this plugin does not support {current}"));
            }
        }
        None
    }

    #[allow(dead_code)]
    pub fn requested_permissions(&self) -> BTreeSet<PluginPermission> {
        self.requested_permission_keys()
            .into_iter()
            .filter_map(|key| {
                parse_permission(&key)
                    .ok()
                    .map(|(permission, _)| permission)
            })
            .collect()
    }

    pub fn requested_permission_keys(&self) -> Vec<String> {
        let mut keys = BTreeSet::new();
        for permission in &self.permissions {
            if let Ok((parsed, origin)) = parse_permission(permission) {
                if let Some(origin) = origin {
                    keys.insert(format!("network:{origin}"));
                } else {
                    keys.insert(parsed.as_str().to_owned());
                }
            }
        }
        if !self.entrypoints.styles.is_empty() {
            keys.insert(PluginPermission::StyleRegister.as_str().to_owned());
        }
        if !self.entrypoints.scenes.is_empty() {
            keys.insert(PluginPermission::SceneRegister.as_str().to_owned());
        }
        keys.into_iter().collect()
    }
}

pub fn is_plugin_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() < 3 || bytes.len() > 128 || !value.contains('.') {
        return false;
    }
    let mut last_dot = false;
    for (index, ch) in value.chars().enumerate() {
        match ch {
            'a'..='z' | '0'..='9' => last_dot = false,
            '-' if index > 0 && !last_dot => {}
            '.' if index > 0 && !last_dot => last_dot = true,
            _ => return false,
        }
    }
    !last_dot
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

pub fn parse_semver(value: &str) -> Option<SemVer> {
    let core = value.split('-').next().unwrap_or(value).split('+').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
    })
}

pub fn engine_matches(requirement: &str, installed: &str) -> bool {
    let installed = parse_semver(installed);
    let Some(installed) = installed else {
        return false;
    };
    let requirement = requirement.trim();
    if let Some(min) = requirement.strip_prefix(">=") {
        return parse_semver(min.trim()).is_some_and(|min| installed >= min);
    }
    if let Some(exact) = requirement.strip_prefix('=') {
        return parse_semver(exact.trim()).is_some_and(|exact| installed == exact);
    }
    parse_semver(requirement).is_some_and(|exact| installed == exact)
}

fn validate_entrypoints(entrypoints: &PluginEntrypoints) -> Result<(), ManifestError> {
    let mut seen = BTreeSet::new();
    for path in entrypoints
        .styles
        .iter()
        .chain(entrypoints.scenes.iter())
        .chain(entrypoints.script.iter())
        .chain(entrypoints.component.iter())
    {
        if !is_safe_package_path(path) || !seen.insert(path.replace('\\', "/")) {
            return Err(ManifestError::MalformedEntrypoint);
        }
    }
    if let Some(script) = &entrypoints.script {
        if !script.ends_with(".js") {
            return Err(ManifestError::MalformedEntrypoint);
        }
    }
    if let Some(component) = &entrypoints.component {
        if !component.ends_with(".wasm") {
            return Err(ManifestError::MalformedEntrypoint);
        }
    }
    for style in &entrypoints.styles {
        if !style.ends_with(".css") {
            return Err(ManifestError::MalformedEntrypoint);
        }
    }
    for scene in &entrypoints.scenes {
        if !scene.ends_with(".json") && !scene.ends_with(".scene.json") {
            return Err(ManifestError::MalformedEntrypoint);
        }
    }
    Ok(())
}

pub fn is_safe_package_path(path: &str) -> bool {
    if path.is_empty() || path.len() > 240 || path.contains('\0') || path.contains(':') {
        return false;
    }
    let normalized = path.replace('\\', "/");
    if normalized.starts_with('/') || normalized.starts_with("./") {
        return false;
    }
    let mut parts = 0;
    for component in normalized.split('/') {
        if component.is_empty()
            || component == "."
            || component == ".."
            || component.starts_with('.')
        {
            return false;
        }
        parts += 1;
        if parts > 8 {
            return false;
        }
    }
    true
}

pub fn current_platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "android") {
        // Android is `target_os = "android"`, never `linux`; unknown targets stay incompatible.
        "android"
    } else {
        "unknown"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn local_file_worlds_require_the_exact_sensitive_capability() {
        for (world, storage, network) in [
            ("provider-local-files", false, false),
            ("provider-local-files-storage", true, false),
            ("provider-local-files-network", false, true),
            ("provider-local-files-network-storage", true, true),
        ] {
            let mut value: serde_json::Value =
                serde_json::from_str(&valid_provider_json()).unwrap();
            value["provider"]["world"] = json!(world);
            value["provider"]["capabilities"] = json!(["provider.catalog", "provider.localFiles"]);
            let mut permissions = vec!["provider.catalog", "provider.localFiles"];
            if storage {
                permissions.push("plugin.storage");
            }
            if network {
                permissions.push("network:https://example.com");
            }
            value["permissions"] = json!(permissions);
            assert!(
                PluginManifest::parse(&serde_json::to_vec(&value).unwrap()).is_ok(),
                "{world}"
            );
            value["provider"]["capabilities"] = json!(["provider.catalog"]);
            assert!(PluginManifest::parse(&serde_json::to_vec(&value).unwrap()).is_err());
            value["provider"]["capabilities"] = json!(["provider.catalog", "provider.localFiles"]);
            value["provider"]["world"] = json!("provider");
            assert!(PluginManifest::parse(&serde_json::to_vec(&value).unwrap()).is_err());
        }
        assert!(PluginPermission::ProviderLocalFiles.sensitive());
    }

    #[test]
    fn v5_files_use_the_worker_shape_and_do_not_extend_provider_permissions() {
        let source = valid_json().replace("\"apiVersion\": 1", "\"apiVersion\": 5").replace(
            r#""entrypoints": { "styles": ["styles/main.css"] }"#,
            r#""entrypoints": { "script": "main.js" }, "permissions": ["files.read", "files.write"]"#,
        );
        let manifest = PluginManifest::parse(source.as_bytes()).unwrap();
        assert!(manifest.compatibility_issue().is_none());
        assert!(PluginManifest::parse(
            source
                .replace("\"apiVersion\": 5", "\"apiVersion\": 4")
                .as_bytes()
        )
        .is_err());
        assert!(PluginManifest::parse(
            source
                .replace("\"apiVersion\": 5", "\"apiVersion\": 3")
                .as_bytes()
        )
        .is_err());
    }

    #[test]
    fn song_badges_require_permission_and_bounded_plain_text_declarations() {
        let mut value: serde_json::Value = serde_json::from_str(&valid_provider_json()).unwrap();
        let badge = serde_json::json!({
            "id": "catalog", "providerIds": ["provider.example"],
            "label": "Example", "labels": {"zh-CN": "示例"}, "color": "#123abc"
        });
        value["songBadges"] = serde_json::json!([badge]);
        assert!(PluginManifest::parse(&serde_json::to_vec(&value).unwrap()).is_err());
        value["permissions"]
            .as_array_mut()
            .unwrap()
            .push("ui.songBadges".into());
        assert!(PluginManifest::parse(&serde_json::to_vec(&value).unwrap()).is_ok());
        for invalid in [
            serde_json::json!({"color": "url(https://invalid.test)"}),
            serde_json::json!({"label": "bad\nlabel"}),
            serde_json::json!({"label": "x".repeat(49)}),
            serde_json::json!({"providerIds": []}),
            serde_json::json!({"providerIds": ["*"]}),
            serde_json::json!({"labels": {"en-US": ""}}),
        ] {
            let mut changed = value.clone();
            changed["songBadges"][0]
                .as_object_mut()
                .unwrap()
                .extend(invalid.as_object().unwrap().clone());
            assert!(PluginManifest::parse(&serde_json::to_vec(&changed).unwrap()).is_err());
        }
        value["songBadges"] = serde_json::json!([badge.clone(), badge]);
        assert!(PluginManifest::parse(&serde_json::to_vec(&value).unwrap()).is_err());
    }

    fn valid_json() -> String {
        r#"{
            "manifestVersion": 1,
            "id": "dev.example.sakura",
            "name": "Sakura",
            "version": "1.0.0",
            "apiVersion": 1,
            "entrypoints": { "styles": ["styles/main.css"] }
        }"#
        .to_owned()
    }

    fn valid_provider_json() -> String {
        r#"{
            "manifestVersion": 2,
            "id": "dev.example.catalog",
            "name": "Example catalog",
            "version": "1.0.0",
            "apiVersion": 3,
            "entrypoints": { "component": "component/provider.wasm" },
            "provider": {
                "id": "dev.example.catalog",
                "witVersion": "0.1.0",
                "world": "provider",
                "capabilities": ["provider.catalog"]
            },
            "permissions": ["provider.catalog"]
        }"#
        .to_owned()
    }

    #[test]
    fn parses_a_valid_compositional_manifest() {
        let manifest = PluginManifest::parse(valid_json().as_bytes()).expect("valid");
        assert_eq!(manifest.id, "dev.example.sakura");
        assert!(manifest
            .requested_permissions()
            .contains(&PluginPermission::StyleRegister));
    }

    #[test]
    fn rejects_invalid_ids_and_semver() {
        assert!(!is_plugin_id("Sakura"));
        assert!(!is_plugin_id("local"));
        assert!(is_plugin_id("dev.example.plugin"));
        assert!(parse_semver("1.2.3-local").is_some());
        assert!(parse_semver("01").is_none());
        let mut json = valid_json().replace("dev.example.sakura", "not an id");
        assert_eq!(
            PluginManifest::parse(json.as_bytes()).unwrap_err(),
            ManifestError::InvalidId
        );
        json = valid_json().replace("1.0.0", "v1");
        assert_eq!(
            PluginManifest::parse(json.as_bytes()).unwrap_err(),
            ManifestError::InvalidVersion
        );
    }

    #[test]
    fn rejects_path_escape_and_marks_unsupported_api_incompatible() {
        let json = valid_json().replace("\"apiVersion\": 1", "\"apiVersion\": 99");
        let manifest = PluginManifest::parse(json.as_bytes()).expect("structurally valid");
        assert_eq!(
            manifest.compatibility_issue().as_deref(),
            Some("this plugin API version is not supported")
        );
        let v2 = valid_json().replace("\"apiVersion\": 1", "\"apiVersion\": 2");
        assert!(PluginManifest::parse(v2.as_bytes())
            .expect("v2")
            .compatibility_issue()
            .is_none());
        let json = valid_json().replace("styles/main.css", "../main.css");
        assert_eq!(
            PluginManifest::parse(json.as_bytes()).unwrap_err(),
            ManifestError::MalformedEntrypoint
        );
    }

    #[test]
    fn api_v4_is_compositional_and_gates_page_permissions_by_version() {
        let v4 = valid_json()
            .replace("\"apiVersion\": 1", "\"apiVersion\": 4")
            .replace(
                r#""entrypoints": { "styles": ["styles/main.css"] }"#,
                r#""entrypoints": { "script": "dist/main.js" },
                   "permissions": ["track.read", "ui.sidebar", "ui.pages", "ui.navigation", "ui.layout"]"#,
            );
        let manifest = PluginManifest::parse(v4.as_bytes()).expect("v4 compositional manifest");
        assert!(manifest.compatibility_issue().is_none());
        assert!(manifest
            .requested_permissions()
            .contains(&PluginPermission::UiPages));

        let v2_pages = v4.replace("\"apiVersion\": 4", "\"apiVersion\": 2");
        assert_eq!(
            PluginManifest::parse(v2_pages.as_bytes()).unwrap_err(),
            ManifestError::UnknownPermission
        );

        // A Provider Component cannot move to v4: its provider.* permissions are v3-only...
        let provider_v4 = valid_provider_json().replace("\"apiVersion\": 3", "\"apiVersion\": 4");
        assert_eq!(
            PluginManifest::parse(provider_v4.as_bytes()).unwrap_err(),
            ManifestError::UnknownPermission
        );
        // ...and even without them the manifest v2 component shape requires API v3.
        let bare_provider_v4 = provider_v4.replace(
            r#""permissions": ["provider.catalog"]"#,
            r#""permissions": []"#,
        );
        assert_eq!(
            PluginManifest::parse(bare_provider_v4.as_bytes()).unwrap_err(),
            ManifestError::ManifestApiMismatch
        );
    }

    #[test]
    fn platform_list_matches_only_the_current_target() {
        let current = current_platform();
        assert_ne!(current, "unknown", "every shipped target has a platform id");
        let with = |platforms: &str| {
            valid_json().replace(
                "\"apiVersion\": 1",
                &format!("\"apiVersion\": 1, \"platforms\": [{platforms}]"),
            )
        };
        let own = PluginManifest::parse(with(&format!("\"{current}\"")).as_bytes()).unwrap();
        assert!(own.compatibility_issue().is_none());
        // `unknown` is never treated as a wildcard and desktop ids never match Android.
        let other = if current == "android" {
            "\"linux\", \"unknown\""
        } else {
            "\"android\", \"unknown\""
        };
        let foreign = PluginManifest::parse(with(other).as_bytes()).unwrap();
        assert_eq!(
            foreign.compatibility_issue(),
            Some(format!("this plugin does not support {current}"))
        );
    }

    #[test]
    fn future_api_permissions_install_as_incompatible_instead_of_malformed() {
        let future = valid_json()
            .replace(
                "\"apiVersion\": 1",
                &format!("\"apiVersion\": {}", CURRENT_API_VERSION + 1),
            )
            .replace(
                r#""entrypoints": { "styles": ["styles/main.css"] }"#,
                r#""entrypoints": { "script": "dist/main.js" },
                   "permissions": ["ui.pages", "ui.someFutureSlot"]"#,
            );
        let manifest = PluginManifest::parse(future.as_bytes()).expect("structurally valid");
        assert_eq!(
            manifest.compatibility_issue().as_deref(),
            Some("this plugin API version is not supported")
        );
        let zero = valid_json().replace("\"apiVersion\": 1", "\"apiVersion\": 0");
        assert!(PluginManifest::parse(zero.as_bytes())
            .expect("structurally valid")
            .compatibility_issue()
            .is_some());
        // A supported API still rejects permissions it does not define.
        let unknown = future.replace(
            &format!("\"apiVersion\": {}", CURRENT_API_VERSION + 1),
            &format!("\"apiVersion\": {CURRENT_API_VERSION}"),
        );
        assert_eq!(
            PluginManifest::parse(unknown.as_bytes()).unwrap_err(),
            ManifestError::UnknownPermission
        );
    }

    #[test]
    fn engine_requirement_accepts_current_app() {
        assert!(engine_matches(">=0.1.0", "0.1.0"));
        assert!(!engine_matches(">=9.0.0", "0.1.0"));
    }

    #[test]
    fn provider_v3_requires_a_component_matching_permissions_and_frozen_wit() {
        let manifest = PluginManifest::parse(valid_provider_json().as_bytes()).expect("v3");
        assert_eq!(manifest.manifest_version, 2);
        assert_eq!(manifest.api_version, 3);
        assert_eq!(
            manifest.provider.as_ref().expect("provider").capabilities,
            vec![ProviderCapability::Catalog]
        );
        assert!(api_supported(3));

        let missing_permission = valid_provider_json().replace(
            r#""permissions": ["provider.catalog"]"#,
            r#""permissions": []"#,
        );
        assert_eq!(
            PluginManifest::parse(missing_permission.as_bytes()).unwrap_err(),
            ManifestError::InvalidProvider
        );
        let wrong_wit = valid_provider_json().replace("0.1.0", "0.2.0");
        assert_eq!(
            PluginManifest::parse(wrong_wit.as_bytes()).unwrap_err(),
            ManifestError::InvalidProvider
        );
    }

    #[test]
    fn provider_world_imports_exactly_match_granted_host_authority() {
        let mut value: serde_json::Value =
            serde_json::from_str(&valid_provider_json()).expect("fixture json");
        value["provider"]["world"] = serde_json::json!("provider-network-storage");
        value["permissions"] = serde_json::json!([
            "provider.catalog",
            "plugin.storage",
            "network:https://api.example.com"
        ]);
        let manifest =
            PluginManifest::parse(serde_json::to_vec(&value).expect("encode").as_slice())
                .expect("network and storage world");
        let world =
            ProviderWorld::parse(&manifest.provider.expect("provider").world).expect("known world");
        assert!(world.has_network());
        assert!(world.has_storage());
        assert!(!world.has_credentials());

        value["permissions"] = serde_json::json!(["provider.catalog", "plugin.storage"]);
        assert_eq!(
            PluginManifest::parse(serde_json::to_vec(&value).unwrap().as_slice()).unwrap_err(),
            ManifestError::InvalidProvider
        );
        value["provider"]["world"] = serde_json::json!("provider-unknown");
        assert_eq!(
            PluginManifest::parse(serde_json::to_vec(&value).unwrap().as_slice()).unwrap_err(),
            ManifestError::InvalidProvider
        );
    }

    #[test]
    fn credential_imports_are_exclusive_to_account_capability() {
        let mut value: serde_json::Value =
            serde_json::from_str(&valid_provider_json()).expect("fixture json");
        value["provider"]["world"] = serde_json::json!("provider-account");
        value["provider"]["capabilities"] =
            serde_json::json!(["provider.catalog", "provider.account"]);
        value["permissions"] = serde_json::json!([
            "provider.catalog",
            "provider.account",
            "plugin.storage",
            "network:https://accounts.example.com"
        ]);
        PluginManifest::parse(serde_json::to_vec(&value).unwrap().as_slice())
            .expect("account world");

        value["provider"]["capabilities"] = serde_json::json!(["provider.catalog"]);
        assert_eq!(
            PluginManifest::parse(serde_json::to_vec(&value).unwrap().as_slice()).unwrap_err(),
            ManifestError::InvalidProvider
        );
    }

    #[test]
    fn legacy_and_component_runtime_shapes_cannot_be_mixed() {
        let legacy_api_three = valid_json().replace("\"apiVersion\": 1", "\"apiVersion\": 3");
        assert_eq!(
            PluginManifest::parse(legacy_api_three.as_bytes()).unwrap_err(),
            ManifestError::ManifestApiMismatch
        );
        let component_script = valid_provider_json().replace(
            r#""component": "component/provider.wasm""#,
            r#""component": "component/provider.wasm", "script": "dist/main.js""#,
        );
        assert_eq!(
            PluginManifest::parse(component_script.as_bytes()).unwrap_err(),
            ManifestError::ManifestApiMismatch
        );
        let legacy_provider_permission = valid_json().replace(
            r#""entrypoints": { "styles": ["styles/main.css"] }"#,
            r#""entrypoints": { "styles": ["styles/main.css"] }, "permissions": ["provider.catalog"]"#,
        );
        assert_eq!(
            PluginManifest::parse(legacy_provider_permission.as_bytes()).unwrap_err(),
            ManifestError::UnknownPermission
        );
    }
}
