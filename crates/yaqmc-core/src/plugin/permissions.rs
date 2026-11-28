use std::net::IpAddr;
use std::str::FromStr;
use thiserror::Error;

pub const LOCAL_BACKEND_ORIGIN: &str = "http://127.0.0.1:43821";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PluginPermission {
    TrackRead,
    TrackDownload,
    LyricsRead,
    PlayerRead,
    PlayerControl,
    ThemeRead,
    PluginStorage,
    SceneRegister,
    StyleRegister,
    UiContextMenu,
    UiPlayerBar,
    UiSidebar,
    UiNotify,
    UiSongBadges,
    UiPages,
    UiNavigation,
    UiLayout,
    UiLyrics,
    FilesRead,
    FilesWrite,
    ProviderLocalFiles,
    ShortcutsRegister,
    PlaylistsRead,
    PlaylistsWrite,
    Network,
    ProviderCatalog,
    ProviderPlayback,
    ProviderRecommendation,
    ProviderLyrics,
    ProviderComments,
    ProviderAccount,
}

pub const V1_PERMISSIONS: &[PluginPermission] = &[
    PluginPermission::TrackRead,
    PluginPermission::LyricsRead,
    PluginPermission::PlayerRead,
    PluginPermission::PlayerControl,
    PluginPermission::ThemeRead,
    PluginPermission::PluginStorage,
    PluginPermission::SceneRegister,
    PluginPermission::StyleRegister,
];

pub const V2_PERMISSIONS: &[PluginPermission] = &[
    PluginPermission::UiSongBadges,
    PluginPermission::UiContextMenu,
    PluginPermission::UiPlayerBar,
    PluginPermission::UiSidebar,
    PluginPermission::UiNotify,
    PluginPermission::Network,
];

/// API v4 extends the compositional (manifest v1) shape: plugin pages, navigation entries for
/// those pages, and host-defined layout knobs. Provider Components (API v3) cannot request them.
pub const V4_PERMISSIONS: &[PluginPermission] = &[
    PluginPermission::UiPages,
    PluginPermission::UiNavigation,
    PluginPermission::UiLayout,
    PluginPermission::UiLyrics,
];

/// API v5 keeps the v4 worker surface and adds native user-selected file capabilities.
pub const V5_PERMISSIONS: &[PluginPermission] =
    &[PluginPermission::FilesRead, PluginPermission::FilesWrite];

pub const V3_PERMISSIONS: &[PluginPermission] = &[
    PluginPermission::ProviderLocalFiles,
    PluginPermission::UiSongBadges,
    PluginPermission::PluginStorage,
    PluginPermission::Network,
    PluginPermission::ProviderCatalog,
    PluginPermission::ProviderPlayback,
    PluginPermission::ProviderRecommendation,
    PluginPermission::ProviderLyrics,
    PluginPermission::ProviderComments,
    PluginPermission::ProviderAccount,
];

pub const V6_PERMISSIONS: &[PluginPermission] = &[
    PluginPermission::TrackDownload,
    PluginPermission::ShortcutsRegister,
    PluginPermission::PlaylistsRead,
    PluginPermission::PlaylistsWrite,
];

const RESERVED: &[&str] = &[
    "network",
    "filesystem",
    "account",
    "native",
    "shell",
    "network.fetch",
    "filesystem.read",
    "account.credentials",
];

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PermissionError {
    #[error("the permission is reserved and unavailable")]
    Reserved,
    #[error("the permission format is unknown")]
    Unknown,
}

impl PluginPermission {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TrackRead => "track.read",
            Self::TrackDownload => "track.download",
            Self::LyricsRead => "lyrics.read",
            Self::PlayerRead => "player.read",
            Self::PlayerControl => "player.control",
            Self::ThemeRead => "theme.read",
            Self::PluginStorage => "plugin.storage",
            Self::SceneRegister => "scene.register",
            Self::StyleRegister => "style.register",
            Self::UiContextMenu => "ui.contextMenu",
            Self::UiPlayerBar => "ui.playerBar",
            Self::UiSidebar => "ui.sidebar",
            Self::UiNotify => "ui.notify",
            Self::UiSongBadges => "ui.songBadges",
            Self::UiPages => "ui.pages",
            Self::UiNavigation => "ui.navigation",
            Self::UiLayout => "ui.layout",
            Self::UiLyrics => "ui.lyrics",
            Self::FilesRead => "files.read",
            Self::FilesWrite => "files.write",
            Self::ProviderLocalFiles => "provider.localFiles",
            Self::ShortcutsRegister => "shortcuts.register",
            Self::PlaylistsRead => "playlists.read",
            Self::PlaylistsWrite => "playlists.write",
            Self::Network => "network",
            Self::ProviderCatalog => "provider.catalog",
            Self::ProviderPlayback => "provider.playback",
            Self::ProviderRecommendation => "provider.recommendation",
            Self::ProviderLyrics => "provider.lyrics",
            Self::ProviderComments => "provider.comments",
            Self::ProviderAccount => "provider.account",
        }
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::TrackRead => "Read current track",
            Self::TrackDownload => "Download the current track when permitted by its provider",
            Self::LyricsRead => "Read lyrics",
            Self::PlayerRead => "Read playback state",
            Self::PlayerControl => "Control playback",
            Self::ThemeRead => "Read theme",
            Self::PluginStorage => "Private plugin storage",
            Self::SceneRegister => "Register lyrics scenes",
            Self::StyleRegister => "Register styles",
            Self::UiContextMenu => "Add track context-menu actions",
            Self::UiPlayerBar => "Add Player Bar actions",
            Self::UiSidebar => "Add sidebar commands",
            Self::UiNotify => "Show notifications",
            Self::UiSongBadges => "Display plugin-defined song badges",
            Self::UiPages => "Add plugin pages",
            Self::UiNavigation => "Add navigation entries for its pages",
            Self::UiLayout => "Rearrange supported YAQMC page sections",
            Self::UiLyrics => "Add lyrics toolbar actions and window buttons",
            Self::FilesRead => "Read files and folders selected by the user",
            Self::FilesWrite => "Modify and delete files in user-selected locations",
            Self::ProviderLocalFiles => "Read and play audio from user-selected folders",
            Self::ShortcutsRegister => "Register application shortcuts for this plugin",
            Self::PlaylistsRead => "Read this plugin's local playlists",
            Self::PlaylistsWrite => "Manage this plugin's local playlists",
            Self::Network => "Scoped HTTPS network access",
            Self::ProviderCatalog => "Provide catalog and discovery data",
            Self::ProviderPlayback => "Resolve playable sources",
            Self::ProviderRecommendation => "Provide recommendations",
            Self::ProviderLyrics => "Provide lyrics",
            Self::ProviderComments => "Provide song comments",
            Self::ProviderAccount => "Manage this provider instance account",
        }
    }

    #[allow(dead_code)]
    pub fn sensitive(self) -> bool {
        matches!(
            self,
            Self::PlayerControl
                | Self::TrackDownload
                | Self::Network
                | Self::ProviderPlayback
                | Self::ProviderAccount
                | Self::FilesRead
                | Self::FilesWrite
                | Self::ProviderLocalFiles
                | Self::PlaylistsWrite
        )
    }
}

impl FromStr for PluginPermission {
    type Err = PermissionError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_permission(value).map(|(permission, _)| permission)
    }
}

pub fn parse_permission(
    value: &str,
) -> Result<(PluginPermission, Option<String>), PermissionError> {
    if let Some(origin) = value.strip_prefix("network:") {
        let origin = parse_network_origin(origin)?;
        return Ok((PluginPermission::Network, Some(origin)));
    }
    if RESERVED
        .iter()
        .any(|reserved| *reserved == value || value.starts_with(&format!("{reserved}.")))
    {
        return Err(PermissionError::Reserved);
    }
    for permission in V1_PERMISSIONS
        .iter()
        .chain(V2_PERMISSIONS.iter())
        .chain(V3_PERMISSIONS.iter())
        .chain(V4_PERMISSIONS.iter())
        .chain(V5_PERMISSIONS.iter())
        .chain(V6_PERMISSIONS.iter())
    {
        if permission.as_str() == value {
            return Ok((*permission, None));
        }
    }
    Err(PermissionError::Unknown)
}

fn parse_network_origin(value: &str) -> Result<String, PermissionError> {
    if value == LOCAL_BACKEND_ORIGIN {
        return Ok(LOCAL_BACKEND_ORIGIN.to_owned());
    }
    parse_https_origin(value)
}

pub fn permission_allowed_for_api(permission: PluginPermission, api_version: u32) -> bool {
    match api_version {
        1 => V1_PERMISSIONS.contains(&permission),
        2 => V1_PERMISSIONS.contains(&permission) || V2_PERMISSIONS.contains(&permission),
        3 => V3_PERMISSIONS.contains(&permission),
        4 => {
            V1_PERMISSIONS.contains(&permission)
                || V2_PERMISSIONS.contains(&permission)
                || V4_PERMISSIONS.contains(&permission)
        }
        5 => permission_allowed_for_api(permission, 4) || V5_PERMISSIONS.contains(&permission),
        6 => permission_allowed_for_api(permission, 5) || V6_PERMISSIONS.contains(&permission),
        _ => false,
    }
}

pub fn parse_https_origin(value: &str) -> Result<String, PermissionError> {
    let rest = value
        .strip_prefix("https://")
        .ok_or(PermissionError::Unknown)?;
    if rest.is_empty()
        || rest.contains('/')
        || rest.contains('?')
        || rest.contains('#')
        || rest.contains('@')
        || rest.contains('*')
        || rest.contains('\\')
    {
        return Err(PermissionError::Unknown);
    }
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => {
            let port: u16 = port.parse().map_err(|_| PermissionError::Unknown)?;
            (host, Some(port))
        }
        _ => (rest, None),
    };
    let host = host.to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") {
        return Err(PermissionError::Unknown);
    }
    if host.parse::<IpAddr>().is_ok() {
        return Err(PermissionError::Unknown);
    }
    if !is_dns_hostname(&host) {
        return Err(PermissionError::Unknown);
    }
    Ok(match port {
        None | Some(443) => format!("https://{host}"),
        Some(port) => format!("https://{host}:{port}"),
    })
}

pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(value) => {
            value.is_loopback()
                || value.is_private()
                || value.is_link_local()
                || value.is_unspecified()
                || value.is_broadcast()
                || value.octets()[0] == 0
                || (value.octets()[0] == 169 && value.octets()[1] == 254)
                || value.octets()[0] >= 224
        }
        IpAddr::V6(value) => {
            value.is_loopback()
                || value.is_unique_local()
                || value.is_unicast_link_local()
                || value.is_unspecified()
                || value.is_multicast()
                || value
                    .to_ipv4_mapped()
                    .is_some_and(|mapped| is_blocked_ip(IpAddr::V4(mapped)))
        }
    }
}

fn is_dns_hostname(host: &str) -> bool {
    if host.len() < 4
        || host.len() > 253
        || !host.contains('.')
        || host.starts_with('.')
        || host.ends_with('.')
    {
        return false;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_v6_permissions_are_not_granted_to_previous_versions() {
        for permission in V6_PERMISSIONS {
            assert_eq!(
                parse_permission(permission.as_str()).unwrap().0,
                *permission
            );
            for version in 1..6 {
                assert!(!permission_allowed_for_api(*permission, version));
            }
            assert!(permission_allowed_for_api(*permission, 6));
        }
        assert!(PluginPermission::PlaylistsWrite.sensitive());
        assert!(PluginPermission::TrackDownload.sensitive());
    }

    #[test]
    fn file_permissions_require_v5_and_are_sensitive() {
        for (name, permission) in [
            ("files.read", PluginPermission::FilesRead),
            ("files.write", PluginPermission::FilesWrite),
        ] {
            assert_eq!(parse_permission(name).unwrap(), (permission, None));
            assert!(permission_allowed_for_api(permission, 5));
            assert!(permission_allowed_for_api(permission, 6));
            assert!(permission.sensitive());
            for version in [1, 2, 3, 4, 7] {
                assert!(!permission_allowed_for_api(permission, version));
            }
        }
        assert!(parse_permission("filesystem.read").is_err());
    }

    #[test]
    fn v1_permissions_parse_and_reserved_are_denied() {
        assert_eq!(
            parse_permission("player.control").unwrap(),
            (PluginPermission::PlayerControl, None)
        );
        assert_eq!(parse_permission("network"), Err(PermissionError::Reserved));
        assert_eq!(
            parse_permission("filesystem.read"),
            Err(PermissionError::Reserved)
        );
        assert_eq!(parse_permission("eval"), Err(PermissionError::Unknown));
        assert_eq!(PluginPermission::TrackRead.label(), "Read current track");
        assert!(PluginPermission::PlayerControl.sensitive());
        assert!(PluginPermission::Network.sensitive());
    }

    #[test]
    fn scoped_https_origins_parse_and_wildcards_are_rejected() {
        assert_eq!(
            parse_permission("network:https://api.example.com").unwrap(),
            (
                PluginPermission::Network,
                Some("https://api.example.com".into())
            )
        );
        assert_eq!(
            parse_permission("network:https://api.example.com:8443")
                .unwrap()
                .1,
            Some("https://api.example.com:8443".into())
        );
        assert!(parse_permission("network:*").is_err());
        assert!(parse_permission("network:https://*").is_err());
        assert!(parse_permission("network:https://*.example.com").is_err());
        assert!(parse_permission("network:https://127.0.0.1").is_err());
        assert!(parse_permission("network:https://localhost").is_err());
        assert!(parse_permission("network:http://api.example.com").is_err());
        assert!(parse_permission("network:https://api.example.com/path").is_err());
        assert!(is_blocked_ip("127.0.0.1".parse().unwrap()));
        assert!(is_blocked_ip("10.0.0.1".parse().unwrap()));
        assert!(is_blocked_ip("169.254.169.254".parse().unwrap()));
        assert!(!is_blocked_ip("1.1.1.1".parse().unwrap()));
    }

    #[test]
    fn only_the_declared_loopback_backend_origin_is_allowed() {
        assert_eq!(
            parse_permission("network:http://127.0.0.1:43821").unwrap(),
            (
                PluginPermission::Network,
                Some(LOCAL_BACKEND_ORIGIN.to_owned())
            )
        );
        assert!(parse_permission("network:http://127.0.0.1").is_err());
        assert!(parse_permission("network:http://127.0.0.1:43822").is_err());
        assert!(parse_permission("network:http://localhost:43821").is_err());
        assert!(parse_permission("network:http://10.0.0.1:43821").is_err());
        assert!(parse_permission("network:http://127.0.0.2:43821").is_err());
    }

    #[test]
    fn provider_capabilities_are_v3_only_and_sensitive_where_required() {
        assert_eq!(
            parse_permission("provider.catalog").unwrap(),
            (PluginPermission::ProviderCatalog, None)
        );
        assert!(permission_allowed_for_api(
            PluginPermission::ProviderCatalog,
            3
        ));
        assert!(!permission_allowed_for_api(
            PluginPermission::ProviderCatalog,
            2
        ));
        assert!(PluginPermission::ProviderPlayback.sensitive());
        assert!(PluginPermission::ProviderAccount.sensitive());
        assert!(!PluginPermission::ProviderCatalog.sensitive());
    }

    #[test]
    fn page_permissions_are_v4_only_and_v4_keeps_the_v2_surface() {
        for (name, permission) in [
            ("ui.pages", PluginPermission::UiPages),
            ("ui.navigation", PluginPermission::UiNavigation),
            ("ui.layout", PluginPermission::UiLayout),
            ("ui.lyrics", PluginPermission::UiLyrics),
        ] {
            assert_eq!(parse_permission(name).unwrap(), (permission, None));
            assert!(permission_allowed_for_api(permission, 4));
            assert!(permission_allowed_for_api(permission, 5));
            for older in [1, 2, 3, 7] {
                assert!(!permission_allowed_for_api(permission, older));
            }
            assert!(!permission.sensitive());
        }
        for carried in [
            PluginPermission::TrackRead,
            PluginPermission::UiSidebar,
            PluginPermission::Network,
        ] {
            assert!(permission_allowed_for_api(carried, 4));
        }
        assert!(!permission_allowed_for_api(
            PluginPermission::ProviderCatalog,
            4
        ));
        assert_eq!(
            parse_permission("ui.pages.raw"),
            Err(PermissionError::Unknown)
        );
    }
}
