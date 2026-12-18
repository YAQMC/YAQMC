//! Stable player and lyric values shared by Core and providers.

use crate::playback::{AudioFormatInfo, AudioQuality};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtworkVariant {
    pub src: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Artwork {
    pub src: String,
    pub alt: String,
    pub dominant_color: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<ArtworkVariant>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ArtistSummary {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct AlbumSummary {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTrackReference {
    pub provider_id: String,
    /// Original catalog member when the host wraps a song in a federation.
    /// Display metadata only; playback continues to use provider_id/track_id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_provider_id: Option<String>,
    #[serde(default = "crate::profile::default_profile_id")]
    pub profile_id: String,
    pub track_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numeric_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum PlaybackCapability {
    Full,
    Preview {
        #[serde(rename = "startMs")]
        start_ms: u64,
        #[serde(rename = "endMs")]
        end_ms: u64,
    },
    Unavailable {
        reason: String,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum SongAvailability {
    Available,
    Unavailable {
        reason: String,
    },
    EntitlementRequired {
        #[serde(rename = "requiredTier")]
        required_tier: String,
    },
}

impl SongAvailability {
    #[doc(hidden)]
    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available | Self::EntitlementRequired { .. })
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Song {
    pub id: String,
    pub title: String,
    /// Optional provider-supplied context label (for example an original-song
    /// credit on a search result). Display metadata only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// Search results may mark this track as the original version (原唱).
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_original: bool,
    pub artists: Vec<ArtistSummary>,
    pub album: AlbumSummary,
    pub artwork: Artwork,
    pub duration_ms: u64,
    pub track_number: u32,
    pub is_favorite: bool,
    pub quality: AudioQuality,
    pub availability: SongAvailability,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio_formats: Vec<AudioFormatInfo>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unavailable_qualities: Vec<AudioQuality>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playback_capability: Option<PlaybackCapability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<ProviderTrackReference>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ShareEntityKind {
    Song,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareTarget {
    pub provider_id: String,
    #[serde(default = "crate::profile::default_profile_id")]
    pub profile_id: String,
    pub entity_kind: ShareEntityKind,
    pub entity_id: String,
    pub title: String,
    pub artists: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_https_url: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricVocalist {
    pub id: String,
    pub display_name: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricWord {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub id: String,
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub romanization: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vocalist_id: Option<String>,
    #[serde(default)]
    pub words: Vec<LyricWord>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricMetadata {
    pub source_label: String,
    /// BCP 47 tag of the sung language when the provider knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translated_language: Option<String>,
    pub offset_ms: i64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LyricSyncMode {
    Unsynchronized,
    Line,
    Word,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricDocument {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<SongComment>,
    pub song_id: String,
    pub sync_mode: LyricSyncMode,
    pub metadata: LyricMetadata,
    #[serde(default)]
    pub vocalists: Vec<LyricVocalist>,
    pub lines: Vec<LyricLine>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongComment {
    pub id: String,
    pub content: String,
    pub author: String,
    pub liked_count: u64,
    /// Whether the signed-in viewer has liked this comment.
    #[serde(default)]
    pub is_liked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<CommentReplyTarget>,
    /// IP region label reported by the service, when it exposes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentReplyTarget {
    pub author: String,
    pub content: String,
}

#[cfg(test)]
mod profile_compat_tests {
    use super::*;
    use crate::DEFAULT_PROFILE_ID;
    use serde_json::json;

    #[test]
    fn legacy_track_reference_and_share_target_use_default_profile() {
        let reference: ProviderTrackReference = serde_json::from_value(json!({
            "providerId": "qqmusic",
            "trackId": "song-1"
        }))
        .expect("legacy track reference deserializes");
        assert_eq!(reference.profile_id, DEFAULT_PROFILE_ID);

        let target: ShareTarget = serde_json::from_value(json!({
            "providerId": "qqmusic",
            "entityKind": "song",
            "entityId": "song-1",
            "title": "Song",
            "artists": []
        }))
        .expect("legacy share target deserializes");
        assert_eq!(target.profile_id, DEFAULT_PROFILE_ID);
    }
}
