//! Error mapping from the pinned `qqmusic-api` surface into YAQMC errors.
//! Production A/B signing stays on in-tree MD5 `zzb` (Keep).

use qqmusic_api::{NetworkErrorKind, QmError, QrLoginReason};

use crate::qqmusic::QQMusicError;

pub(crate) fn map_phone_login_error(error: QmError) -> QQMusicError {
    match error {
        QmError::Login { code: 20271, .. } => QQMusicError::VerificationCodeInvalid,
        QmError::Login { code: 20279, .. } => QQMusicError::DeviceLimit,
        QmError::Login { code: 104604, .. } => QQMusicError::RateLimited,
        QmError::Login {
            code: 20272 | 20277 | 20278 | 20450,
            ..
        } => QQMusicError::AuthorizationRejected,
        QmError::Login {
            code: 20261 | 20274,
            ..
        } => QQMusicError::InvalidRequest,
        other => map_qmapi_error(other),
    }
}

pub(crate) fn map_qmapi_error(error: QmError) -> QQMusicError {
    match error {
        QmError::Network(network) => match network.kind {
            NetworkErrorKind::Timeout => QQMusicError::Timeout,
            NetworkErrorKind::Cancelled => QQMusicError::Cancelled,
            NetworkErrorKind::Connect
            | NetworkErrorKind::Builder
            | NetworkErrorKind::Redirect
            | NetworkErrorKind::Body
            | NetworkErrorKind::Other => QQMusicError::Offline,
        },
        QmError::Http {
            status: 401 | 403, ..
        } => QQMusicError::AuthenticationExpired,
        QmError::Http { status: 404, .. } => QQMusicError::NotFound,
        QmError::Http { status: 429, .. } => QQMusicError::RateLimited,
        QmError::Http { status: 408, .. } => QQMusicError::Timeout,
        QmError::Http { .. } => QQMusicError::Offline,
        QmError::RateLimited => QQMusicError::RateLimited,
        QmError::CgiApi { code: 10004, .. } => QQMusicError::Unavailable,
        QmError::CredentialExpired(_)
        | QmError::CredentialInvalid(_)
        | QmError::CredentialRefresh(_) => QQMusicError::AuthenticationExpired,
        QmError::QrLogin {
            reason: QrLoginReason::Refused,
        } => QQMusicError::AuthorizationRejected,
        QmError::QrLogin {
            reason: QrLoginReason::Timeout,
        } => QQMusicError::Timeout,
        QmError::QrLogin { .. } => QQMusicError::Protocol,
        // Generic Login is used for server-side business failures and must
        // never be rendered as an authorization refusal.
        QmError::Login { .. } => QQMusicError::Protocol,
        QmError::GlobalApi { .. } | QmError::CgiApi { .. } => QQMusicError::SchemaChanged,
        QmError::SignatureRequired | QmError::Protocol { .. } => QQMusicError::Protocol,
        QmError::Deserialize(_) | QmError::ApiData(_) | QmError::JsonPath(_) => {
            QQMusicError::MalformedResponse
        }
        QmError::ValueError(_) => QQMusicError::InvalidRequest,
        QmError::Io(_) | QmError::Other(_) => QQMusicError::Offline,
    }
}

#[cfg(test)]
mod tests {
    use qqmusic_api::{NetworkError, NetworkErrorKind, QmError, QrLoginReason};

    use super::*;
    #[test]
    fn map_phone_login_error_preserves_business_codes() {
        assert!(matches!(
            map_phone_login_error(QmError::Login {
                message: "invalid code".into(),
                code: 20271,
            }),
            QQMusicError::VerificationCodeInvalid
        ));
        assert!(matches!(
            map_phone_login_error(QmError::Login {
                message: "device limit".into(),
                code: 20279,
            }),
            QQMusicError::DeviceLimit
        ));
        assert!(matches!(
            map_phone_login_error(QmError::Login {
                message: "rate limited".into(),
                code: 104604,
            }),
            QQMusicError::RateLimited
        ));
        for code in [20272, 20277, 20278, 20450] {
            assert!(matches!(
                map_phone_login_error(QmError::Login {
                    message: "restricted".into(),
                    code,
                }),
                QQMusicError::AuthorizationRejected
            ));
        }
        for code in [20261, 20274] {
            assert!(matches!(
                map_phone_login_error(QmError::Login {
                    message: "invalid request".into(),
                    code,
                }),
                QQMusicError::InvalidRequest
            ));
        }
    }

    #[test]
    fn map_qmapi_error_preserves_timeout_cancel_rate_limit_and_auth() {
        assert!(matches!(
            map_qmapi_error(QmError::Network(NetworkError {
                kind: NetworkErrorKind::Timeout,
                message: "t".into(),
            })),
            QQMusicError::Timeout
        ));
        assert!(matches!(
            map_qmapi_error(QmError::Network(NetworkError {
                kind: NetworkErrorKind::Cancelled,
                message: "c".into(),
            })),
            QQMusicError::Cancelled
        ));
        assert!(matches!(
            map_qmapi_error(QmError::RateLimited),
            QQMusicError::RateLimited
        ));
        assert!(matches!(
            map_qmapi_error(QmError::CredentialExpired("x".into())),
            QQMusicError::AuthenticationExpired
        ));
        assert!(matches!(
            map_qmapi_error(QmError::QrLogin {
                reason: QrLoginReason::Refused
            }),
            QQMusicError::AuthorizationRejected
        ));
        for reason in [
            QrLoginReason::MissingCredential,
            QrLoginReason::LoginFailed,
            QrLoginReason::FlowEnded,
        ] {
            assert!(matches!(
                map_qmapi_error(QmError::QrLogin { reason }),
                QQMusicError::Protocol
            ));
        }
        assert!(matches!(
            map_qmapi_error(QmError::QrLogin {
                reason: QrLoginReason::Timeout
            }),
            QQMusicError::Timeout
        ));
        assert!(matches!(
            map_qmapi_error(QmError::Login {
                message: "loginFailed".into(),
                code: -1,
            }),
            QQMusicError::Protocol
        ));
        assert!(matches!(
            map_qmapi_error(QmError::Http {
                status: 401,
                body: String::new(),
            }),
            QQMusicError::AuthenticationExpired
        ));
        assert!(matches!(
            map_qmapi_error(QmError::Http {
                status: 404,
                body: String::new(),
            }),
            QQMusicError::NotFound
        ));
        assert!(matches!(
            map_qmapi_error(QmError::GlobalApi {
                code: -1,
                data: String::new(),
            }),
            QQMusicError::SchemaChanged
        ));
        assert!(matches!(
            map_qmapi_error(QmError::SignatureRequired),
            QQMusicError::Protocol
        ));
        assert!(matches!(
            map_qmapi_error(QmError::ValueError("bad".into())),
            QQMusicError::InvalidRequest
        ));
    }
}
