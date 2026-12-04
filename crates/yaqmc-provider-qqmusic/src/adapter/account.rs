use crate::qqmusic::account as local;
use yaqmc_provider_api as api;

impl From<local::AccountEntitlement> for api::AccountEntitlement {
    fn from(value: local::AccountEntitlement) -> Self {
        Self {
            tier: match value.tier {
                local::EntitlementTier::Free => api::EntitlementTier::Free,
                local::EntitlementTier::GreenDiamond => api::EntitlementTier::GreenDiamond,
                local::EntitlementTier::SuperVip => api::EntitlementTier::SuperVip,
                local::EntitlementTier::Unknown => api::EntitlementTier::Unknown,
            },
            membership: value.membership,
            expires_at_ms: value.expires_at_ms,
            secondary_entitlements: value.secondary_entitlements,
            permitted_qualities: value.permitted_qualities,
            observed_maximum_quality: value.observed_maximum_quality,
            restrictions: value.restrictions,
        }
    }
}

impl From<local::AccountState> for api::AccountState {
    fn from(state: local::AccountState) -> Self {
        macro_rules! map_states {
            ($($variant:ident { $($field:ident),+ $(; $converted:ident => $value:expr)? }),+ $(,)?) => {
                match state {
                    $(local::AccountState::$variant { $($field,)+ $($converted,)? } =>
                        Self::$variant { $($field,)+ $($converted: $value,)? },)+
                }
            };
        }
        map_states! {
            Guest { profile, entitlement },
            RestoringSession { profile, entitlement },
            StartingLogin { attempt_id, owner_lease_id, poll_after_ms, profile, entitlement },
            WaitingForScan { attempt_id, owner_lease_id, qr_image_data_uri, expires_at_ms, poll_after_ms, launch_url, profile, entitlement },
            WaitingForConfirmation { attempt_id, owner_lease_id, expires_at_ms, poll_after_ms, profile, entitlement },
            Authenticated { profile; entitlement => entitlement.into() },
            SessionExpired { profile; entitlement => entitlement.map(Into::into) },
            ReauthenticationRequired { profile; entitlement => entitlement.map(Into::into) },
            SecureStoreUnavailable { profile; entitlement => entitlement.map(Into::into) },
            Cancelled { attempt_id, profile, entitlement },
            Expired { attempt_id, profile, entitlement },
            Rejected { attempt_id, profile, entitlement },
            NetworkError { attempt_id, profile, entitlement },
            ProtocolError { attempt_id, profile, entitlement },
        }
    }
}

impl local::AccountSnapshot {
    pub(super) fn into_scoped(self, profile: &api::ProviderProfileKey) -> api::AccountSnapshot {
        api::AccountSnapshot {
            provider_id: profile.provider_id.clone(),
            profile_id: profile.profile_id.clone(),
            account: self.account.into(),
            revision: self.revision,
            capabilities: self.capabilities,
        }
    }
}

impl local::AccountPlaylistSummary {
    pub(super) fn into_scoped(
        self,
        profile: &api::ProviderProfileKey,
    ) -> api::AccountPlaylistSummary {
        api::AccountPlaylistSummary {
            provider_id: profile.provider_id.clone(),
            profile_id: profile.profile_id.clone(),
            id: self.id,
            reference: self.reference,
            title: self.title,
            description: self.description,
            owner: self.owner,
            artwork: self.artwork,
            ownership: self.ownership,
            capabilities: self.capabilities,
            track_count: self.track_count,
            updated_at_ms: self.updated_at_ms,
        }
    }
}

impl From<api::AccountPlaylistSummary> for local::AccountPlaylistSummary {
    fn from(value: api::AccountPlaylistSummary) -> Self {
        Self {
            id: value.id,
            reference: value.reference,
            title: value.title,
            description: value.description,
            owner: value.owner,
            artwork: value.artwork,
            ownership: value.ownership,
            capabilities: value.capabilities,
            track_count: value.track_count,
            updated_at_ms: value.updated_at_ms,
        }
    }
}

impl local::PlaylistMutationResult {
    pub(super) fn into_scoped(
        self,
        profile: &api::ProviderProfileKey,
    ) -> api::PlaylistMutationResult {
        api::PlaylistMutationResult {
            client_operation_id: self.client_operation_id,
            status: self.status,
            playlist: self.playlist.map(|playlist| playlist.into_scoped(profile)),
            error_code: self.error_code,
            auth_revision: self.auth_revision,
        }
    }
}

impl local::RemotePlayHistoryItem {
    pub(super) fn into_scoped(
        self,
        profile: &api::ProviderProfileKey,
    ) -> api::ProviderResult<api::RemotePlayHistoryItem> {
        Ok(api::RemotePlayHistoryItem {
            song: super::scoped_song(self.song, profile)?,
            played_at_ms: self.played_at_ms,
            source: match self.source {
                local::RemotePlayHistorySource::QqmusicAccount => {
                    api::RemotePlayHistorySource::QqmusicAccount
                }
                local::RemotePlayHistorySource::LocalPlayback => {
                    api::RemotePlayHistorySource::LocalPlayback
                }
            },
        })
    }
}
